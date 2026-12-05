use std::process::ExitCode;

#[cfg(unix)]
mod collector_worker;

#[cfg(unix)]
use leashd::clock;

#[cfg(unix)]
fn main() -> ExitCode {
    use std::{env, path::Path, sync::Arc};

    use collector_worker::Collector;
    use leash_store::Archive;
    use leashd::{project_view, serve_store, ProjectView};

    let (Ok(database), Some(runtime), Some(custody)) = (
        env::var("LEASH_DATABASE_URL"),
        env::var_os("LEASH_RUNTIME_DIR").filter(|path| !path.is_empty()),
        env::var_os("LEASH_CUSTODY_DIR").filter(|path| !path.is_empty()),
    ) else {
        eprintln!("leashd: set LEASH_DATABASE_URL, LEASH_RUNTIME_DIR and LEASH_CUSTODY_DIR");
        return ExitCode::FAILURE;
    };
    let collector = match Collector::configured() {
        Ok(collector) => collector,
        Err(error) => {
            eprintln!("leashd: {error}");
            return ExitCode::FAILURE;
        }
    };
    let Ok(archive) = Archive::open(custody) else {
        eprintln!("leashd: could not open custody");
        return ExitCode::FAILURE;
    };
    let archive = Arc::new(archive);
    let capture_database = database.clone();
    let capture_archive = Arc::clone(&archive);
    let start_capture = move || match collector {
        Some(collector) => collector.start(capture_database, capture_archive),
        None => Ok(()),
    };
    let pack_name = env::var("LEASH_PACK_NAME")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "history".into());
    let project: Arc<ProjectView> = Arc::new(move |snapshot, query, through| {
        project_view(snapshot, &archive, query, through, &pack_name)
    });
    if let Err(error) = serve_store(database, Path::new(&runtime), project, start_capture) {
        eprintln!("leashd: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(not(unix))]
fn main() -> ExitCode {
    eprintln!("leashd: the Live API requires a Unix socket");
    ExitCode::FAILURE
}
