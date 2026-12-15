//! Deterministic real D-Bus/service acceptance; each arm owns its private bus.
#[cfg(target_os = "linux")]
#[path = "linux_desktop_services.rs"]
mod desktop;
#[cfg(target_os = "linux")]
#[path = "seam_skia_linux_native_services.rs"]
mod notifications;
#[cfg(target_os = "linux")]
mod p2 {
    use openapp_platform::linux::bus;
    use openapp_platform_services::{linux, PrintFailure, PrintOutcome, PrintService};
    use openapp_signals::SignalRuntime;
    use std::collections::HashMap;
    use std::io::Read;
    use std::os::fd::AsFd;
    use std::sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    };
    use std::time::{Duration, Instant};
    use zbus::zvariant::{Fd, OwnedObjectPath, OwnedValue};
    struct PrintPortal {
        code: Arc<AtomicU32>,
        bytes: Arc<Mutex<Vec<u8>>>,
    }
    async fn response(
        connection: &zbus::Connection,
        header: zbus::message::Header<'_>,
        options: HashMap<String, OwnedValue>,
        code: u32,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let sender = header
            .sender()
            .unwrap()
            .as_str()
            .trim_start_matches(':')
            .replace('.', "_");
        let token: String =
            String::try_from(options.get("handle_token").unwrap().try_clone().unwrap()).unwrap();
        let path: OwnedObjectPath =
            format!("/org/freedesktop/portal/desktop/request/{sender}/{token}")
                .try_into()
                .unwrap();
        let results = HashMap::from([("token", OwnedValue::from(73u32))]);
        connection
            .emit_signal(
                None::<&str>,
                path.clone(),
                "org.freedesktop.portal.Request",
                "Response",
                &(code, results),
            )
            .await?;
        Ok(path)
    }
    #[zbus::interface(name = "org.freedesktop.portal.Print")]
    impl PrintPortal {
        #[allow(clippy::too_many_arguments)] // Portal wire signature plus connection/header injection.
        async fn prepare_print(
            &self,
            _parent: &str,
            _title: &str,
            _settings: HashMap<String, OwnedValue>,
            _page_setup: HashMap<String, OwnedValue>,
            options: HashMap<String, OwnedValue>,
            #[zbus(connection)] connection: &zbus::Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            response(
                connection,
                header,
                options,
                self.code.load(Ordering::SeqCst),
            )
            .await
        }
        async fn print(
            &self,
            _parent: &str,
            _title: &str,
            fd: Fd<'_>,
            options: HashMap<String, OwnedValue>,
            #[zbus(connection)] connection: &zbus::Connection,
            #[zbus(header)] header: zbus::message::Header<'_>,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            assert_eq!(u32::try_from(options.get("token").unwrap()).unwrap(), 73);
            let mut file: std::fs::File = fd.as_fd().try_clone_to_owned().unwrap().into();
            file.read_to_end(&mut self.bytes.lock().unwrap()).unwrap();
            response(connection, header, options, 0).await
        }
    }
    fn wait(mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !ready() && Instant::now() < deadline {
            bus::pump_signals();
            SignalRuntime::flush();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ready(), "private service timed out");
    }
    pub fn run() {
        let code = Arc::new(AtomicU32::new(0));
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let portal = zbus::blocking::connection::Builder::session()
            .unwrap()
            .name("org.freedesktop.portal.Desktop")
            .unwrap()
            .serve_at(
                "/org/freedesktop/portal/desktop",
                PrintPortal {
                    code: code.clone(),
                    bytes: bytes.clone(),
                },
            )
            .unwrap()
            .build()
            .unwrap();
        let service = linux::print::LinuxPrintService::new();
        let pdf = b"%PDF-1.7\nprivate test document\n";
        let outcome = service.print_pdf(pdf, None);
        wait(|| !matches!(outcome.peek(), PrintOutcome::Pending));
        assert_eq!(outcome.peek(), PrintOutcome::Completed);
        assert_eq!(&*bytes.lock().unwrap(), pdf);
        code.store(1, Ordering::SeqCst);
        let cancelled = service.print_pdf(pdf, None);
        wait(|| !matches!(cancelled.peek(), PrintOutcome::Pending));
        assert_eq!(cancelled.peek(), PrintOutcome::Cancelled);
        code.store(2, Ordering::SeqCst);
        let rejected = service.print_pdf(pdf, None);
        wait(|| !matches!(rejected.peek(), PrintOutcome::Pending));
        assert!(matches!(
            rejected.peek(),
            PrintOutcome::Failed(PrintFailure::Backend(_))
        ));
        assert_eq!(
            service.print_pdf(b"not a PDF", None).peek(),
            PrintOutcome::Failed(PrintFailure::InvalidPdf)
        );
        portal.close().unwrap();
        // A private executable receives bytes through stdin, never a real printer.
        let directory = tempfile::tempdir().unwrap();
        let recorded = directory.path().join("received.pdf");
        let lp = directory.path().join("lp");
        std::fs::write(
            &lp,
            "#!/bin/sh\n/bin/cat > \"$OPENAPP_LP_CAPTURE\"\nexit \"${OPENAPP_LP_EXIT:-0}\"\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&lp, std::fs::Permissions::from_mode(0o700)).unwrap();
        // Fresh single-thread environment setup happens in a separate harness arm.
        for exit in ["0", "1"] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("cups")
                .env("PATH", directory.path())
                .env("OPENAPP_LP_CAPTURE", &recorded)
                .env("OPENAPP_LP_EXIT", exit)
                .env_remove("FLATPAK_ID")
                .env_remove("SNAP")
                .status()
                .unwrap();
            assert!(status.success());
            assert_eq!(std::fs::read(&recorded).unwrap(), pdf);
        }
        let updates = Arc::new(Mutex::new(Vec::new()));
        let capture = updates.clone();
        let connection = bus::dedicated_session().unwrap();
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("com.canonical.Unity.LauncherEntry")
            .unwrap()
            .member("Update")
            .unwrap()
            .build();
        let _subscription = bus::subscribe_signal(
            &connection,
            rule.into(),
            |message| {
                message
                    .body()
                    .deserialize::<(String, HashMap<String, OwnedValue>)>()
                    .ok()
            },
            move |update| capture.lock().unwrap().push(update),
        )
        .unwrap();
        let launcher =
            openapp_platform_services::launcher_entry::LauncherEntry::new("com.example.x").unwrap();
        launcher.update(Some(3), Some(0.5), true).unwrap();
        wait(|| !updates.lock().unwrap().is_empty());
        {
            let updates = updates.lock().unwrap();
            let (uri, properties) = &updates[0];
            assert_eq!(uri, "application://com.example.x.desktop");
            assert_eq!(i64::try_from(&properties["count"]).unwrap(), 3);
            assert_eq!(f64::try_from(&properties["progress"]).unwrap(), 0.5);
            assert!(bool::try_from(&properties["urgent"]).unwrap());
        }
        assert!(launcher.update(None, Some(f64::NAN), false).is_err());
        drop(launcher);
        wait(|| updates.lock().unwrap().len() == 2);
        assert!(!bool::try_from(&updates.lock().unwrap()[1].1["count-visible"]).unwrap());
    }
    pub fn cups() {
        let service = linux::print::LinuxPrintService::new();
        let outcome = service.print_pdf(b"%PDF-1.7\nprivate test document\n", None);
        wait(|| !matches!(outcome.peek(), PrintOutcome::Pending));
        if std::env::var("OPENAPP_LP_EXIT").as_deref() == Ok("0") {
            assert_eq!(outcome.peek(), PrintOutcome::Completed);
        } else {
            assert!(matches!(
                outcome.peek(),
                PrintOutcome::Failed(PrintFailure::Backend(_))
            ));
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "common/linux_contracts/mod.rs"]
mod contracts;

#[cfg(target_os = "linux")]
fn main() {
    // Match libtest's listing protocol so nextest can enumerate this
    // fresh-process harness without starting a desktop service during discovery.
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--list") {
        if !args.iter().any(|arg| arg == "--ignored") {
            println!("linux_live_services: test");
            for (name, _) in contracts::CASES {
                println!("{name}: test");
            }
        }
        return;
    }
    if args.first().map(String::as_str) == Some("--service-case") {
        contracts::run_child(args.get(1).expect("service case name"));
        return;
    }
    if let Some(name) = args.iter().find(|arg| arg.starts_with("linux_contracts::")) {
        contracts::run(name);
        return;
    }
    if args.iter().any(|arg| arg == "--ignored") {
        return;
    }
    match args.first().map(String::as_str) {
        Some("notifications") => notifications::run_notifications_and_tray(),
        Some("desktop") => desktop::run_desktop_services(),
        Some("p2") => p2::run(),
        Some("cups") => p2::cups(),
        _ => {
            for (arm, sandbox) in [
                ("desktop", false),
                ("notifications", false),
                ("notifications", true),
                ("p2", false),
            ] {
                let script = "export DBUS_SYSTEM_BUS_ADDRESS=\"$DBUS_SESSION_BUS_ADDRESS\"; exec \"$1\" \"$2\"";
                let mut command = std::process::Command::new("dbus-run-session");
                command
                    .args(["--", "sh", "-c", script, "linux-live-services"])
                    .arg(std::env::current_exe().unwrap())
                    .arg(arm)
                    .env("OPENAPP_NATIVE_SERVICES_CHILD", "1")
                    .env("OPENAPP_LINUX_DESKTOP_CHILD", "1")
                    .env("GTK_THEME", "Adwaita")
                    .env_remove("FLATPAK_ID")
                    .env_remove("SNAP");
                if sandbox {
                    command.env("FLATPAK_ID", "com.openapp.NativeServicesProbe");
                }
                assert!(command.status().unwrap().success(), "arm {arm}");
                println!("linux_live_services::{arm} sandbox={sandbox} PASSED");
            }
            // An exact selection of the historical aggregate must not rerun
            // every independently enumerated contract under nextest.
            if !args.iter().any(|arg| arg == "linux_live_services") {
                for (name, _) in contracts::CASES {
                    contracts::run(name);
                }
            }
        }
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {}
