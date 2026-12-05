//! Custody: original bytes, held once, under their hash.
//!
//! The format is the one `leash-history` writes, so that program restores an archive without Leash.
//! A file is cut into chunks, each compressed and stored under the SHA-256 of its own bytes. A
//! manifest, stored under the SHA-256 of its text, lists the chunks with the file's length and hash.
//!
//! ```text
//! objects/ab/ab12….zst      a chunk
//! manifests/cd34….json      a manifest
//! blobs/ef/ef56…            the manifest that holds the blob bl_ef56…, as text
//! ```
//!
//! Nothing is served unchecked. Bytes whose hash is wrong are an error and not an answer (INV-01).

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use leash_model::{BlobId, Custody, HostId, Record};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The size of a chunk. Every chunk but a file's last has it, so a slice can be found without
/// reading the chunks before it.
pub const CHUNK: usize = 4 * 1024 * 1024;
const LEVEL: i32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum CustodyError {
    #[error("custody: {doing} failed: {source}")]
    Io {
        doing: &'static str,
        source: io::Error,
    },
    #[error("invalid custody manifest: {0}")]
    Manifest(&'static str),
    #[error("{0} is not in custody")]
    Missing(BlobId),
    #[error("{blob} is damaged in custody and is not served: {why}")]
    Damaged { blob: BlobId, why: String },
}

fn io_error(doing: &'static str) -> impl Fn(io::Error) -> CustodyError {
    move |source| CustodyError::Io { doing, source }
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: u32,
    machine: String,
    source: String,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    path: String,
    kind: String,
    bytes: u64,
    sha256: String,
    chunks: Vec<String>,
}

/// What was kept, and how to name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub blob: BlobId,
    pub bytes: u64,
    /// The manifest's hash: what `leash-history restore` is given.
    pub manifest: String,
}

impl Kept {
    /// All of it, for a record's `raw`.
    pub fn whole(&self) -> Custody {
        Custody {
            blob: self.blob.clone(),
            offset: 0,
            length: self.bytes,
            slice: self.blob.clone(),
        }
    }
}

pub struct Archive {
    root: PathBuf,
}

impl Archive {
    /// Use a folder as an archive, making it, and entering it only by its owner, when it is new.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self, CustodyError> {
        let root = root.into();
        for part in ["objects", "manifests", "blobs"] {
            private_folder(&root.join(part)).map_err(io_error("making the archive"))?;
        }
        Ok(Self { root })
    }

    /// Keep bytes that came from `source` on `host`. What is held already is not written again.
    pub fn keep(&self, host: &HostId, source: &str, from: impl Read) -> Result<Kept, CustodyError> {
        self.keep_stream(host, source, from, None)
    }

    /// Keep a stream under a digest supplied by its producer. A disagreement
    /// leaves no manifest or blob name for the rejected stream.
    pub fn keep_verified(
        &self,
        host: &HostId,
        source: &str,
        from: impl Read,
        expected: &BlobId,
    ) -> Result<Kept, CustodyError> {
        self.keep_stream(host, source, from, Some(expected))
    }

    fn keep_stream(
        &self,
        host: &HostId,
        source: &str,
        mut from: impl Read,
        expected: Option<&BlobId>,
    ) -> Result<Kept, CustodyError> {
        let reading = io_error("reading what to keep");
        let mut whole = Sha256::new();
        let (mut bytes, mut chunks) = (0u64, Vec::new());
        let mut buffer = Vec::with_capacity(CHUNK);
        loop {
            buffer.clear();
            (&mut from)
                .take(CHUNK as u64)
                .read_to_end(&mut buffer)
                .map_err(&reading)?;
            if buffer.is_empty() {
                break;
            }
            let id = hex(&Sha256::digest(&buffer));
            // A chunk that is here already is trusted only if it still unpacks to its own hash.
            if self.chunk(&BlobId::of(&buffer), &id).is_err() {
                let packed =
                    zstd::encode_all(&buffer[..], LEVEL).map_err(io_error("compressing"))?;
                replace(&self.object(&id), &packed).map_err(io_error("writing a chunk"))?;
            }
            whole.update(&buffer);
            bytes += buffer.len() as u64;
            chunks.push(id);
        }
        let sha256: [u8; 32] = whole.finalize().into();
        let blob = BlobId::from_digest(sha256);
        if expected.is_some_and(|expected| expected != &blob) {
            return Err(CustodyError::Manifest("file checksum differs"));
        }
        let name = Path::new(source)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("bytes")
            .to_owned();
        let manifest = Manifest {
            format: 1,
            machine: host.to_string(),
            source: source.to_owned(),
            files: vec![Entry {
                path: name,
                kind: "file".to_owned(),
                bytes,
                sha256: hex(&sha256),
                chunks,
            }],
        };
        let text =
            serde_json::to_vec(&manifest).expect("a manifest of strings and numbers is JSON");
        let id = hex(&Sha256::digest(&text));
        let manifest = self.root.join("manifests").join(format!("{id}.json"));
        if fs::read(&manifest).ok().as_ref() != Some(&text) {
            replace(&manifest, &text).map_err(io_error("writing a manifest"))?;
        }
        // Other files may hold the same bytes, and the first of them keeps the name.
        if self.entry(&blob).is_err() {
            replace(&self.pointer(&blob), id.as_bytes()).map_err(io_error("naming a blob"))?;
        }
        Ok(Kept {
            blob,
            bytes,
            manifest: id,
        })
    }

    /// Join a previous archive to this one by content. Manifest entry names are labels,
    /// never destination paths. Verify every file before publishing the manifest or pointers.
    pub fn import_manifest(
        &self,
        source: &Path,
        id: &str,
    ) -> Result<Vec<(String, Kept)>, CustodyError> {
        if !is_hash(id) {
            return Err(CustodyError::Manifest("expected a SHA-256 digest"));
        }
        let origin = Archive {
            root: source.into(),
        };
        let relative = Path::new("manifests").join(format!("{id}.json"));
        let text =
            fs::read(source.join(&relative)).map_err(io_error("reading the source manifest"))?;
        if hex(&Sha256::digest(&text)) != id {
            return Err(CustodyError::Manifest("manifest checksum differs"));
        }
        let manifest: Manifest = serde_json::from_slice(&text)
            .map_err(|_| CustodyError::Manifest("unreadable manifest"))?;
        if manifest.format != 1 {
            return Err(CustodyError::Manifest("unsupported format version"));
        }
        let mut files = Vec::with_capacity(manifest.files.len());
        for entry in manifest.files {
            if !is_hash(&entry.sha256)
                || entry.chunks.len() as u64 != entry.bytes.div_ceil(CHUNK as u64)
            {
                return Err(CustodyError::Manifest("invalid file digest or chunk count"));
            }
            let blob = format!("{}{}", BlobId::PREFIX, entry.sha256)
                .parse::<BlobId>()
                .map_err(|_| CustodyError::Manifest("invalid file digest"))?;
            let mut digest = Sha256::new();
            let mut remaining = entry.bytes;
            for chunk in entry.chunks {
                if !is_hash(&chunk) {
                    return Err(CustodyError::Manifest("invalid chunk digest"));
                }
                let bytes = origin.chunk(&blob, &chunk)?;
                if bytes.len() as u64 != remaining.min(CHUNK as u64) {
                    return Err(CustodyError::Manifest("incorrect chunk length"));
                }
                digest.update(&bytes);
                remaining -= bytes.len() as u64;
                if self.chunk(&blob, &chunk).is_err() {
                    let packed = zstd::encode_all(&bytes[..], LEVEL)
                        .map_err(io_error("compressing imported bytes"))?;
                    replace(&self.object(&chunk), &packed)
                        .map_err(io_error("writing an imported chunk"))?;
                }
            }
            if BlobId::from_digest(digest.finalize().into()) != blob {
                return Err(CustodyError::Manifest("file checksum differs"));
            }
            files.push((
                entry.path,
                Kept {
                    blob,
                    bytes: entry.bytes,
                    manifest: id.to_owned(),
                },
            ));
        }
        let destination = self.root.join(relative);
        if fs::read(&destination).ok().as_ref() != Some(&text) {
            replace(&destination, &text).map_err(io_error("writing the imported manifest"))?;
        }
        for (_, kept) in &files {
            if self.entry(&kept.blob).is_err() {
                replace(&self.pointer(&kept.blob), id.as_bytes())
                    .map_err(io_error("naming an imported blob"))?;
            }
        }
        Ok(files)
    }

    /// The bytes a record names, checked against the hash it names them by.
    pub fn read(&self, at: &Custody) -> Result<Vec<u8>, CustodyError> {
        let damaged = |why: &str| CustodyError::Damaged {
            blob: at.blob.clone(),
            why: why.to_owned(),
        };
        let entry = self.entry(&at.blob)?;
        let end = at
            .offset
            .checked_add(at.length)
            .filter(|end| *end <= entry.bytes);
        let Some(end) = end else {
            return Err(damaged("it is shorter than the record says"));
        };
        let mut out = Vec::with_capacity(at.length as usize);
        let first = (at.offset / CHUNK as u64) as usize;
        for (n, id) in entry.chunks.iter().enumerate().skip(first) {
            let start = n as u64 * CHUNK as u64;
            if start >= end {
                break;
            }
            let chunk = self.chunk(&at.blob, id)?;
            if chunk.len() != CHUNK && n + 1 != entry.chunks.len() {
                return Err(damaged("a chunk before the last is not full"));
            }
            let from = at.offset.max(start) - start;
            let to = end.min(start + chunk.len() as u64).saturating_sub(start);
            if from < to {
                out.extend_from_slice(&chunk[from as usize..to as usize]);
            }
        }
        if BlobId::of(&out) != at.slice || out.len() as u64 != at.length {
            return Err(damaged("the bytes do not match the record's hash"));
        }
        Ok(out)
    }

    /// INV-01 for one record: the bytes behind it are there and are the ones it names. A record with
    /// no `raw` claims nothing.
    pub fn check(&self, record: &Record) -> Result<(), CustodyError> {
        match &record.raw {
            Some(at) => self.read(at).map(drop),
            None => Ok(()),
        }
    }

    fn entry(&self, blob: &BlobId) -> Result<Entry, CustodyError> {
        let damaged = |why: String| CustodyError::Damaged {
            blob: blob.clone(),
            why,
        };
        let id = match fs::read_to_string(self.pointer(blob)) {
            Ok(id) => id,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(CustodyError::Missing(blob.clone()))
            }
            Err(e) => return Err(io_error("finding a blob")(e)),
        };
        if !is_hash(&id) {
            return Err(damaged("the name of its manifest is not a hash".into()));
        }
        let text = fs::read(self.root.join("manifests").join(format!("{id}.json")))
            .map_err(|_| damaged("its manifest is gone".into()))?;
        if hex(&Sha256::digest(&text)) != id {
            return Err(damaged("its manifest has changed".into()));
        }
        let manifest: Manifest = serde_json::from_slice(&text)
            .map_err(|e| damaged(format!("its manifest is unreadable: {e}")))?;
        let entry = manifest
            .files
            .into_iter()
            .find(|f| blob.as_str().strip_prefix(BlobId::PREFIX) == Some(f.sha256.as_str()));
        match entry {
            Some(entry) if manifest.format == 1 && entry.chunks.iter().all(|c| is_hash(c)) => {
                Ok(entry)
            }
            Some(_) => Err(damaged("its manifest is not one this program knows".into())),
            None => Err(damaged("its manifest names other bytes".into())),
        }
    }

    fn chunk(&self, blob: &BlobId, id: &str) -> Result<Vec<u8>, CustodyError> {
        let damaged = |why: String| CustodyError::Damaged {
            blob: blob.clone(),
            why,
        };
        let file =
            File::open(self.object(id)).map_err(|_| damaged(format!("chunk {id} is gone")))?;
        let mut out = Vec::new();
        zstd::Decoder::new(file)
            .and_then(|d| d.take(CHUNK as u64 + 1).read_to_end(&mut out))
            .map_err(|e| damaged(format!("chunk {id} does not unpack: {e}")))?;
        if hex(&Sha256::digest(&out)) != id {
            return Err(damaged(format!("chunk {id} has changed")));
        }
        Ok(out)
    }

    fn object(&self, id: &str) -> PathBuf {
        self.root
            .join("objects")
            .join(&id[..2])
            .join(format!("{id}.zst"))
    }

    fn pointer(&self, blob: &BlobId) -> PathBuf {
        let hash = &blob.as_str()[BlobId::PREFIX.len()..];
        self.root.join("blobs").join(&hash[..2]).join(hash)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn private_folder(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

/// Write a file whole or not at all, over whatever is there, so a reader never meets half of one.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let folder = path
        .parent()
        .expect("every path in an archive has a folder");
    private_folder(folder)?;
    let partial = folder.join(format!(
        ".{}.{}.partial",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = (|| {
        let mut file = File::create(&partial)?;
        file.write_all(bytes)?;
        sync(&file)?;
        fs::rename(&partial, path)?;
        sync(&File::open(folder)?)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&partial);
    }
    done
}

/// A network share may not support the drive-cache flush macOS asks for. The plain one does.
fn sync(file: &File) -> io::Result<()> {
    use rustix::io::Errno;
    match file.sync_all() {
        Err(e)
            if [Errno::NOTSUP, Errno::OPNOTSUPP]
                .iter()
                .any(|n| e.raw_os_error() == Some(n.raw_os_error())) =>
        {
            rustix::fs::fsync(file).map_err(Into::into)
        }
        other => other,
    }
}
