use std::env;
use std::io;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use leash_capture::bridge::{collect_page, CollectError};
use leash_capture::checkpoint::{CheckpointError, CollectorStore};
use leash_capture::collector::legacy_host_id;
use leash_model::HostId;
use leash_store::{Archive, Store};
use serde_json::{Map, Value};

use crate::clock;

const COLLECTOR_FRAME_LIMIT: NonZeroUsize = NonZeroUsize::new(16 * 1024 * 1024).unwrap();
const COLLECTOR_INTERVAL: Duration = Duration::from_millis(250);

pub struct Collector {
    executable: PathBuf,
    read_host: HostId,
    options: Map<String, Value>,
}

impl Collector {
    pub fn configured() -> Result<Option<Self>, &'static str> {
        let Some(executable) = env::var_os("LEASH_COLLECTOR").filter(|path| !path.is_empty())
        else {
            return Ok(None);
        };
        let read_host = env::var("LEASH_COLLECTOR_READ_HOST")
            .ok()
            .and_then(|name| legacy_host_id(&name).ok())
            .ok_or("set LEASH_COLLECTOR_READ_HOST to the original read-host name")?;
        let options = match env::var("LEASH_COLLECTOR_OPTIONS") {
            Ok(options) => serde_json::from_str(&options)
                .map_err(|_| "LEASH_COLLECTOR_OPTIONS must hold a JSON object")?,
            Err(env::VarError::NotPresent) => Map::new(),
            Err(env::VarError::NotUnicode(_)) => {
                return Err("LEASH_COLLECTOR_OPTIONS must be UTF-8")
            }
        };
        Ok(Some(Self {
            executable: executable.into(),
            read_host,
            options,
        }))
    }

    pub fn start(self, database: String, archive: Arc<Archive>) -> io::Result<()> {
        let store = self.open_store(&database).map_err(io::Error::other)?;
        thread::Builder::new()
            .name("leash-collector".into())
            .spawn(move || self.run(&database, &archive, store))?;
        Ok(())
    }

    fn open_store(&self, database: &str) -> Result<CollectorStore, CheckpointError> {
        CollectorStore::new(Store::open(database)?, self.read_host.clone())
    }

    fn run(self, database: &str, archive: &Archive, mut store: CollectorStore) {
        loop {
            let started = Instant::now();
            if self.collect(&mut store, archive).is_ok() {
                thread::sleep(COLLECTOR_INTERVAL.saturating_sub(started.elapsed()));
                continue;
            }
            eprintln!("leashd: collector page failed and will be retried");
            store = loop {
                thread::sleep(Duration::from_secs(1));
                match self.open_store(database) {
                    Ok(reopened) => break reopened,
                    Err(_) => {
                        eprintln!("leashd: could not open the collector store and will retry")
                    }
                }
            };
        }
    }

    fn collect(&self, store: &mut CollectorStore, archive: &Archive) -> Result<(), CollectError> {
        let mut command = Command::new(&self.executable);
        command
            .env_remove("LEASH_DATABASE_URL")
            .stderr(Stdio::null());
        collect_page(
            store,
            archive,
            command,
            self.options.clone(),
            COLLECTOR_FRAME_LIMIT,
            clock(),
        )
        .map(|_| ())
    }
}
