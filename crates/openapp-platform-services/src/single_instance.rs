//! Single-instance lock/forwarding service and discrete secondary-launch Events.
//! Event listeners receive each forwarded argv at flush, without merging or replay.
//! InstanceLock owns the native advisory lock; forwarding errors remain explicit.
//!
//! This is the service tier under the application door, not the door itself:
//! an application opts in with `WidgetApp::single_instance()`, which takes the
//! lock for the run and delivers a later launch's URLs on
//! `WidgetApp::deep_links` and its document paths on
//! `WidgetApp::opened_documents`. [`SingleInstanceService`] and
//! [`InstanceLock`] are this crate's items; the `openapp` umbrella exports
//! neither.

use openapp_platform::PlatformError;
use openapp_signals::Event;

/// Single-instance coordination: a process-wide advisory lock so a second
/// launch defers to the primary instead of opening a second copy, plus the
/// forwarded-args stream the primary observes when a secondary launches.
///
/// [`crate::PlatformSingleInstanceService`] is native on every launch host:
/// an advisory lockfile plus a UID-authenticated Unix socket on macOS and
/// Linux, and a user-authenticated local named pipe on Windows. `MockSingleInstanceService` (test
/// support) takes a REAL `std::fs` advisory lock and drives the
/// forwarded-args stream from a test. [`NoopSingleInstanceService`] backs a
/// target without a native service: it still takes the advisory lock, but
/// cannot forward arguments.
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait SingleInstanceService: crate::service_sealed::Sealed + 'static {
    /// Attempt to become the primary instance for `app_id`. Returns
    /// `Some(InstanceLock)` on the FIRST launch (lock acquired); `None` when
    /// another instance already holds the lock.
    ///
    /// The returned [`InstanceLock`] is an RAII guard: holding it keeps the
    /// advisory lock; dropping it (on primary exit) releases the lock so a later
    /// launch can become primary.
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock>;

    /// Forward this launch's args to the running primary (a secondary instance
    /// calls this then exits 0). The cross-platform default is
    /// `Err(PlatformError::Unsupported { .. })` — a backend that cannot honor
    /// the IPC returns `Unsupported` rather than silently pretending it
    /// forwarded.
    /// Every platform expects full argv, including argv\[0\], and makes existing
    /// relative document arguments absolute in the secondary's working directory
    /// before forwarding. Flags and URLs retain their original values and order.
    fn forward_args_to_primary(&self, args: &[String]) -> Result<(), PlatformError>;

    /// Each secondary launch's forwarded argv, in arrival order at flush.
    /// Subscribe before delivery; this Event has no retained latest payload.
    fn secondary_launches(&self) -> Event<Vec<String>>;
}

// ─────────────────────────────────────────────────────────────────────
// InstanceLock (RAII guard) + AlreadyRunning (carrier)
// ─────────────────────────────────────────────────────────────────────

/// RAII guard returned by [`SingleInstanceService::try_acquire`]. OWNS the
/// locked [`std::fs::File`]; [`Drop`] calls `File::unlock()` so the advisory
/// lock is released when the primary exits (the guard drops).
///
/// # Drop discipline
///
/// The explicit `unlock()` in `Drop` is what makes "a second launch can become
/// primary after the first exits" work *deterministically*: although the OS
/// releases all advisory locks held by a file descriptor when the descriptor is
/// closed (which `File`'s own `Drop` does anyway), the explicit `unlock()`
/// before the file closes is the contract a second, independently-opened handle
/// observes as `WouldBlock`-while-held → `Ok`-after-drop. Reverting the
/// `unlock()` call is the documented mutation that re-REDs
/// `tests/seam_p5ps_single_instance_flock_acquire_release.rs`.
pub struct InstanceLock {
    /// The locked lockfile handle. Held for the lifetime of the guard; the
    /// advisory lock is released by `Drop` (explicit `unlock()`) and by the
    /// `File`'s own close on drop.
    file: std::fs::File,
    cleanup: Option<Box<dyn FnOnce() + Send + Sync>>,
}

impl InstanceLock {
    /// Construct a guard owning an already-locked file. Internal to the crate —
    /// callers obtain an `InstanceLock` only via
    /// [`SingleInstanceService::try_acquire`], which takes the advisory lock
    /// before wrapping the handle.
    ///
    /// Callers: the host services that lock a file and the __test-support mock.
    pub(crate) fn from_locked_file(file: std::fs::File) -> Self {
        Self {
            file,
            cleanup: None,
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub(crate) fn set_cleanup(&mut self, cleanup: impl FnOnce() + Send + Sync + 'static) {
        self.cleanup = Some(Box::new(cleanup));
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
        // Best-effort explicit release of the advisory lock BEFORE the `File`'s
        // own close drops it. Ignoring the `unlock()` `Result` is intentional —
        // the OS releases the lock on close regardless, but the explicit
        // `unlock()` is the deterministic-release contract a second handle
        // observes (and the AP#18 revert-replay anchor — see the type rustdoc).
        //
        // `File::unlock` stabilized in Rust 1.89; the workspace MSRV literal is
        // 1.89 and the build CHANNEL is pinned 1.96 (rust-toolchain.toml).
        // DECISIONS.md D9 ratifies `std::fs` flock as the single-instance lock
        // source; the declared minimum now supports these stable APIs.
        let _ = self.file.unlock();
    }
}

/// The primary-already-running carrier (a type of its own, although
/// [`SingleInstanceService::try_acquire`] returns `Option`).
///
/// `pid` is surfaced off the critical path; a richer accessor that reads the lockfile
/// contents may hand back an `AlreadyRunning` so a caller can bring the primary
/// forward / forward args + exit. The `forward` closure is the per-`app_id`
/// arg-forward; on macOS it connects to the primary's UID-authenticated Unix
/// socket. The struct is `#[non_exhaustive]`.
#[non_exhaustive]
pub struct AlreadyRunning {
    /// PID of the running primary (recoverable from the lockfile contents /
    /// `std::process::id`).
    pub pid: u32,
    /// Forward args to the running instance (caller forwards then exits 0).
    /// On macOS it uses the same socket and frame as
    /// `SingleInstanceService::forward_args_to_primary`. The closure type is the
    /// stable public shape.
    ///
    /// `clippy::type_complexity` is allowed because the boxed-`FnOnce` type IS
    /// the public contract (factoring it into a private alias would not simplify
    /// the documented surface).
    #[allow(clippy::type_complexity)]
    pub forward: Box<dyn FnOnce(&[String]) -> Result<(), PlatformError>>,
}

// ─────────────────────────────────────────────────────────────────────
// MockSingleInstanceService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`SingleInstanceService`] trait.
///
/// Test support uses a real lock and fires one Event per forwarded argv.
/// Multiple triggers before one flush remain distinct occurrences.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockSingleInstanceService {
    /// Co-owned Event fired by the main-thread producer.
    secondary_launch: Event<Vec<String>>,
    /// Spy capture of every `forward_args_to_primary(&[String])` call, in call
    /// order — the in-test observable for the outbound arg-forward path.
    forwarded: std::cell::RefCell<Vec<Vec<String>>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockSingleInstanceService {
    /// Constructs a new mock with the forwarded-args signal seeded to `None`
    /// (no secondary launch forwarded yet) and an empty arg-forward spy log.
    ///
    /// The inner `Event<Vec<String>>` is allocated via `Event::new`,
    /// which auto-resolves to the currently-active `SignalScope` (or the
    /// per-thread default scope when none is active).
    pub fn new() -> Self {
        Self {
            secondary_launch: Event::new(),
            forwarded: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// Fire one forwarded-argv occurrence for delivery on the next flush.
    pub fn trigger_secondary_launch(&self, args: Vec<String>) {
        self.secondary_launch.fire(args);
    }

    /// The captured `forward_args_to_primary(&[String])` calls, in call order —
    /// test-only inspection of the outbound arg-forward spy.
    pub fn forwarded_args(&self) -> Vec<Vec<String>> {
        self.forwarded.borrow().clone()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockSingleInstanceService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockSingleInstanceService {}
#[cfg(any(test, feature = "__test-support"))]
impl SingleInstanceService for MockSingleInstanceService {
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock> {
        // Take a REAL `std::fs` advisory lock so a second handle to the same
        // path genuinely observes the kernel lock state (the band-aid-immune
        // flock observable flows through the trait, not a canned `Some`/`None`).
        // The lockfile lives under the OS temp dir keyed by `app_id` so the
        // mock witness does not touch the real
        // `~/Library/Application Support/<app_id>/instance.lock` path the macOS
        // production impl uses.
        let mut path = std::env::temp_dir();
        path.push(format!("openapp.mock-singleinstance.{app_id}.lock"));
        let file = std::fs::File::create(&path).ok()?;
        // `File::try_lock` / `TryLockError` stabilized in Rust 1.89; allowed per
        // the MSRV-gap note on `InstanceLock::drop` above (DECISIONS.md D9).
        match file.try_lock() {
            Ok(()) => Some(InstanceLock::from_locked_file(file)),
            Err(std::fs::TryLockError::WouldBlock) => None,
            Err(std::fs::TryLockError::Error(e)) => {
                log::warn!(
                    "MockSingleInstanceService::try_acquire: try_lock on {path:?} \
                     returned an unexpected I/O error: {e:?}; treating as already-held"
                );
                None
            }
        }
    }

    fn forward_args_to_primary(&self, args: &[String]) -> Result<(), PlatformError> {
        self.forwarded.borrow_mut().push(args.to_vec());
        Ok(())
    }

    fn secondary_launches(&self) -> Event<Vec<String>> {
        self.secondary_launch.clone()
    }
}

// ─────────────────────────────────────────────────────────────────────
// Shared flock ACQUIRE helper (Windows-port Wave 2, svc-05 / R4)
// ─────────────────────────────────────────────────────────────────────

/// Take the per-app advisory lock `lock_dir/instance.lock` (creating
/// `lock_dir`), write this process's pid into it, and return the held
/// [`InstanceLock`] — or `None` when another process holds it or any step
/// fails (logged; "cannot acquire" is the safe answer, never a false primary).
///
/// The one acquire implementation every backend shares: the macOS service
/// points it at `~/Library/Application Support/<app_id>`, the cross-platform
/// [`NoopSingleInstanceService`] at [`fallback_instance_lock_dir`], and the
/// Windows service at `%LOCALAPPDATA%\<app_id>`. `std::fs::File::
/// try_lock` is `flock`/`LockFileEx` underneath, released on drop or process
/// exit, so a crashed primary never leaves a stale lock.
pub fn try_acquire_instance_lock(lock_dir: &std::path::Path, app_id: &str) -> Option<InstanceLock> {
    use std::io::Write as _;

    if let Err(e) = std::fs::create_dir_all(lock_dir) {
        log::warn!(
            "try_acquire_instance_lock({app_id:?}): create_dir_all({lock_dir:?}) failed: {e:?} \
             — treating as 'cannot acquire' (returns None)"
        );
        return None;
    }
    let lock_path = lock_dir.join("instance.lock");
    let mut options = std::fs::OpenOptions::new();
    options.create(true).read(true).write(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // A pre-existing symlink must never redirect the PID write to another
        // file. Private directories also keep other users away from the lock.
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = match options.open(&lock_path) {
        Ok(f) => f,
        Err(e) => {
            log::warn!(
                "try_acquire_instance_lock({app_id:?}): open({lock_path:?}) failed: {e:?} \
                 — treating as 'cannot acquire' (returns None)"
            );
            return None;
        }
    };
    let lock_result = file.try_lock();
    match lock_result {
        Ok(()) => {
            let pid = std::process::id();
            if let Err(e) = file
                .set_len(0)
                .and_then(|()| write!(file, "{pid}"))
                .and_then(|()| file.flush())
            {
                log::warn!(
                    "try_acquire_instance_lock({app_id:?}): writing pid={pid} into \
                     {lock_path:?} failed: {e:?} (lock still held; AlreadyRunning.pid \
                     may be unrecoverable for this launch)"
                );
            }
            Some(InstanceLock::from_locked_file(file))
        }
        Err(std::fs::TryLockError::WouldBlock) => None,
        Err(std::fs::TryLockError::Error(e)) => {
            log::warn!(
                "try_acquire_instance_lock({app_id:?}): try_lock on {lock_path:?} returned \
                 an unexpected I/O error: {e:?} — treating as 'cannot acquire' (returns None)"
            );
            None
        }
    }
}

/// The lock directory the cross-platform [`NoopSingleInstanceService`] uses:
/// `%LOCALAPPDATA%\<app_id>` on Windows (per-user, non-roaming — a lock must
/// never travel with a roaming profile). Unix tries `$XDG_RUNTIME_DIR/openapp/
/// <app_id>`, `$XDG_CACHE_HOME/<app_id>`, then `/tmp/openapp-<effective-uid>/
/// <app_id>`. Its directories are created privately and checked for ownership,
/// permissions and symlinks. Other targets retain the temporary-directory path.
///
/// Returns `None` for an invalid app id or when no safe directory is available.
/// An unusable Unix candidate falls through to the next; existing directories
/// with unsafe ownership/permissions are refused, never changed to suit us.
pub fn fallback_instance_lock_dir(app_id: &str) -> Option<std::path::PathBuf> {
    if let Err(e) = crate::app_dir::validate_app_id(app_id, "single_instance_lock") {
        log::warn!("fallback_instance_lock_dir: {e}");
        return None;
    }
    #[cfg(windows)]
    {
        match openapp_env::var_os("LOCALAPPDATA") {
            Some(root) if !root.is_empty() => Some(std::path::PathBuf::from(root).join(app_id)),
            _ => {
                log::warn!(
                    "fallback_instance_lock_dir({app_id:?}): %LOCALAPPDATA% is unset — \
                     no lock directory (returns None)"
                );
                None
            }
        }
    }
    #[cfg(unix)]
    {
        // TESTED-BY: openapp-platform-services::misc_2::airtight_single_instance::h1_noop_try_acquire_is_a_real_best_effort_lock
        // SAFETY: geteuid has no arguments, no memory access through Rust
        // pointers, and no failure case. Effective UID matches file ownership.
        let uid = unsafe { libc::geteuid() };
        match prepare_unix_lock_dir(
            uid,
            app_id,
            &|key| openapp_env::var_os(key),
            std::path::Path::new("/tmp"),
        ) {
            Ok(dir) => Some(dir),
            Err(e) => {
                log::warn!("fallback_instance_lock_dir({app_id:?}): {e}");
                None
            }
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        Some(
            std::env::temp_dir()
                .join("openapp-instance-locks")
                .join(app_id),
        )
    }
}

#[cfg(unix)]
#[derive(Clone, Copy)]
enum UnixLockRootKind {
    Runtime,
    Cache,
    Temporary,
}

#[cfg(unix)]
fn unix_lock_roots(
    uid: u32,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    temp_root: &std::path::Path,
) -> Vec<(std::path::PathBuf, UnixLockRootKind)> {
    let mut roots = Vec::new();
    for (key, kind) in [
        ("XDG_RUNTIME_DIR", UnixLockRootKind::Runtime),
        ("XDG_CACHE_HOME", UnixLockRootKind::Cache),
    ] {
        if let Some(path) = env(key)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            roots.push((path, kind));
        }
    }
    roots.push((
        temp_root.join(format!("openapp-{uid}")),
        UnixLockRootKind::Temporary,
    ));
    roots
}

#[cfg(unix)]
fn verify_unix_lock_directory(
    path: &std::path::Path,
    uid: u32,
    private: bool,
) -> std::io::Result<()> {
    use std::os::unix::fs::MetadataExt as _;
    let metadata = std::fs::symlink_metadata(path)?;
    let mode = metadata.mode() & 0o777;
    let unsafe_mode = if private {
        mode != 0o700
    } else {
        mode & 0o022 != 0
    };
    if !metadata.is_dir() || metadata.uid() != uid || unsafe_mode {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "{} is not a safe, owned {}directory",
                path.display(),
                if private { "private " } else { "" }
            ),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn ensure_unix_lock_directory(
    path: &std::path::Path,
    uid: u32,
    private: bool,
) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    verify_unix_lock_directory(path, uid, private)
}

#[cfg(unix)]
fn prepare_unix_lock_dir(
    uid: u32,
    app_id: &str,
    env: &dyn Fn(&str) -> Option<std::ffi::OsString>,
    temp_root: &std::path::Path,
) -> std::io::Result<std::path::PathBuf> {
    let mut last_error = std::io::Error::new(std::io::ErrorKind::NotFound, "no Unix lock root");
    for (root, kind) in unix_lock_roots(uid, env, temp_root) {
        let candidate = (|| {
            let root = match kind {
                UnixLockRootKind::Runtime => {
                    // XDG runtime roots must already exist and be private.
                    verify_unix_lock_directory(&root, uid, true)?;
                    let namespace = root.join("openapp");
                    ensure_unix_lock_directory(&namespace, uid, true)?;
                    namespace
                }
                UnixLockRootKind::Cache => {
                    ensure_unix_lock_directory(&root, uid, false)?;
                    root.clone()
                }
                UnixLockRootKind::Temporary => {
                    ensure_unix_lock_directory(&root, uid, true)?;
                    root.clone()
                }
            };
            let dir = root.join(app_id);
            ensure_unix_lock_directory(&dir, uid, true)?;
            Ok(dir)
        })();
        match candidate {
            Ok(dir) => return Ok(dir),
            Err(e) => {
                log::warn!(
                    "single-instance lock candidate {} refused: {e}",
                    root.display()
                );
                last_error = e;
            }
        }
    }
    Err(last_error)
}

// ─────────────────────────────────────────────────────────────────────
// NoopSingleInstanceService (fallback for a target without a native backend)
// ─────────────────────────────────────────────────────────────────────

/// The cross-platform [`SingleInstanceService`] for targets without a native
/// backend.
///
/// **Acquire is real, best-effort**:
/// `try_acquire` takes the shared advisory file lock
/// ([`try_acquire_instance_lock`]) under [`fallback_instance_lock_dir`], so a
/// second launch on the same machine is refused — the same guarantee the macOS
/// service gives, minus arg forwarding. `None` means "another process holds
/// the lock" or "the lock is unavailable" (logged), never a silent primary.
///
/// **IPC is absent**: the secondary-launch signal is pinned to `None` and
/// `forward_args_to_primary` returns `Err(PlatformError::Unsupported { .. })`
/// — **NOT `Ok`**: an app that believes it forwarded its args to a running
/// primary when it did not would fail silently.
///
/// macOS, Windows and Linux each have a native service behind
/// [`crate::PlatformSingleInstanceService`]; this type backs it only on a
/// target without one.
pub struct NoopSingleInstanceService {
    /// Co-owned Event fired by the main-thread producer.
    secondary_launch: Event<Vec<String>>,
}

impl NoopSingleInstanceService {
    /// Construct a new no-op service. Initializes the inner secondary-launch
    /// signal to `None` under the currently-active `SignalScope`.
    pub fn new() -> Self {
        Self {
            secondary_launch: Event::new(),
        }
    }
}

impl Default for NoopSingleInstanceService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopSingleInstanceService {}
impl SingleInstanceService for NoopSingleInstanceService {
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock> {
        // R4 (Windows-port Wave 2): a real best-effort lock, so a second
        // launch is refused even where no native backend exists yet.
        let dir = fallback_instance_lock_dir(app_id)?;
        try_acquire_instance_lock(&dir, app_id)
    }

    fn forward_args_to_primary(&self, _args: &[String]) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported {
            capability: "single_instance_forward",
            backend: "noop",
        })
    }

    fn secondary_launches(&self) -> Event<Vec<String>> {
        self.secondary_launch.clone()
    }
}

#[cfg(all(test, unix))]
mod unix_directory_tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    use std::path::{Path, PathBuf};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "openapp-lock-policy-{}-{nonce}",
                std::process::id()
            ));
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .unwrap();
            Self(path)
        }

        fn uid(&self) -> u32 {
            std::fs::metadata(&self.0).unwrap().uid()
        }

        fn directory(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&path)
                .unwrap();
            path
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unix_temp_roots_separate_users_and_ignore_relative_xdg() {
        let env = |key: &str| {
            Some(
                if key == "XDG_RUNTIME_DIR" {
                    "relative"
                } else {
                    ""
                }
                .into(),
            )
        };
        let a = unix_lock_roots(1001, &env, Path::new("/tmp"));
        let b = unix_lock_roots(1002, &env, Path::new("/tmp"));
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].0, Path::new("/tmp/openapp-1001"));
        assert_eq!(b[0].0, Path::new("/tmp/openapp-1002"));
        assert_ne!(a[0].0, b[0].0);
    }

    #[test]
    fn unix_private_directories_refuse_foreign_owners_modes_and_symlinks() {
        let f = Fixture::new();
        let dir = f.directory("private");
        assert!(verify_unix_lock_directory(&dir, f.uid().wrapping_add(1), true).is_err());
        for mode in [0o755, 0o775, 0o777] {
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
            assert!(ensure_unix_lock_directory(&dir, f.uid(), true).is_err());
            assert_eq!(
                std::fs::metadata(&dir).unwrap().mode() & 0o777,
                mode,
                "never chmod an unsafe directory"
            );
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let link = f.0.join("symlink");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(ensure_unix_lock_directory(&link, f.uid(), true).is_err());
    }

    #[test]
    fn unix_invalid_runtime_falls_back_to_cache() {
        let f = Fixture::new();
        let runtime = f.directory("runtime");
        let cache = f.directory("cache");
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = |key: &str| {
            Some(
                if key == "XDG_RUNTIME_DIR" {
                    runtime.as_os_str()
                } else {
                    cache.as_os_str()
                }
                .to_owned(),
            )
        };
        let dir = prepare_unix_lock_dir(f.uid(), "com.example.lock", &env, &f.0).unwrap();
        assert_eq!(dir, cache.join("com.example.lock"));
        assert_eq!(std::fs::metadata(runtime).unwrap().mode() & 0o777, 0o755);
        assert_eq!(std::fs::metadata(dir).unwrap().mode() & 0o777, 0o700);
    }

    #[test]
    fn unix_symlink_namespace_is_refused_without_writing_through_it() {
        let f = Fixture::new();
        let runtime = f.directory("runtime");
        let cache = f.directory("cache");
        let target = f.directory("target");
        std::os::unix::fs::symlink(&target, runtime.join("openapp")).unwrap();
        let env = |key: &str| {
            Some(
                if key == "XDG_RUNTIME_DIR" {
                    runtime.as_os_str()
                } else {
                    cache.as_os_str()
                }
                .to_owned(),
            )
        };
        let dir = prepare_unix_lock_dir(f.uid(), "com.example.lock", &env, &f.0).unwrap();
        assert_eq!(dir, cache.join("com.example.lock"));
        assert!(!target.join("com.example.lock").exists());
    }

    #[test]
    fn unix_unowned_temporary_namespace_is_refused() {
        let f = Fixture::new();
        let uid = f.uid().wrapping_add(1);
        let namespace = f.directory(&format!("openapp-{uid}"));
        assert!(prepare_unix_lock_dir(uid, "com.example.lock", &|_| None, &f.0).is_err());
        assert!(!namespace.join("com.example.lock").exists());
        assert_eq!(std::fs::metadata(namespace).unwrap().uid(), f.uid());
    }

    #[test]
    fn unix_writable_cache_root_falls_back_without_chmod() {
        let f = Fixture::new();
        let cache = f.directory("cache");
        std::fs::set_permissions(&cache, std::fs::Permissions::from_mode(0o777)).unwrap();
        let env = |key: &str| (key == "XDG_CACHE_HOME").then(|| cache.as_os_str().to_owned());
        let dir = prepare_unix_lock_dir(f.uid(), "com.example.lock", &env, &f.0).unwrap();
        assert_eq!(
            dir,
            f.0.join(format!("openapp-{}", f.uid()))
                .join("com.example.lock")
        );
        assert_eq!(std::fs::metadata(cache).unwrap().mode() & 0o777, 0o777);
    }
}
