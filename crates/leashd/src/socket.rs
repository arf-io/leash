use std::fs::{self, DirBuilder, File, Permissions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

/// The daemon's 0600 Unix socket. Its lock serializes starts and stale-socket recovery.
#[derive(Debug)]
pub struct LocalListener {
    listener: UnixListener,
    path: PathBuf,
    device: u64,
    inode: u64,
    _lock: File,
}

impl LocalListener {
    /// Bind `live.sock` in a private runtime directory.
    ///
    /// The directory protects the socket from connections between binding it and
    /// setting the socket mode. An existing listener keeps its socket.
    pub fn bind(directory: &Path) -> io::Result<Self> {
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(directory)?;
        let directory = directory.canonicalize()?;
        let metadata = fs::metadata(&directory)?;
        if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "the Live API runtime directory must be private",
            ));
        }

        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(directory.join(".live.lock"))?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => already_in_use(),
            TryLockError::Error(error) => error,
        })?;

        let path = directory.join("live.sock");
        let listener = bind_socket(&path)?;
        let metadata = fs::symlink_metadata(&path)?;
        let endpoint = Self {
            listener,
            path,
            device: metadata.dev(),
            inode: metadata.ino(),
            _lock: lock,
        };
        fs::set_permissions(&endpoint.path, Permissions::from_mode(0o600))?;
        Ok(endpoint)
    }

    pub fn accept(&self) -> io::Result<UnixStream> {
        self.listener.accept().map(|(stream, _)| stream)
    }
}

impl Drop for LocalListener {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|metadata| {
            metadata.file_type().is_socket()
                && metadata.dev() == self.device
                && metadata.ino() == self.inode
        }) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn already_in_use() -> io::Error {
    io::Error::new(
        ErrorKind::AddrInUse,
        "the Live API socket is already in use",
    )
}

fn bind_socket(path: &Path) -> io::Result<UnixListener> {
    match UnixListener::bind(path) {
        Err(error) if error.kind() == ErrorKind::AddrInUse => {}
        result => return result,
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.file_type().is_socket() {
        return Err(already_in_use());
    }
    match UnixStream::connect(path) {
        Ok(_) => Err(already_in_use()),
        Err(error) if error.kind() == ErrorKind::ConnectionRefused => {
            fs::remove_file(path)?;
            UnixListener::bind(path)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn private_temp_dir() -> tempfile::TempDir {
        // The build directory can be on a share that cannot bind Unix sockets.
        tempfile::Builder::new()
            .prefix("leash-test-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap()
    }

    #[test]
    fn publishes_a_private_socket_and_releases_it_on_drop() {
        let temp = private_temp_dir();
        let directory = temp.path().join("runtime");
        let server = LocalListener::bind(&directory).unwrap();
        let socket = directory.join("live.sock");

        assert_eq!(fs::metadata(&socket).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&directory).unwrap().mode() & 0o777, 0o700);

        let mut client = UnixStream::connect(&socket).unwrap();
        client.write_all(b"sample").unwrap();
        let mut accepted = server.accept().unwrap();
        let mut message = [0; 6];
        accepted.read_exact(&mut message).unwrap();
        assert_eq!(&message, b"sample");

        drop(server);
        assert!(!socket.exists());
        assert!(LocalListener::bind(&directory).is_ok());
    }

    #[test]
    fn refuses_a_second_daemon_without_disrupting_the_first() {
        let temp = private_temp_dir();
        let server = LocalListener::bind(temp.path()).unwrap();

        let error = LocalListener::bind(temp.path()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrInUse);
        let _client = UnixStream::connect(temp.path().join("live.sock")).unwrap();
        assert!(server.accept().is_ok());
    }

    #[test]
    fn recovers_the_socket_left_behind_by_a_crash() {
        let temp = private_temp_dir();
        let socket = temp.path().join("live.sock");
        drop(UnixListener::bind(&socket).unwrap());
        assert!(socket.exists());

        let server = LocalListener::bind(temp.path()).unwrap();
        let _client = UnixStream::connect(&socket).unwrap();
        assert!(server.accept().is_ok());
    }

    #[test]
    fn preserves_an_existing_file_at_the_socket_path() {
        let temp = private_temp_dir();
        let socket = temp.path().join("live.sock");
        fs::write(&socket, b"keep this file").unwrap();

        let error = LocalListener::bind(temp.path()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrInUse);
        assert_eq!(fs::read(socket).unwrap(), b"keep this file");
    }

    #[test]
    fn refuses_a_runtime_directory_open_to_other_users() {
        let temp = private_temp_dir();
        fs::set_permissions(temp.path(), Permissions::from_mode(0o755)).unwrap();

        let error = LocalListener::bind(temp.path()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert!(!temp.path().join("live.sock").exists());
    }

    #[test]
    fn cleanup_preserves_a_replacement_at_the_socket_path() {
        let temp = private_temp_dir();
        let socket = temp.path().join("live.sock");
        let server = LocalListener::bind(temp.path()).unwrap();

        fs::remove_file(&socket).unwrap();
        fs::write(&socket, b"replacement").unwrap();
        drop(server);
        assert_eq!(fs::read(socket).unwrap(), b"replacement");
    }
}
