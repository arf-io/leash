use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use leash_capture::native::{import, Format};
use leash_model::Timestamp;
use leash_store::{Archive, Store};

enum Reader {
    Lines(Format),
    Cline,
    Agy,
    Aider,
    Gemini,
    OpenCode,
    Hermes,
    Fx,
}

pub fn run(args: Vec<String>) -> Result<(), String> {
    let [format, source] = args.as_slice() else {
        return Err(
            "usage: leash import-transcript {codex|claude|hermes|fx|cline|opencode|gemini|aider|agy} SOURCE"
                .into(),
        );
    };
    let reader =
        match format.as_str() {
            "codex" => Reader::Lines(Format::Codex),
            "claude" => Reader::Lines(Format::ClaudeCode),
            "cline" => Reader::Cline,
            "agy" => Reader::Agy,
        "aider" => Reader::Aider,
        "gemini" => Reader::Gemini,
            "opencode" => Reader::OpenCode,
            "hermes" => Reader::Hermes,
            "fx" => Reader::Fx,
            _ => return Err(
                "the native reader accepts codex, claude, hermes, fx, cline, opencode, gemini, aider and agy"
                    .into(),
            ),
        };
    let host = std::env::var("LEASH_HOST_ID")
        .ok()
        .and_then(|value| value.parse().ok())
        .ok_or("set LEASH_HOST_ID to the host's Leash ID")?;
    let url = std::env::var("LEASH_DATABASE_URL")
        .map_err(|_| "set LEASH_DATABASE_URL for transcript import")?;
    let root = std::env::var_os("LEASH_CUSTODY_DIR")
        .filter(|path| !path.is_empty())
        .ok_or("set LEASH_CUSTODY_DIR for transcript import")?;
    let seen = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_micros()).ok())
        .and_then(|micros| Timestamp::from_unix_micros(micros).ok())
        .ok_or("the local clock is outside the supported range")?;
    let mut store =
        Store::open(&url).map_err(|_| "could not open the transcript import database")?;
    let archive = Archive::open(PathBuf::from(root)).map_err(|error| error.to_string())?;
    let report = match reader {
        Reader::Fx => {
            leash_capture::fx::import(Path::new(source), &host, seen, &archive, &mut store)
        }
        Reader::Cline => {
            leash_capture::cline::import(Path::new(source), &host, seen, &archive, &mut store)
        }
        Reader::Agy => {
            leash_capture::agy::import(Path::new(source), &host, seen, &archive, &mut store)
        }
        Reader::Aider => {
            leash_capture::aider::import(Path::new(source), &host, seen, &archive, &mut store)
        }
        Reader::Gemini => {
            leash_capture::gemini::import(Path::new(source), &host, seen, &archive, &mut store)
        }
        Reader::OpenCode => {
            leash_capture::opencode::import(Path::new(source), &host, seen, &archive, &mut store)
        }
        Reader::Hermes => leash_capture::hermes::import_messages(
            Path::new(source),
            &host,
            seen,
            &archive,
            &mut store,
        ),
        Reader::Lines(reader) => {
            let input =
                File::open(source).map_err(|error| format!("cannot open transcript: {error}"))?;
            import(
                BufReader::new(input),
                reader,
                source,
                &host,
                seen,
                &archive,
                &mut store,
            )
        }
    }
    .map_err(|error| error.to_string())?;
    println!(
        "Imported {} new records. {} transcript items had named gaps.",
        report.new_records, report.gaps
    );
    Ok(())
}
