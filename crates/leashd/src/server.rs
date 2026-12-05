use std::io;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, SystemTime};

use leash_model::Timestamp;
use leash_store::{Store, StoreError};

use crate::{serve_peer, Connection, LocalListener, ProjectView, StoreViews, Wake};

const REQUEST_LIMIT: NonZeroUsize = NonZeroUsize::new(64 * 1024).unwrap();
const REPLAY_PAGE: NonZeroUsize = NonZeroUsize::new(64).unwrap();

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("could not listen for changes in the record store")]
    Store(#[from] StoreError),
    #[error("could not listen on the local Live API socket")]
    Socket(#[from] io::Error),
    #[error("could not start the collector worker")]
    Startup(#[source] io::Error),
}

/// Run the local daemon. Register for commit hints before accepting clients.
pub fn serve_store(
    database: String,
    runtime: &Path,
    project: Arc<ProjectView>,
    start_capture: impl FnOnce() -> io::Result<()>,
) -> Result<(), ServerError> {
    let notices = read_notices(&database)?;
    let listener = LocalListener::bind(runtime)?;
    let database: Arc<str> = database.into();
    let wakes = Arc::new(WakeRegistry::default());
    {
        let database = Arc::clone(&database);
        let wakes = Arc::clone(&wakes);
        thread::Builder::new()
            .name("leash-store-notices".into())
            .spawn(move || broadcast(notices, &database, &wakes))?;
    }
    start_capture().map_err(ServerError::Startup)?;

    loop {
        let stream = match listener.accept() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        let database = Arc::clone(&database);
        let wakes = Arc::clone(&wakes);
        let project = Arc::clone(&project);
        thread::Builder::new()
            .name("leash-live-peer".into())
            .spawn(move || {
                let source =
                    Store::open(&database).and_then(|store| StoreViews::new(store, project));
                let Ok(source) = source else {
                    eprintln!("leashd: could not open the record store for a Live API peer");
                    return;
                };
                if let Err(error) = serve_peer(
                    stream,
                    Connection::new(source, REPLAY_PAGE),
                    REQUEST_LIMIT,
                    |wake| Ok(wakes.register(wake)),
                    clock,
                ) {
                    eprintln!("leashd: {error}");
                }
            })?;
    }
}

pub fn clock() -> Timestamp {
    let micros = match SystemTime::now().duration_since(SystemTime::UNIX_EPOCH) {
        Ok(now) => now.as_micros() as i128,
        Err(before) => -(before.duration().as_micros() as i128),
    };
    i64::try_from(micros)
        .ok()
        .and_then(|micros| Timestamp::from_unix_micros(micros).ok())
        .unwrap_or_else(|| Timestamp::from_unix_micros(0).unwrap())
}

fn read_notices(database: &str) -> Result<Store, StoreError> {
    let mut store = Store::open(database)?;
    store.listen()?;
    Ok(store)
}

fn broadcast(mut store: Store, database: &str, wakes: &WakeRegistry) {
    loop {
        match store.wait(Duration::from_secs(1)) {
            Ok(true) => wakes.notify(),
            Ok(false) => {}
            Err(_) => {
                store = loop {
                    thread::sleep(Duration::from_millis(250));
                    if let Ok(reconnected) = read_notices(database) {
                        break reconnected;
                    }
                };
                wakes.notify();
            }
        }
    }
}

#[derive(Default)]
struct WakeRegistry(Mutex<Vec<Weak<Wake>>>);

impl WakeRegistry {
    fn register(&self, wake: Wake) -> Arc<Wake> {
        let keep = Arc::new(wake);
        let mut registrations = self.0.lock().expect("wake registration lock");
        registrations.retain(|wake| wake.strong_count() > 0);
        registrations.push(Arc::downgrade(&keep));
        keep
    }

    fn notify(&self) {
        let mut registrations = self.0.lock().expect("wake registration lock");
        registrations.retain(|registration| {
            let Some(wake) = registration.upgrade() else {
                return false;
            };
            wake.notify();
            true
        });
    }
}
