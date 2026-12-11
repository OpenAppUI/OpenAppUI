//! Linux inotify, FreeDesktop Trash and FileManager1 backend.

use crate::filesystem::{FileSystemService, FsEntry, FsWatch};
use openapp_platform::{linux::bus, PlatformError};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

fn error(operation: &'static str, message: impl ToString) -> PlatformError {
    PlatformError::FileSystem {
        operation,
        message: message.to_string(),
    }
}

// The portal accepts O_PATH directories, but rejects O_PATH | O_NOFOLLOW.
// Pin the directory without following a final symlink, then reopen "." relative
// to that descriptor. Removing O_NOFOLLOW must not re-resolve the caller's path.
fn portal_directory_fd(directory: &fs::File) -> std::io::Result<fs::File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    // SAFETY: directory stays alive throughout openat; "." is a valid constant
    // C string. No creation flag is supplied, so no mode argument is needed.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            c".".as_ptr(),
            libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: openat returned a new owned descriptor, transferred exactly once.
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}

fn portal_trash_fd(path: &Path) -> std::io::Result<fs::File> {
    // Trailing slashes or "/." otherwise make the kernel follow a directory
    // symlink before applying O_NOFOLLOW to the last component.
    let components = path.components();
    let path = components.as_path();
    match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(file) => Ok(file),
        Err(error) if error.raw_os_error() == Some(libc::EISDIR) => {
            let directory = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path)?;
            portal_directory_fd(&directory)
        }
        Err(error) => Err(error),
    }
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(path)?;
    // SAFETY: geteuid has no arguments or memory effects through Rust pointers.
    let uid = unsafe { libc::geteuid() };
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "trash directory must be owned by this user, private and not a symlink",
        ));
    }
    Ok(())
}

fn percent_path(path: &Path) -> String {
    let mut out = String::new();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn deletion_date() -> std::io::Result<String> {
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: time writes no output through its null pointer; localtime_r
    // initializes the local tm, and strftime writes at most the buffer length.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        if libc::localtime_r(&now, tm.as_mut_ptr()).is_null() {
            return Err(std::io::Error::other("localtime failed"));
        }
        let mut buffer = [0u8; 32];
        let format = c"%Y-%m-%dT%H:%M:%S";
        let count = libc::strftime(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            format.as_ptr(),
            tm.as_ptr(),
        );
        if count == 0 {
            return Err(std::io::Error::other("strftime failed"));
        }
        Ok(String::from_utf8_lossy(&buffer[..count]).into_owned())
    }
}

fn rename_without_replacing(source: &Path, destination: &Path) -> std::io::Result<()> {
    let source = std::ffi::CString::new(source.as_os_str().as_bytes())?;
    let destination = std::ffi::CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: both paths are live NUL-terminated strings. RENAME_NOREPLACE
    // preserves a concurrently created destination and rejects EXDEV; there
    // is no copy/delete fallback that could destroy the original contents.
    let result = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            source.as_ptr(),
            libc::AT_FDCWD,
            destination.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Move into FreeDesktop Trash, using an injected data root for hermetic tests.
/// Cross-device moves are rejected; contents are never copied and deleted.
pub fn trash_at(path: &Path, data_home: &Path) -> std::io::Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let meta = fs::symlink_metadata(&absolute)?;
    fs::create_dir_all(data_home)?;
    let home_trash = data_home.join("Trash");
    private_dir(&home_trash)?;
    let mut top = None;
    let trash = if meta.dev() == fs::metadata(&home_trash)?.dev() {
        home_trash
    } else {
        let mut mount = absolute
            .parent()
            .ok_or_else(|| std::io::Error::other("no parent directory"))?
            .canonicalize()?;
        while let Some(parent) = mount.parent() {
            if fs::metadata(parent)?.dev() != meta.dev() {
                break;
            }
            mount = parent.to_owned();
        }
        // SAFETY: geteuid has no arguments or memory effects through Rust pointers.
        let uid = unsafe { libc::geteuid() };
        let shared = mount.join(".Trash");
        let valid_shared = fs::symlink_metadata(&shared)
            .is_ok_and(|m| m.is_dir() && m.mode() & libc::S_ISVTX != 0);
        let trash = if valid_shared {
            shared.join(uid.to_string())
        } else {
            mount.join(format!(".Trash-{uid}"))
        };
        private_dir(&trash)?;
        top = Some(mount);
        trash
    };
    let files = trash.join("files");
    let info = trash.join("info");
    private_dir(&files)?;
    private_dir(&info)?;
    let original = top
        .as_ref()
        .and_then(|top| absolute.strip_prefix(top).ok())
        .unwrap_or(&absolute);
    let date = deletion_date()?;
    let basename = absolute
        .file_name()
        .ok_or_else(|| std::io::Error::other("cannot trash a filesystem root"))?;
    for attempt in 0..10_000 {
        let mut name = basename.to_os_string();
        if attempt != 0 {
            name.push(format!(".{}.{attempt}", std::process::id()));
        }
        let destination = files.join(&name);
        if fs::symlink_metadata(&destination).is_ok() {
            continue;
        }
        let mut info_name = name;
        info_name.push(".trashinfo");
        let info_path = info.join(info_name);
        let mut record = match OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&info_path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let result = writeln!(
            record,
            "[Trash Info]\nPath={}\nDeletionDate={date}",
            percent_path(original)
        )
        .and_then(|_| record.sync_all())
        .and_then(|_| rename_without_replacing(&absolute, &destination));
        if let Err(e) = result {
            let _ = fs::remove_file(&info_path);
            return Err(e);
        }
        return Ok(destination);
    }
    Err(std::io::Error::other("trash name collision limit reached"))
}

/// Linux filesystem service: the native backend behind
/// [`crate::PlatformFileSystemService`] on Linux hosts. Directory watches reuse the shared
/// notify-to-main pump, so every change event reaches the UI thread through the one channel
/// the other hosts use.
#[derive(Default)]
pub struct LinuxFileSystemService;

impl LinuxFileSystemService {
    /// Construct the stateless backend.
    pub fn new() -> Self {
        Self
    }
}

impl crate::service_sealed::Sealed for LinuxFileSystemService {}
impl FileSystemService for LinuxFileSystemService {
    #[cfg(feature = "fs-watch")]
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        crate::filesystem::watch_notify(path, recursive)
    }
    #[cfg(not(feature = "fs-watch"))]
    fn watch(&self, path: &Path, recursive: bool) -> Result<FsWatch, PlatformError> {
        crate::NoopFileSystemService::new().watch(path, recursive)
    }
    fn read_dir(&self, path: &Path) -> Result<Vec<FsEntry>, PlatformError> {
        crate::filesystem::read_dir_std(path)
    }
    fn read_file(&self, path: &Path) -> Result<Vec<u8>, PlatformError> {
        crate::filesystem::read_file_std(path)
    }
    fn write_file(&self, path: &Path, bytes: &[u8]) -> Result<(), PlatformError> {
        crate::filesystem::write_file_std(path, bytes)
    }

    fn move_to_trash(&self, path: &Path) -> Result<(), PlatformError> {
        if bus::is_sandboxed() {
            let connection = bus::session().ok_or(PlatformError::Unsupported {
                capability: "move_to_trash",
                backend: "linux-no-portal",
            })?;
            // Regular files require read/write access; directories use O_PATH.
            // Never create/truncate a source or hand a symlink's target over.
            let file = portal_trash_fd(path).map_err(|e| error("move_to_trash", e))?;
            let reply = connection
                .call_method(
                    Some("org.freedesktop.portal.Desktop"),
                    "/org/freedesktop/portal/desktop",
                    Some("org.freedesktop.portal.Trash"),
                    "TrashFile",
                    &(zbus::zvariant::Fd::from(&file),),
                )
                .map_err(|e| error("move_to_trash", e))?;
            let success: u32 = reply
                .body()
                .deserialize()
                .map_err(|e| error("move_to_trash", e))?;
            return if success == 1 {
                Ok(())
            } else {
                Err(error("move_to_trash", "portal declined trash request"))
            };
        }
        let root =
            super::xdg_data_home().ok_or_else(|| error("move_to_trash", "no XDG data home"))?;
        trash_at(path, &root)
            .map(|_| ())
            .map_err(|e| error("move_to_trash", e))
    }

    fn reveal_in_file_manager(&self, path: &Path) -> Result<(), PlatformError> {
        let path = if path.is_absolute() {
            path.to_owned()
        } else {
            std::env::current_dir()
                .map_err(|e| error("reveal", e))?
                .join(path)
        };
        if let Some(connection) = bus::session() {
            let owner = connection
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus"),
                    "NameHasOwner",
                    &("org.freedesktop.FileManager1",),
                )
                .ok()
                .and_then(|m| m.body().deserialize::<bool>().ok())
                .unwrap_or(false);
            if owner {
                let uri = crate::Url::from_file_path(&path)
                    .map_err(|_| error("reveal", "path cannot form a file URI"))?;
                connection
                    .call_method(
                        Some("org.freedesktop.FileManager1"),
                        "/org/freedesktop/FileManager1",
                        Some("org.freedesktop.FileManager1"),
                        "ShowItems",
                        &(vec![uri.as_str()], ""),
                    )
                    .map_err(|e| error("reveal", e))?;
                return Ok(());
            }
        }
        super::url::launch(path.parent().unwrap_or(&path).as_os_str())
    }
    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::LinuxFileSystem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_directory_fd_stays_on_the_pinned_inode_after_path_replacement() {
        use std::os::fd::AsRawFd;
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("directory");
        let target = root.path().join("important directory");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(target.join("important.txt"), b"keep this").unwrap();
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&source)
            .unwrap();
        let original = directory.metadata().unwrap();
        let moved = root.path().join("moved directory");
        fs::rename(&source, &moved).unwrap();
        std::os::unix::fs::symlink(&target, &source).unwrap();
        let fd = portal_directory_fd(&directory).unwrap();
        let reopened = fd.metadata().unwrap();
        assert!(reopened.is_dir());
        assert_eq!(
            (reopened.dev(), reopened.ino()),
            (original.dev(), original.ino())
        );
        assert_ne!(reopened.ino(), target.metadata().unwrap().ino());
        // SAFETY: fd remains owned and live for both descriptor queries.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        assert_ne!(flags, -1);
        assert_ne!(flags & libc::O_PATH, 0);
        assert_eq!(flags & libc::O_NOFOLLOW, 0);
        // SAFETY: same live fd, no third argument required by F_GETFD.
        let descriptor_flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
        assert_ne!(descriptor_flags, -1);
        assert_ne!(descriptor_flags & libc::FD_CLOEXEC, 0);
        assert!(
            portal_trash_fd(&source).is_err(),
            "a new request must reject the replacement symlink"
        );
        assert_eq!(
            fs::read(target.join("important.txt")).unwrap(),
            b"keep this"
        );
    }
    #[test]
    fn trash_refuses_symlinks_and_never_replaces_a_destination() {
        use std::os::unix::ffi::OsStringExt;
        let root =
            std::env::temp_dir().join(format!("openapp-trash-safety-{}", std::process::id()));
        fs::create_dir_all(root.join("data")).unwrap();
        fs::create_dir_all(root.join("target")).unwrap();
        let source = root.join("source");
        let destination = root.join("destination");
        fs::write(&source, "original").unwrap();
        fs::write(&destination, "existing").unwrap();
        assert_eq!(
            rename_without_replacing(&source, &destination)
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), "original");
        assert_eq!(fs::read_to_string(&destination).unwrap(), "existing");
        std::os::unix::fs::symlink(root.join("target"), root.join("data/Trash")).unwrap();
        assert_eq!(
            trash_at(&source, &root.join("data")).unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        assert_eq!(fs::read_to_string(&source).unwrap(), "original");
        let raw = PathBuf::from(std::ffi::OsString::from_vec(vec![b'/', 0xff, b' ']));
        assert_eq!(percent_path(&raw), "/%FF%20");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn trash_info_encodes_paths_and_preserves_colliding_contents() {
        let root = std::env::temp_dir().join(format!("openapp-trash-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("a b%é.txt");
        fs::write(&source, "one").unwrap();
        let first = trash_at(&source, &root.join("data")).unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "one");
        let record = fs::read_to_string(root.join("data/Trash/info/a b%é.txt.trashinfo")).unwrap();
        assert!(record.contains("a%20b%25%C3%A9.txt"));
        assert!(record.contains("DeletionDate="));
        fs::write(&source, "two").unwrap();
        let second = trash_at(&source, &root.join("data")).unwrap();
        assert_ne!(first, second);
        assert_eq!(fs::read_to_string(&first).unwrap(), "one");
        assert_eq!(fs::read_to_string(second).unwrap(), "two");
        fs::remove_dir_all(root).unwrap();
    }
}
