//! macOS production [`PrintService`] real implementation — hand an
//! already-rendered PDF to `NSPrintOperation` and present the system print
//! dialog.
//!
//! # Design — least surface, zero new dependency
//!
//! The PDF bytes reach paper through the pre-PDFKit AppKit recipe:
//!
//! 1. Decode the bytes into an `NSPDFImageRep` (`objc2-app-kit`; the
//!    `imageRepWithData:` constructor returns `None` on malformed input →
//!    [`PrintFailure::InvalidPdf`]).
//! 2. Wrap it in a minimal paginating `NSView` subclass (`PdfPrintView`) that
//!    implements the three-method printing protocol — `knowsPageRange:`,
//!    `rectForPage:`, `drawRect:` — driving one `NSPDFImageRep` page per printed
//!    page.
//! 3. Build the operation with `NSPrintOperation::printOperationWithView:printInfo:`
//!    over a copy of `NSPrintInfo::sharedPrintInfo`, and `runOperation`.
//!
//! ## Why not PDFKit (`PDFDocument` / `PDFView`)
//!
//! `PDFView::printOperationForPrintInfo:...` is fewer lines at the call site, but
//! it needs `objc2-pdf-kit`, which is **not** in the objc2-0.5 family this
//! workspace pins (`objc2-app-kit 0.2` / `objc2-foundation 0.2`) and is not in
//! the resolved dependency graph — adopting it would add a new workspace
//! dependency and risk an objc2 version-family split. `NSPDFImageRep` +
//! `NSPrintOperation` are both in the already-present `objc2-app-kit`, so the
//! AppKit-only recipe is the genuinely smaller surface HERE. If PDFKit is
//! adopted for other reasons later, the call site collapses to a few lines
//! without changing the [`PrintService`] contract.
//!
//! # The `Option<WindowId>` parameter
//!
//! [`PrintService::print_pdf`] accepts an `Option<WindowId>` naming the window
//! the print dialog belongs to. This backend does not use it: the platform tier
//! owns windows through winit and exposes no `WindowId → NSWindow` accessor to
//! this crate, so the panel is the **standalone app-modal** one
//! (`runOperation`) for either value, and the terminal outcome is known as soon
//! as it returns.
//!
//! # Threading
//!
//! Every AppKit call here is main-thread-only. `print_pdf` fetches a
//! `MainThreadMarker` and, off the main thread, returns
//! `Failed(Backend("print requested off the main thread"))` rather than risk UB
//! — a print is always triggered by a UI action, so production always holds the
//! main thread.
//!
//! # SAFETY
//!
//! Every `unsafe { ... }` block carries a per-block `// SAFETY:` comment naming
//! the contract that makes it sound, mirroring [`crate::macos::power`].

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::{declare_class, msg_send_id, mutability, ClassType, DeclaredClass};
use objc2_app_kit::{NSPDFImageRep, NSPrintInfo, NSPrintOperation, NSView};
use objc2_foundation::{MainThreadMarker, NSCopying, NSData, NSPoint, NSRange, NSRect, NSSize};

use openapp_platform::WindowId;
use openapp_signals::{ReadSignal, Signal};

use crate::print::{PrintFailure, PrintOutcome, PrintService};

// ─────────────────────────────────────────────────────────────────────
// PdfPrintView — the minimal paginating NSView backed by an NSPDFImageRep
// ─────────────────────────────────────────────────────────────────────

/// Ivars carried by every [`PdfPrintView`]: the decoded PDF representation the
/// printing callbacks draw, plus the page size the view frame was sized to.
///
/// `RefCell` because `declare_class!`'s selector methods take `&self` and
/// `setCurrentPage:` mutates the rep's cursor through the immutable receiver
/// (mirrors `SleepObserverIvars` in `macos/power.rs`).
pub(crate) struct PdfPrintViewIvars {
    rep: Retained<NSPDFImageRep>,
    page_size: RefCell<NSSize>,
}

declare_class!(
    /// A paginating `NSView` subclass that renders an `NSPDFImageRep` for
    /// printing. Implements the AppKit printing protocol
    /// (`knowsPageRange:` / `rectForPage:` / `drawRect:`) — one PDF page per
    /// printed page. Never presented on screen; it exists only as the view
    /// `NSPrintOperation` paginates and draws.
    pub(crate) struct PdfPrintView;

    // SAFETY:
    // - Superclass `NSView` imposes no subclassing requirements beyond the
    //   standard responder chain, which we do not touch.
    // - `MainThreadOnly` matches AppKit's documented main-thread contract for
    //   every `NSView` method, including the printing callbacks.
    // - `PdfPrintView` implements no `Drop`; the `Retained<PdfPrintView>` is
    //   released when the `NSPrintOperation` that holds it is dropped.
    unsafe impl ClassType for PdfPrintView {
        type Super = NSView;
        type Mutability = mutability::MainThreadOnly;
        const NAME: &'static str = "OpenAppPdfPrintView";
    }

    impl DeclaredClass for PdfPrintView {
        type Ivars = PdfPrintViewIvars;
    }

    unsafe impl PdfPrintView {
        /// The printing system asks the view for its page range. We report
        /// `1 ..= pageCount` (AppKit page numbers are 1-based).
        #[method(knowsPageRange:)]
        // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
        unsafe fn knows_page_range(&self, range: *mut NSRange) -> bool {
            // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
            // SAFETY: AppKit passes a valid, writable `NSRange*` for the
            // duration of this call (the documented `knowsPageRange:`
            // contract); we write both fields before returning.
            let count = unsafe { self.ivars().rep.pageCount() };
            if !range.is_null() {
                // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
                // SAFETY: `range` is non-null (checked) and, per the `knowsPageRange:` contract
                // above, AppKit's writable `NSRange` for the duration of this call.
                unsafe {
                    (*range).location = 1;
                    (*range).length = count.max(0) as usize;
                }
            }
            true
        }

        /// The printing system asks for the rect of page `page` (1-based). We
        /// point the rep at that page and return the page-sized rect at the
        /// origin, so `drawRect:` draws the matching page.
        #[method(rectForPage:)]
        // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
        unsafe fn rect_for_page(&self, page: isize) -> NSRect {
            // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
            // SAFETY: `setCurrentPage:` accepts any 0-based page index; we clamp
            // to the valid range. `page` is AppKit's 1-based page number.
            unsafe { self.ivars().rep.setCurrentPage((page - 1).max(0)) };
            let size = *self.ivars().page_size.borrow();
            NSRect::new(NSPoint::new(0.0, 0.0), size)
        }

        /// Draw the rep's current page. `NSPDFImageRep::draw` renders the page
        /// selected by the preceding `rectForPage:` at the current origin.
        #[method(drawRect:)]
        // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
        unsafe fn draw_rect(&self, _dirty: NSRect) {
            // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
            // SAFETY: called by AppKit inside an active `NSGraphicsContext`
            // (the print context) after `rectForPage:` selected the page.
            unsafe { self.ivars().rep.draw() };
        }
    }
);

impl PdfPrintView {
    /// Construct a print view over `rep`, sized to `page_size`. Main-thread-only.
    fn new(
        rep: Retained<NSPDFImageRep>,
        page_size: NSSize,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>();
        let this = this.set_ivars(PdfPrintViewIvars {
            rep,
            page_size: RefCell::new(page_size),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), page_size);
        // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
        // SAFETY: `initWithFrame:` is the canonical NSView designated
        // initializer; the ivars are populated via `set_ivars` immediately
        // above, satisfying the `DeclaredClass::Ivars` contract. The frame is
        // the page rect so single-page pagination lines up at the origin.
        unsafe { msg_send_id![super(this), initWithFrame: frame] }
    }
}

// ─────────────────────────────────────────────────────────────────────
// Operation construction (shared by the run path + the test probe)
// ─────────────────────────────────────────────────────────────────────

/// Build (but do NOT run) an `NSPrintOperation` over a PDF-backed view.
/// Main-thread-only. Returns [`PrintFailure::InvalidPdf`] when the bytes do not
/// decode into a PDF representation.
fn build_operation(
    pdf: &[u8],
    mtm: MainThreadMarker,
) -> Result<Retained<NSPrintOperation>, PrintFailure> {
    crate::print::admit_pdf(pdf)?;
    let data = NSData::with_bytes(pdf);
    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: `imageRepWithData:` takes an immutable `&NSData` and returns
    // `None` on undecodable input (the documented contract); we own `data` for
    // the call.
    let rep = unsafe { NSPDFImageRep::imageRepWithData(&data) }.ok_or(PrintFailure::InvalidPdf)?;
    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: `pageCount` / `bounds` are plain accessors on the rep we just
    // constructed. A valid PDF has >= 1 page; guard against a degenerate 0.
    let page_count = unsafe { rep.pageCount() };
    if page_count < 1 {
        return Err(PrintFailure::InvalidPdf);
    }
    // Size the view to the first page's bounds.
    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: `setCurrentPage:` + `bounds` are plain accessors; page 0 is valid
    // because `page_count >= 1`.
    let page_size = unsafe {
        rep.setCurrentPage(0);
        rep.bounds().size
    };

    let view = PdfPrintView::new(rep, page_size, mtm);

    // Copy the shared print info so we never mutate the process-wide default.
    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: `sharedPrintInfo` returns a live singleton; `NSCopying::copy`
    // returns an owned, independent `NSPrintInfo`.
    let info = unsafe { NSPrintInfo::sharedPrintInfo() };
    let info = info.copy();

    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: `printOperationWithView:printInfo:` retains the view + info and
    // returns an owned operation; both arguments outlive the call.
    let op = unsafe {
        NSPrintOperation::printOperationWithView_printInfo(view.as_super(), info.as_ref())
    };
    Ok(op)
}

// ─────────────────────────────────────────────────────────────────────
// MacosPrintService
// ─────────────────────────────────────────────────────────────────────

/// macOS production [`PrintService`] — builds an `NSPrintOperation` over a
/// PDF-backed view and runs the system print dialog.
///
/// Stateless: construction touches neither AppKit nor the reactive graph, and
/// the main-thread requirement is enforced inside [`PrintService::print_pdf`]
/// (not at construction), so the umbrella `openapp::print_pdf` convenience can
/// build one per call exactly as it builds a `PlatformUrlService`.
pub struct MacosPrintService;

impl MacosPrintService {
    /// Construct the macOS print service. Stateless; no main-thread requirement
    /// at construction (see the type docs).
    pub fn new() -> Self {
        MacosPrintService
    }
}

impl Default for MacosPrintService {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::service_sealed::Sealed for MacosPrintService {}
impl PrintService for MacosPrintService {
    fn print_pdf(&self, pdf: &[u8], _window: Option<WindowId>) -> ReadSignal<PrintOutcome> {
        // A print is always triggered by a UI action, so production holds the
        // main thread. Off it, refuse honestly rather than risk AppKit UB.
        let Some(mtm) = MainThreadMarker::new() else {
            return Signal::new(PrintOutcome::Failed(PrintFailure::Backend(
                "print requested off the main thread".to_owned(),
            )))
            .read_only();
        };

        let op = match build_operation(pdf, mtm) {
            Ok(op) => op,
            Err(reason) => return Signal::new(PrintOutcome::Failed(reason)).read_only(),
        };

        // The standalone app-modal panel (see the module docs on the window
        // parameter). `runOperation` presents the dialog and returns
        // `true` when the job was sent, `false` when the user cancelled.
        // UNTESTABLE-ON-MACOS: `print_pdf` runs the app-modal print panel, which blocks until a user presses Print or Cancel (the same operation run without the panel: print_macos_smoke::two_page_pdf_prints_each_page_to_a_file)
        // SAFETY: `op` is a live operation with a retained view + print info;
        // `runOperation` is the documented main-thread present-and-run call.
        let ran = unsafe { op.runOperation() };
        let outcome = if ran {
            PrintOutcome::Completed
        } else {
            PrintOutcome::Cancelled
        };
        Signal::new(outcome).read_only()
    }

    fn backend_kind(&self) -> crate::ServiceBackendKind {
        crate::ServiceBackendKind::MacosPrint
    }
}

// ─────────────────────────────────────────────────────────────────────
// Test-only construction probe (non-presenting) — the macOS smoke's seam
// ─────────────────────────────────────────────────────────────────────

/// A pure-Rust snapshot of a freshly-built (never-run) `NSPrintOperation`, so
/// the main-thread smoke can prove the operation was constructed from the PDF
/// and its print info is inspectable WITHOUT presenting a dialog. Carries no
/// foreign (objc2) type across the crate boundary.
#[cfg(any(test, feature = "__test-support"))]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintOpProbe {
    /// The page count the operation's view reports via `knowsPageRange:`.
    pub page_count: usize,
    /// The operation's print-info `jobDisposition` string — non-empty proves
    /// the copied `NSPrintInfo` is live and readable.
    pub job_disposition: String,
}

/// Build the print operation from `pdf` and return a [`PrintOpProbe`] WITHOUT
/// running it (no dialog is presented). Main-thread-only — the caller passes a
/// [`MainThreadMarker`] it holds (the harness=false smoke's `main` IS the
/// process main thread).
///
/// This is the seam the `tests/print_macos_smoke.rs` main-thread target drives:
/// it exercises the real construction path (decode → paginating view → operation
/// → print info) up to but not including `runOperation`.
#[cfg(any(test, feature = "__test-support"))]
pub fn build_print_operation_probe(
    pdf: &[u8],
    mtm: MainThreadMarker,
) -> Result<PrintOpProbe, PrintFailure> {
    let op = build_operation(pdf, mtm)?;

    // Read the page count back through the operation's own view — the same
    // `knowsPageRange:` the printing system would call.
    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: the operation retains the `PdfPrintView` we installed; `view()`
    // returns it, and `knowsPageRange:` writes the range we then read.
    let page_count = unsafe {
        let view = op.view().expect("operation must retain its view");
        let mut range = NSRange::new(0, 0);
        let _: bool = objc2::msg_send![&*view, knowsPageRange: (&mut range as *mut NSRange)];
        range.length
    };

    // Read the print info's job disposition — proves the copied NSPrintInfo is
    // live and inspectable without running anything.
    // TESTED-BY: openapp-platform-services::print_macos_smoke::print_macos_smoke
    // SAFETY: `printInfo` returns the operation's retained print info;
    // `jobDisposition` is a plain accessor returning a retained `NSString`.
    let job_disposition: String = unsafe {
        let info = op.printInfo();
        let disp: Retained<objc2_foundation::NSString> = info.jobDisposition();
        disp.to_string()
    };

    Ok(PrintOpProbe {
        page_count,
        job_disposition,
    })
}

/// Run the print operation for `pdf` NON-interactively into the PDF file at
/// `path` and return `runOperation`'s verdict (`true` = the job ran) — the seam
/// that drives the printing callbacks (`knowsPageRange:`, `rectForPage:`,
/// `drawRect:`) for real without a user: no print panel, no progress panel,
/// and an `NSPrintSaveJob` disposition with `NSPrintJobSavingURL` naming
/// `path`, so the "printer" is a file the caller then inspects.
/// Main-thread-only, like [`build_print_operation_probe`].
#[cfg(any(test, feature = "__test-support"))]
pub fn run_print_operation_to_pdf_file(
    pdf: &[u8],
    path: &std::path::Path,
    mtm: MainThreadMarker,
) -> Result<bool, PrintFailure> {
    use objc2_app_kit::{NSPrintJobSavingURL, NSPrintSaveJob};
    use objc2_foundation::{NSString, NSURL};

    let op = build_operation(pdf, mtm)?;
    let ns_path = NSString::from_str(&path.to_string_lossy());
    // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
    // SAFETY: `+fileURLWithPath:` builds a file URL from the live `ns_path`;
    // no disk access, no main-thread requirement.
    let url = unsafe { NSURL::fileURLWithPath(&ns_path) };
    // TESTED-BY: openapp-platform-services::print_macos_smoke::two_page_pdf_prints_each_page_to_a_file
    // SAFETY: `op` is a live operation that retains its view + print info.
    // The panel setters take plain BOOLs; `printInfo` returns the operation's
    // retained info, `setJobDisposition:` takes AppKit's exported
    // `NSPrintSaveJob` constant, and `-dictionary` is the info's live
    // `NSMutableDictionary`, whose `setObject:forKey:` retains the URL under
    // the exported `NSPrintJobSavingURL` key. `runOperation` then runs
    // synchronously on this (main) thread with no panel to present.
    unsafe {
        op.setShowsPrintPanel(false);
        op.setShowsProgressPanel(false);
        let info = op.printInfo();
        info.setJobDisposition(NSPrintSaveJob);
        let dict: Retained<objc2::runtime::AnyObject> = msg_send_id![&*info, dictionary];
        let _: () = objc2::msg_send![&*dict, setObject: &*url, forKey: NSPrintJobSavingURL];
        Ok(op.runOperation())
    }
}
