use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::time::Duration;

use leash_api::{
    check_runtime_dir, runtime_dir, ClientMessage, LocalClient, Query, QueryResult, RecordSummary,
    RequestId, ServerMessage, LIVE_SOCKET_NAME,
};
use leash_store::Archive;

const PAGE: NonZeroU16 = NonZeroU16::new(100).unwrap();

pub fn is_command(command: &str) -> bool {
    matches!(
        command,
        "diff" | "search" | "links" | "effects" | "index-vectors" | "file" | "export" | "restore"
    )
}

pub fn run(args: Vec<String>) -> Result<(), String> {
    match args.as_slice() {
        [command, before, after] if command == "diff" => {
            let id = |v: &str| v.parse().map_err(|e: leash_model::IdError| e.to_string());
            let QueryResult::FileDiff(diff) = query(Query::FileDiff {
                before: id(before)?,
                after: id(after)?,
            })?
            else {
                return Err("unexpected diff reply".into());
            };
            match diff {
                leash_api::FileDiff::Identical=>println!("Identical file bytes."),
                leash_api::FileDiff::Binary{before_bytes,after_bytes}=>println!("Binary files differ ({before_bytes} → {after_bytes} bytes)."),
                leash_api::FileDiff::TooLarge{before_bytes,after_bytes}=>println!("Comparison exceeds the display limit ({before_bytes} → {after_bytes} bytes). Export both versions for a full diff."),
                leash_api::FileDiff::Text{lines,omitted}=>{
                    for line in lines {
                        let (mark,num)=if let Some(n)=line.before {('-',n)} else {('+',line.after.unwrap_or_default())};
                        println!("{mark}{num:>5}  {}{}",line.text.escape_debug(),if line.clipped {"…"} else {""});
                        if !line.newline && !line.clipped {println!("         [no final newline]");}
                    }
                    if omitted>0 {println!("{omitted} more changed lines.");}
                }
            }
        }
        [command, path] if command == "index-vectors" => {
            let model = word_model(path)?;
            let url = std::env::var("LEASH_DATABASE_URL")
                .map_err(|_| "set LEASH_DATABASE_URL for indexing")?;
            let mut store = leash_store::Store::open(&url).map_err(|e| e.to_string())?;
            let total = store
                .index_vectors(&model)
                .map_err(|e| format!("could not index vectors (PostgreSQL needs pgvector): {e}"))?;
            println!("Indexed {total} records with {}.", model.id);
        }
        [command, flag, path, terms @ ..]
            if command == "search" && flag == "--vector" && !terms.is_empty() =>
        {
            let model = word_model(path)?;
            let vector = model
                .embed(&terms.join(" "))
                .ok_or("the query has no terms in the local embedding vocabulary")?;
            let QueryResult::SearchVector(result) = query(Query::SearchVector {
                model: model.id,
                vector,
                limit: PAGE,
            })?
            else {
                return Err("the daemon returned an unexpected vector search reply".into());
            };
            if result.items.is_empty() {
                println!("No matching records.");
            }
            for hit in &result.items {
                print_record(hit);
            }
            more(result.truncated);
        }
        [command, flag, ..] if command == "search" && flag == "--vector" => {
            return Err("usage: leash search --vector MODEL.vec WORDS".into())
        }
        [command, terms @ ..] if command == "search" && !terms.is_empty() => {
            let QueryResult::SearchText(results) = query(Query::SearchText {
                term: terms.join(" "),
                limit: PAGE,
            })?
            else {
                return Err("the daemon returned an unexpected search reply".into());
            };
            if results.items.is_empty() {
                println!("No matching records.");
            }
            for hit in &results.items {
                print_record(hit);
            }
            more(results.truncated);
        }
        [command, record] if command == "links" => {
            let record = record
                .parse()
                .map_err(|error: leash_model::IdError| error.to_string())?;
            let QueryResult::Linked(links) = query(Query::Linked { record })? else {
                return Err("the daemon returned an unexpected links reply".into());
            };
            for edge in links.outgoing {
                println!("→ {}  {}", edge.kind, edge.to);
            }
            for edge in links.incoming.items {
                println!("← {}  {}  {}", edge.kind, edge.from.record, edge.from.grade);
            }
            more(links.incoming.truncated);
        }
        [command, call] if command == "effects" => {
            let call = call
                .parse()
                .map_err(|error: leash_model::IdError| error.to_string())?;
            let QueryResult::FileEffects(effects) = query(Query::FileEffects { call })? else {
                return Err("the daemon returned an unexpected file effects reply".into());
            };
            for effect in effects.items {
                print_record(&effect.observation);
                if let Some(path) = effect.path {
                    println!("  {}", path.escape_debug());
                }
                if let Some(owner) = effect.attribution {
                    print_owner(&owner);
                }
            }
            more(effects.truncated);
        }
        [command, file] if command == "file" => {
            let file = file
                .parse()
                .map_err(|error: leash_model::IdError| error.to_string())?;
            let QueryResult::FileStory(story) = query(Query::FileStory { file, limit: PAGE })?
            else {
                return Err("the daemon returned an unexpected file story reply".into());
            };
            for version in story.items {
                print_record(&version.observation);
                if let Some(harness) = version.harness {
                    println!("  writer harness {}", harness.escape_debug());
                }
                if let Some(path) = version.path {
                    println!("  {}", path.escape_debug());
                }
                if let Some(owner) = version.attribution {
                    print_owner(&owner);
                }
                if let Some(bytes) = version.bytes {
                    println!("  held {} bytes  {}", bytes.length, bytes.slice);
                }
            }
            more(story.truncated);
        }
        [command, observation, destination] if matches!(command.as_str(), "export" | "restore") => {
            let observation = observation
                .parse()
                .map_err(|error: leash_model::IdError| error.to_string())?;
            let QueryResult::FileVersion(version) = query(Query::FileVersion { observation })?
            else {
                return Err("the daemon returned an unexpected file version reply".into());
            };
            let bytes = version
                .bytes
                .ok_or("that version has no verified and exportable file bytes")?;
            let custody = std::env::var_os("LEASH_CUSTODY_DIR")
                .filter(|path| !path.is_empty())
                .ok_or("set LEASH_CUSTODY_DIR to the daemon's local custody directory")?;
            let archive =
                Archive::open(PathBuf::from(custody)).map_err(|error| error.to_string())?;
            let destination = Path::new(destination);
            if command == "export" {
                archive
                    .export(&bytes, destination)
                    .map_err(|error| error.to_string())?;
                println!("Exported {} bytes.", bytes.length);
            } else {
                #[cfg(any(target_os = "linux", target_vendor = "apple"))]
                {
                    let previous = archive
                        .restore(&version.host, &bytes, destination)
                        .map_err(|error| error.to_string())?;
                    println!(
                        "Restored the file. Previous bytes are held as {}.",
                        previous.blob
                    );
                }
                #[cfg(not(any(target_os = "linux", target_vendor = "apple")))]
                return Err(
                    "in-place restore requires atomic file exchange on this platform".into(),
                );
            }
        }
        _ => {
            return Err(
                "see leash --help for search, links, file, export and restore arguments".into(),
            )
        }
    }
    Ok(())
}

fn query(query: Query) -> Result<QueryResult, String> {
    let socket = if let Some(socket) =
        std::env::var_os("LEASH_SOCKET").filter(|path| !path.is_empty())
    {
        PathBuf::from(socket)
    } else {
        let runtime = runtime_dir();
        check_runtime_dir(&runtime).map_err(|error| format!("cannot discover leashd: {error}"))?;
        runtime.join(LIVE_SOCKET_NAME)
    };
    let mut client = LocalClient::connect(&socket)
        .map_err(|error| format!("cannot connect to leashd: {error}"))?;
    client
        .stream()
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| error.to_string())?;
    client
        .send(&ClientMessage::Query {
            request_id: RequestId(1),
            query,
        })
        .map_err(|error| error.to_string())?;
    match client.receive().map_err(|error| error.to_string())? {
        Some(ServerMessage::QueryResult {
            request_id: RequestId(1),
            result,
            ..
        }) => Ok(result),
        Some(ServerMessage::Refused {
            request_id: RequestId(1),
            error,
            ..
        }) => Err(format!("the daemon refused this query: {error:?}")),
        _ => Err("the daemon closed or returned an unexpected reply".into()),
    }
}

fn print_record(record: &RecordSummary) {
    println!(
        "{}  {}  {}  {}",
        record.at, record.kind, record.grade, record.record
    );
    if let Some(preview) = &record.preview {
        println!(
            "  {}{}",
            preview.text.escape_debug(),
            if preview.more { "…" } else { "" }
        );
    }
}

fn more(truncated: bool) {
    if truncated {
        println!("More records match than this page can show.");
    }
}

fn print_owner(owner: &leash_model::FileOwner) {
    use leash_model::AttributionBasis::*;
    let basis = match owner.basis {
        Reported => "reported by source",
        ProcessSession => "audit session and tool window",
        CorroboratedAudit => "held version linked to an audited write",
        CorroboratedSession => "held version linked to one audited session",
        NamedPath => "named path and tool window",
        Ambiguous => "ambiguous",
        Session => "session only",
        Unowned => "unowned",
    };
    println!("  {basis}");
    if let Some(session) = &owner.session {
        println!("  session {session}");
    }
    if let Some(call) = &owner.call {
        println!("  call {call}");
    }
    for record in &owner.evidence {
        println!("  evidence {record}");
    }
}

fn word_model(path: &str) -> Result<leash_store::EmbeddingModel, String> {
    let file =
        std::fs::File::open(path).map_err(|e| format!("opening the embedding model: {e}"))?;
    leash_store::EmbeddingModel::read(std::io::BufReader::new(file)).map_err(|e| e.to_string())
}
