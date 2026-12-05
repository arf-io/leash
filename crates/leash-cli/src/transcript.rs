use std::time::{SystemTime, UNIX_EPOCH};

use leash_capture::transcript::Transcript;
use leash_model::Timestamp;
use leash_store::{Archive, Store};

pub fn run(args: Vec<String>) -> Result<(), String> {
    let [format, source] = args.as_slice() else {
        return Err(
            "usage: leash import-transcript {codex|claude|hermes|fx|cline|opencode|gemini|aider|agy} SOURCE"
                .into(),
        );
    };
    let harness = format
        .parse()
        .map_err(|_| format!("unknown native transcript format {format:?}"))?;
    let input = Transcript {
        harness,
        path: source.into(),
    };
    let (host, seen, archive, mut store) = destination()?;
    let report = input
        .import::<false>(&host, seen, &archive, &mut store)
        .map_err(|error| error.to_string())?;
    println!(
        "Imported {} new records. {} transcript items had named gaps.",
        report.new_records, report.gaps
    );
    Ok(())
}

fn destination() -> Result<(leash_model::HostId, Timestamp, Archive, Store), String> {
    let host = std::env::var("LEASH_HOST_ID")
        .ok()
        .and_then(|value| value.parse().ok())
        .ok_or("set LEASH_HOST_ID to the host's Leash ID")?;
    let url = std::env::var("LEASH_DATABASE_URL")
        .map_err(|_| "set LEASH_DATABASE_URL for history import")?;
    let root = std::env::var_os("LEASH_CUSTODY_DIR")
        .filter(|path| !path.is_empty())
        .ok_or("set LEASH_CUSTODY_DIR for history import")?;
    let seen = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_micros()).ok())
        .and_then(|micros| Timestamp::from_unix_micros(micros).ok())
        .ok_or("the local clock is outside the supported range")?;
    let store = Store::open(&url).map_err(|_| "could not open the history import database")?;
    let archive = Archive::open(root).map_err(|error| error.to_string())?;
    Ok((host, seen, archive, store))
}

pub fn vault(args: Vec<String>) -> Result<(), String> {
    let [root] = args.as_slice() else {
        return Err("usage: leash import-vault ROOT".into());
    };
    let (host, seen, archive, mut store) = destination()?;
    let report = leash_capture::vault::import(
        std::path::Path::new(root),
        &host,
        seen,
        &archive,
        &mut store,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Imported {} new records from {} vault versions.",
        report.new_records, report.gaps
    );
    Ok(())
}

pub fn archive(args: Vec<String>) -> Result<(), String> {
    let [source, digest] = args.as_slice() else {
        return Err("usage: leash import-archive ROOT MANIFEST_SHA256".into());
    };
    let root = std::env::var_os("LEASH_CUSTODY_DIR")
        .filter(|path| !path.is_empty())
        .ok_or("set LEASH_CUSTODY_DIR for archive import")?;
    let archive = Archive::open(root).map_err(|e| e.to_string())?;
    let files = archive
        .import_manifest(std::path::Path::new(source), digest)
        .map_err(|e| e.to_string())?;
    for (path, file) in files {
        println!(
            "{}",
            serde_json::json!({"path":path,"blob":file.blob,"bytes":file.bytes})
        );
    }
    Ok(())
}

pub fn backups(args: Vec<String>) -> Result<(), String> {
    let [source, root] = args.as_slice() else {
        return Err("usage: leash import-backups TRANSCRIPT FILE_HISTORY_ROOT".into());
    };
    let (host, seen, archive, mut store) = destination()?;
    let report = leash_capture::backups::import::<false>(
        source.as_ref(),
        root.as_ref(),
        &host,
        seen,
        &archive,
        &mut store,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Imported {} new backup records. {} backups were unavailable.",
        report.new_records, report.gaps
    );
    Ok(())
}

pub fn audit(args: Vec<String>) -> Result<(), String> {
    let [path] = args.as_slice() else {
        return Err("usage: leash import-audit JOURNAL.jsonl".into());
    };
    let (host, seen, archive, mut store) = destination()?;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let result = leash_capture::audit::import(
        std::io::BufReader::new(file),
        path,
        &host,
        seen,
        &archive,
        &mut store,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Imported {} new audit records. {} unrecognized operations.",
        result.new_records, result.gaps
    );
    Ok(())
}

pub fn git(args: Vec<String>) -> Result<(), String> {
    let (repo, rev) = match args.as_slice() {
        [repo] => (repo, "HEAD"),
        [repo, rev] => (repo, rev.as_str()),
        _ => return Err("usage: leash import-git WORKTREE [REVISION]".into()),
    };
    let (host, seen, archive, mut store) = destination()?;
    let (added, matched) =
        leash_capture::git::import(repo.as_ref(), rev, &host, seen, &archive, &mut store)
            .map_err(|e| e.to_string())?;
    println!("Imported {added} new records. {matched} changed files match a held version.");
    Ok(())
}
