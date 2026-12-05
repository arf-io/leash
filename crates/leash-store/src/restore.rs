use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use leash_model::Custody;

use crate::{Archive, CustodyError};

#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error(transparent)]
    Custody(#[from] CustodyError),
    #[error("restoring or exporting a file: {0}")]
    Io(#[from] io::Error),
    #[error("the file changed during restore. Its displaced contents are kept at {path}")]
    Displaced { path: PathBuf },
}

impl Archive {
    /// Export verified bytes to a new file. An existing name is left alone.
    pub fn export(&self, version: &Custody, destination: &Path) -> Result<(), RestoreError> {
        let bytes = self.read(version)?;
        let parent = parent(destination);
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(destination)
            .map_err(|error| error.error)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    }

    /// Replace a regular file with verified bytes, holding the current bytes first.
    /// If the file was replaced concurrently, its displaced name is kept for recovery.
    #[cfg(any(target_os = "linux", target_vendor = "apple"))]
    pub fn restore(
        &self,
        host: &leash_model::HostId,
        version: &Custody,
        destination: &Path,
    ) -> Result<crate::Kept, RestoreError> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        use rustix::fs::{openat, renameat_with, Mode, OFlags, RenameFlags};

        let bytes = self.read(version)?;
        let name = destination.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "restore requires a file name")
        })?;
        let parent = parent(destination);
        let directory = File::open(parent)?;
        let open_file = |directory: &File, name: &std::ffi::OsStr| {
            openat(
                directory,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map(File::from)
            .map_err(io::Error::from)
        };
        let original = open_file(&directory, name)?;
        original.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => io::Error::new(
                io::ErrorKind::WouldBlock,
                "another operation holds the file",
            ),
            fs::TryLockError::Error(error) => error,
        })?;
        let metadata = original.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "restore requires a regular file",
            )
            .into());
        }
        let source = destination.to_string_lossy();
        let previous = self.keep(host, &source, &original)?;

        let stage = tempfile::Builder::new()
            .prefix(".leash-restore-")
            .tempdir_in(parent)?;
        let working = File::open(stage.path())?;
        let name_in_stage = std::ffi::OsStr::new("displaced");
        let mut replacement = File::create(stage.path().join(name_in_stage))?;
        replacement.write_all(&bytes)?;
        replacement.set_permissions(fs::Permissions::from_mode(metadata.mode() & 0o777))?;
        replacement.sync_all()?;
        let current = original.metadata()?;
        if (current.ctime(), current.ctime_nsec()) != (metadata.ctime(), metadata.ctime_nsec()) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "the file changed before restore",
            )
            .into());
        }

        // The exchange preserves the inode actually displaced, even if the name changed
        // after we held the original. Temporarily stop automatic cleanup before the swap.
        let recovery = stage.keep();
        if let Err(error) = renameat_with(
            &working,
            name_in_stage,
            &directory,
            name,
            RenameFlags::EXCHANGE,
        ) {
            let _ = fs::remove_dir_all(&recovery);
            return Err(io::Error::from(error).into());
        }
        let displaced = recovery.join(name_in_stage);
        let verify = || -> Result<bool, RestoreError> {
            directory.sync_all()?;
            working.sync_all()?;
            let actual = open_file(&working, name_in_stage)?;
            let info = actual.metadata()?;
            Ok((info.dev(), info.ino()) == (metadata.dev(), metadata.ino())
                && self.keep(host, &source, actual)?.blob == previous.blob)
        };
        if !verify().unwrap_or(false) {
            return Err(RestoreError::Displaced { path: displaced });
        }
        fs::remove_file(displaced)?;
        fs::remove_dir(recovery)?;
        Ok(previous)
    }
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}
