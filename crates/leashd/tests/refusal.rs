use std::process::Command;

#[test]
fn refuses_to_start_without_the_store_and_socket_configuration() {
    let result = Command::new(env!("CARGO_BIN_EXE_leashd"))
        .env_remove("LEASH_DATABASE_URL")
        .env_remove("LEASH_RUNTIME_DIR")
        .env_remove("LEASH_CUSTODY_DIR")
        .output()
        .expect("leashd should start");

    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    #[cfg(unix)]
    assert_eq!(
        result.stderr,
        b"leashd: set LEASH_DATABASE_URL, LEASH_RUNTIME_DIR and LEASH_CUSTODY_DIR\n"
    );
    #[cfg(not(unix))]
    assert_eq!(
        result.stderr,
        b"leashd: the Live API requires a Unix socket\n"
    );
}
