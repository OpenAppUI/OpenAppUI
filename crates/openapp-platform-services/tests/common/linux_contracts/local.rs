use openapp_platform_services::{linux, FileSystemService, LocaleSource, MimeService, MimeType};
use std::path::PathBuf;

fn root(key: &str) -> PathBuf {
    std::env::var_os(key).unwrap().into()
}
fn write(path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) {
    let path = path.as_ref();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}
pub fn mime_globs() {
    let user = root("XDG_DATA_HOME");
    let system = root("XDG_DATA_DIRS");
    write(user.join("mime/globs2"), "# private database\ninvalid:ignored\n50:text/user:*.xyz\n50:text/longer:*.long.xyz\n70:text/specific:*.special.xyz\n50:text/makefile:Makefile:cs\n");
    write(
        system.join("mime/globs2"),
        "50:text/system:*.xyz\n80:text/high:*.high.xyz\n",
    );
    let service = linux::mime::LinuxMimeService::new();
    for (path, expected) in [
        ("A.XYZ", "text/user"),
        ("a.long.xyz", "text/longer"),
        ("a.special.xyz", "text/specific"),
        ("a.high.xyz", "text/high"),
        ("Makefile", "text/makefile"),
    ] {
        assert_eq!(
            service.from_path(std::path::Path::new(path)),
            Some(MimeType::from(expected))
        );
    }
    assert_eq!(service.from_path(std::path::Path::new("makefile")), None);
    assert_eq!(
        service.from_extension(".XYZ"),
        Some(MimeType::from("text/user"))
    );
    assert_eq!(
        service.from_extension("png"),
        Some(MimeType::from("image/png")),
        "built-in fallback survives an incomplete database"
    );
    write(user.join("mime/globs2"), "100:text/reloaded:*.xyz\n");
    let second = linux::mime::LinuxMimeService::new();
    assert_eq!(
        second.from_extension("xyz"),
        Some(MimeType::from("text/user")),
        "transient service construction must reuse the loaded filename database"
    );
}
pub fn mime_defaults() {
    let user = root("XDG_DATA_HOME");
    let system = root("XDG_DATA_DIRS");
    let config = root("XDG_CONFIG_HOME");
    for (directory, name, hidden) in [
        (&user, "hidden", true),
        (&system, "hidden", false),
        (&user, "user", false),
        (&system, "system", false),
    ] {
        write(
            directory.join(format!("applications/{name}.desktop")),
            format!("[Desktop Entry]\nType=Application\nHidden={hidden}\n"),
        );
    }
    let defaults = |entry: &str| {
        format!("[Added Associations]\ntext/custom=hidden.desktop;\n[Default Applications]\ntext/custom={entry}\n")
    };
    write(config.join("gnome-mimeapps.list"), defaults("../escape.desktop;bad\\entry.desktop;not-an-entry;missing.desktop;hidden.desktop;user.desktop;"));
    write(
        config.join("kde-mimeapps.list"),
        defaults("system.desktop;"),
    );
    write(config.join("mimeapps.list"), defaults("system.desktop;"));
    let service = linux::mime::LinuxMimeService::new();
    let mime = MimeType::from("text/custom");
    assert_eq!(
        service.default_app_for(&mime),
        Some(user.join("applications/user.desktop")),
        "hidden user entries mask lower-root copies; malformed and missing entries cannot win"
    );
    write(
        config.join("gnome-mimeapps.list"),
        defaults("system.desktop;"),
    );
    assert_eq!(
        service.default_app_for(&mime),
        Some(system.join("applications/system.desktop")),
        "default-app changes are read without recreating the cached MIME service"
    );
    assert_eq!(
        service.default_app_for(&MimeType::from("application/unconfigured")),
        None
    );
}
pub fn locale_messages() {
    let source = linux::locale::LinuxLocaleSource::new();
    let tags = source
        .locales_signal()
        .peek()
        .iter()
        .map(|locale| locale.as_bcp47().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(tags, ["fr", "en-GB", "de-DE", "es-ES"]);
    assert_eq!(
        source.locales_signal().peek(),
        linux::locale::LinuxLocaleSource::new()
            .locales_signal()
            .peek()
    );
    assert_eq!(source.region_signal().peek().as_deref(), Some("DE"));
    // Per-login preferences are captured once; the numeric locale supplies
    // formatting region independently of LANGUAGE display preferences.
}
pub fn locale_posix() {
    let source = linux::locale::LinuxLocaleSource::new();
    assert_eq!(source.locales_signal().peek(), [openapp_geo::Locale::EN_US]);
    assert_eq!(source.region_signal().peek(), None);
}
pub fn filesystem() {
    use std::os::unix::{ffi::OsStringExt, fs::PermissionsExt};
    let directory = tempfile::tempdir().unwrap();
    let service = linux::filesystem::LinuxFileSystemService::new();
    let filename = std::ffi::OsString::from_vec(b"raw-\xff %\n.bin".to_vec());
    let file = directory.path().join(&filename);
    let bytes = b"binary \0 \xff contents";
    service.write_file(&file, bytes).unwrap();
    assert_eq!(service.read_file(&file).unwrap(), bytes);
    let entries = service.read_dir(directory.path()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, file);
    assert!(!entries[0].is_dir);
    assert!(service
        .read_file(&directory.path().join("missing"))
        .is_err());
    service.move_to_trash(&file).unwrap();
    assert!(!file.exists());
    let trash = root("XDG_DATA_HOME").join("Trash");
    assert_eq!(
        std::fs::read(trash.join("files").join(&filename)).unwrap(),
        bytes
    );
    let mut info = filename.clone();
    info.push(".trashinfo");
    let info = trash.join("info").join(info);
    let record = std::fs::read_to_string(&info).unwrap();
    assert!(record.starts_with("[Trash Info]\nPath="));
    assert!(record.contains("raw-%FF%20%25%0A.bin\nDeletionDate="));
    for path in [trash.clone(), trash.join("files"), trash.join("info")] {
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    assert_eq!(
        std::fs::metadata(info).unwrap().permissions().mode() & 0o777,
        0o600
    );
}
#[cfg(feature = "fs-watch")]
pub fn watch() {
    use super::support::{quiet, wait};
    use openapp_platform_services::{pump_fs_watches, FsEvent};
    use openapp_signals::SignalRuntime;
    let directory = tempfile::tempdir().unwrap();
    let nested = directory.path().join("nested");
    std::fs::create_dir(&nested).unwrap();
    let original = nested.join("first");
    let renamed = nested.join("second");
    write(&original, "initial");
    let service = linux::filesystem::LinuxFileSystemService::new();
    let owned = service.watch(directory.path(), true).unwrap();
    let retained = owned.events_signal();
    write(&original, "modified");
    wait(|| {
        pump_fs_watches();
        SignalRuntime::flush();
        retained.peek() == Some(FsEvent::Modified(original.clone()))
    });
    std::fs::rename(&original, &renamed).unwrap();
    wait(|| {
        pump_fs_watches();
        SignalRuntime::flush();
        retained.peek()
            == Some(FsEvent::Renamed {
                from: original.clone(),
                to: renamed.clone(),
            })
    });
    std::fs::remove_file(&renamed).unwrap();
    wait(|| {
        pump_fs_watches();
        SignalRuntime::flush();
        retained.peek() == Some(FsEvent::Removed(renamed.clone()))
    });
    let snapshot = retained.peek();
    drop(owned);
    let control = service.watch(directory.path(), true).unwrap();
    write(&renamed, "after drop");
    wait(|| {
        pump_fs_watches();
        SignalRuntime::flush();
        matches!(control.events_signal().peek(), Some(FsEvent::Created(path) | FsEvent::Modified(path)) if path == renamed)
    });
    quiet(|| {
        pump_fs_watches();
        SignalRuntime::flush();
        retained.peek() == snapshot
    });
    assert!(service
        .watch(&directory.path().join("missing"), true)
        .is_err());
}
struct TrashPortal {
    calls: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
    accepted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

struct DirectoryTrashPortal {
    identities: std::sync::Arc<std::sync::Mutex<Vec<(u64, u64)>>>,
    accepted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[zbus::interface(name = "org.freedesktop.portal.Trash")]
impl DirectoryTrashPortal {
    fn trash_file(&self, fd: zbus::zvariant::Fd<'_>) -> zbus::fdo::Result<u32> {
        use std::os::fd::{AsFd, AsRawFd};
        use std::os::unix::fs::MetadataExt;
        // SAFETY: this method owns a live received descriptor.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        // Match GLib's directory exception without allowing O_PATH +
        // O_NOFOLLOW (which could name a symlink instead of its directory).
        if flags < 0 || flags & libc::O_PATH == 0 || flags & libc::O_NOFOLLOW != 0 {
            return Err(zbus::fdo::Error::InvalidArgs(
                "directory TrashFile requires an ordinary O_PATH descriptor".into(),
            ));
        }
        let file: std::fs::File = fd.as_fd().try_clone_to_owned().unwrap().into();
        let metadata = file.metadata().unwrap();
        if !metadata.is_dir() {
            return Err(zbus::fdo::Error::InvalidArgs("expected directory".into()));
        }
        self.identities
            .lock()
            .unwrap()
            .push((metadata.dev(), metadata.ino()));
        Ok(u32::from(
            self.accepted.load(std::sync::atomic::Ordering::Acquire),
        ))
    }
}

pub fn sandbox_trash_symlinks() {
    use openapp_platform_services::FileSystemService;
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    struct CountingTrashPortal(std::sync::Arc<std::sync::atomic::AtomicUsize>);
    #[zbus::interface(name = "org.freedesktop.portal.Trash")]
    impl CountingTrashPortal {
        fn trash_file(&self, _fd: zbus::zvariant::Fd<'_>) -> u32 {
            // Count every received request, even descriptors that another
            // portal implementation would reject before reading its contents.
            self.0.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            1
        }
    }
    let _portal = super::support::serve(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        CountingTrashPortal(calls.clone()),
    );
    let root = std::path::PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    let target = root.join("important.txt");
    let bytes = b"important\0document\xff";
    std::fs::write(&target, bytes).unwrap();
    let directory = root.join("important directory");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(directory.join("child"), bytes).unwrap();
    let service = openapp_platform_services::linux::filesystem::LinuxFileSystemService::new();
    for (name, destination) in [
        ("file shortcut", target.clone()),
        ("directory shortcut", directory.clone()),
        ("dangling shortcut", root.join("absent")),
    ] {
        let shortcut = root.join(name);
        std::os::unix::fs::symlink(&destination, &shortcut).unwrap();
        for request in [shortcut.clone(), shortcut.join(""), shortcut.join(".")] {
            assert!(
                service.move_to_trash(&request).is_err(),
                "unsupported symlink must be refused: {}",
                request.display()
            );
            assert_eq!(
                calls.load(std::sync::atomic::Ordering::Acquire),
                0,
                "a symlink must never hand its target to the portal"
            );
        }
        assert_eq!(std::fs::read_link(&shortcut).unwrap(), destination);
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert_eq!(std::fs::read(directory.join("child")).unwrap(), bytes);
    }
    service.move_to_trash(&target).unwrap();
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::Acquire),
        1,
        "the same portal remains usable for a real file after refused symlinks"
    );
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert!(!root.join("Trash").exists());
}

pub fn sandbox_trash_directory() {
    use openapp_platform_services::FileSystemService;
    use std::os::unix::fs::MetadataExt;
    let identities = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let _portal = super::support::serve(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        DirectoryTrashPortal {
            identities: identities.clone(),
            accepted: accepted.clone(),
        },
    );
    let root = std::path::PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    let service = openapp_platform_services::linux::filesystem::LinuxFileSystemService::new();
    for name in ["empty directory", "nonempty directory"] {
        let source = root.join(name);
        std::fs::create_dir(&source).unwrap();
        if name.starts_with("nonempty") {
            std::fs::write(source.join("child.txt"), b"keep child contents").unwrap();
        }
        let metadata = source.metadata().unwrap();
        let expected = (metadata.dev(), metadata.ino());
        accepted.store(true, std::sync::atomic::Ordering::Release);
        for request in [source.clone(), source.join(""), source.join(".")] {
            service.move_to_trash(&request).unwrap();
            assert_eq!(identities.lock().unwrap().last(), Some(&expected));
        }
        accepted.store(false, std::sync::atomic::Ordering::Release);
        let count = identities.lock().unwrap().len();
        assert!(service.move_to_trash(&source).is_err());
        assert_eq!(identities.lock().unwrap().len(), count + 1);
        assert!(
            source.is_dir(),
            "portal refusal must not fall back to host trash"
        );
        if name.starts_with("nonempty") {
            assert_eq!(
                std::fs::read(source.join("child.txt")).unwrap(),
                b"keep child contents"
            );
        }
    }
    assert_eq!(identities.lock().unwrap().len(), 8);
    assert!(!root.join("Trash").exists());
}

#[zbus::interface(name = "org.freedesktop.portal.Trash")]
impl TrashPortal {
    fn trash_file(&self, fd: zbus::zvariant::Fd<'_>) -> zbus::fdo::Result<u32> {
        use std::io::Read;
        use std::os::fd::{AsFd, AsRawFd};
        // SAFETY: the descriptor received in this method is live throughout.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFL) };
        if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDWR {
            return Err(zbus::fdo::Error::InvalidArgs(
                "TrashFile requires read/write access".into(),
            ));
        }
        let mut file: std::fs::File = fd.as_fd().try_clone_to_owned().unwrap().into();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        self.calls.lock().unwrap().push(bytes);
        Ok(u32::from(
            self.accepted.load(std::sync::atomic::Ordering::Acquire),
        ))
    }
}

pub fn sandbox_trash() {
    use openapp_platform_services::FileSystemService;
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let _portal = super::support::serve(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        TrashPortal {
            calls: calls.clone(),
            accepted: accepted.clone(),
        },
    );
    let root = std::path::PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    let source = root.join("document with spaces.txt");
    let bytes = b"original\0document\xff";
    std::fs::write(&source, bytes).unwrap();
    let service = openapp_platform_services::linux::filesystem::LinuxFileSystemService::new();
    service.move_to_trash(&source).unwrap();
    assert_eq!(calls.lock().unwrap().as_slice(), &[bytes.to_vec()]);
    assert_eq!(
        std::fs::read(&source).unwrap(),
        bytes,
        "opening the fd must never truncate the document"
    );
    accepted.store(false, std::sync::atomic::Ordering::Release);
    assert!(service.move_to_trash(&source).is_err());
    assert_eq!(calls.lock().unwrap().len(), 2);
    assert_eq!(
        std::fs::read(&source).unwrap(),
        bytes,
        "portal refusal must not fall back to host trash"
    );
    assert!(!root.join("Trash").exists());
    assert!(service.move_to_trash(&root.join("missing")).is_err());
    assert_eq!(calls.lock().unwrap().len(), 2);
}
