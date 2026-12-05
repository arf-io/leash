//! Explicitly watched local files. A scan holds bytes but attests to no writer.

use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use leash_model::{
    Draft, FileId, Grade, HostId, Kind, Plane, Producer, Record, Ref, RefKind, Subject, Surface,
    Timestamp,
};
use leash_store::{Archive, CustodyError};
use rustix::fs::{open, Mode, OFlags};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum FileCaptureError {
    #[error("watching file: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Custody(#[from] CustodyError),
    #[error(transparent)]
    Seal(#[from] leash_model::SealError),
}

/// Capture one stable version, or the confirmed removal of a previously captured file.
/// The prior observation comes from the store so restarting a scan does not add versions.
pub fn observe_file(
    archive: &Archive,
    host: &HostId,
    path: &Path,
    previous: Option<&Record>,
    at: Timestamp,
) -> Result<Vec<Record>, FileCaptureError> {
    let name = path
        .to_str()
        .filter(|_| path.is_absolute())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "watched paths must be absolute UTF-8 paths",
            )
        })?;
    let before = previous
        .and_then(|record| record.body.get("post"))
        .and_then(serde_json::Value::as_str);
    let previous_file = previous.and_then(|record| {
        record
            .refs
            .iter()
            .filter(|edge| edge.kind == RefKind::About)
            .find_map(|edge| edge.to.as_str().parse::<FileId>().ok())
    });
    let mut changes = Vec::new();
    match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(opened) => {
            let opened = File::from(opened);
            let initial = opened.metadata()?;
            if !initial.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "watched path is not a regular file",
                )
                .into());
            }
            let file = FileId::inode(host, initial.dev(), initial.ino());
            let held = archive.keep(host, name, &opened)?;
            let final_state = opened.metadata()?;
            if (initial.len(), initial.ctime(), initial.ctime_nsec())
                != (
                    final_state.len(),
                    final_state.ctime(),
                    final_state.ctime_nsec(),
                )
            {
                return Err(
                    io::Error::new(io::ErrorKind::Interrupted, "file changed during scan").into(),
                );
            }
            if before == Some(held.blob.as_str()) && previous_file.as_ref() == Some(&file) {
                return Ok(Vec::new());
            }
            let named = path.symlink_metadata()?;
            if (named.dev(), named.ino()) != (initial.dev(), initial.ino()) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "watched name changed during scan",
                )
                .into());
            }
            let prior = match previous_file {
                Some(prior_file) if prior_file != file && before.is_some() => {
                    changes.push((prior_file, "unlink", before, None));
                    None
                }
                _ => before,
            };
            changes.push((
                file,
                if prior.is_some() { "write" } else { "create" },
                prior,
                Some(held.whole()),
            ));
        }
        Err(rustix::io::Errno::NOENT) => {
            if let Some(file) = previous_file.filter(|_| before.is_some()) {
                changes.push((file, "unlink", before, None));
            }
        }
        Err(error) => return Err(io::Error::from(error).into()),
    };
    let mut records = Vec::with_capacity(changes.len() * 2);
    for (file, op, before, raw) in changes {
        let draft = Draft {
            kind: Kind::FsObservation,
            plane: Plane::World,
            at,
            seen: at,
            host: host.clone(),
            producer: Producer {
                surface: Surface::Files,
                key: None,
            },
            subject: Subject::default(),
            refs: vec![Ref {
                kind: RefKind::About,
                to: file.into(),
            }],
            body: json!({ "op": op, "source": "scan", "path": name, "pre": before, "post": raw.as_ref().map(|raw| &raw.blob) }),
            grade: if raw.is_some() {
                Grade::Held
            } else {
                Grade::Observed
            },
            raw,
            source: None,
            receipt: None,
        };
        let observation = draft.clone().seal()?;
        let gap = Draft {
            kind: Kind::Gap,
            plane: Plane::Proof,
            refs: vec![Ref {
                kind: RefKind::About,
                to: observation.id().clone().into(),
            }],
            body: json!({"reason": "the file scan did not identify a writer"}),
            grade: Grade::Gap,
            raw: None,
            ..draft
        }
        .seal()?;
        records.extend([observation, gap]);
    }
    Ok(records)
}
