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
    let archive = Archive::open(root).map_err(|error| error.to_string())?;
    let report = input
        .import::<false>(&host, seen, &archive, &mut store)
        .map_err(|error| error.to_string())?;
    println!(
        "Imported {} new records. {} transcript items had named gaps.",
        report.new_records, report.gaps
    );
    Ok(())
}
