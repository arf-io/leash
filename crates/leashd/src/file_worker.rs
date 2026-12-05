use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use leash_capture::file::observe_file;
use leash_model::{Draft, Grade, HostId, Kind, Plane, Producer, Subject, Surface};
use leash_store::{Archive, Store, StoreError};
use serde_json::json;

use crate::clock;

pub struct FileWatcher {
    host: HostId,
    paths: Vec<PathBuf>,
}

impl FileWatcher {
    pub fn configured() -> Result<Option<Self>, &'static str> {
        let Some(value) = std::env::var_os("LEASH_WATCH_FILES").filter(|v| !v.is_empty()) else {
            return Ok(None);
        };
        let paths: Vec<_> = std::env::split_paths(&value).collect();
        if paths
            .iter()
            .any(|path| !path.is_absolute() || path.to_str().is_none())
        {
            return Err("LEASH_WATCH_FILES must contain absolute UTF-8 paths");
        }
        let host = std::env::var("LEASH_HOST_ID")
            .ok()
            .and_then(|host| host.parse().ok())
            .ok_or("LEASH_HOST_ID must be this host's Leash ID when file watching is enabled")?;
        Ok(Some(Self { host, paths }))
    }

    pub fn start(self, database: &str, archive: Arc<Archive>) -> io::Result<()> {
        let mut store = Store::open(database).map_err(io::Error::other)?;
        let database = database.to_owned();
        std::thread::Builder::new()
            .name("leash-files".into())
            .spawn(move || {
                let mut unavailable = BTreeSet::new();
                loop {
                    if self.scan(&mut store, &archive, &mut unavailable).is_err() {
                        eprintln!("leashd: file scan could not commit and will be retried");
                        while Store::open(&database)
                            .map(|reopened| store = reopened)
                            .is_err()
                        {
                            std::thread::sleep(Duration::from_secs(1));
                        }
                    }
                    std::thread::sleep(Duration::from_millis(750));
                }
            })?;
        Ok(())
    }

    fn scan(
        &self,
        store: &mut Store,
        archive: &Archive,
        unavailable: &mut BTreeSet<PathBuf>,
    ) -> Result<(), StoreError> {
        for path in &self.paths {
            let name = path
                .to_str()
                .expect("watch configuration validated UTF-8 paths");
            let previous = store.snapshot()?.latest_file_scan(&self.host, name)?;
            let at = clock();
            let records = match observe_file(
                archive,
                &self.host,
                path,
                previous.as_ref().map(|row| &row.record),
                at,
            ) {
                Ok(records) => {
                    unavailable.remove(path);
                    records
                }
                Err(_) if !unavailable.contains(path) => {
                    // The failed observation establishes no deletion or version.
                    let gap = Draft {
                        kind: Kind::Gap, plane: Plane::Proof, at, seen: at,
                        host: self.host.clone(), producer: Producer { surface: Surface::Files, key: None },
                        subject: Subject::default(), refs: Vec::new(),
                        body: json!({"path": name, "reason": "the scan could not hold a stable copy"}),
                        grade: Grade::Gap, raw: None, source: None, receipt: None,
                    }.seal().map_err(|error| StoreError::View { collection: "file scan".into(), why: error.to_string() })?;
                    store.append(&[gap])?;
                    unavailable.insert(path.clone());
                    continue;
                }
                Err(_) => continue,
            };
            if records.is_empty() {
                continue;
            }
            let mut batch = store.batch()?;
            let latest = batch.latest_file_scan(&self.host, name)?;
            if latest.as_ref().map(|row| row.cursor) == previous.as_ref().map(|row| row.cursor) {
                batch.append(&records)?;
                batch.commit()?;
            }
        }
        Ok(())
    }
}
