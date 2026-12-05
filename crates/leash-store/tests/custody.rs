//! Original bytes: kept once, and never served when they are not the ones a record names (INV-01).

use std::fs;
use std::path::{Path, PathBuf};

use leash_model::{BlobId, Custody, HostId};
use leash_store::{Archive, CustodyError};
use proptest::prelude::*;

const CHUNK: usize = 4 * 1024 * 1024;

fn host() -> HostId {
    HostId::assign("2026-12-03T14:00:00Z".parse().unwrap(), [7; 10]).unwrap()
}

/// A folder under the build folder when there is one, removed afterwards.
fn folder() -> tempfile::TempDir {
    let root = std::env::var_os("LEASH_BUILD_ROOT").map_or_else(std::env::temp_dir, PathBuf::from);
    tempfile::Builder::new()
        .prefix("leash-custody-")
        .tempdir_in(root)
        .unwrap()
}

/// Bytes that do not compress to nothing and differ from chunk to chunk.
fn noise(length: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    (0..length)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn slice_of(archive: &Archive, whole: &[u8], offset: usize, length: usize) -> Custody {
    let kept = archive.keep(&host(), "a/log.jsonl", whole).unwrap();
    Custody {
        blob: kept.blob,
        offset: offset as u64,
        length: length as u64,
        slice: BlobId::of(&whole[offset..offset + length]),
    }
}

fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[test]
fn bytes_read_back_across_every_chunk_edge() {
    let dir = folder();
    let archive = Archive::open(dir.path()).unwrap();
    let whole = noise(2 * CHUNK + 17);
    for (offset, length) in [
        (0, whole.len()),
        (0, CHUNK),
        (CHUNK - 3, 6),
        (CHUNK, CHUNK),
        (2 * CHUNK, 17),
        (2 * CHUNK + 16, 1),
        (5, 0),
    ] {
        let at = slice_of(&archive, &whole, offset, length);
        assert_eq!(
            archive.read(&at).unwrap(),
            whole[offset..offset + length],
            "{offset}+{length}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn any_bytes_and_any_slice_read_back(
        whole in prop::collection::vec(any::<u8>(), 0..4000),
        a in any::<prop::sample::Index>(),
        b in any::<prop::sample::Index>(),
    ) {
        let dir = folder();
        let archive = Archive::open(dir.path()).unwrap();
        let (x, y) = (a.index(whole.len() + 1), b.index(whole.len() + 1));
        let at = slice_of(&archive, &whole, x.min(y), x.abs_diff(y));
        prop_assert_eq!(archive.read(&at).unwrap(), &whole[x.min(y)..x.max(y)]);
    }
}

/// A transcript that grew is the same chunks and one more.
#[test]
fn bytes_held_already_are_not_written_again() {
    let dir = folder();
    let archive = Archive::open(dir.path()).unwrap();
    let mut whole = noise(2 * CHUNK);
    archive.keep(&host(), "a/log.jsonl", &whole[..]).unwrap();
    let objects = |dir: &Path| files(&dir.join("objects")).len();
    assert_eq!(objects(dir.path()), 2);
    whole.extend(b"one more line\n");
    archive.keep(&host(), "a/log.jsonl", &whole[..]).unwrap();
    assert_eq!(objects(dir.path()), 3);
}

/// INV-01: flip any one byte anywhere in the archive, and the bytes are reported, not served.
#[test]
fn a_changed_byte_is_reported_and_not_served() {
    let whole = noise(CHUNK + 1000);
    for part in ["objects", "manifests", "blobs"] {
        let dir = folder();
        let archive = Archive::open(dir.path()).unwrap();
        let at = slice_of(&archive, &whole, CHUNK - 10, 20);
        for file in files(&dir.path().join(part)) {
            let good = fs::read(&file).unwrap();
            for at_byte in [0, good.len() / 2, good.len() - 1] {
                let mut bad = good.clone();
                bad[at_byte] ^= 1;
                fs::write(&file, &bad).unwrap();
                match archive.read(&at) {
                    Err(CustodyError::Damaged { .. } | CustodyError::Missing(_)) => {}
                    Err(other) => panic!("{part}, byte {at_byte}: {other}"),
                    // zstd keeps a few bits no decoder reads, so a flip there changes nothing.
                    Ok(bytes) => assert_eq!(bytes, whole[CHUNK - 10..CHUNK + 10]),
                }
            }
            fs::write(&file, &good).unwrap();
        }
        assert!(
            archive.read(&at).is_ok(),
            "{part}: put back, the bytes are served again"
        );
    }
}

#[test]
fn bytes_that_are_gone_or_never_came_are_reported() {
    let dir = folder();
    let archive = Archive::open(dir.path()).unwrap();
    let whole = noise(5000);
    let at = slice_of(&archive, &whole, 0, 100);
    let mut never = at.clone();
    never.blob = BlobId::of(b"never kept");
    assert!(matches!(
        archive.read(&never),
        Err(CustodyError::Missing(_))
    ));
    let mut past = at.clone();
    (past.offset, past.length) = (4990, 20);
    assert!(matches!(
        archive.read(&past),
        Err(CustodyError::Damaged { .. })
    ));
    fs::remove_file(&files(&dir.path().join("objects"))[0]).unwrap();
    assert!(matches!(
        archive.read(&at),
        Err(CustodyError::Damaged { .. })
    ));
}

#[test]
fn only_the_owner_can_enter_the_archive() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("archive");
    let archive = Archive::open(&root).unwrap();
    archive.keep(&host(), "a", &b"bytes"[..]).unwrap();
    for part in ["", "objects", "manifests", "blobs"] {
        let mode = fs::metadata(root.join(part)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{part:?}");
    }
}

/// The promise that an archive outlives Leash. Run it where leash-history is installed:
/// cargo test -p leash-store --test custody -- --ignored
#[test]
#[ignore = "needs the leash-history program"]
fn leash_history_restores_what_leash_kept() {
    let dir = folder();
    let archive = Archive::open(dir.path()).unwrap();
    let whole = noise(CHUNK + 1234);
    let kept = archive.keep(&host(), "a/log.jsonl", &whole[..]).unwrap();
    let out = dir.path().join("restored");
    let done = std::process::Command::new("leash-history")
        .arg("restore")
        .args([dir.path(), Path::new(&kept.manifest), &out])
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(fs::read(out.join("log.jsonl")).unwrap(), whole);
}

#[test]
fn restore_keeps_replaced_bytes_and_export_preserves_existing_names() {
    let work = tempfile::tempdir_in("/tmp").unwrap();
    let archive = Archive::open(work.path().join("archive")).unwrap();
    let version = archive
        .keep(&host(), "notes.txt", &b"earlier version"[..])
        .unwrap();
    let destination = work.path().join("notes.txt");
    fs::write(&destination, b"current version").unwrap();

    assert!(archive.export(&version.whole(), &destination).is_err());
    assert_eq!(fs::read(&destination).unwrap(), b"current version");
    let export = work.path().join("export.txt");
    archive.export(&version.whole(), &export).unwrap();
    assert_eq!(fs::read(export).unwrap(), b"earlier version");

    let replaced = archive
        .restore(&host(), &version.whole(), &destination)
        .unwrap();
    assert_eq!(fs::read(&destination).unwrap(), b"earlier version");
    assert_eq!(archive.read(&replaced.whole()).unwrap(), b"current version");
    assert_eq!(replaced.blob, BlobId::of(b"current version"));
}

#[test]
fn restore_refuses_missing_custody_and_symlink_destinations() {
    use std::os::unix::fs::symlink;

    let work = tempfile::tempdir_in("/tmp").unwrap();
    let archive = Archive::open(work.path().join("archive")).unwrap();
    let version = archive
        .keep(&host(), "notes.txt", &b"held bytes"[..])
        .unwrap();
    let destination = work.path().join("notes.txt");
    fs::write(&destination, b"keep this").unwrap();
    let link = work.path().join("link.txt");
    symlink(&destination, &link).unwrap();
    assert!(archive.restore(&host(), &version.whole(), &link).is_err());
    let missing = BlobId::of(b"missing");
    let missing = leash_model::Custody {
        blob: missing.clone(),
        offset: 0,
        length: 7,
        slice: missing,
    };
    assert!(archive.restore(&host(), &missing, &destination).is_err());
    assert_eq!(fs::read(destination).unwrap(), b"keep this");
}

/// Keeping the same bytes again mends an archive that was damaged, part by part, in any part.
#[test]
fn keeping_bytes_again_mends_what_was_damaged() {
    let whole = noise(CHUNK + 1000);
    for part in ["objects", "manifests", "blobs"] {
        let dir = folder();
        let archive = Archive::open(dir.path()).unwrap();
        let at = slice_of(&archive, &whole, 100, 300);
        for file in files(&dir.path().join(part)) {
            fs::write(&file, b"damaged").unwrap();
            assert!(
                archive.read(&at).is_err() || part == "objects",
                "{part}: damage was not seen"
            );
            // Reported as kept, so it must be so: the bytes are read back from the archive.
            archive.keep(&host(), "a/log.jsonl", &whole[..]).unwrap();
            assert_eq!(archive.read(&at).unwrap(), whole[100..400], "{part}");
        }
    }
}

#[test]
fn previous_manifest_verifies_all_files_before_publishing_blob_names() {
    use sha2::{Digest, Sha256};
    fn digest(text: &[u8]) -> String {
        format!("{:x}", Sha256::digest(text))
    }
    let original = folder();
    let dest = folder();
    let origin = Archive::open(original.path()).unwrap();
    let destination = Archive::open(dest.path()).unwrap();
    let mut bytes = vec![73; CHUNK + 1];
    let mut entries = Vec::new();
    let mut originals = Vec::new();
    for last in [24, 88] {
        bytes[CHUNK] = last;
        let f = origin.keep(&host(), "sample", &bytes[..]).unwrap();
        let m: serde_json::Value = serde_json::from_slice(
            &fs::read(
                original
                    .path()
                    .join("manifests")
                    .join(format!("{}.json", f.manifest)),
            )
            .unwrap(),
        )
        .unwrap();
        let mut entry = m["files"][0].clone();
        entry["path"] = format!("folder/file-{last}").into();
        entries.push(entry);
        originals.push(f);
    }
    let write_manifest = |entries: &[serde_json::Value]| {
        let text = serde_json::to_vec(
            &serde_json::json!({"format":1,"machine":"sample","source":"fixture","files":entries}),
        )
        .unwrap();
        let id = digest(&text);
        fs::write(
            original.path().join("manifests").join(format!("{id}.json")),
            text,
        )
        .unwrap();
        id
    };
    let mut bad = entries.clone();
    bad[1]["sha256"] = digest(b"other").into();
    let wrong = write_manifest(&bad);
    assert!(destination
        .import_manifest(original.path(), &wrong)
        .is_err());
    assert!(originals
        .iter()
        .all(|f| destination.read(&f.whole()).is_err()));
    assert!(!dest
        .path()
        .join("manifests")
        .join(format!("{wrong}.json"))
        .exists());
    let good = write_manifest(&entries);
    let first = destination.import_manifest(original.path(), &good).unwrap();
    assert_eq!(
        destination.import_manifest(original.path(), &good).unwrap(),
        first
    );
    assert_eq!(first.len(), 2);
    assert_eq!(files(&dest.path().join("objects")).len(), 3);
    for (i, (name, imported)) in first.iter().enumerate() {
        let last = [24, 88][i];
        assert_eq!(name, &format!("folder/file-{last}"));
        let actual = destination.read(&imported.whole()).unwrap();
        assert_eq!(actual.len(), CHUNK + 1);
        assert_eq!(actual[CHUNK], last);
        assert_eq!(imported.blob, originals[i].blob);
    }
}
