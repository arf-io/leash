//! Hold Claude file-history preimages beside their transcript session.
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::native::{ImportError, ImportReport};
use leash_model::{
    Draft, FileId, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, SessionId, Subject, Surface,
    Timestamp,
};
use leash_store::{Archive, Store};
use rustix::fs::{openat, Mode, OFlags};
use serde_json::{json, Value};

const LIMIT: u64 = 16 << 20;

fn component(text: &str) -> io::Result<&str> {
    if !text.is_empty()
        && text != "."
        && text != ".."
        && !text.contains('/')
        && !text.contains('\0')
    {
        Ok(text)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid backup name",
        ))
    }
}

fn open_backup(root: &File, session: &str, name: &str) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let session = openat(
        root,
        component(session)?,
        flags | OFlags::DIRECTORY,
        Mode::empty(),
    )?;
    let file = File::from(openat(session, component(name)?, flags, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "backup must be a regular file",
        ));
    }
    Ok(file)
}

struct Context<'a> {
    archive: &'a Archive,
    host: &'a HostId,
    seen: Timestamp,
    root: &'a File,
    session: SessionId,
    directory: &'a str,
    cwd: &'a Path,
    time: Option<Timestamp>,
}
impl Context<'_> {
    fn version(&self, tracking: &str, meta: &Value) -> Result<Draft, ImportError> {
        let path = Path::new(tracking);
        let target = match (
            meta["realParentDir"].as_str().filter(|s| !s.is_empty()),
            path.file_name(),
        ) {
            (Some(dir), Some(name)) => Path::new(dir).join(name),
            _ => self.cwd.join(path),
        };
        let label = target
            .to_str()
            .ok_or(ImportError::Format("backup path must be UTF-8"))?;
        let at = meta["backupTime"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .or_else(|| {
                meta["backupTime"]
                    .as_f64()
                    .and_then(crate::collector::collector_time)
            })
            .or(self.time)
            .ok_or(ImportError::Format("backup has no recorded time"))?;
        let mut draft = Draft {
            kind: Kind::FsObservation,
            plane: Plane::World,
            at,
            seen: self.seen,
            host: self.host.clone(),
            producer: Producer {
                surface: Surface::Files,
                key: None,
            },
            subject: Subject {
                session: Some(self.session.clone()),
                ..Subject::default()
            },
            refs: vec![Ref {
                kind: RefKind::About,
                to: FileId::historical(self.host, "claude_backup", label, self.session.as_str())
                    .into(),
            }],
            body: json!({"source":"harness_backup","harness":"claude","op":"preimage","path":label,"version":meta["version"]}),
            raw: None,
            grade: Grade::Observed,
            source: None,
            receipt: None,
        };
        if meta.is_object() && meta["backupFileName"].is_null() {
            draft.body["existed"] = json!(false);
            return Ok(draft);
        }
        let backup = meta["backupFileName"]
            .as_str()
            .and_then(|s| open_backup(self.root, self.directory, s).ok());
        if let Some(file) = backup {
            let before = file.metadata()?;
            let kept = self.archive.keep(self.host, label, &file)?;
            let after = file.metadata()?;
            if (before.ctime(), before.ctime_nsec(), before.len())
                != (after.ctime(), after.ctime_nsec(), after.len())
            {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "backup changed during capture",
                )
                .into());
            }
            draft.body["pre"] = json!(kept.blob);
            draft.body["existed"] = json!(true);
            draft.raw = Some(kept.whole());
            draft.grade = Grade::Held;
        } else {
            draft.kind = Kind::Gap;
            draft.grade = Grade::Gap;
            draft.plane = Plane::Proof;
            draft.body["reason"] = json!("the harness backup has no readable regular file");
        }
        Ok(draft)
    }
}

pub fn import<const FOLLOW: bool>(
    source: &Path,
    root: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let root = File::open(root)?;
    let mut input = BufReader::new(File::open(source)?);
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or(ImportError::Format("invalid transcript filename"))?;
    let parent = source
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "subagents"))
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|n| n.to_str());
    let mut cwd = PathBuf::new();
    let mut last_time = None;
    let mut buffer = Vec::new();
    let mut report = ImportReport::default();
    loop {
        buffer.clear();
        let bytes = (&mut input)
            .take(LIMIT + 1)
            .read_until(b'\n', &mut buffer)?;
        if bytes as u64 > LIMIT {
            return Err(ImportError::Format("backup transcript line exceeds 16 MiB"));
        }
        if bytes == 0 || FOLLOW && !buffer.ends_with(b"\n") {
            break;
        }
        let Ok(row) = serde_json::from_slice::<Value>(&buffer) else {
            continue;
        };
        if let Some(value) = row["cwd"].as_str() {
            cwd = PathBuf::from(value)
        }
        if let Some(time) = row["timestamp"].as_str().and_then(|s| s.parse().ok()) {
            last_time = Some(time)
        }
        let items: Vec<(&str, &Value)> = match row["type"].as_str() {
            Some("file-history-snapshot") => row["snapshot"]["trackedFileBackups"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.as_str(), v))
                .collect(),
            Some("file-history-delta") => row["trackingPath"]
                .as_str()
                .map(|p| (p, &row["backup"]))
                .into_iter()
                .collect(),
            _ => continue,
        };
        let directory = parent.unwrap_or_else(|| row["sessionId"].as_str().unwrap_or(stem));
        let native = parent
            .map(|p| format!("{p}/{stem}"))
            .unwrap_or_else(|| directory.to_owned());
        let context = Context {
            archive,
            root: &root,
            host,
            seen,
            session: SessionId::of("claude", &native, host),
            directory,
            cwd: &cwd,
            time: row["snapshot"]["timestamp"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .or(last_time),
        };
        let mut records = Vec::new();
        for (tracking, metadata) in items {
            let draft = context.version(tracking, metadata)?;
            report.gaps += usize::from(draft.kind == Kind::Gap);
            records.push(draft.seal()?);
        }
        report.new_records += store.append(&records)?.new;
    }
    Ok(report)
}
