#[path = "../../leash-store/tests/support/mod.rs"]
#[allow(dead_code)]
mod support;

use leash_capture::{file::observe_file, git::import};
use leash_model::{HostId, Kind, RefKind};
use leash_store::{Archive, Cursor, Store};
use std::{fs, process::Command};

#[test]
fn commit_comparison_uses_held_bytes_and_remembers_the_exact_version() {
    let db = support::Database::new();
    let mut store = Store::open(&db.url()).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap().join("work");
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&root)
            .args([
                "-c",
                "user.name=Sample",
                "-c",
                "user.email=sample@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "--quiet"]);
    let at = "2026-01-10T00:00:00Z".parse().unwrap();
    let host = HostId::assign(at, [5; 10]).unwrap();
    let archive = Archive::open(scratch.path().join("held")).unwrap();
    let matched = root.join("one leaf");
    let other = root.join("second");
    fs::write(&matched, b"one\0\n").unwrap();
    fs::write(&other, b"working tree").unwrap();
    let observed = observe_file(&archive, &host, &matched, None, at).unwrap();
    store.append(&observed).unwrap();
    store
        .append(&observe_file(&archive, &host, &other, None, at).unwrap())
        .unwrap();
    fs::write(&other, b"committed instead").unwrap();
    git(&["add", "--", "one leaf", "second"]);
    git(&["commit", "--quiet", "-m", "Sample"]);
    fs::write(&matched, b"bytes changed after commit").unwrap();
    assert_eq!(
        import(&root, "HEAD", &host, at, &archive, &mut store).unwrap(),
        (3, 1)
    );
    assert_eq!(
        import(&root, "HEAD", &host, at, &archive, &mut store).unwrap(),
        (0, 1)
    );
    let rows = store
        .snapshot()
        .unwrap()
        .records_after(Cursor(0), 30)
        .unwrap();
    let comparison = rows
        .iter()
        .find(|r| r.record.kind == Kind::Git && r.record.body["path"].is_string())
        .unwrap();
    assert!(comparison
        .record
        .refs
        .iter()
        .any(|r| r.kind == RefKind::Corroborates && r.to.as_str() == observed[0].id().as_str()));
    git(&["commit", "--allow-empty", "--quiet", "-m", "No changes"]);
    assert_eq!(
        import(&root, "HEAD", &host, at, &archive, &mut store).unwrap(),
        (2, 0)
    );
    assert!(import(&root, "--help", &host, at, &archive, &mut store).is_err());
}
