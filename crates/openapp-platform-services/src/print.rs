//! Print service: hand an already-rendered PDF to the OS print pipeline and
//! observe the outcome reactively.
//!
//! The app renders the PDF itself (one renderer, so the printed page cannot
//! drift from an exported one); the service hands the bytes to the host's
//! print path and returns a per-job [`ReadSignal<PrintOutcome>`](PrintOutcome)
//! completion slot — reactive, no callback.
//!
//! - [`PrintService`] — `print_pdf(&[u8], Option<WindowId>) ->
//!   ReadSignal<PrintOutcome>` + `backend_kind`.
//! - [`PrintOutcome`] / [`PrintFailure`] — the reactive completion vocabulary.
//! - `crate::PlatformPrintService` — the system print panel
//!   (`NSPrintOperation`) on macOS and the desktop print portal (or CUPS) on
//!   Linux; Windows uses the system print dialog and GDI spooler. Other targets
//!   wrap [`NoopPrintService`], which reports `Failed(Unsupported)`.
//! - `MockPrintService` (`#[cfg(any(test, feature = "__test-support"))]`) — the
//!   in-test spy + reactive-completion driver.

use openapp_platform::WindowId;
use openapp_signals::{ReadSignal, Signal};

/// The reactive outcome of a print job — the value carried by the
/// [`ReadSignal<PrintOutcome>`](PrintService::print_pdf) a print job returns.
///
/// A fresh job's signal is seeded [`PrintOutcome::Pending`]; the terminal value
/// ([`Completed`](PrintOutcome::Completed) / [`Cancelled`](PrintOutcome::Cancelled)
/// / [`Failed`](PrintOutcome::Failed)) is delivered by a later `Signal::set`, so
/// a subscribed `effect()` re-fires on the next `SignalRuntime::flush()` and
/// observes the transition. On Linux the transition is asynchronous (the job
/// runs off the UI thread and the user dismisses the dialog later); the macOS
/// and Windows modal dialogs have finished before `print_pdf` returns, so the
/// signal already holds its terminal value there.
///
/// Exhaustive: an outcome a future paint-target print path adds
/// (e.g. a preview-only disposition) is a compile error in the app's match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintOutcome {
    /// The initial value of every job's outcome signal: the print operation has
    /// been started (or requested) and has not yet reached a terminal state.
    Pending,
    /// The user confirmed the print panel and the job was sent to the printer.
    Completed,
    /// The user dismissed the print panel without printing.
    Cancelled,
    /// The print operation could not run. Carries a typed [`PrintFailure`]
    /// reason (never a dishonest [`Completed`](PrintOutcome::Completed)).
    Failed(PrintFailure),
}

/// Why a print job reached [`PrintOutcome::Failed`].
///
/// Exhaustive: a new failure mode is a compile error in the app's match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrintFailure {
    /// Printing is not available. Either the host has no print backend
    /// ([`NoopPrintService`]; `PlatformPrintService::is_available` is `false`
    /// there; macOS, Linux and Windows have native backends), or the Linux
    /// backend found nothing to take the job when it ran: inside a Flatpak or
    /// Snap sandbox without a print portal, or outside one with neither a
    /// portal that prints nor the CUPS `lp` command. `is_available` stays `true` in the
    /// second case: it reports the backend, and does not probe the session.
    Unsupported,
    /// The bytes handed to [`PrintService::print_pdf`] could not be decoded into
    /// a printable PDF document.
    InvalidPdf,
    /// The print backend rejected the operation. Carries a boundary-converted,
    /// human-readable message (no foreign error type is embedded).
    Backend(String),
}

/// Abstract print service: hand the OS an already-rendered PDF and observe the
/// outcome reactively.
///
/// Implementations live three places, mirroring the [`UrlService`](crate::UrlService)
/// / [`FileSystemService`](crate::FileSystemService) precedent:
///
/// - `MockPrintService` (below; `#[cfg(any(test, feature = "__test-support"))]`) —
///   records each `print_pdf` call and drives the returned signal's terminal
///   outcome from the test.
/// - [`NoopPrintService`] — the always-exported fallback for a host without a
///   print backend (returns a signal already at `Failed(Unsupported)`).
/// - `crate::macos::print::MacosPrintService` (macOS) — builds an
///   `NSPrintOperation` over a PDF-backed view and runs it, setting the returned
///   signal to `Completed` / `Cancelled` / `Failed`.
/// - `crate::linux::print::LinuxPrintService` (Linux) — the desktop print
///   portal, with a bounded CUPS fallback.
/// - `crate::windows::print::WindowsPrintService` (Windows) — the system print
///   dialog, Windows PDF decoder and GDI spooler.
///
/// `crate::PlatformPrintService` wraps the host's backend (macOS, Linux, Windows) or
/// [`NoopPrintService`] (any other target), so app code never names
/// `#[cfg]` branches.
///
/// Sealed: the framework provides the host, mock and no-op services.
pub trait PrintService: crate::service_sealed::Sealed + 'static {
    /// Print an already-rendered PDF document.
    ///
    /// `pdf` is the raw PDF bytes (the app renders these itself — the framework
    /// does not render for it in this seam). `window` names the window the
    /// print dialog belongs to; `None` requests a standalone dialog. Only the
    /// Linux print portal uses it (the dialog is parented to that window);
    /// macOS and Windows present a standalone modal panel for either value.
    ///
    /// Returns a fresh [`ReadSignal<PrintOutcome>`](PrintOutcome) seeded
    /// [`PrintOutcome::Pending`]; the terminal outcome is delivered by a later
    /// `Signal::set` (reactive completion — NO callback). Each call mints one
    /// signal (a print is a rare, discrete user action), so a subscriber sees a
    /// fresh Pending → terminal transition per job. The service is the job's
    /// ONE writer; the caller reads.
    fn print_pdf(&self, pdf: &[u8], window: Option<WindowId>) -> ReadSignal<PrintOutcome>;

    /// The backend-identity discriminant: which backend this service is.
    fn backend_kind(&self) -> crate::ServiceBackendKind;
}

// ─────────────────────────────────────────────────────────────────────
// NoopPrintService (the fallback for a host without a print backend)
// ─────────────────────────────────────────────────────────────────────

/// No-op [`PrintService`] for a host without a print backend.
///
/// Every `print_pdf` returns a signal already at
/// `PrintOutcome::Failed(PrintFailure::Unsupported)` — **NOT `Completed`**: an
/// app that believes it printed when nothing happened would lose the user's
/// print silently. A caller that means to fire-and-forget opts into that
/// explicitly by ignoring the returned signal.
///
/// `crate::PlatformPrintService` wraps this type on targets without a host
/// backend. macOS, Linux and Windows have native backends; on other targets
/// `is_available()` is `false`.
pub struct NoopPrintService;

impl NoopPrintService {
    /// Construct a new no-op print service. Stateless; construction touches
    /// neither AppKit nor the reactive graph.
    pub fn new() -> Self {
        NoopPrintService
    }
}

impl Default for NoopPrintService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for NoopPrintService {}
impl PrintService for NoopPrintService {
    fn print_pdf(&self, _pdf: &[u8], _window: Option<WindowId>) -> ReadSignal<PrintOutcome> {
        // Seed the terminal failure directly: there is no OS to hand the PDF to,
        // and the honest outcome is known immediately. `Signal::new` auto-
        // resolves to the active `SignalScope` (or the per-thread default).
        Signal::new(PrintOutcome::Failed(PrintFailure::Unsupported)).read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

// ─────────────────────────────────────────────────────────────────────
// MockPrintService (__test-support gated)
// ─────────────────────────────────────────────────────────────────────

/// Test-driven mock for the [`PrintService`] trait.
///
/// Each [`PrintService::print_pdf`] call records `(pdf.to_vec(), window)` into a
/// spy `Vec` and mints a fresh outcome signal seeded [`PrintOutcome::Pending`]
/// (matching every real backend's fresh-job seed), retaining a handle to the most
/// recent one so a test can drive its terminal outcome with [`Self::complete_last`]
/// — modelling the real backend's async completion WITHOUT any AppKit / dialog.
///
/// # Test-support visibility gate
///
/// Gated `#[cfg(any(test, feature = "__test-support"))]` per Q18 (the canonical
/// __test-support exemption), mirroring [`MockUrlService`](crate::MockUrlService) /
/// `MockPowerService`. Not part of the stable user-facing surface.
#[cfg(any(test, feature = "__test-support"))]
pub struct MockPrintService {
    /// Spy capture of every `print_pdf(pdf, window)` call, in call order.
    jobs: std::cell::RefCell<Vec<(Vec<u8>, Option<WindowId>)>>,
    /// Handle to the most recently returned outcome signal, so
    /// [`Self::complete_last`] can drive its terminal value.
    last: std::cell::RefCell<Option<Signal<PrintOutcome>>>,
}

#[cfg(any(test, feature = "__test-support"))]
impl MockPrintService {
    /// Construct a new mock with an empty job spy.
    pub fn new() -> Self {
        Self {
            jobs: std::cell::RefCell::new(Vec::new()),
            last: std::cell::RefCell::new(None),
        }
    }

    /// The captured `print_pdf` calls, in call order — `(pdf bytes, window)`.
    pub fn jobs(&self) -> Vec<(Vec<u8>, Option<WindowId>)> {
        self.jobs.borrow().clone()
    }

    /// Drive the most recently returned job's outcome signal to `outcome` — the
    /// in-test stand-in for the OS delivering the terminal result. One
    /// `Signal::set` per call (the subscriber re-fires on the next flush).
    ///
    /// Panics if no `print_pdf` call has been made yet (a test error).
    pub fn complete_last(&self, outcome: PrintOutcome) {
        self.last
            .borrow()
            .as_ref()
            .expect("complete_last called before any print_pdf")
            .set(outcome);
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl Default for MockPrintService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl crate::service_sealed::Sealed for MockPrintService {}
#[cfg(any(test, feature = "__test-support"))]
impl PrintService for MockPrintService {
    fn print_pdf(&self, pdf: &[u8], window: Option<WindowId>) -> ReadSignal<PrintOutcome> {
        self.jobs.borrow_mut().push((pdf.to_vec(), window));
        // Every fresh job seeds `Pending`, exactly like the real backends; the
        // terminal outcome arrives via `complete_last` (the in-test stand-in for
        // the OS delivering the result).
        let sig = Signal::new(PrintOutcome::Pending);
        *self.last.borrow_mut() = Some(sig.clone());
        sig.read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::Noop
    }
}

/// Shared encoded-PDF admission; native parsers validate pages after admission.
pub(crate) fn admit_pdf(pdf: &[u8]) -> Result<(), PrintFailure> {
    if pdf.len() > 64 * 1024 * 1024 || !pdf.starts_with(b"%PDF-") {
        Err(PrintFailure::InvalidPdf)
    } else {
        Ok(())
    }
}
