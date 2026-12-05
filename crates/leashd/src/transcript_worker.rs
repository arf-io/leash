use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use leash_capture::transcript::{Harness, Transcript};
use leash_model::HostId;
use leash_store::{Archive, Store};

pub struct NativeCapture {
    host: HostId,
    sources: Vec<Transcript>,
}

impl NativeCapture {
    pub fn configured() -> Result<Option<Self>, &'static str> {
        let Some(value) = std::env::var_os("LEASH_TRANSCRIPTS") else {
            return Ok(None);
        };
        let sources: Vec<Transcript> =
            serde_json::from_str(value.to_str().ok_or("LEASH_TRANSCRIPTS must be UTF-8")?)
                .map_err(|_| {
                    "LEASH_TRANSCRIPTS must be a JSON list of native harness and path pairs"
                })?;
        if sources.is_empty() {
            return Ok(None);
        }
        if sources.iter().any(|s| !s.path.is_absolute()) {
            return Err("LEASH_TRANSCRIPTS requires absolute source paths");
        }
        let host = std::env::var("LEASH_HOST_ID")
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or("native capture requires LEASH_HOST_ID")?;
        Ok(Some(Self { host, sources }))
    }

    pub fn start(self, database: String, archive: Arc<Archive>) -> io::Result<()> {
        let mut store = Store::open(&database).map_err(io::Error::other)?;
        thread::Builder::new()
            .name("leash-transcripts".into())
            .spawn(move || {
                let mut last = vec![None; self.sources.len()];
                let mut failed = vec![false; self.sources.len()];
                loop {
                    for (i, source) in self.sources.iter().enumerate() {
                        let before = signature(source);
                        if before
                            .as_ref()
                            .is_ok_and(|stamp| last[i].as_ref() == Some(stamp))
                        {
                            continue;
                        }
                        // Remember only the inputs seen before reading. A concurrent append
                        // triggers a new pass, and durable IDs cover replay after restart.
                        let result = before
                            .map_err(leash_capture::native::ImportError::Io)
                            .and_then(|stamp| {
                                source.import::<true>(
                                    &self.host,
                                    crate::clock(),
                                    &archive,
                                    &mut store,
                                )?;
                                Ok(stamp)
                            });
                        let has_error = result.is_err();
                        if has_error && !failed[i] {
                            eprintln!(
                                "leashd: native source {} ({:?}) failed; retrying",
                                i + 1,
                                source.harness
                            );
                        }
                        if matches!(&result, Err(leash_capture::native::ImportError::Store(_))) {
                            if let Ok(reopened) = Store::open(&database) {
                                store = reopened;
                            }
                        }
                        last[i] = result.ok();
                        failed[i] = has_error;
                    }
                    thread::sleep(Duration::from_millis(750));
                }
            })?;
        Ok(())
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    dev: u64,
    inode: u64,
    length: u64,
    changed: (i64, i64),
    modified: (i64, i64),
}

fn database_files(path: &Path, paths: &mut Vec<PathBuf>) {
    paths.push(path.to_owned());
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    paths.push(wal.into());
}

fn children(path: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(path) {
        Ok(entries) => entries.collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn signature(source: &Transcript) -> io::Result<Vec<(PathBuf, Stamp)>> {
    let path = &source.path;
    fs::metadata(path)?;
    let mut paths = vec![path.clone()];
    match source.harness {
        Harness::Hermes | Harness::Opencode => database_files(path, &mut paths),
        Harness::Cline => paths.push(path.with_extension("messages.json")),
        Harness::Gemini => {
            if let Some(project) = path
                .ancestors()
                .skip(1)
                .take(2)
                .find(|dir| dir.file_name().is_some_and(|s| s == "chats"))
                .and_then(Path::parent)
            {
                paths.push(project.join(".project_root"));
            }
        }
        Harness::Fx => {
            paths.push(path.join("history.jsonl"));
            for entry in children(&path.join("sessions"))? {
                if entry.file_type()?.is_dir() {
                    if entry.file_name() == "v2" {
                        for child in children(&entry.path())? {
                            if child.file_type()?.is_dir()
                                && !child.file_name().to_string_lossy().starts_with('.')
                            {
                                paths.push(child.path().join("log.jsonl"));
                            }
                        }
                        continue;
                    }
                    paths.push(entry.path().join("session.json"));
                    paths.push(entry.path().join("usage-v2.json"));
                }
            }
        }
        Harness::Agy => {
            paths.push(path.join("history.jsonl"));
            database_files(&path.join("conversation_summaries.db"), &mut paths);
            for entry in children(&path.join("conversations"))? {
                if entry.file_type()?.is_file()
                    && entry.path().extension().is_some_and(|s| s == "db")
                {
                    database_files(&entry.path(), &mut paths);
                }
            }
        }
        Harness::Aider | Harness::Codex | Harness::Claude => (),
    }
    paths.sort_unstable();
    paths.dedup();
    let mut result = Vec::new();
    for name in paths {
        match fs::metadata(&name) {
            Ok(meta) => result.push((
                name,
                Stamp {
                    dev: meta.dev(),
                    inode: meta.ino(),
                    length: meta.len(),
                    changed: (meta.ctime(), meta.ctime_nsec()),
                    modified: (meta.mtime(), meta.mtime_nsec()),
                },
            )),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
    }
    Ok(result)
}
