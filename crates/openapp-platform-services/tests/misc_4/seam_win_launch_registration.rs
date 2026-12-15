//! svc-11: native scheme registration succeeds, and the shared parser delivers
//! the registered scheme's launch URL (it delivers every non-file URL, whether
//! or not this process registered it).
use openapp_platform_services::{PlatformUrlService, UrlService};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteTreeW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};

struct OwnedTestScheme(Vec<u16>);
impl Drop for OwnedTestScheme {
    fn drop(&mut self) {
        // SAFETY: this test proved this unique namespace absent before creation;
        // only the exact owned test scheme subtree is removed, never a parent.
        let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(self.0.as_ptr())) };
        assert!(
            result.0 == 0 || result.0 == 2,
            "owned test scheme cleanup failed"
        );
    }
}
#[test]
fn native_scheme_registration_succeeds_and_every_launch_url_is_delivered() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scheme = format!("openapp-port-test-{}-{nonce}", std::process::id());
    let key: Vec<u16> = format!(r"Software\Classes\{scheme}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut handle = HKEY::default();
    // SAFETY: terminated test-only key path, query-only handle if it exists.
    let found = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            KEY_READ,
            &mut handle,
        )
    };
    if found.0 == 0 {
        // SAFETY: successful read-only open returned this owned key handle.
        let _ = unsafe { RegCloseKey(handle) };
        panic!("refusing to overwrite an existing scheme key");
    }
    assert_eq!(found.0, 2, "unique key must be absent before the test");
    let _cleanup = OwnedTestScheme(key);
    let service = PlatformUrlService::new();
    assert!(service.register_scheme(&scheme).is_ok());
    let link = format!("{scheme}://cold/空");
    let (links, documents) = openapp_platform::launch_routes::scan_launch_args([
        "app",
        &link,
        "unregistered-port-test://delivered",
    ]);
    assert_eq!(
        links,
        [
            url::Url::parse(&link).unwrap(),
            url::Url::parse("unregistered-port-test://delivered").unwrap()
        ]
    );
    assert!(documents.is_empty());
}

#[test]
#[ignore = "real owned Windows cold-launch loops; execute separately on the native desktop"]
fn native_cold_argv_reaches_sinks_through_both_event_loop_entry_points() {
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::{Duration, Instant};
    struct Probe {
        created: Rc<Cell<bool>>,
        links: Rc<RefCell<Vec<url::Url>>>,
        documents: Rc<RefCell<Vec<Vec<PathBuf>>>>,
        // Guards drop before their scope; both outlive the native launch loop.
        launch_subscriptions: Vec<openapp_signals::EventSubscription>,
        launch_scope: openapp_signals::SignalScope,
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, _: &WindowHandle) {
            self.created.set(true);
            let seen_links = self.links.clone();
            let seen_documents = self.documents.clone();
            let subscriptions = &mut self.launch_subscriptions;
            self.launch_scope.run(|| {
                let links = openapp_signals::Event::new();
                let documents = openapp_signals::Event::new();
                subscriptions.push(links.subscribe(move |link: &url::Url| {
                    seen_links.borrow_mut().push(link.clone());
                }));
                subscriptions.push(documents.subscribe(move |docs: &Vec<PathBuf>| {
                    seen_documents.borrow_mut().push(docs.clone());
                }));
                // Subscribe before binding: fire has no retained initial value.
                openapp_platform::launch_routes::bind_deep_links(links);
                openapp_platform::launch_routes::bind_opened_documents(documents);
            });
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn about_to_wait(&mut self) -> NextWake {
            // This raw App drives the typed Event delivery phase itself.
            openapp_platform::launch_routes::drain_launch_events();
            openapp_signals::SignalRuntime::flush();
            openapp_platform::request_quit();
            NextWake::Soon
        }
    }
    const MODE: &str = "OPENAPP_WIN_COLD_MODE";
    const SCHEME: &str = "OPENAPP_WIN_COLD_SCHEME";
    const DOCUMENT: &str = "OPENAPP_WIN_COLD_DOCUMENT";
    if let Ok(mode) = std::env::var(MODE) {
        let scheme = std::env::var(SCHEME).unwrap();
        let key: Vec<u16> = format!(r"Software\Classes\{scheme}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        assert!(scheme.starts_with("openapp-port-test-"));
        assert!(openapp_platform_services::url::scheme_registry_entries(
            &scheme,
            &std::env::current_exe().unwrap()
        )
        .is_ok());
        let mut prior = HKEY::default();
        // SAFETY: validated unique test scheme, read-only absence check before owning cleanup.
        let found = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                None,
                KEY_READ,
                &mut prior,
            )
        };
        if found.0 == 0 {
            let _ = unsafe { RegCloseKey(prior) };
            panic!("refusing an existing test scheme")
        }
        assert_eq!(found.0, 2);
        let _cleanup = OwnedTestScheme(key);
        assert!(PlatformUrlService::new().register_scheme(&scheme).is_ok());
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        let created = Rc::new(Cell::new(false));
        let links = Rc::new(RefCell::new(Vec::new()));
        let documents = Rc::new(RefCell::new(Vec::new()));
        let app = Probe {
            created: created.clone(),
            links: links.clone(),
            documents: documents.clone(),
            launch_subscriptions: Vec::new(),
            launch_scope: openapp_signals::SignalScope::new(),
        };
        let config = WindowConfig::default()
            .title("svc-11 owned cold launch")
            .backend(openapp_platform::Backend::Softbuffer);
        if mode == "run" {
            openapp_platform::run_app(config, app).unwrap();
        } else {
            openapp_platform::run_app_pumped(config, app, 8, Duration::from_millis(10)).unwrap();
        }
        assert!(created.get());
        assert_eq!(
            links.borrow().as_slice(),
            [url::Url::parse(&format!("{scheme}://cold/空")).unwrap()]
        );
        assert_eq!(
            documents.borrow().as_slice(),
            [vec![PathBuf::from(std::env::var_os(DOCUMENT).unwrap())]]
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let document = directory.path().join("cold document 空 🦀.txt");
    std::fs::write(&document, "cold launch document").unwrap();
    for mode in ["run", "pumped"] {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let scheme = format!("openapp-port-test-{}-{mode}-{nonce}", std::process::id());
        let key: Vec<u16> = format!(r"Software\Classes\{scheme}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut old = HKEY::default();
        // SAFETY: test-only terminated path; prove absence before delegating its creation to our child.
        let found = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                None,
                KEY_READ,
                &mut old,
            )
        };
        if found.0 == 0 {
            let _ = unsafe { RegCloseKey(old) };
            panic!("existing key must never be overwritten")
        }
        assert_eq!(found.0, 2);
        let _cleanup = OwnedTestScheme(key); // Also cleans after a child panic/timeout.
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "seam_win_launch_registration::native_cold_argv_reaches_sinks_through_both_event_loop_entry_points", "--ignored", "--nocapture",
                "--skip", &format!("{scheme}://cold/空"), "--skip", document.to_str().unwrap()])
            .env(MODE, mode).env(SCHEME, &scheme).env(DOCUMENT, &document).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("owned {mode} cold-launch child exceeded deadline")
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(status.success(), "{mode} cold launch failed");
    }
}
