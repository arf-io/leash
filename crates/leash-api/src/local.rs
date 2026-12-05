use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const LIVE_SOCKET_NAME: &str = "live.sock";

/// The local socket directory shared by the daemon and its clients.
pub fn runtime_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("LEASH_RUNTIME_DIR").filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    if let Some(path) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        if path.is_absolute() {
            return path.join("leash");
        }
    }
    Path::new("/tmp").join(format!("leash-{}", effective_uid()))
}

/// An automatically discovered socket must be in a directory private to this user.
pub fn check_runtime_dir(path: &Path) -> io::Result<()> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_dir()
        || metadata.uid() != effective_uid()
        || metadata.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the Live API runtime directory must be private and owned by the current user",
        ));
    }
    Ok(())
}

fn effective_uid() -> u32 {
    // SAFETY: geteuid reads the process identity and takes no arguments.
    unsafe { libc::geteuid() }
}
