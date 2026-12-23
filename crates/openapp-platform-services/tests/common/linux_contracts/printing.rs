use super::support::{fixture_script, serve, shell_quote, wait};
use openapp_platform_services::{
    linux::print::LinuxPrintService, PrintFailure, PrintOutcome, PrintService,
};
use openapp_signals::{guarded_root_effect, ReadSignal, SignalRuntime};
use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::os::fd::AsFd;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use zbus::blocking::Connection;
use zbus::zvariant::{Fd, OwnedObjectPath, OwnedValue};

const NAME: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const PDF: &[u8] = b"%PDF-1.7\nprivate \0 UTF-8: \xc3\xa9 document\n";
type Results = HashMap<String, OwnedValue>;
struct Call {
    path: OwnedObjectPath,
    printing: bool,
    bytes: Vec<u8>,
}
struct PortalState {
    calls: Vec<Call>,
    wrong_path: bool,
    token: Option<OwnedValue>,
}
impl Default for PortalState {
    fn default() -> Self {
        Self {
            calls: Vec::new(),
            wrong_path: false,
            token: Some(OwnedValue::from(73u32)),
        }
    }
}
struct Portal(Arc<Mutex<PortalState>>);
fn record(
    state: &Mutex<PortalState>,
    header: zbus::message::Header<'_>,
    options: Results,
    printing: bool,
    bytes: Vec<u8>,
) -> OwnedObjectPath {
    assert!(bool::try_from(&options["modal"]).unwrap());
    if printing {
        assert_eq!(u32::try_from(&options["token"]).unwrap(), 73);
    }
    let token = <&str>::try_from(&options["handle_token"]).unwrap();
    let sender = header
        .sender()
        .unwrap()
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let path: OwnedObjectPath = format!("{PATH}/request/{sender}/{token}")
        .try_into()
        .unwrap();
    let mut state = state.lock().unwrap();
    state.calls.push(Call {
        path: path.clone(),
        printing,
        bytes,
    });
    if state.wrong_path {
        format!("{PATH}/request/wrong/handle").try_into().unwrap()
    } else {
        path
    }
}
#[zbus::interface(name = "org.freedesktop.portal.Print")]
impl Portal {
    #[allow(clippy::too_many_arguments)] // Portal's fixed method signature.
    fn prepare_print(
        &self,
        parent: &str,
        title: &str,
        settings: Results,
        page_setup: Results,
        options: Results,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> OwnedObjectPath {
        assert_eq!(parent, "");
        assert_eq!(title, "OpenApp document");
        assert!(settings.is_empty() && page_setup.is_empty());
        record(&self.0, header, options, false, Vec::new())
    }
    fn print(
        &self,
        parent: &str,
        title: &str,
        fd: Fd<'_>,
        options: Results,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> OwnedObjectPath {
        assert_eq!(parent, "");
        assert_eq!(title, "OpenApp document");
        let mut file: std::fs::File = fd.as_fd().try_clone_to_owned().unwrap().into();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        record(&self.0, header, options, true, bytes)
    }
}
struct Fixture {
    connection: Connection,
    state: Arc<Mutex<PortalState>>,
}
impl Fixture {
    fn new() -> Self {
        let state = Arc::new(Mutex::new(PortalState::default()));
        Self {
            connection: serve(NAME, PATH, Portal(state.clone())),
            state,
        }
    }
    fn call(&self, index: usize) -> OwnedObjectPath {
        wait(|| self.state.lock().unwrap().calls.len() > index);
        self.state.lock().unwrap().calls[index].path.clone()
    }
    fn response(&self, index: usize, code: u32) {
        let path = self.call(index);
        let state = self.state.lock().unwrap();
        let results: Results = if !state.calls[index].printing {
            state
                .token
                .as_ref()
                .map(|token| HashMap::from([("token".into(), token.try_clone().unwrap())]))
                .unwrap_or_default()
        } else {
            HashMap::new()
        };
        self.connection
            .emit_signal(
                None::<&str>,
                path,
                "org.freedesktop.portal.Request",
                "Response",
                &(code, results),
            )
            .unwrap();
    }
}
fn terminal(signal: ReadSignal<PrintOutcome>) -> PrintOutcome {
    wait(|| !matches!(signal.peek(), PrintOutcome::Pending));
    signal.peek()
}
fn prepare_result(code: u32, expected: PrintOutcome) {
    let fixture = Fixture::new();
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    fixture.response(0, code);
    assert_eq!(terminal(result), expected);
    assert_eq!(
        fixture.state.lock().unwrap().calls.len(),
        1,
        "PreparePrint failure must not pass PDF bytes to Print"
    );
}
pub fn prepare_cancel() {
    prepare_result(1, PrintOutcome::Cancelled);
}
pub fn prepare_failure() {
    let fixture = Fixture::new();
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    fixture.response(0, 2);
    assert!(matches!(
        terminal(result),
        PrintOutcome::Failed(PrintFailure::Backend(_))
    ));
    assert_eq!(fixture.state.lock().unwrap().calls.len(), 1);
}
pub fn invalid_token() {
    for token in [None, Some(OwnedValue::from(-1i32))] {
        let fixture = Fixture::new();
        fixture.state.lock().unwrap().token = token;
        let service = LinuxPrintService::new();
        let result = service.print_pdf(PDF, None);
        fixture.response(0, 0);
        assert!(matches!(
            terminal(result),
            PrintOutcome::Failed(PrintFailure::Backend(_))
        ));
        assert_eq!(fixture.state.lock().unwrap().calls.len(), 1);
        fixture.connection.close().unwrap();
    }
}
fn final_result(code: u32) -> PrintOutcome {
    let fixture = Fixture::new();
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    fixture.response(0, 0);
    fixture.call(1);
    {
        let state = fixture.state.lock().unwrap();
        assert!(state.calls[1].printing);
        assert_eq!(
            state.calls[1].bytes, PDF,
            "the portal receives an owned, rewound memfd with the exact document bytes"
        );
        assert_ne!(state.calls[0].path, state.calls[1].path);
    }
    fixture.response(1, code);
    terminal(result)
}
pub fn final_cancel() {
    assert_eq!(final_result(1), PrintOutcome::Cancelled);
}
pub fn final_failure() {
    assert!(matches!(
        final_result(2),
        PrintOutcome::Failed(PrintFailure::Backend(_))
    ));
}
pub fn wrong_path() {
    let fixture = Fixture::new();
    fixture.state.lock().unwrap().wrong_path = true;
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    assert!(matches!(
        terminal(result),
        PrintOutcome::Failed(PrintFailure::Backend(_))
    ));
    assert_eq!(fixture.state.lock().unwrap().calls.len(), 1);
}
pub fn malformed() {
    let fixture = Fixture::new();
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    let path = fixture.call(0);
    fixture
        .connection
        .emit_signal(
            None::<&str>,
            path,
            "org.freedesktop.portal.Request",
            "Response",
            &("invalid signature",),
        )
        .unwrap();
    assert!(matches!(
        terminal(result),
        PrintOutcome::Failed(PrintFailure::Backend(_))
    ));
    assert_eq!(fixture.state.lock().unwrap().calls.len(), 1);
}
pub fn concurrent() {
    let fixture = Fixture::new();
    let service = LinuxPrintService::new();
    let first = service.print_pdf(PDF, None);
    fixture.call(0);
    let second = service.print_pdf(b"%PDF-1.7\nsecond", None);
    fixture.call(1);
    assert_ne!(fixture.call(0), fixture.call(1));
    fixture.response(1, 0);
    fixture.call(2);
    assert_eq!(
        fixture.state.lock().unwrap().calls[2].bytes,
        b"%PDF-1.7\nsecond"
    );
    fixture.response(2, 0);
    assert_eq!(terminal(second), PrintOutcome::Completed);
    assert_eq!(
        first.peek(),
        PrintOutcome::Pending,
        "a response must be matched by its job path"
    );
    fixture.response(0, 1);
    assert_eq!(terminal(first), PrintOutcome::Cancelled);
}
pub fn drop_job() {
    let fixture = Fixture::new();
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    fixture.call(0);
    let effects = Rc::new(Cell::new(0));
    let captured = effects.clone();
    let main = std::thread::current().id();
    let observed = result.clone();
    let _effect = guarded_root_effect(move || {
        if !matches!(observed.get(), PrintOutcome::Pending) {
            assert_eq!(std::thread::current().id(), main);
            captured.set(captured.get() + 1);
        }
    });
    SignalRuntime::flush();
    drop(service);
    fixture.response(0, 0);
    fixture.call(1);
    fixture.response(1, 0);
    // A second live job is a positive control for the pump and portal after
    // the first owner's cancellation guard was dropped.
    let live = LinuxPrintService::new();
    let barrier = live.print_pdf(PDF, None);
    fixture.response(2, 1);
    assert_eq!(terminal(barrier), PrintOutcome::Cancelled);
    assert_eq!(result.peek(), PrintOutcome::Pending);
    assert_eq!(effects.get(), 0);
}
pub fn sandbox_no_fallback() {
    let marker = tempfile::NamedTempFile::new().unwrap();
    fixture_script(
        "lp",
        &format!("printf 'spawned' > {}", shell_quote(marker.path())),
    );
    let service = LinuxPrintService::new();
    let result = service.print_pdf(PDF, None);
    assert_eq!(
        terminal(result),
        PrintOutcome::Failed(PrintFailure::Unsupported)
    );
    assert!(
        std::fs::read(marker.path()).unwrap().is_empty(),
        "sandbox printing must never invoke a host lp executable"
    );
}
/// The desktop portal answers for the portals its session has a backend for: a
/// window manager with only a screen-sharing backend has no Print interface.
pub fn portal_without_printing() {
    struct ScreenCast;
    #[zbus::interface(name = "org.freedesktop.portal.ScreenCast")]
    impl ScreenCast {
        #[zbus(property)]
        fn available_source_types(&self) -> u32 {
            1
        }
    }
    let _portal = serve(NAME, PATH, ScreenCast);
    let directory = tempfile::tempdir().unwrap();
    let document = directory.path().join("document");
    fixture_script("lp", &format!("/bin/cat > {}", shell_quote(&document)));
    let service = LinuxPrintService::new();
    assert_eq!(
        terminal(service.print_pdf(PDF, None)),
        PrintOutcome::Completed
    );
    assert_eq!(std::fs::read(document).unwrap(), PDF);
}
pub fn cups() {
    let directory = tempfile::tempdir().unwrap();
    let arguments = directory.path().join("arguments");
    let document = directory.path().join("document");
    fixture_script(
        "lp",
        &format!(
            "printf '%s\\n' \"$@\" > {}\n/bin/cat > {}",
            shell_quote(&arguments),
            shell_quote(&document)
        ),
    );
    let service = LinuxPrintService::new();
    let signal = service.print_pdf(PDF, None);
    let effects = Rc::new(Cell::new(0));
    let captured = effects.clone();
    let ui = std::thread::current().id();
    let observed = signal.clone();
    let _effect = guarded_root_effect(move || {
        if !matches!(observed.get(), PrintOutcome::Pending) {
            assert_eq!(std::thread::current().id(), ui);
            captured.set(captured.get() + 1);
        }
    });
    SignalRuntime::flush();
    assert_eq!(terminal(signal), PrintOutcome::Completed);
    assert_eq!(
        std::fs::read_to_string(arguments).unwrap(),
        "-t\nOpenApp document\n-\n"
    );
    assert_eq!(std::fs::read(document).unwrap(), PDF);
    assert_eq!(effects.get(), 1);
    assert_eq!(
        service.print_pdf(b"invalid", None).peek(),
        PrintOutcome::Failed(PrintFailure::InvalidPdf)
    );
}
