//! INV-26's spirit at the binary's front door: what is not built refuses and says so.

use std::process::Command;

#[test]
fn reports_unavailable_capability_and_exits_unsuccessfully() {
    // A verb M0 does not deliver is named as unavailable, never guessed at.
    let result = Command::new(env!("CARGO_BIN_EXE_leash"))
        .arg("wire")
        .output()
        .expect("leash should start");
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    let err = String::from_utf8_lossy(&result.stderr);
    assert!(
        err.starts_with("leash: `wire` is not available yet"),
        "{err}"
    );

    let result = Command::new(env!("CARGO_BIN_EXE_leash"))
        .arg("--socket")
        .output()
        .expect("leash should start");
    assert_eq!(result.status.code(), Some(1));
    let err = String::from_utf8_lossy(&result.stderr);
    assert!(err.contains("--socket requires a path"), "{err}");
}
