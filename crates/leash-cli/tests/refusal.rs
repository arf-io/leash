//! INV-26's spirit at the binary's front door: what is not built refuses and says so.
//! The front end exists now (m0-33); what refuses is what is still missing — a live run
//! with no pack named, and every verb beyond the M0 screens.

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

    // Bare `leash` is the live front end; the pack defaults to the history pack, so
    // what an unconfigured run lacks is a daemon socket - and the refusal names all
    // three ways to give one, and what works meanwhile.
    let result = Command::new(env!("CARGO_BIN_EXE_leash"))
        .env_remove("LEASH_PACK")
        .env_remove("LEASH_SOCKET")
        .env_remove("LEASH_RUNTIME_DIR")
        .output()
        .expect("leash should start");
    assert_eq!(result.status.code(), Some(1));
    let err = String::from_utf8_lossy(&result.stderr);
    assert!(
        err.contains("no daemon socket named")
            && err.contains("LEASH_RUNTIME_DIR")
            && err.contains("--sample"),
        "{err}"
    );
}
