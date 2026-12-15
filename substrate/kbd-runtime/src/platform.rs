//! Operating-system file semantics the runtime depends on.
//!
//! Durability, owner-only creation and atomic replacement differ between Unix and
//! Windows. Every platform difference in those primitives lives here, so callers
//! state their intent once and stay free of `#[cfg]` branches. Subsystems that are
//! inherently Unix-only (anchored no-follow projection migration, the Unix-socket
//! control transport) remain gated where they are implemented.
//!
//! * Unix makes a rename or newly created entry durable by fsyncing the parent
//!   directory through a read-only handle. Windows refuses that: `File::open` on a
//!   directory fails with `ERROR_ACCESS_DENIED` (os error 5) because directories can
//!   only be opened with `FILE_FLAG_BACKUP_SEMANTICS`, and `FlushFileBuffers` needs a
//!   writable handle. NTFS journals directory metadata, so a completed rename or
//!   create is already durable there, and the directory flush is a no-op.
//! * Unix restricts runtime secrets and journals with mode `0600`. Windows has no
//!   mode bits; runtime state lives under the user's profile, whose inherited ACL
//!   already limits access to the owner, SYSTEM and Administrators.
//! * Unix `rename` atomically replaces a destination even while another process has
//!   it open. Windows refuses with a sharing or access violation while any handle
//!   lacks `FILE_SHARE_DELETE` (antivirus and indexers commonly hold such handles
//!   briefly), so replacement retries for a bounded interval.

use std::fs::OpenOptions;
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
        OpenOptions::new().write(true).open(path)?.sync_all()
    }
}

/// Create files readable and writable only by their owner (mode `0600` on Unix).
/// On Windows the file inherits the owner-only ACL of the runtime directory.
pub fn owner_only(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600)
    }
    #[cfg(not(unix))]
    {
        options
    }
}

/// Atomically replace `destination` with `source` (both in the same directory).
/// Windows transiently refuses a replacement while another process holds the
/// destination open without delete sharing; those failures are retried for about
/// half a second before the last error is returned. Unix renames once.
pub fn replace_file(source: impl AsRef<Path>, destination: impl AsRef<Path>) -> io::Result<()> {
    let (source, destination) = (source.as_ref(), destination.as_ref());
    #[cfg(windows)]
    {
        const ATTEMPTS: u64 = 10;
        let mut attempt = 0;
        loop {
            match std::fs::rename(source, destination) {
                Ok(()) => return Ok(()),
                Err(error) if attempt + 1 < ATTEMPTS && is_transient_sharing_error(&error) => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(10 * attempt));
                }
                Err(error) => return Err(error),
            }
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(source, destination)
    }
}

/// `ERROR_ACCESS_DENIED` (5), `ERROR_SHARING_VIOLATION` (32) and
/// `ERROR_LOCK_VIOLATION` (33) are what `MoveFileExW` reports while another handle
/// keeps the destination open.
#[cfg(windows)]
fn is_transient_sharing_error(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kbd-platform-{label}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn syncs_an_existing_directory() {
        let dir = scratch("sync");
        sync_directory(&dir).expect("directory sync must succeed on every platform");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_path_is_an_error() {
        let missing = std::env::temp_dir().join("kbd-platform-missing-path-does-not-exist");
        assert!(sync_directory(&missing).is_err());
    }

    #[test]
    fn replace_file_overwrites_an_existing_destination() {
        let dir = scratch("replace");
        let (source, destination) = (dir.join("next.tmp"), dir.join("state.json"));
        std::fs::write(&destination, b"old").unwrap();
        std::fs::write(&source, b"new").unwrap();
        replace_file(&source, &destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        assert!(!source.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn owner_only_files_are_created() {
        let dir = scratch("owner");
        let path = dir.join("secret");
        owner_only(OpenOptions::new().create_new(true).write(true))
            .open(&path)
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
