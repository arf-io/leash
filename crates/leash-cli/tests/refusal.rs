use std::process::Command;

#[test]
fn reports_unavailable_capability_and_exits_unsuccessfully() {
    let result = Command::new(env!("CARGO_BIN_EXE_leash"))
        .output()
        .expect("leash should start");

    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert_eq!(
        result.stderr,
        b"leash: the front end and commands are not available yet\n"
    );
}
