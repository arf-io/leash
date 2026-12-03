use std::process::Command;

#[test]
fn reports_unavailable_capability_and_exits_unsuccessfully() {
    let result = Command::new(env!("CARGO_BIN_EXE_leashd"))
        .output()
        .expect("leashd should start");

    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert_eq!(
        result.stderr,
        b"leashd: the Live API daemon is not available yet\n"
    );
}
