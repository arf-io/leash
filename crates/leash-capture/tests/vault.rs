#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_model::{BlobId, HostId, Kind};
use leash_store::{Archive, Cursor, Store};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;

#[test]
fn vault_versions_join_custody_with_checked_delta_bytes_and_named_gaps() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let custody = tempfile::tempdir().unwrap();
    let archive = Archive::open(custody.path()).unwrap();
    let src = Connection::open(root.path().join("vault.sqlite")).unwrap();
    src.execute_batch("CREATE TABLE versions(id INTEGER PRIMARY KEY,path TEXT,kind TEXT,inode TEXT,sha256 TEXT,size INTEGER,chunk_size INTEGER,seen REAL,base INTEGER,nchunks INTEGER,chunks BLOB)").unwrap();
    let chunk = |bytes: &[u8], codec: u8| {
        let sha = Sha256::digest(bytes);
        let hex = format!("{sha:x}");
        let dir = root.path().join("chunks").join(&hex[..2]);
        fs::create_dir_all(&dir).unwrap();
        let mut content = vec![codec];
        match codec {
            b'r' => content.extend_from_slice(bytes),
            b'Z' => content.extend(zstd::encode_all(bytes, 1).unwrap()),
            b'z' => {
                let mut z =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
                z.write_all(bytes).unwrap();
                content.extend(z.finish().unwrap());
            }
            _ => unreachable!(),
        }
        fs::write(dir.join(hex), content).unwrap();
        sha.to_vec()
    };
    let mut list = chunk(b"abcd", b'r');
    list.extend(chunk(b"efg", b'z'));
    let write_version = |id: i64, bytes: &[u8], base: Option<i64>, changes: &[u8]| {
        src.execute(
            "INSERT INTO versions VALUES(?1,'demo','file','24',?2,?3,4,?1,?4,2,?5)",
            params![
                id,
                format!("{:x}", Sha256::digest(bytes)),
                bytes.len() as i64,
                base,
                changes
            ],
        )
        .unwrap();
    };
    write_version(1, b"abcdefg", None, &list);
    let mut delta = 1_u32.to_be_bytes().to_vec();
    delta.extend(chunk(b"hij", b'Z'));
    write_version(2, b"abcdhij", Some(1), &delta);
    write_version(3, b"badname", Some(2), &[]);
    src.execute(
        "INSERT INTO versions(id,path,kind,seen) VALUES(4,'demo','deleted',4)",
        [],
    )
    .unwrap();
    write_version(5, b"abcdefg", None, &list);
    let at = "2026-01-10T00:00:00Z".parse().unwrap();
    let host = HostId::assign(at, [5; 10]).unwrap();
    let import = |store: &mut Store| {
        leash_capture::vault::import(root.path(), &host, at, &archive, store)
            .unwrap()
            .new_records
    };
    assert_eq!(import(&mut store), 10);
    assert_eq!(import(&mut store), 0);
    let all = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 30)
        .unwrap();
    let files: Vec<_> = all
        .iter()
        .map(|r| &r.record)
        .filter(|r| r.kind == Kind::FsObservation)
        .collect();
    assert_eq!(
        archive.read(files[0].raw.as_ref().unwrap()).unwrap(),
        b"abcdefg"
    );
    assert_eq!(
        archive.read(files[1].raw.as_ref().unwrap()).unwrap(),
        b"abcdhij"
    );
    assert_eq!(files[1].body["pre"], BlobId::of(b"abcdefg").to_string());
    assert!(files[2].raw.is_none());
    assert!(all
        .iter()
        .any(|r| r.record.body["reason"] == "file checksum differs"));
    assert_eq!(files[0].refs[0], files[1].refs[0]);
    assert_ne!(files[0].refs[0], files[4].refs[0]);
}
