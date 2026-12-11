//! macOS [`SingleInstanceService`]: the `std::fs` advisory lock plus the
//! UID-authenticated Unix-socket argv transport the Linux service uses too.
//!
//! - **Lock.** `try_acquire` takes an advisory lock on
//!   `~/Library/Application Support/<app_id>/instance.lock` and writes the
//!   primary's pid into it; the returned [`InstanceLock`] releases it on drop.
//! - **Listener.** The primary binds a Unix domain socket and serves it through
//!   `unix_socket`: a connection is admitted only when its peer's
//!   effective uid (`getpeereid`) equals the primary's own, and carries one
//!   frame through the shared codec (at most 256 arguments, 64 KiB). A
//!   delivered argv reaches [`SingleInstanceService::secondary_launches`] on
//!   the UI thread through the launch pump. The listener lives exactly as long
//!   as the [`InstanceLock`].
//! - **Forward.** A secondary launch (whose `try_acquire` returned `None`)
//!   connects, authenticates the primary the same way, writes its frame and
//!   waits for the verdict.
//!
//! # Socket path
//!
//! `instance.sock` beside `instance.lock`, when that path fits the 104-byte
//! `sun_path` of a macOS socket address. A longer app-support path (a long
//! home directory or app id) falls back to `openapp-<hash>.sock` in the
//! per-user temporary directory (`std::env::temp_dir()`, `$TMPDIR`, which
//! macOS makes private to the user), where `<hash>` is the 64-bit FNV-1a hash
//! of the app id in hex. Primary and secondary compute the same path from the
//! same inputs.

#![cfg(target_os = "macos")]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use openapp_platform::PlatformError;
use openapp_signals::Event;

use crate::launch_pump::Pump;
use crate::single_instance::{AlreadyRunning, InstanceLock, SingleInstanceService};
use crate::unix_socket;

/// The capacity of a macOS socket address's `sun_path`, terminating NUL
/// included: a socket path must be shorter than this.
const SUN_PATH_CAPACITY: usize = 104;

/// The socket's file name beside `instance.lock`.
const SOCKET_FILE: &str = "instance.sock";

/// The 64-bit FNV-1a hash of `bytes`: stable across processes, builds and
/// toolchains, so a primary and a secondary of different builds agree.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The primary's socket path for `app_id` (see the module docs): beside the
/// lock in `lock_dir` when that fits `sun_path`, else in `temp_dir`.
fn socket_path(lock_dir: &Path, app_id: &str, temp_dir: &Path) -> PathBuf {
    let beside_lock = lock_dir.join(SOCKET_FILE);
    if beside_lock.as_os_str().len() < SUN_PATH_CAPACITY {
        beside_lock
    } else {
        temp_dir.join(format!("openapp-{:016x}.sock", fnv1a_64(app_id.as_bytes())))
    }
}

/// macOS production [`SingleInstanceService`]: an advisory lock in the app's
/// Application Support directory and a UID-authenticated Unix socket for the
/// forwarded argv (see the module docs).
///
/// Constructs on any thread; construct it on the UI thread, whose launch pump
/// ([`crate::pump_secondary_launches`]) delivers [`Self::secondary_launches`].
pub struct MacosSingleInstanceService {
    /// The socket path `try_acquire` chose, which `forward_args_to_primary`
    /// connects to.
    path: RefCell<Option<PathBuf>>,
    pump: Rc<Pump>,
}

impl MacosSingleInstanceService {
    /// Construct the service. The listener starts in
    /// [`try_acquire`](SingleInstanceService::try_acquire).
    pub fn new() -> Self {
        Self {
            path: RefCell::new(None),
            pump: Pump::new(None),
        }
    }

    /// `~/Library/Application Support/<app_id>`, the directory of the
    /// lockfile, from `$HOME`. Returns `None` (after a `log::warn!`) when
    /// `HOME` is unset.
    fn lockfile_path(app_id: &str) -> Option<PathBuf> {
        let home = match std::env::var("HOME") {
            Ok(h) if !h.is_empty() => h,
            _ => {
                log::warn!(
                    "MacosSingleInstanceService::try_acquire: $HOME is unset/empty; \
                     cannot build the instance lockfile path for app_id={app_id:?} — \
                     treating as 'cannot acquire' (returns None)"
                );
                return None;
            }
        };
        let mut path = PathBuf::from(home);
        path.push("Library");
        path.push("Application Support");
        path.push(app_id);
        Some(path)
    }

    /// Read the running primary's pid from the `<app_id>` lockfile contents
    /// (written by `try_acquire` when a launch becomes primary). Returns `None`
    /// when the lockfile is absent / empty / unparseable.
    fn read_primary_pid(app_id: &str) -> Option<u32> {
        let dir = Self::lockfile_path(app_id)?;
        let contents = std::fs::read_to_string(dir.join("instance.lock")).ok()?;
        contents.trim().parse::<u32>().ok()
    }

    /// Surface the running primary as an [`AlreadyRunning`] carrier: the `pid`
    /// recovered from the lockfile contents and a `forward` closure that hands
    /// argv to the primary over the same socket
    /// [`forward_args_to_primary`](SingleInstanceService::forward_args_to_primary)
    /// uses. Returns `None` when no primary pid is recoverable.
    pub fn already_running(&self, app_id: &str) -> Option<AlreadyRunning> {
        let pid = Self::read_primary_pid(app_id)?;
        let path = socket_path(&Self::lockfile_path(app_id)?, app_id, &std::env::temp_dir());
        Some(AlreadyRunning {
            pid,
            forward: Box::new(move |args: &[String]| unix_socket::forward(&path, args, None)),
        })
    }
}

impl Default for MacosSingleInstanceService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosSingleInstanceService {}
impl SingleInstanceService for MacosSingleInstanceService {
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock> {
        let dir = Self::lockfile_path(app_id)?;
        let path = socket_path(&dir, app_id, &std::env::temp_dir());
        *self.path.borrow_mut() = Some(path.clone());
        let mut lock = crate::single_instance::try_acquire_instance_lock(&dir, app_id)?;
        match unix_socket::listen(&path, &self.pump) {
            Ok(cleanup) => lock.set_cleanup(cleanup),
            Err(error) => {
                log::warn!(
                    "single-instance socket {}: {error} — treating as 'cannot acquire'",
                    path.display()
                );
                return None;
            }
        }
        Some(lock)
    }

    fn forward_args_to_primary(&self, args: &[String]) -> Result<(), PlatformError> {
        let path = self
            .path
            .borrow()
            .clone()
            .ok_or_else(|| PlatformError::FileSystem {
                operation: "single_instance_forward",
                message: "call try_acquire before forwarding".into(),
            })?;
        unix_socket::forward(&path, args, None)
    }

    fn secondary_launches(&self) -> Event<Vec<String>> {
        self.pump.argv.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::{fnv1a_64, socket_path, SOCKET_FILE, SUN_PATH_CAPACITY};
    use std::path::Path;

    #[test]
    fn a_short_lock_directory_keeps_the_socket_beside_the_lock() {
        let dir = Path::new("/Users/me/Library/Application Support/com.example.notes");
        assert_eq!(
            socket_path(dir, "com.example.notes", Path::new("/private/tmp")),
            dir.join(SOCKET_FILE)
        );
    }

    #[test]
    fn a_path_over_sun_path_falls_back_to_a_hashed_temp_socket() {
        let app_id = "com.example.".to_owned() + &"long".repeat(20);
        let dir = Path::new("/Users/me/Library/Application Support").join(&app_id);
        let temp = Path::new("/var/folders/xy/T");
        let path = socket_path(&dir, &app_id, temp);
        assert_eq!(path.parent(), Some(temp));
        assert!(
            path.as_os_str().len() < SUN_PATH_CAPACITY,
            "{}",
            path.display()
        );
        // The same inputs give the same path; another app id another one.
        assert_eq!(path, socket_path(&dir, &app_id, temp));
        assert_ne!(
            path,
            socket_path(&dir.join("x"), &(app_id.clone() + "x"), temp)
        );
    }

    #[test]
    fn the_boundary_is_the_sun_path_capacity() {
        // A directory whose `instance.sock` path is exactly 103 bytes fits.
        let fits = "/".to_owned() + &"d".repeat(SUN_PATH_CAPACITY - 3 - SOCKET_FILE.len());
        let path = socket_path(Path::new(&fits), "a", Path::new("/t"));
        assert_eq!(path.as_os_str().len(), SUN_PATH_CAPACITY - 1);
        assert!(path.ends_with(SOCKET_FILE));
        // One byte longer does not.
        let over = fits + "d";
        assert!(!socket_path(Path::new(&over), "a", Path::new("/t")).ends_with(SOCKET_FILE));
    }

    #[test]
    fn the_hash_is_fnv1a_64() {
        // The published FNV-1a 64 test vectors.
        assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
