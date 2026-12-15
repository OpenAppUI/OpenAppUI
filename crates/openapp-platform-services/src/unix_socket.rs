//! The single-instance argv transport the macOS and Linux services share: a
//! Unix domain socket the primary binds beside its instance lock.
//!
//! - **Listener** ([`listen`]). The primary removes a socket a killed primary
//!   left behind (the held lock proves it stale), binds, restricts the socket
//!   file to its owner (`0600`) and serves connections on a worker thread until
//!   the [`InstanceLock`](crate::InstanceLock) drops.
//! - **Peer authentication** ([`admit_peer`]). Each accepted connection's peer
//!   effective uid is read from the kernel (`SO_PEERCRED` on Linux,
//!   `getpeereid` — `LOCAL_PEERCRED` — on macOS) and must equal this process's
//!   own. A foreign or unidentifiable peer is refused with a log line before a
//!   byte of its frame is read.
//! - **One bounded frame** ([`serve`]). An admitted connection carries one frame
//!   through the shared codec (`single_instance_codec`: at most 256 arguments
//!   and 64 KiB, read under a deadline); a malformed or over-bound frame is
//!   rejected whole. A delivered frame is queued for the main-thread launch
//!   pump, the event loop is woken, and the sender receives a one-byte verdict.
//! - **Client** ([`forward`]). A secondary authenticates the primary the same
//!   way before it writes its frame, then waits for the verdict.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use openapp_platform::PlatformError;

use crate::launch_pump::{Pump, QUEUE_CAPACITY};
use crate::pump_secondary_launches;
use crate::single_instance_codec::{self as codec, LaunchFrame};

/// Why a connection was refused before a byte of its frame was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PeerRefusal {
    /// The kernel reported no credentials for the peer.
    Unidentified,
    /// The peer runs as another user.
    ForeignUser {
        /// The peer's effective uid.
        peer: u32,
        /// This process's effective uid.
        own: u32,
    },
}

impl std::fmt::Display for PeerRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unidentified => f.write_str("the peer's uid could not be read"),
            Self::ForeignUser { peer, own } => {
                write!(f, "the peer's uid {peer} is not this process's uid {own}")
            }
        }
    }
}

/// The peer rule: a connection is admitted only when its peer's effective uid
/// is known and equals `own`.
pub(crate) fn admit_peer(peer: Option<u32>, own: u32) -> Result<(), PeerRefusal> {
    match peer {
        None => Err(PeerRefusal::Unidentified),
        Some(peer) if peer == own => Ok(()),
        Some(peer) => Err(PeerRefusal::ForeignUser { peer, own }),
    }
}

/// This process's effective uid.
pub(crate) fn own_euid() -> u32 {
    // TESTED-BY: openapp-platform-services::misc_4::seam_single_instance_socket_peer_auth::a_same_user_forward_reaches_secondary_launches_once
    // SAFETY: geteuid takes no arguments, touches no memory through Rust
    // pointers and cannot fail.
    unsafe { libc::geteuid() }
}

/// The connected peer's effective uid, from `SO_PEERCRED`.
#[cfg(target_os = "linux")]
fn peer_euid(stream: &UnixStream) -> Option<u32> {
    let mut credential = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: getsockopt writes no more than `length` bytes into a correctly
    // sized ucred; the live stream owns the socket descriptor throughout the
    // call, and the credential is read only after the call filled it whole.
    unsafe {
        if libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            credential.as_mut_ptr().cast(),
            &mut length,
        ) == 0
            && length as usize == std::mem::size_of::<libc::ucred>()
        {
            Some(credential.assume_init().uid)
        } else {
            None
        }
    }
}

/// The connected peer's effective uid, from `getpeereid` (`LOCAL_PEERCRED`).
#[cfg(target_os = "macos")]
fn peer_euid(stream: &UnixStream) -> Option<u32> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // TESTED-BY: openapp-platform-services::misc_4::seam_single_instance_socket_peer_auth::a_same_user_forward_reaches_secondary_launches_once
    // SAFETY: getpeereid writes one uid and one gid through pointers to the two
    // live locals above; the live stream owns the socket descriptor throughout
    // the call.
    let status = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    (status == 0).then_some(uid)
}

/// Why one served connection delivered nothing.
#[derive(Debug)]
pub(crate) enum Refusal {
    /// The peer was refused before its frame was read.
    Peer(PeerRefusal),
    /// The frame was malformed, over a codec bound, or not sent in time.
    Frame(io::Error),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Peer(refusal) => write!(f, "connection refused: {refusal}"),
            Self::Frame(error) => write!(f, "launch frame rejected: {error}"),
        }
    }
}

/// A reader whose every read ends by one shared deadline, so a peer that sends
/// a frame slowly cannot hold the listener past [`codec::FRAME_DEADLINE`].
struct DeadlineReader<'a> {
    stream: &'a mut UnixStream,
    deadline: Instant,
}

impl Read for DeadlineReader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let remaining = self
            .deadline
            .checked_duration_since(Instant::now())
            .filter(|duration| !duration.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "instance frame deadline"))?;
        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(bytes)
    }
}

/// Serve one accepted connection whose peer has effective uid `peer`: admit
/// the peer against `own`, then read exactly one bounded frame. Nothing is read
/// from a refused peer.
pub(crate) fn serve(
    stream: &mut UnixStream,
    peer: Option<u32>,
    own: u32,
) -> Result<LaunchFrame, Refusal> {
    admit_peer(peer, own).map_err(Refusal::Peer)?;
    // An accepted socket inherits the listener's non-blocking mode on macOS;
    // the frame is read blocking, under the deadline.
    stream
        .set_nonblocking(false)
        .and_then(|()| stream.set_write_timeout(Some(codec::FRAME_DEADLINE)))
        .map_err(Refusal::Frame)?;
    codec::read_frame(&mut DeadlineReader {
        stream,
        deadline: Instant::now() + codec::FRAME_DEADLINE,
    })
    .map_err(Refusal::Frame)
}

/// Bind the primary's listener at `path` and serve it on a worker thread,
/// feeding delivered frames to `pump`. The returned cleanup stops the worker
/// and removes the socket file; the caller hands it to the
/// [`InstanceLock`](crate::InstanceLock) so the listener lives exactly as long
/// as the lock.
pub(crate) fn listen(
    path: &Path,
    pump: &Pump,
) -> io::Result<impl FnOnce() + Send + Sync + 'static> {
    // The held lock proves a socket left by a killed primary is stale.
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    if let Err(error) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .and_then(|()| listener.set_nonblocking(true))
    {
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let (sender, receiver) = mpsc::sync_channel(QUEUE_CAPACITY);
    *pump.receiver.borrow_mut() = Some(receiver);
    *pump.active.borrow_mut() = Some(stop.clone());
    let can_post = openapp_async::spawner_installed();
    let own = own_euid();
    let worker = std::thread::spawn(move || {
        while !worker_stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let peer = peer_euid(&stream);
                    match serve(&mut stream, peer, own) {
                        Ok(frame) => {
                            let accepted = sender.try_send(frame).is_ok();
                            if accepted {
                                if can_post {
                                    openapp_async::main_thread_post(|| {
                                        pump_secondary_launches();
                                    });
                                }
                                openapp_platform::wake_event_loop();
                            } else {
                                log::warn!(
                                    "single-instance socket: the launch queue is full; a \
                                     secondary launch was dropped"
                                );
                            }
                            let _ = stream.write_all(&[u8::from(accepted)]);
                        }
                        Err(refusal @ Refusal::Peer(_)) => {
                            log::warn!("single-instance socket: {refusal}");
                        }
                        Err(refusal @ Refusal::Frame(_)) => {
                            log::warn!("single-instance socket: {refusal}");
                            let _ = stream.write_all(&[0]);
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => {
                    log::warn!("single-instance socket accept: {error}");
                    break;
                }
            }
        }
    });
    let path = path.to_path_buf();
    Ok(move || {
        stop.store(true, Ordering::Release);
        let _ = worker.join();
        let _ = std::fs::remove_file(path);
    })
}

/// The secondary side: hand `args` (the full argv, `argv[0]` included) and an
/// optional desktop activation token to the primary listening at `path`.
///
/// Existing relative document arguments are made absolute in this process's
/// working directory first (the primary's differs); flags, URLs and order are
/// kept. The primary is authenticated by uid before a byte is written, and
/// `Ok(())` means it accepted the frame.
pub(crate) fn forward(
    path: &Path,
    args: &[String],
    activation_token: Option<String>,
) -> Result<(), PlatformError> {
    let error = |message: String| PlatformError::FileSystem {
        operation: "single_instance_forward",
        message,
    };
    let argv = openapp_platform::launch_routes::normalize_launch_args(
        openapp_geo::Platform::current(),
        args,
    )?;
    let frame = LaunchFrame {
        argv,
        activation_token,
    };
    codec::encode(&frame).map_err(|e| error(e.to_string()))?;
    let mut last = None;
    for attempt in 0..3 {
        match UnixStream::connect(path) {
            Ok(mut stream) => {
                // A socket another user bound in the primary's place never
                // receives this launch's arguments.
                admit_peer(peer_euid(&stream), own_euid())
                    .map_err(|refusal| error(format!("the primary was refused: {refusal}")))?;
                stream
                    .set_read_timeout(Some(codec::CLIENT_DEADLINE))
                    .and_then(|()| stream.set_write_timeout(Some(codec::CLIENT_DEADLINE)))
                    .map_err(|e| error(e.to_string()))?;
                codec::write_frame(&mut stream, &frame).map_err(|e| error(e.to_string()))?;
                let mut accepted = [0];
                stream
                    .read_exact(&mut accepted)
                    .map_err(|e| error(e.to_string()))?;
                return if accepted[0] == 1 {
                    Ok(())
                } else {
                    Err(error("primary rejected frame".into()))
                };
            }
            Err(e) => last = Some(e),
        }
        if attempt < 2 {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Err(error(last.map_or_else(
        || "no connection attempt was made".to_owned(),
        |e| e.to_string(),
    )))
}

/// **Test support** — [`serve`] with this process's uid as `own`.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn serve_for_test(
    stream: &mut UnixStream,
    peer_uid: Option<u32>,
) -> Result<Vec<String>, String> {
    serve(stream, peer_uid, own_euid())
        .map(|frame| frame.argv)
        .map_err(|refusal| refusal.to_string())
}

#[cfg(test)]
mod tests {
    use super::{admit_peer, PeerRefusal};

    #[test]
    fn the_peer_rule_admits_only_a_known_equal_uid() {
        assert_eq!(admit_peer(Some(501), 501), Ok(()));
        assert_eq!(
            admit_peer(Some(0), 501),
            Err(PeerRefusal::ForeignUser { peer: 0, own: 501 })
        );
        assert_eq!(admit_peer(None, 501), Err(PeerRefusal::Unidentified));
    }
}
