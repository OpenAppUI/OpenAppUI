//! lsvc-10a: real per-user lock directories and kernel lock behavior.
//! Environment cases run in children so no test mutates shared process state.

use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("openapp-lsvc10a-{}-{nonce}", std::process::id()));
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn child(test: &str, runtime: Option<&Path>, cache: Option<&Path>) -> bool {
    const KEY: &str = "OPENAPP_INSTANCE_DIRECTORY_WITNESS_CHILD";
    if std::env::var(KEY).as_deref() == Ok(test) {
        return true;
    }
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            &format!("seam_unix_instance_lock_directory::{test}"),
            "--nocapture",
        ])
        .env(KEY, test);
    for (key, value) in [("XDG_RUNTIME_DIR", runtime), ("XDG_CACHE_HOME", cache)] {
        if let Some(path) = value {
            command.env(key, path);
        } else {
            command.env_remove(key);
        }
    }
    assert!(command.status().unwrap().success(), "{test} child failed");
    false
}

#[test]
fn unix_runtime_directory_is_private_and_holds_a_real_lock() {
    let fixture = Fixture::new();
    if !child(
        "unix_runtime_directory_is_private_and_holds_a_real_lock",
        Some(&fixture.0),
        None,
    ) {
        return;
    }
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap());
    let dir = openapp_platform_services::fallback_instance_lock_dir("com.example.lock").unwrap();
    assert_eq!(dir, runtime.join("openapp/com.example.lock"));
    for path in [runtime.join("openapp"), dir.clone()] {
        let metadata = std::fs::symlink_metadata(path).unwrap();
        assert!(metadata.is_dir());
        assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
        assert_eq!(metadata.uid(), std::fs::metadata(&runtime).unwrap().uid());
    }
    let held =
        openapp_platform_services::try_acquire_instance_lock(&dir, "com.example.lock").unwrap();
    let other = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join("instance.lock"))
        .unwrap();
    assert!(matches!(
        other.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    assert_eq!(
        other.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    drop(held);
    other
        .try_lock()
        .expect("dropping the guard releases the kernel lock");
}

#[test]
fn unix_cache_directory_is_used_without_a_runtime_root() {
    let fixture = Fixture::new();
    if !child(
        "unix_cache_directory_is_used_without_a_runtime_root",
        None,
        Some(&fixture.0),
    ) {
        return;
    }
    let root = PathBuf::from(std::env::var_os("XDG_CACHE_HOME").unwrap());
    let dir =
        openapp_platform_services::fallback_instance_lock_dir("com.example.cache-lock").unwrap();
    assert_eq!(dir, root.join("com.example.cache-lock"));
    assert_eq!(
        std::fs::metadata(dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn unix_last_resort_directory_contains_the_effective_uid() {
    let fixture = Fixture::new();
    if !child(
        "unix_last_resort_directory_contains_the_effective_uid",
        None,
        None,
    ) {
        return;
    }
    let app = format!("com.example.uid-lock-{}", std::process::id());
    let uid = std::fs::metadata(&fixture.0).unwrap().uid();
    let dir = openapp_platform_services::fallback_instance_lock_dir(&app).unwrap();
    assert_eq!(
        dir,
        Path::new("/tmp").join(format!("openapp-{uid}")).join(app)
    );
    assert_eq!(
        std::fs::metadata(dir.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn unix_lock_file_symlinks_are_refused_without_modifying_the_target() {
    let fixture = Fixture::new();
    let victim = fixture.0.join("victim");
    std::fs::write(&victim, "keep this file").unwrap();
    std::os::unix::fs::symlink(&victim, fixture.0.join("instance.lock")).unwrap();
    assert!(
        openapp_platform_services::try_acquire_instance_lock(&fixture.0, "com.example.lock")
            .is_none()
    );
    assert_eq!(std::fs::read_to_string(victim).unwrap(), "keep this file");
}
