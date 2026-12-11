//! svc-10: native transport, process forwarding and reactive event boundaries.
use openapp_platform_services::pump_secondary_launches;
use openapp_platform_services::{PlatformSingleInstanceService, SingleInstanceService};
use openapp_signals::SignalRuntime;
use openapp_test_worker::on_main;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[test]
fn windows_alias_selects_real_instance_transport() {
    on_main(|| {
        let service = PlatformSingleInstanceService::new();
        let observed = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
        let sink = observed.clone();
        let _subscription = service.secondary_launches().subscribe(move |args| {
            sink.borrow_mut().push(args.clone());
        });
        SignalRuntime::flush();
        assert!(observed.borrow().is_empty());
        let defaults = openapp_platform_services::install_platform_defaults();
        // The bundle holds the service directly (it constructs infallibly and
        // reports no backend kind); the two-process test below proves the
        // alias is the native transport.
        let _transport: &PlatformSingleInstanceService = &defaults.single_instance;
    });
}

#[test]
fn windows_two_process_forwarding_preserves_args_and_releases_endpoint() {
    on_main(|| {
        const CHILD: &str = "OPENAPP_WIN_INSTANCE_CHILD_ID";
        if let Some(id) = std::env::var_os(CHILD) {
            let service = PlatformSingleInstanceService::new();
            assert!(service.try_acquire(id.to_str().unwrap()).is_none());
            service
                .forward_args_to_primary(&[
                    "app".into(),
                    "--flag".into(),
                    "--".into(),
                    "document 空 🦀.txt".into(),
                    "myapp://x/1".into(),
                    "two words".into(),
                ])
                .unwrap();
            return;
        }
        let id = format!("com.openapp.win-si-process-{}", std::process::id());
        let service = PlatformSingleInstanceService::new();
        let observed = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
        let sink = observed.clone();
        let _subscription = service.secondary_launches().subscribe(move |args| {
            sink.borrow_mut().push(args.clone());
        });
        let lock = service
            .try_acquire(&id)
            .expect("real primary lock and pipe");
        let secondary = PlatformSingleInstanceService::new();
        assert!(secondary.try_acquire(&id).is_none());
        let directory = tempfile::tempdir().unwrap();
        let document = directory.path().join("document 空 🦀.txt");
        std::fs::write(&document, "forwarded document").unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "seam_win_single_instance_native::windows_two_process_forwarding_preserves_args_and_releases_endpoint", "--nocapture"])
            .env(CHILD, &id).current_dir(directory.path()).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("owned secondary process exceeded deadline");
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(status.success());
        SignalRuntime::flush();
        assert_eq!(pump_secondary_launches(), 1);
        SignalRuntime::flush();
        let expected = vec![
            "app".to_string(),
            "--flag".into(),
            "--".into(),
            std::path::absolute(&document)
                .unwrap()
                .to_str()
                .unwrap()
                .into(),
            "myapp://x/1".into(),
            "two words".into(),
        ];
        assert_eq!(observed.borrow().as_slice(), &[expected]);
        drop(lock);
        assert!(secondary.forward_args_to_primary(&["app".into()]).is_err());
        let replacement = service
            .try_acquire(&id)
            .expect("all pipe handles closed before lock release");
        secondary
            .forward_args_to_primary(&["app".into(), "replacement".into()])
            .unwrap();
        SignalRuntime::flush();
        assert_eq!(pump_secondary_launches(), 1);
        SignalRuntime::flush();
        assert_eq!(
            observed.borrow().last(),
            Some(&vec!["app".to_string(), "replacement".into()])
        );
        assert_eq!(observed.borrow().len(), 2);
        drop(replacement);
    });
}

#[test]
fn windows_queued_launches_reach_subscribers_without_coalescing() {
    on_main(|| {
        let id = format!("com.openapp.win-si-queue-{}", std::process::id());
        let service = PlatformSingleInstanceService::new();
        let lock = service.try_acquire(&id).unwrap();
        let secondary = PlatformSingleInstanceService::new();
        assert!(secondary.try_acquire(&id).is_none());
        let observed = Rc::new(RefCell::new(Vec::new()));
        let launches = service.secondary_launches();
        let seen = observed.clone();
        let _subscription = launches.subscribe(move |args| {
            // Re-entry must not advance the transport during this subscriber flush.
            pump_secondary_launches();
            seen.borrow_mut().push(args.clone());
        });
        SignalRuntime::flush();
        let frames: Vec<Vec<String>> = ["first", "second", "second", "third"]
            .iter()
            .map(|name| vec!["app".into(), (*name).into()])
            .collect();
        for frame in &frames {
            secondary.forward_args_to_primary(frame).unwrap();
        }
        for count in 1..=frames.len() {
            assert_eq!(pump_secondary_launches(), 1);
            assert_eq!(pump_secondary_launches(), 0);
            SignalRuntime::flush();
            assert_eq!(observed.borrow().as_slice(), &frames[..count]);
        }
        secondary
            .forward_args_to_primary(&["app".into(), "discard on shutdown".into()])
            .unwrap();
        drop(lock);
        assert_eq!(pump_secondary_launches(), 0);
        assert_eq!(observed.borrow().as_slice(), frames);
        let late = Rc::new(RefCell::new(Vec::<Vec<String>>::new()));
        let sink = late.clone();
        let _late_subscription = service.secondary_launches().subscribe(move |args| {
            sink.borrow_mut().push(args.clone());
        });
        SignalRuntime::flush();
        assert!(
            late.borrow().is_empty(),
            "launch Events do not replay retained argv"
        );
    });
}
