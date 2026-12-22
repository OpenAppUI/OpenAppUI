//! Owned sibling temporary files and one atomic replacement/cleanup path.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct ReplaceOptions {
    #[cfg(unix)]
    mode: u32,
    sync_file: bool,
}

impl ReplaceOptions {
    pub(crate) const FILE_SYSTEM: Self = Self {
        #[cfg(unix)]
        mode: 0o666,
        sync_file: false,
    };
    #[cfg(target_os = "linux")]
    pub(crate) const DESKTOP_ENTRY: Self = Self {
        mode: 0o644,
        sync_file: true,
    };
}

struct OwnedTemp {
    path: PathBuf,
    file: Option<File>,
    published: bool,
}

impl OwnedTemp {
    fn create_at(path: PathBuf, _options: &ReplaceOptions) -> io::Result<Self> {
        let mut open = OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(_options.mode);
        }
        // Ownership starts only AFTER exclusive creation succeeds. An occupied
        // candidate (including a dangling symlink) is never followed or removed.
        let file = open.open(&path)?;
        Ok(Self {
            path,
            file: Some(file),
            published: false,
        })
    }

    fn create(destination: &Path, options: &ReplaceOptions) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        destination.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "destination has no file name")
        })?;
        for _ in 0..128 {
            let candidate = format!(
                ".openapp-tmp-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            match Self::create_at(destination.with_file_name(candidate), options) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                result => return result,
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "temporary file candidates occupied",
        ))
    }

    fn publish(mut self, destination: &Path) -> io::Result<()> {
        // Close before rename, including on Windows where an open file can
        // prevent replacement. The guard still owns cleanup until rename wins.
        drop(self.file.take());
        rename_with_sharing_retry(&self.path, destination)?;
        self.published = true;
        Ok(())
    }
}

impl Drop for OwnedTemp {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.published {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Write a complete sibling and replace the destination. Syncing the file is
/// explicit; neither current caller requests parent-directory fsync, so this
/// promises atomic visibility, not survival of a rename across power loss.
pub(crate) fn replace(path: &Path, bytes: &[u8], options: ReplaceOptions) -> io::Result<()> {
    let mut temporary = OwnedTemp::create(path, &options)?;
    let file = temporary.file.as_mut().expect("new temporary file is open");
    file.write_all(bytes)?;
    if options.sync_file {
        file.sync_all()?;
    }
    temporary.publish(path)
}

/// Run `operation`, retrying the Windows sharing violation (32) and access
/// denied (5) a concurrent replacement causes, with the service's bounded budget
/// (3 × 20ms). Other errors and platforms return immediately, retaining the
/// original failure.
fn with_sharing_retry<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut attempt = 0;
    loop {
        match operation() {
            Ok(value) => return Ok(value),
            Err(e)
                if cfg!(windows)
                    && attempt < 3
                    && matches!(e.raw_os_error(), Some(32) | Some(5)) =>
            {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    }
}

fn rename_with_sharing_retry(from: &Path, to: &Path) -> io::Result<()> {
    with_sharing_retry(|| std::fs::rename(from, to))
}

/// Read a file that a writer may be replacing. On Windows, opening the name at
/// the instant `replace` renames over it can fail with access denied while the
/// replaced file is pending deletion (or a sharing violation); the read retries
/// with the rename's budget, so a reader sees the old or the new complete file.
pub(crate) fn read_with_sharing_retry(path: &Path) -> io::Result<Vec<u8>> {
    with_sharing_retry(|| std::fs::read(path))
}

/// Document-strength replacement, using the same exclusively owned temporary.
/// Preserve an existing file's permissions; a new file gets the user's default
/// ones (0666 filtered by umask on Unix), like any file they create, except a
/// recovery file: it holds content the user did not choose to save anywhere, so
/// only they can read it. Syncing after rename has a distinct
/// outcome because the original destination can no longer be promised intact.
pub(crate) fn replace_document(
    path: &Path,
    bytes: &[u8],
) -> io::Result<crate::DocumentWriteOutcome> {
    let options = ReplaceOptions {
        #[cfg(unix)]
        mode: if crate::document_records::is_recovery_file(path) {
            0o600
        } else {
            0o666
        },
        sync_file: true,
    };
    let mut temporary = OwnedTemp::create(path, &options)?;
    let file = temporary.file.as_mut().expect("open document temporary");
    if let Ok(metadata) = std::fs::metadata(path) {
        file.set_permissions(metadata.permissions())?;
    }
    file.write_all(bytes)?;
    file.sync_all()?;
    temporary.publish(path)?;
    #[cfg(unix)]
    {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        if let Err(error) = File::open(parent).and_then(|directory| directory.sync_all()) {
            return Ok(crate::DocumentWriteOutcome::CommittedNotSynced(
                error.to_string(),
            ));
        }
    }
    Ok(crate::DocumentWriteOutcome::Durable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn long_valid_destination_names_use_short_exclusive_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("a".repeat(250));
        std::fs::write(&destination, b"old").unwrap();
        replace(&destination, b"new", ReplaceOptions::FILE_SYSTEM).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_publish_cleans_only_its_owned_temporary_and_preserves_destination() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("directory");
        std::fs::create_dir(&destination).unwrap();
        std::fs::write(destination.join("sentinel"), b"old").unwrap();
        assert!(replace(&destination, b"new", ReplaceOptions::FILE_SYSTEM).is_err());
        assert_eq!(std::fs::read(destination.join("sentinel")).unwrap(), b"old");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_document_gets_the_default_permissions_and_a_recovery_file_stays_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mode = |name: &str| {
            let metadata = std::fs::metadata(dir.path().join(name)).unwrap();
            metadata.permissions().mode() & 0o777
        };
        std::fs::write(dir.path().join("plain.txt"), b"by any other program").unwrap();
        replace_document(&dir.path().join("new.txt"), b"first save").unwrap();
        assert_eq!(mode("new.txt"), mode("plain.txt"));

        let shared = std::fs::Permissions::from_mode(0o640);
        std::fs::set_permissions(dir.path().join("new.txt"), shared).unwrap();
        replace_document(&dir.path().join("new.txt"), b"second save").unwrap();
        assert_eq!(mode("new.txt"), 0o640, "an existing file keeps its own");

        replace_document(&dir.path().join("draft.recovery"), b"unsaved").unwrap();
        assert_eq!(mode("draft.recovery"), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn occupied_candidate_symlink_is_not_owned_followed_or_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        let candidate = dir.path().join("candidate");
        std::fs::write(&victim, b"unrelated").unwrap();
        std::os::unix::fs::symlink(&victim, &candidate).unwrap();
        assert!(OwnedTemp::create_at(candidate.clone(), &ReplaceOptions::FILE_SYSTEM).is_err());
        assert!(candidate.is_symlink());
        assert_eq!(std::fs::read(&victim).unwrap(), b"unrelated");
        std::fs::remove_file(&victim).unwrap();
        assert!(OwnedTemp::create_at(candidate.clone(), &ReplaceOptions::FILE_SYSTEM).is_err());
        assert!(candidate.is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn service_write_preserves_a_preexisting_legacy_temporary_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let unrelated = dir.path().join("unrelated");
        let temporary = dir
            .path()
            .join(format!("target.tmp.{}", std::process::id()));
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(&unrelated, b"unrelated").unwrap();
        std::os::unix::fs::symlink(&unrelated, &temporary).unwrap();
        crate::filesystem::write_file_std(&target, b"new").unwrap();
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"unrelated");
        assert!(temporary.is_symlink());
        assert!(!target.is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
    }

    #[test]
    fn occupied_regular_file_is_never_owned_or_removed() {
        let dir = tempfile::tempdir().unwrap();
        let candidate = dir.path().join("candidate");
        std::fs::write(&candidate, b"unrelated").unwrap();
        assert!(OwnedTemp::create_at(candidate.clone(), &ReplaceOptions::FILE_SYSTEM).is_err());
        assert_eq!(std::fs::read(&candidate).unwrap(), b"unrelated");
    }

    #[test]
    fn overlapping_writers_publish_independent_complete_payloads() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("file");
        let mut a = OwnedTemp::create(&destination, &ReplaceOptions::FILE_SYSTEM).unwrap();
        let mut b = OwnedTemp::create(&destination, &ReplaceOptions::FILE_SYSTEM).unwrap();
        assert_ne!(a.path, b.path);
        a.file.as_mut().unwrap().write_all(b"AAAA").unwrap();
        b.file.as_mut().unwrap().write_all(b"BBBBBB").unwrap();
        a.publish(&destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"AAAA");
        b.publish(&destination).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"BBBBBB");

        let barrier = std::sync::Barrier::new(9);
        let remaining = std::sync::atomic::AtomicUsize::new(8);
        std::thread::scope(|scope| {
            let barrier = &barrier;
            let remaining = &remaining;
            let path = &destination;
            scope.spawn(move || {
                barrier.wait();
                loop {
                    // The service's read path (read_file_std), which a reader
                    // racing the replacements uses.
                    let bytes = read_with_sharing_retry(path).unwrap();
                    assert!(
                        bytes == b"BBBBBB"
                            || (bytes.len() == 16384
                                && (1..=8).contains(&bytes[0])
                                && bytes.iter().all(|b| *b == bytes[0]))
                    );
                    if remaining.load(Ordering::Acquire) == 0 {
                        break;
                    }
                }
            });
            for value in 1..=8 {
                let path = &destination;
                scope.spawn(move || {
                    barrier.wait();
                    let payload = vec![value; 16384];
                    let result = (0..20)
                        .try_for_each(|_| replace(path, &payload, ReplaceOptions::FILE_SYSTEM));
                    remaining.fetch_sub(1, Ordering::Release);
                    result.unwrap();
                });
            }
        });
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
