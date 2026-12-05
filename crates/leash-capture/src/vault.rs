//! Reconstruct a vault version in its original order, then join it to custody by hash.
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::Path;

use leash_model::{
    BlobId, Draft, FileId, Grade, HostId, Kind, Plane, Producer, Ref, RefKind, Subject, Surface,
    Timestamp,
};
use leash_store::{Archive, CustodyError, Store};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::native::{ImportError, ImportReport};

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

struct Version {
    id: i64,
    path: String,
    kind: String,
    inode: Option<String>,
    digest: Option<String>,
    size: Option<u64>,
    width: Option<usize>,
    at: Timestamp,
}

type ChunkId = [u8; 32];

fn chunk_list(
    db: &Connection,
    version: &Version,
    width: usize,
    size: u64,
) -> Result<Vec<ChunkId>, ImportError> {
    let mut chain = Vec::new();
    let mut id = version.id;
    loop {
        let item = db
            .query_row(
                "SELECT base,nchunks,chunks FROM versions WHERE id=? AND path=? AND chunk_size=?",
                rusqlite::params![id, version.path, width as i64],
                |row| {
                    Ok((
                        row.get::<_, Option<i64>>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                    ))
                },
            )
            .optional()?
            .ok_or(ImportError::Format("vault delta has no matching base"))?;
        let (base, n, data) = item;
        let n =
            usize::try_from(n).map_err(|_| ImportError::Format("negative vault chunk count"))?;
        if n > 4_194_304 || chain.len() >= 128 {
            return Err(ImportError::Format("vault chunk list exceeds its limit"));
        }
        if chain.is_empty() && n as u64 != size.div_ceil(width as u64) {
            return Err(ImportError::Format("vault size differs from chunk count"));
        }
        chain.push((n, data));
        match base {
            Some(prior) if prior < id => id = prior,
            Some(_) => return Err(ImportError::Format("invalid vault delta chain")),
            None => break,
        }
    }
    let (count, base) = chain.pop().expect("at least one version");
    if base.len() != count * 32 {
        return Err(ImportError::Format("invalid vault chunk list"));
    }
    let mut chunks: Vec<Option<ChunkId>> =
        base.as_chunks::<32>().0.iter().copied().map(Some).collect();
    while let Some((count, delta)) = chain.pop() {
        chunks.resize(count, None);
        if !delta.len().is_multiple_of(36) {
            return Err(ImportError::Format("incomplete vault delta"));
        }
        for item in delta.as_chunks::<36>().0 {
            let index = u32::from_be_bytes(item[..4].try_into().unwrap()) as usize;
            *chunks
                .get_mut(index)
                .ok_or(ImportError::Format("vault delta index outside file"))? =
                Some(item[4..].try_into().unwrap());
        }
    }
    chunks
        .into_iter()
        .map(|id| id.ok_or(ImportError::Format("vault delta leaves a missing chunk")))
        .collect()
}

struct Chunks<'a> {
    root: &'a Path,
    hashes: std::vec::IntoIter<ChunkId>,
    current: Cursor<Vec<u8>>,
    remaining: u64,
    width: usize,
}

impl Read for Chunks<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.current.read(buf)?;
        if n != 0 || buf.is_empty() {
            return Ok(n);
        }
        let Some(hash) = self.hashes.next() else {
            return if self.remaining == 0 {
                Ok(0)
            } else {
                Err(invalid("missing vault chunk"))
            };
        };
        let name: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        let mut file = File::open(self.root.join("chunks").join(&name[..2]).join(&name))?;
        let mut flag = [0];
        file.read_exact(&mut flag)?;
        let reader: Box<dyn Read> = match flag[0] {
            b'r' => Box::new(file),
            b'z' => Box::new(flate2::read::ZlibDecoder::new(file)),
            b'Z' => Box::new(zstd::stream::read::Decoder::new(file)?),
            _ => return Err(invalid("unknown vault chunk codec")),
        };
        let length = self.remaining.min(self.width as u64);
        let mut bytes = Vec::new();
        reader.take(length + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != length || <[u8; 32]>::from(Sha256::digest(&bytes)) != hash {
            return Err(invalid("incorrect vault chunk length or checksum"));
        }
        self.remaining -= length;
        self.current = Cursor::new(bytes);
        self.current.read(buf)
    }
}

fn keep(
    db: &Connection,
    root: &Path,
    v: &Version,
    host: &HostId,
    archive: &Archive,
) -> Result<leash_store::Kept, ImportError> {
    let width = v
        .width
        .filter(|w| (1..=16 * 1024 * 1024).contains(w))
        .ok_or(ImportError::Format("invalid vault chunk size"))?;
    let size = v
        .size
        .ok_or(ImportError::Format("vault version has no byte count"))?;
    let expected = v
        .digest
        .as_ref()
        .and_then(|s| format!("{}{}", BlobId::PREFIX, s).parse().ok())
        .ok_or(ImportError::Format("invalid vault file digest"))?;
    let stream = Chunks {
        root,
        hashes: chunk_list(db, v, width, size)?.into_iter(),
        current: Cursor::new(Vec::new()),
        remaining: size,
        width,
    };
    Ok(archive.keep_verified(host, &v.path, stream, &expected)?)
}

struct Previous {
    file: FileId,
    inode: Option<String>,
    blob: Option<BlobId>,
}

pub fn import(
    root: &Path,
    host: &HostId,
    seen: Timestamp,
    archive: &Archive,
    store: &mut Store,
) -> Result<ImportReport, ImportError> {
    let db =
        Connection::open_with_flags(root.join("vault.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut rows = db.prepare(
        "SELECT id,path,kind,inode,sha256,size,chunk_size,seen FROM versions ORDER BY id",
    )?;
    let mut rows = rows.query([])?;
    let mut previous = HashMap::<String, Previous>::new();
    let mut report = ImportReport::default();
    while let Some(row) = rows.next()? {
        let seconds: f64 = row.get(7)?;
        let micros = seconds * 1_000_000.;
        if !micros.is_finite() || micros.abs() >= i64::MAX as f64 {
            return Err(ImportError::Format("invalid vault capture time"));
        }
        let v = Version {
            id: row.get(0)?,
            path: row.get(1)?,
            kind: row.get(2)?,
            inode: row.get(3)?,
            digest: row.get(4)?,
            size: row
                .get::<_, Option<i64>>(5)?
                .and_then(|v| u64::try_from(v).ok()),
            width: row
                .get::<_, Option<i64>>(6)?
                .and_then(|v| usize::try_from(v).ok()),
            at: Timestamp::from_unix_micros(micros.round() as i64)
                .map_err(|_| ImportError::Format("invalid vault capture time"))?,
        };
        let prior = previous
            .remove(&v.path)
            .filter(|p| v.kind == "deleted" || (v.inode.is_some() && p.inode == v.inode));
        let file = prior
            .as_ref()
            .map(|p| p.file.clone())
            .unwrap_or_else(|| FileId::historical(host, "vault", &v.path, &v.id.to_string()));
        let mut record = Draft {
            kind: Kind::FsObservation,
            plane: Plane::World,
            at: v.at,
            seen,
            host: host.clone(),
            producer: Producer {
                surface: Surface::Files,
                key: None,
            },
            subject: Subject::default(),
            refs: vec![Ref {
                kind: RefKind::About,
                to: file.clone().into(),
            }],
            body: json!({"source":"vault","path":v.path,"version":v.id,"op":v.kind,"pre":prior.and_then(|p|p.blob)}),
            grade: Grade::Observed,
            raw: None,
            source: None,
            receipt: None,
        };
        let reason = match v.kind.as_str() {
            "file" | "sqlite" | "raw" => match keep(&db, root, &v, host, archive) {
                Ok(kept) => {
                    record.raw = Some(kept.whole());
                    record.grade = Grade::Held;
                    record.body["post"] = json!(kept.blob);
                    "the vault recorded bytes without identifying the writer"
                }
                Err(ImportError::Format(reason)) => reason,
                Err(ImportError::Custody(CustodyError::Manifest(reason))) => reason,
                Err(ImportError::Custody(CustodyError::Io {
                    doing: "reading what to keep",
                    ..
                })) => "the vault chunk is unavailable or damaged",
                Err(error) => return Err(error),
            },
            "deleted" => "the vault recorded a deletion without identifying the writer",
            _ => "the vault retained no regular file bytes for this version",
        };
        if v.kind != "deleted" {
            previous.insert(
                v.path.clone(),
                Previous {
                    file,
                    inode: v.inode,
                    blob: record.raw.as_ref().map(|c| c.blob.clone()),
                },
            );
        }
        let observed = record.clone().seal()?;
        let gap = Draft {
            kind: Kind::Gap,
            plane: Plane::Proof,
            grade: Grade::Gap,
            raw: None,
            refs: vec![Ref {
                kind: RefKind::About,
                to: observed.id().clone().into(),
            }],
            body: json!({"reason":reason}),
            ..record
        }
        .seal()?;
        report.new_records += store.append(&[observed, gap])?.new;
        report.gaps += 1;
    }
    Ok(report)
}
