//! User-authenticated local named-pipe forwarding.
//!
//! The shared file lock owns the listener lifetime. Interprocess owns pipe
//! creation, stream validation and I/O; a protected user-only DACL and peer
//! token checks authenticate both directions. Workers carry owned launch
//! frames, never main-thread signals. Reads, writes and teardown are bounded.

use crate::single_instance::{fallback_instance_lock_dir, try_acquire_instance_lock};
use crate::single_instance_codec::{self as codec, LaunchFrame};
use crate::{InstanceLock, SingleInstanceService};
use interprocess::os::windows::{
    named_pipe::{pipe_mode, PipeListener, PipeListenerOptions, PipeStream},
    security_descriptor::SecurityDescriptor,
    ToWtf16,
};
use openapp_platform::PlatformError;
use openapp_signals::Event;

use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

const POLL: Duration = Duration::from_millis(5);
use codec::FRAME_DEADLINE;
type Stream = PipeStream<pipe_mode::Bytes, pipe_mode::Bytes>;
type AsyncStream =
    interprocess::os::windows::named_pipe::tokio::PipeStream<pipe_mode::Bytes, pipe_mode::Bytes>;

fn runtime() -> io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
}

fn to_async(stream: Stream, runtime: &tokio::runtime::Runtime) -> io::Result<BoundedStream> {
    stream.set_nonblocking(false)?;
    let handle = OwnedHandle::try_from(stream)
        .map_err(|_| io::Error::other("instance stream has shared ownership"))?;
    let _entered = runtime.enter();
    AsyncStream::try_from(handle)
        .map(BoundedStream)
        .map_err(|e| io::Error::other(e.to_string()))
}

use crate::launch_pump::{Pump, QUEUE_CAPACITY};
use crate::pump_secondary_launches;

fn process_user_sid(pid: u32) -> io::Result<String> {
    let win_error = |e: windows::core::Error| io::Error::other(e.to_string());
    // SAFETY: query-only owned process/token handles; no impersonation or token
    // mutation. OwnedHandle closes each successful native handle on every exit.
    unsafe {
        let process =
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(win_error)?;
        let process = OwnedHandle::from_raw_handle(process.0);
        let mut token = HANDLE::default();
        OpenProcessToken(HANDLE(process.as_raw_handle()), TOKEN_QUERY, &mut token)
            .map_err(win_error)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let handle = HANDLE(token.as_raw_handle());
        let mut length = 0;
        let _ = GetTokenInformation(handle, TokenUser, None, 0, &mut length);
        if length < std::mem::size_of::<TOKEN_USER>() as u32 || length > 65536 {
            return Err(io::Error::other("invalid process token size"));
        }
        // usize allocation supplies TOKEN_USER alignment; SID storage stays live
        // until ConvertSidToStringSidW finishes copying it.
        let words = (length as usize).div_ceil(std::mem::size_of::<usize>());
        let mut buffer = vec![0usize; words];
        GetTokenInformation(
            handle,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            length,
            &mut length,
        )
        .map_err(win_error)?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut sid = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid).map_err(win_error)?;
        let result = sid.to_string().map_err(|e| io::Error::other(e.to_string()));
        let _ = LocalFree(Some(HLOCAL(sid.0.cast())));
        result
    }
}

fn pipe_path(app_id: &str, sid: &str) -> String {
    // A bounded deterministic name, independent of Rust's random hash seed.
    // Include the user identity so unrelated users do not share a namespace.
    let mut digest = Sha256::new();
    digest.update(sid.as_bytes());
    digest.update([0]);
    digest.update(app_id.as_bytes());
    format!(r"\\.\pipe\openapp.si.{:x}", digest.finalize())
}

fn same_user(pid: io::Result<u32>, sid: &str) -> bool {
    pid.ok()
        .and_then(|pid| process_user_sid(pid).ok())
        .as_deref()
        == Some(sid)
}

// Client SQOS explicitly forbids a server from impersonating beyond identity.
// Interprocess then validates and owns the handle. Its default connector does
// not expose SQOS flags, so this small native opening boundary is intentional.
fn connect(path: &str, deadline: Instant) -> io::Result<Stream> {
    let wide = openapp_platform::__private::wide_null(path)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
    loop {
        // SAFETY: terminated live path, no inheritable security attributes,
        // overlapped byte-pipe handle transferred exactly once to OwnedHandle.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                0x80000000 | 0x40000000,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        match opened {
            Ok(handle) => {
                // SAFETY: successful CreateFileW returned a fresh owned handle.
                let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
                let stream =
                    Stream::try_from(handle).map_err(|e| io::Error::other(e.to_string()))?;
                stream.set_nonblocking(true)?;
                return Ok(stream);
            }
            Err(e)
                if matches!(e.code().0 as u32 & 0xffff, 2 | 231) && Instant::now() < deadline =>
            {
                std::thread::sleep(POLL);
            }
            Err(e) => return Err(io::Error::other(e.to_string())),
        }
    }
}

struct DeadlineIo<'a> {
    stream: &'a mut AsyncStream,
    runtime: &'a tokio::runtime::Runtime,
    deadline: Instant,
    stop: Option<&'a AtomicBool>,
}
impl DeadlineIo<'_> {
    fn check(&self) -> io::Result<()> {
        if self.stop.is_some_and(|stop| stop.load(Ordering::Acquire)) {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                "instance listener stopped",
            ));
        }
        if Instant::now() >= self.deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "instance frame deadline",
            ));
        }
        Ok(())
    }
}
async fn stopped(stop: Option<&AtomicBool>) {
    loop {
        if stop.is_some_and(|stop| stop.load(Ordering::Acquire)) {
            return;
        }
        tokio::time::sleep(POLL).await;
    }
}
impl Read for DeadlineIo<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.runtime.block_on(async {
            tokio::select! {
                result = tokio::time::timeout_at(self.deadline.into(), tokio::io::AsyncReadExt::read(self.stream, bytes)) => {
                    result.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "instance frame deadline"))?
                }
                () = stopped(self.stop) => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "instance listener stopped")),
            }
        })
    }
}
impl Write for DeadlineIo<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check()?;
        self.runtime.block_on(async {
            tokio::select! {
                result = tokio::time::timeout_at(self.deadline.into(), tokio::io::AsyncWriteExt::write(self.stream, bytes)) => {
                    result.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "instance frame deadline"))?
                }
                () = stopped(self.stop) => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "instance listener stopped")),
            }
        })
    }
    // Delivery uses peer ACK/receipt; never an unbounded native flush.
    fn flush(&mut self) -> io::Result<()> {
        self.check()
    }
}

fn listener(path: &str, sid: &str) -> io::Result<PipeListener<pipe_mode::Bytes, pipe_mode::Bytes>> {
    let sddl = format!("D:P(A;;GA;;;{sid})");
    let wide = sddl
        .to_wtf_16()
        .map_err(|e| io::Error::other(e.to_string()))?;
    let descriptor = SecurityDescriptor::deserialize(&wide)?;
    PipeListenerOptions::new()
        .path(path)
        .nonblocking(true)
        .accept_remote(false)
        .inheritable(false)
        .input_buffer_size_hint(codec::MAX_TOTAL_BYTES as u32 + 4)
        .output_buffer_size_hint(512)
        .security_descriptor(Some(descriptor))
        .create_duplex::<pipe_mode::Bytes>()
}

struct BoundedStream(AsyncStream);
impl Drop for BoundedStream {
    fn drop(&mut self) {
        // Successful exchanges prove consumption with ACK/receipt. Failed or
        // stopped exchanges discard outstanding data: do not launch an unbounded
        // interprocess limbo flush that keeps this instance's endpoint alive.
        self.0.assume_flushed();
        if self.0.is_server() {
            // SAFETY: this exclusively owned live server instance is ending;
            // ACK/receipt has completed or the exchange failed. Disconnect
            // discards residual bytes and releases its peer even when the async
            // driver still holds a pending-read completion reference.
            let _ = unsafe {
                windows::Win32::System::Pipes::DisconnectNamedPipe(HANDLE(self.0.as_raw_handle()))
            };
        }
    }
}

/// Windows instance service with a user-only pipe and main-thread launch Events.
/// The returned [`InstanceLock`] owns the transport until it is dropped.
pub struct WindowsSingleInstanceService {
    path: RefCell<Option<String>>,
    pump: Rc<Pump>,
}
impl WindowsSingleInstanceService {
    /// Construct a lazy instance service without opening any native resource.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn new() -> Self {
        let pump = Pump::new(None);
        Self {
            path: RefCell::new(None),
            pump,
        }
    }
}
impl Default for WindowsSingleInstanceService {
    fn default() -> Self {
        Self::new()
    }
}
impl crate::service_sealed::Sealed for WindowsSingleInstanceService {}
impl SingleInstanceService for WindowsSingleInstanceService {
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock> {
        let directory = fallback_instance_lock_dir(app_id)?;
        let sid = process_user_sid(std::process::id()).ok()?;
        let path = pipe_path(app_id, &sid);
        *self.path.borrow_mut() = Some(path.clone());
        let mut lock = try_acquire_instance_lock(&directory, app_id)?;
        let listener = match listener(&path, &sid) {
            Ok(listener) => listener,
            Err(e) => {
                log::warn!("instance pipe setup: {e}");
                return None;
            }
        };
        let runtime = match runtime() {
            Ok(runtime) => runtime,
            Err(e) => {
                log::warn!("instance I/O runtime: {e}");
                return None;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        let (sender, receiver) = mpsc::sync_channel(QUEUE_CAPACITY);
        let can_post = openapp_async::spawner_installed();
        let worker = std::thread::Builder::new()
            .name("openapp-instance-pipe".into())
            .spawn(move || {
                while !worker_stop.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok(stream) => {
                            if !same_user(stream.peer_process_id(), &sid) {
                                continue;
                            }
                            let mut stream = match to_async(stream, &runtime) {
                                Ok(stream) => stream,
                                Err(e) => {
                                    log::warn!("instance async pipe: {e}");
                                    continue;
                                }
                            };
                            let mut io = DeadlineIo {
                                stream: &mut stream.0,
                                runtime: &runtime,
                                deadline: Instant::now() + FRAME_DEADLINE,
                                stop: Some(&worker_stop),
                            };
                            let accepted = codec::read_frame(&mut io)
                                .ok()
                                .is_some_and(|frame| sender.try_send(frame).is_ok());
                            if accepted {
                                if can_post {
                                    openapp_async::main_thread_post(|| {
                                        pump_secondary_launches();
                                    });
                                }
                                openapp_platform::wake_event_loop();
                            }
                            if io.write_all(&[u8::from(accepted)]).is_ok() {
                                // A receipt proves the client consumed the ACK before
                                // closing the server end (avoids truncating that byte).
                                let mut receipt = [0];
                                let _ = io.read_exact(&mut receipt);
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(POLL),
                        Err(e) => {
                            log::warn!("instance pipe accept: {e}");
                            break;
                        }
                    }
                }
            });
        let worker = match worker {
            Ok(worker) => worker,
            Err(e) => {
                log::warn!("instance pipe worker: {e}");
                return None;
            }
        };
        *self.pump.receiver.borrow_mut() = Some(receiver);
        *self.pump.active.borrow_mut() = Some(stop.clone());
        self.pump.delivered_at.set(None);
        lock.set_cleanup(move || {
            stop.store(true, Ordering::Release);
            let _ = worker.join(); // Nonblocking accept and stop-aware I/O above.
        });
        Some(lock)
    }
    fn forward_args_to_primary(&self, args: &[String]) -> Result<(), PlatformError> {
        let error = |message: String| PlatformError::FileSystem {
            operation: "single_instance_forward",
            message,
        };
        let path = self
            .path
            .borrow()
            .clone()
            .ok_or_else(|| error("call try_acquire before forwarding".into()))?;
        let argv = openapp_platform::launch_routes::normalize_launch_args(
            openapp_geo::Platform::current(),
            args,
        )?;
        let frame = LaunchFrame {
            argv,
            activation_token: None,
        };
        codec::encode(&frame).map_err(|e| error(e.to_string()))?;
        // This synchronous service may be called inside the app's Tokio
        // runtime. A dedicated short-lived worker avoids nested block_on and
        // owns all cancellable native I/O; no UI COM apartment is changed.
        std::thread::Builder::new()
            .name("openapp-instance-forward".into())
            .spawn(move || {
                let runtime = runtime().map_err(|e| error(e.to_string()))?;
                let deadline = Instant::now() + codec::CLIENT_DEADLINE;
                let stream = connect(&path, deadline).map_err(|e| error(e.to_string()))?;
                let sid = process_user_sid(std::process::id()).map_err(|e| error(e.to_string()))?;
                if !same_user(stream.peer_process_id(), &sid) {
                    return Err(error("primary user does not match".into()));
                }
                let mut stream = to_async(stream, &runtime).map_err(|e| error(e.to_string()))?;
                let mut io = DeadlineIo {
                    stream: &mut stream.0,
                    runtime: &runtime,
                    deadline,
                    stop: None,
                };
                codec::write_frame(&mut io, &frame).map_err(|e| error(e.to_string()))?;
                let mut accepted = [0];
                io.read_exact(&mut accepted)
                    .map_err(|e| error(e.to_string()))?;
                let _ = io.write_all(&[1]);
                if accepted == [1] {
                    Ok(())
                } else {
                    Err(error("primary rejected frame".into()))
                }
            })
            .map_err(|e| error(e.to_string()))?
            .join()
            .map_err(|_| error("forward worker panicked".into()))?
    }

    fn secondary_launches(&self) -> Event<Vec<String>> {
        self.pump.argv.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_test_worker::on_main;
    use windows::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows::Win32::Security::{
        GetAce, GetSecurityDescriptorControl, RevertToSelf, SecurityIdentification,
        TokenImpersonationLevel, ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED,
    };
    use windows::Win32::System::Pipes::ImpersonateNamedPipeClient;
    use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    struct LocalAllocation(HLOCAL);
    impl Drop for LocalAllocation {
        fn drop(&mut self) {
            // SAFETY: this allocation was returned by a LocalAlloc-based API.
            unsafe {
                let _ = LocalFree(Some(self.0));
            }
        }
    }
    struct Revert;
    impl Drop for Revert {
        fn drop(&mut self) {
            // SAFETY: probe owns this test worker's impersonation interval only.
            if unsafe { RevertToSelf() }.is_err() {
                std::process::abort();
            }
        }
    }

    #[test]
    fn kernel_pipe_acl_is_protected_user_only_and_client_cannot_impersonate() {
        let sid = process_user_sid(std::process::id()).unwrap();
        let path = pipe_path(&format!("acl-probe-{}", std::process::id()), &sid);
        let listener = listener(&path, &sid).unwrap();
        let handle = HANDLE(listener.as_raw_handle());
        // SAFETY: listener is exclusively owned here and accept has not moved
        // its handle. Returned descriptor owns ACL/ACE pointers until freed.
        unsafe {
            let mut flags = 0;
            GetHandleInformation(handle, &mut flags).unwrap();
            assert_eq!(flags & HANDLE_FLAG_INHERIT.0, 0);
            let mut acl = std::ptr::null_mut::<ACL>();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            assert_eq!(
                GetSecurityInfo(
                    handle,
                    SE_KERNEL_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    None,
                    None,
                    Some(&mut acl),
                    None,
                    Some(&mut descriptor)
                )
                .0,
                0
            );
            let _allocation = LocalAllocation(HLOCAL(descriptor.0));
            let mut control = 0;
            let mut revision = 0;
            GetSecurityDescriptorControl(descriptor, &mut control, &mut revision).unwrap();
            assert_ne!(control & SE_DACL_PROTECTED.0, 0);
            assert!(!acl.is_null());
            assert_eq!((*acl).AceCount, 1, "no Everyone or inherited allow ACE");
            let mut ace = std::ptr::null_mut();
            GetAce(acl, 0, &mut ace).unwrap();
            let ace = &*ace.cast::<ACCESS_ALLOWED_ACE>();
            assert_eq!(ace.Header.AceType, 0, "ACCESS_ALLOWED_ACE_TYPE");
            assert!(ace.Header.AceSize as usize >= std::mem::size_of::<ACCESS_ALLOWED_ACE>());
            assert_eq!(
                ace.Mask & 0x1f01ff,
                0x1f01ff,
                "native FILE_ALL_ACCESS mapping"
            );
            let mut actual_sid = PWSTR::null();
            ConvertSidToStringSidW(
                windows::Win32::Security::PSID(std::ptr::addr_of!(ace.SidStart).cast_mut().cast()),
                &mut actual_sid,
            )
            .unwrap();
            let _sid_allocation = LocalAllocation(HLOCAL(actual_sid.0.cast()));
            assert_eq!(actual_sid.to_string().unwrap(), sid);
        }
        let server_sid = sid.clone();
        let worker = std::thread::spawn(move || {
            let runtime = runtime().unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut stream = loop {
                match listener.accept() {
                    Ok(stream) => break to_async(stream, &runtime).unwrap(),
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        std::thread::sleep(POLL)
                    }
                    Err(e) => panic!("native accept: {e}"),
                }
            };
            assert!(same_user(stream.0.peer_process_id(), &server_sid));
            assert!(!same_user(stream.0.peer_process_id(), "S-1-0-0"));
            let mut byte = [0];
            DeadlineIo {
                stream: &mut stream.0,
                runtime: &runtime,
                deadline,
                stop: None,
            }
            .read_exact(&mut byte)
            .unwrap();
            // SAFETY: isolated test worker impersonates only this owned pipe's
            // probe client; Revert runs before any panic unwinds the worker.
            unsafe {
                ImpersonateNamedPipeClient(HANDLE(stream.0.as_raw_handle())).unwrap();
                let _revert = Revert;
                let mut token = HANDLE::default();
                OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token).unwrap();
                let token = OwnedHandle::from_raw_handle(token.0);
                let mut level = 0i32;
                let mut length = 0;
                GetTokenInformation(
                    HANDLE(token.as_raw_handle()),
                    TokenImpersonationLevel,
                    Some(std::ptr::addr_of_mut!(level).cast()),
                    4,
                    &mut length,
                )
                .unwrap();
                assert_eq!(
                    level, SecurityIdentification.0,
                    "actual connector SQOS survives library wrapping"
                );
            }
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        let runtime = runtime().unwrap();
        let mut client = to_async(connect(&path, deadline).unwrap(), &runtime).unwrap();
        DeadlineIo {
            stream: &mut client.0,
            runtime: &runtime,
            deadline,
            stop: None,
        }
        .write_all(&[1])
        .unwrap();
        worker.join().unwrap();
    }

    #[test]
    fn malformed_frames_are_rejected_and_partial_frame_cannot_hold_instance_lock() {
        on_main(|| {
            let id = format!("com.openapp.win-si-hostile-{}", std::process::id());
            let service = WindowsSingleInstanceService::new();
            let received = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
            let sink = received.clone();
            let _subscription = service.secondary_launches().subscribe(move |args| {
                sink.borrow_mut().push(args.clone());
            });
            let lock = service.try_acquire(&id).unwrap();
            let path = service.path.borrow().clone().unwrap();
            let mut invalid_utf8 = 1u32.to_le_bytes().to_vec();
            invalid_utf8.extend_from_slice(&1u32.to_le_bytes());
            invalid_utf8.push(0xff);
            for bytes in [
                (codec::MAX_TOTAL_BYTES as u32 + 1).to_le_bytes().to_vec(),
                {
                    let mut frame = (invalid_utf8.len() as u32).to_le_bytes().to_vec();
                    frame.extend(invalid_utf8);
                    frame
                },
            ] {
                let deadline = Instant::now() + Duration::from_secs(2);
                let runtime = runtime().unwrap();
                let mut client = to_async(connect(&path, deadline).unwrap(), &runtime).unwrap();
                let mut io = DeadlineIo {
                    stream: &mut client.0,
                    runtime: &runtime,
                    deadline,
                    stop: None,
                };
                io.write_all(&bytes).unwrap();
                let mut ack = [1];
                io.read_exact(&mut ack).unwrap();
                assert_eq!(ack, [0]);
                io.write_all(&[1]).unwrap();
            }
            openapp_signals::SignalRuntime::flush();
            assert_eq!(pump_secondary_launches(), 0);
            assert!(received.borrow().is_empty());
            let deadline = Instant::now() + Duration::from_secs(2);
            let runtime = runtime().unwrap();
            let mut client = to_async(connect(&path, deadline).unwrap(), &runtime).unwrap();
            DeadlineIo {
                stream: &mut client.0,
                runtime: &runtime,
                deadline,
                stop: None,
            }
            .write_all(&100u32.to_le_bytes())
            .unwrap();
            // Ensure the worker encounters an incomplete payload before teardown.
            std::thread::sleep(Duration::from_millis(30));
            let started = Instant::now();
            drop(lock);
            assert!(started.elapsed() < Duration::from_millis(800));
            let replacement = service
                .try_acquire(&id)
                .expect("incomplete old pipe closed before releasing lock");
            drop(replacement);
        });
    }

    #[test]
    fn incomplete_frame_expires_and_next_launch_still_forwards_inside_tokio() {
        on_main(|| {
            let id = format!("com.openapp.win-si-deadline-{}", std::process::id());
            let service = WindowsSingleInstanceService::new();
            let received = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
            let sink = received.clone();
            let _subscription = service.secondary_launches().subscribe(move |args| {
                sink.borrow_mut().push(args.clone());
            });
            let lock = service.try_acquire(&id).unwrap();
            let path = service.path.borrow().clone().unwrap();
            let runtime = runtime().unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut client = to_async(connect(&path, deadline).unwrap(), &runtime).unwrap();
            let started = Instant::now();
            let mut io = DeadlineIo {
                stream: &mut client.0,
                runtime: &runtime,
                deadline,
                stop: None,
            };
            io.write_all(&100u32.to_le_bytes()).unwrap();
            io.write_all(&[1]).unwrap();
            let mut ack = [0];
            assert!(
                io.read_exact(&mut ack).is_err(),
                "expired partial frame closes the connection"
            );
            assert!(started.elapsed() < Duration::from_millis(1500));
            let secondary = WindowsSingleInstanceService::new();
            assert!(secondary.try_acquire(&id).is_none());
            runtime.block_on(async {
                secondary
                    .forward_args_to_primary(&["app".into(), "after expired frame".into()])
                    .unwrap();
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(pump_secondary_launches(), 1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                received.borrow().as_slice(),
                &[vec!["app".to_string(), "after expired frame".into()]]
            );
            drop(lock);
        });
    }

    #[test]
    fn unresponsive_small_buffer_primary_cannot_block_secondary_forever() {
        on_main(|| {
            let id = format!("com.openapp.win-si-backpressure-{}", std::process::id());
            let directory = fallback_instance_lock_dir(&id).unwrap();
            let _lock = try_acquire_instance_lock(&directory, &id).unwrap();
            let sid = process_user_sid(std::process::id()).unwrap();
            let path = pipe_path(&id, &sid);
            let sddl = format!("D:P(A;;GA;;;{sid})");
            let wide = sddl.to_wtf_16().unwrap();
            let descriptor = SecurityDescriptor::deserialize(&wide).unwrap();
            let listener = PipeListenerOptions::new()
                .path(path.as_str())
                .nonblocking(true)
                .accept_remote(false)
                .inheritable(false)
                .input_buffer_size_hint(1)
                .output_buffer_size_hint(1)
                .security_descriptor(Some(descriptor))
                .create_duplex::<pipe_mode::Bytes>()
                .unwrap();
            let worker = std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(2);
                let stream = loop {
                    match listener.accept() {
                        Ok(stream) => break stream,
                        Err(e)
                            if e.kind() == io::ErrorKind::WouldBlock
                                && Instant::now() < deadline =>
                        {
                            std::thread::sleep(POLL)
                        }
                        Err(e) => panic!("owned fake primary accept: {e}"),
                    }
                };
                // Never read or acknowledge: exercises backpressure and reply timeout.
                std::thread::sleep(Duration::from_secs(1));
                drop(stream);
            });
            let secondary = WindowsSingleInstanceService::new();
            assert!(secondary.try_acquire(&id).is_none());
            let started = Instant::now();
            let result = secondary.forward_args_to_primary(&["app".into(), "x".repeat(60000)]);
            assert!(result.is_err());
            assert!(started.elapsed() < Duration::from_millis(1500));
            worker.join().unwrap();
        });
    }
}
