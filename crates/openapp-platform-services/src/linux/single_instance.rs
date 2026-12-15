//! UID-authenticated Unix-socket argument forwarding. The socket
//! transport (listener, peer uid check, bounded frame, client) is
//! `crate::unix_socket`, shared with the macOS service; this backend decides
//! where the lock and socket live and carries the desktop activation token.

use crate::single_instance::{fallback_instance_lock_dir, try_acquire_instance_lock};
use crate::unix_socket;
use crate::{InstanceLock, SingleInstanceService};
use openapp_platform::PlatformError;
use openapp_signals::Event;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use crate::launch_pump::Pump;

/// Linux instance service. The returned InstanceLock owns the socket's lifetime.
pub struct LinuxSingleInstanceService {
    path: RefCell<Option<PathBuf>>,
    pump: Rc<Pump>,
}

impl LinuxSingleInstanceService {
    /// Construct the lazy transport and its main-thread event signals.
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn new() -> Self {
        let pump = Pump::new(Some(|token| {
            if !openapp_platform::linux::activation::activate_existing_window(token) {
                log::debug!("Linux secondary-launch activation unavailable or declined");
            }
        }));
        Self {
            path: RefCell::new(None),
            pump,
        }
    }

    /// Activation token paired with the most recently delivered argv, for
    /// Wayland activation; it is handed over here, never copied into process env.
    pub fn secondary_activation_token_signal(&self) -> openapp_signals::ReadSignal<Option<String>> {
        self.pump.token.read_only()
    }
}

impl Default for LinuxSingleInstanceService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for LinuxSingleInstanceService {}
impl SingleInstanceService for LinuxSingleInstanceService {
    fn try_acquire(&self, app_id: &str) -> Option<InstanceLock> {
        let directory = fallback_instance_lock_dir(app_id)?;
        let path = directory.join("instance.sock");
        *self.path.borrow_mut() = Some(path.clone());
        let mut lock = try_acquire_instance_lock(&directory, app_id)?;
        match unix_socket::listen(&path, &self.pump) {
            Ok(cleanup) => lock.set_cleanup(cleanup),
            Err(e) => {
                log::warn!("instance socket {}: {e}", path.display());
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
        let activation_token = std::env::var("XDG_ACTIVATION_TOKEN")
            .ok()
            .or_else(|| std::env::var("DESKTOP_STARTUP_ID").ok());
        unix_socket::forward(&path, args, activation_token)
    }
    fn secondary_launches(&self) -> Event<Vec<String>> {
        self.pump.argv.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pump_secondary_launches;
    use crate::single_instance_codec::{self as codec, LaunchFrame};
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::{Duration, Instant};

    #[test]
    fn queued_launches_reach_every_subscriber_in_order() {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let service = LinuxSingleInstanceService::new();
        let app_id = format!("com.openapp.queued-instance-{}", std::process::id());
        let lock = service.try_acquire(&app_id).unwrap();
        let frames =
            ["first.txt", "second.txt", "second.txt", "third.txt"].map(|document| LaunchFrame {
                argv: vec!["app".into(), format!("/documents/{document}")],
                activation_token: Some(format!("token-{document}")),
            });
        let observed = Rc::new(RefCell::new(Vec::new()));
        let argv = service.secondary_launches();
        let token = service.secondary_activation_token_signal();
        let seen = observed.clone();
        let _effect = argv.subscribe(move |args| {
            // Re-entry cannot advance the paired activation token in this flush.
            pump_secondary_launches();
            seen.borrow_mut().push((args.clone(), token.get()));
        });
        let second_observed = Rc::new(RefCell::new(Vec::new()));
        let seen = second_observed.clone();
        let argv = service.secondary_launches();
        let _second_effect = argv.subscribe(move |args| seen.borrow_mut().push(args.clone()));
        for frame in &frames {
            let mut client = UnixStream::connect(service.path.borrow().as_ref().unwrap()).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            codec::write_frame(&mut client, frame).unwrap();
            let mut accepted = [0];
            client.read_exact(&mut accepted).unwrap();
            assert_eq!(accepted, [1]);
        }
        // The real main-thread queue contains one post per accepted socket
        // frame; draining it happens before reactive subscribers are flushed.
        openapp_async::drain_main_thread_queue();
        pump_secondary_launches();
        pump_secondary_launches();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            observed.borrow().as_slice(),
            &[(frames[0].argv.clone(), frames[0].activation_token.clone())]
        );
        for _ in 1..frames.len() {
            pump_secondary_launches();
            pump_secondary_launches();
            openapp_signals::SignalRuntime::flush();
        }
        assert_eq!(
            observed.borrow().as_slice(),
            frames
                .iter()
                .map(|f| (f.argv.clone(), f.activation_token.clone()))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            second_observed.borrow().as_slice(),
            frames.iter().map(|f| f.argv.clone()).collect::<Vec<_>>()
        );
        assert_eq!(pump_secondary_launches(), 0);
        drop(lock);
    }

    #[test]
    fn killed_primary_leaves_a_recoverable_socket() {
        const CHILD: &str = "OPENAPP_INSTANCE_KILL_CHILD";
        if let Ok(app_id) = std::env::var(CHILD) {
            let service = LinuxSingleInstanceService::new();
            let _lock = service.try_acquire(&app_id).unwrap();
            std::fs::write(std::env::var_os("OPENAPP_INSTANCE_READY").unwrap(), "ready").unwrap();
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        let app_id = format!("com.openapp.killed-instance-{}", std::process::id());
        let ready =
            std::env::temp_dir().join(format!("openapp-killed-instance-{}", std::process::id()));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux::single_instance::tests::killed_primary_leaves_a_recoverable_socket",
                "--nocapture",
            ])
            .env(CHILD, &app_id)
            .env("OPENAPP_INSTANCE_READY", &ready)
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !ready.exists() && Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                panic!("primary exited before acquiring its lock");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let was_ready = ready.exists();
        child.kill().unwrap(); // Unix SIGKILL: no Rust drop or unlink runs.
        child.wait().unwrap();
        assert!(was_ready, "primary readiness deadline");
        std::fs::remove_file(ready).unwrap();
        let service = LinuxSingleInstanceService::new();
        let lock = service
            .try_acquire(&app_id)
            .expect("flock released; stale socket is replaced");
        let socket = service.path.borrow().clone().unwrap();
        assert!(socket.exists());
        drop(lock);
        assert!(!socket.exists());
    }

    #[test]
    fn incomplete_frame_cannot_block_lock_drop() {
        let service = LinuxSingleInstanceService::new();
        let app_id = format!("com.openapp.incomplete-instance-{}", std::process::id());
        let lock = service.try_acquire(&app_id).unwrap();
        let mut client = UnixStream::connect(service.path.borrow().as_ref().unwrap()).unwrap();
        client.write_all(&100u32.to_le_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let started = Instant::now();
        drop(lock);
        assert!(started.elapsed() < Duration::from_millis(800));
    }
    #[test]
    fn two_process_forwarding_and_lock_scoped_shutdown() {
        const CHILD: &str = "OPENAPP_TEST_INSTANCE_CHILD";
        if let Ok(app_id) = std::env::var(CHILD) {
            let service = LinuxSingleInstanceService::new();
            assert!(service.try_acquire(&app_id).is_none());
            service
                .forward_args_to_primary(&[
                    "a".into(),
                    "b c".into(),
                    "--".into(),
                    "document here.txt".into(),
                    "myapp://x/1".into(),
                ])
                .unwrap();
            return;
        }
        let app_id = format!("com.openapp.instance-test-{}", std::process::id());
        let service = LinuxSingleInstanceService::new();
        let lock = service.try_acquire(&app_id).unwrap();
        let path = service.path.borrow().clone().unwrap();
        let secondary_directory = tempfile::tempdir().unwrap();
        let document = secondary_directory.path().join("document here.txt");
        std::fs::write(&document, "secondary launch document").unwrap();
        let forwarded = Rc::new(RefCell::new(None));
        let sink = forwarded.clone();
        let _subscriber = service
            .secondary_launches()
            .subscribe(move |args| *sink.borrow_mut() = Some(args.clone()));
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "linux::single_instance::tests::two_process_forwarding_and_lock_scoped_shutdown",
                "--nocapture",
            ])
            .env(CHILD, &app_id)
            .env("XDG_ACTIVATION_TOKEN", "test-token")
            .current_dir(secondary_directory.path())
            .status()
            .unwrap();
        assert!(status.success());
        let deadline = Instant::now() + Duration::from_secs(2);
        while forwarded.borrow().is_none() && Instant::now() < deadline {
            pump_secondary_launches();
            openapp_signals::SignalRuntime::flush();
            std::thread::sleep(Duration::from_millis(10));
        }
        let forwarded = forwarded.borrow().clone().unwrap();
        assert_eq!(
            forwarded,
            vec![
                "a".to_string(),
                "b c".to_string(),
                "--".to_string(),
                document.to_str().unwrap().to_string(),
                "myapp://x/1".to_string(),
            ]
        );
        let (links, documents) = openapp_platform::launch_routes::scan_launch_args(&forwarded);
        assert_eq!(links, [url::Url::parse("myapp://x/1").unwrap()]);
        assert_eq!(documents, [document]);
        assert_eq!(
            service.secondary_activation_token_signal().get().as_deref(),
            Some("test-token")
        );
        drop(lock);
        assert!(!path.exists());
        assert!(service.try_acquire(&app_id).is_some());
    }
}
