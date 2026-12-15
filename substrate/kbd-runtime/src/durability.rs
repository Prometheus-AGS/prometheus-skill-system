//! Portable durability helpers.
//!
//! Unix makes a rename or newly created entry durable by fsyncing the parent
//! directory through a read-only handle. Windows refuses that: `File::open` on a
//! directory fails with `ERROR_ACCESS_DENIED` (os error 5) because directories can
//! only be opened with `FILE_FLAG_BACKUP_SEMANTICS`, and `FlushFileBuffers` needs a
//! writable handle. NTFS journals directory metadata, so a completed rename or
//! create is already durable there, and the directory flush is a no-op.

use std::io;
use std::path::Path;

/// Make directory entries under `path` durable. On Windows a directory needs no
/// explicit flush; a non-directory path is flushed through a writable handle so a
/// caller that passes a file still gets a real flush on every platform.
pub fn sync_directory(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    #[cfg(unix)]
    {
        std::fs::File::open(path)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        if std::fs::metadata(path)?.is_dir() {
            return Ok(());
        }
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)?
            .sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::sync_directory;

    #[test]
    fn syncs_an_existing_directory() {
        let dir = std::env::temp_dir().join(format!("kbd-durability-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        sync_directory(&dir).expect("directory sync must succeed on every platform");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_path_is_an_error() {
        let missing = std::env::temp_dir().join("kbd-durability-missing-path-does-not-exist");
        assert!(sync_directory(&missing).is_err());
    }
}
