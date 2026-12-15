//! Physical-page viewing over the existing frozen native document/PDF snapshot.
//!
//! # The print service is the application's
//!
//! A widget has no path to the host services `WidgetApp` owns (one place
//! constructs them; there is no ambient registry), so the preview never
//! constructs one. The application hands its [`PrintService`] to
//! [`PrintPreview::new`] / [`PrintPreview::from_document`]: the host's
//! `PlatformPrintService`, or `NoopPrintService` where nothing should print.
//! The application keeps a clone when it observes jobs beyond the preview's
//! life.
mod setup;
mod view;
use crate::{RichDocPdfError, RichDocPdfSnapshot, RichDocPdfStyle};
use openapp_paint::pdf::{PdfMetadata, PdfOptions};
use openapp_platform::WindowId;
use openapp_platform_services::{PrintOutcome, PrintService};
use openapp_scene::SceneViewHandle;
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_text::{DocObjectRenderer, EmbedRendererRegistry, PageSetup, RichDocModel};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A preview command refused before producing output.
///
/// Returned by the [`PrintPreviewHandle`](crate::PrintPreviewHandle)
/// commands. A mounted preview also shows the message in its status line and
/// publishes it on
/// [`PrintPreviewHandle::error_signal`](crate::PrintPreviewHandle::error_signal),
/// with two exceptions that are returned only: [`Self::Busy`] (the status
/// line is showing the pending print job) and [`Self::Retired`]. A cleared
/// preview keeps showing its [`Self::Cleared`] reason when a later command
/// finds it [`Self::Unavailable`]. A handle no preview has mounted yet has
/// no status line: its commands return [`Self::Unavailable`] and publish
/// nothing.
#[derive(Clone, Debug)]
pub enum PrintPreviewError {
    /// No accepted pages are available.
    Unavailable,
    /// A native print job is still pending. It owns its accepted PDF bytes.
    Busy,
    /// The receiving widget has been removed.
    Retired,
    /// Page setup requires an owned document source, finite positive paper and
    /// nonnegative margins leaving a positive body rectangle.
    InvalidSetup,
    /// Shared native preparation or PDF encoding failed.
    Document(Rc<RichDocPdfError>),
    /// The application cleared the preview
    /// ([`PrintPreviewHandle::clear`](crate::PrintPreviewHandle::clear)); its
    /// reason, in the application's words, is shown in the status line.
    Cleared(String),
}
impl std::fmt::Display for PrintPreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Shown in the preview's status line: the active locale's words.
        use crate::bundled_i18n::tr;
        match self {
            Self::Unavailable => f.write_str(&tr!("preview-error-unavailable")),
            Self::Busy => f.write_str(&tr!("preview-error-busy")),
            Self::Retired => f.write_str(&tr!("preview-error-retired")),
            Self::InvalidSetup => f.write_str(&tr!("preview-error-invalid-setup")),
            Self::Document(e) => e.fmt(f),
            Self::Cleared(reason) => f.write_str(reason),
        }
    }
}
impl std::error::Error for PrintPreviewError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        if let Self::Document(e) = self {
            Some(&**e)
        } else {
            None
        }
    }
}
/// Two errors are the same when they are the same variant and, for
/// [`PrintPreviewError::Document`], the same shared failure.
impl openapp_signals::MemoEq for PrintPreviewError {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Document(a), Self::Document(b)) => Rc::ptr_eq(a, b),
            (Self::Cleared(a), Self::Cleared(b)) => a == b,
            (a, b) => {
                !matches!(a, Self::Document(_) | Self::Cleared(_))
                    && std::mem::discriminant(a) == std::mem::discriminant(b)
            }
        }
    }
}
impl From<RichDocPdfError> for PrintPreviewError {
    fn from(error: RichDocPdfError) -> Self {
        Self::Document(Rc::new(error))
    }
}
#[derive(Clone)]
struct Document {
    model: RichDocModel,
    style: RichDocPdfStyle,
    embeds: EmbedRendererRegistry,
    objects: Option<Rc<dyn DocObjectRenderer>>,
}
#[derive(Clone)]
struct PrintJob(ReadSignal<PrintOutcome>);
impl std::fmt::Debug for PrintJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PrintJob")
    }
}
struct State {
    alive: Cell<bool>,
    snapshot: Signal<Option<RichDocPdfSnapshot>>,
    page: Signal<usize>,
    setup: Signal<Option<PageSetup>>,
    generation: Signal<u64>,
    document: RefCell<Option<Document>>,
    /// The camera the scene attaches to; a preview given an up-front handle
    /// adopts the handle's ([`PrintPreview::with_handle`]).
    camera: RefCell<SceneViewHandle>,
    /// Bumped when the camera is swapped: the scene is built at construction,
    /// so it rebuilds around the adopted camera.
    camera_epoch: Signal<u64>,
    job: Signal<Option<PrintJob>>,
    outcome: ReadSignal<Option<PrintOutcome>>,
    error: Signal<Option<PrintPreviewError>>,
    service: Rc<dyn PrintService>,
    window: Cell<Option<WindowId>>,
    metadata: RefCell<PdfMetadata>,
    options: Cell<PdfOptions>,
    fonts: Cell<crate::PdfFontPolicy>,
    /// The export event; a preview given an up-front handle adopts the
    /// handle's ([`PrintPreview::with_handle`]).
    exported: RefCell<Rc<crate::lazy_event::LazyEvent<Vec<u8>>>>,
}
/// One preview's own control: the commands and observations of the preview
/// it was built with. [`PrintPreviewHandle`] reaches it through its slot.
#[derive(Clone)]
pub(super) struct Preview {
    state: Rc<State>,
}
impl Preview {
    fn check(&self) -> Result<(), PrintPreviewError> {
        if self.state.alive.get() && self.state.snapshot.is_alive() {
            Ok(())
        } else {
            Err(PrintPreviewError::Retired)
        }
    }
    fn editable(&self) -> Result<(), PrintPreviewError> {
        self.check()?;
        if self.is_printing() {
            Err(PrintPreviewError::Busy)
        } else {
            Ok(())
        }
    }
    /// Whether the receiving view still exists.
    pub fn is_live(&self) -> bool {
        self.check().is_ok()
    }
    /// Current accepted snapshot; never reconstructed from the display camera.
    pub fn snapshot(&self) -> Option<RichDocPdfSnapshot> {
        self.check().ok()?;
        self.state.snapshot.get()
    }
    /// Number of accepted physical pages.
    pub fn page_count(&self) -> usize {
        self.snapshot().map_or(0, |s| s.pages().len())
    }
    /// Select a page. Invalid indices preserve the current page.
    pub fn select_page(&self, page: usize) -> bool {
        if page >= self.page_count() {
            return false;
        }
        self.state.page.set_if_changed(page);
        let camera = self.view_handle();
        if camera.view_mode_signal().peek() == openapp_scene::SceneViewMode::Manual {
            camera.center_content();
        }
        true
    }
    /// Advance without wrapping at the end.
    pub fn next_page(&self) -> bool {
        if !self.is_live() {
            return false;
        }
        self.select_page(self.state.page.peek().saturating_add(1))
    }
    /// Go back without wrapping at the beginning.
    pub fn previous_page(&self) -> bool {
        if !self.is_live() || self.state.page.peek() == 0 {
            return false;
        }
        self.select_page(self.state.page.peek() - 1)
    }
    /// Shared SceneView camera; it owns all pan/zoom/fit state.
    pub fn view_handle(&self) -> SceneViewHandle {
        self.state.camera.borrow().clone()
    }
    /// Fit the current physical page, following later page/viewport changes.
    pub fn fit_page(&self) -> bool {
        self.view_handle().fit_content(16.)
    }
    /// Fit page width, following later page/viewport changes.
    pub fn fit_width(&self) -> bool {
        self.view_handle().fit_width(16.)
    }
    /// 100% means one PDF point per logical pixel, independent of device DPI.
    /// This is an authoring convention, not a claim of calibrated monitor inches.
    pub fn actual_size(&self) -> bool {
        self.view_handle()
            .actual_size(openapp_scene::ScenePixelUnit::Logical)
    }
    /// Whether the current native job is pending.
    pub fn is_printing(&self) -> bool {
        self.is_live()
            && self
                .state
                .job
                .get()
                .is_some_and(|j| j.0.get() == PrintOutcome::Pending)
    }
    /// Encode exactly the accepted preview, independent of current page/zoom.
    /// A failure is retained visibly, as [`Self::export_pdf`]'s is.
    pub fn pdf_bytes(&self) -> Result<Vec<u8>, PrintPreviewError> {
        let result = self.encode();
        match &result {
            Ok(_) => self.state.error.set(None),
            Err(e) => self.report(e),
        }
        result
    }
    fn encode(&self) -> Result<Vec<u8>, PrintPreviewError> {
        self.check()?;
        let snapshot = self.snapshot().ok_or(PrintPreviewError::Unavailable)?;
        if snapshot.pages().is_empty() {
            return Err(PrintPreviewError::Unavailable);
        }
        Ok(snapshot.to_bytes(
            &self.state.metadata.borrow(),
            self.state.options.get(),
            self.state.fonts.get(),
        )?)
    }
    /// Encode and publish bytes through `exported`, retaining any error visibly.
    pub fn export_pdf(&self) -> Result<(), PrintPreviewError> {
        let bytes = self.pdf_bytes()?;
        self.state.exported.borrow().fire(bytes);
        Ok(())
    }
    /// Dispatch one frozen PDF through the existing PrintService. Repeated
    /// requests during Pending return the same job, without opening two dialogs.
    pub fn print(&self) -> Result<ReadSignal<PrintOutcome>, PrintPreviewError> {
        self.check()?;
        if self.is_printing() {
            if let Some(job) = self.state.job.peek() {
                return Ok(job.0);
            }
        }
        let bytes = self.pdf_bytes()?;
        let service = self.state.service.clone();
        let job = service.print_pdf(&bytes, self.state.window.get());
        self.state.error.set(None);
        self.state.job.set(Some(PrintJob(job.clone())));
        Ok(job)
    }
    fn report(&self, error: &PrintPreviewError) {
        if !self.is_live() || matches!(error, PrintPreviewError::Busy | PrintPreviewError::Retired)
        {
            return;
        }
        // A cleared preview already shows why it has no pages, in the
        // application's words: "unavailable" adds nothing and is not shown
        // over them.
        let cleared = matches!(self.state.error.peek(), Some(PrintPreviewError::Cleared(_)));
        if !(cleared && matches!(error, PrintPreviewError::Unavailable)) {
            self.state.error.set(Some(error.clone()));
        }
    }
    /// Replace a frozen source atomically. Removes owned page-setup capability.
    /// Pending native jobs refuse replacement. Empty ranges remain explicitly empty.
    pub fn set_snapshot(&self, snapshot: RichDocPdfSnapshot) -> Result<(), PrintPreviewError> {
        self.editable()?;
        self.state.document.borrow_mut().take();
        self.publish(snapshot, None);
        Ok(())
    }
    /// Clear unavailable/stale content and prevent export/printing until
    /// replaced. `reason` is the application's own words for the reader
    /// (e.g. "The source document closed"); it is published as
    /// [`PrintPreviewError::Cleared`] and shown in the status line.
    pub fn clear(&self, reason: impl Into<String>) -> Result<(), PrintPreviewError> {
        self.editable()?;
        self.state.document.borrow_mut().take();
        self.state.snapshot.set(None);
        self.state.setup.set(None);
        self.state.job.set(None);
        self.state.page.set_if_changed(0);
        self.state
            .error
            .set(Some(PrintPreviewError::Cleared(reason.into())));
        self.state.generation.update(|g| *g = g.wrapping_add(1));
        Ok(())
    }
    fn publish(&self, snapshot: RichDocPdfSnapshot, setup: Option<PageSetup>) {
        let page = self
            .state
            .page
            .peek()
            .min(snapshot.pages().len().saturating_sub(1));
        {
            self.state.job.set(None);
            self.state.snapshot.set(Some(snapshot));
            self.state.setup.set(setup);
            self.state.page.set_if_changed(page);
            self.state.error.set(None);
            self.state.generation.update(|g| *g = g.wrapping_add(1));
        }
    }
    /// Prepare a replacement through RichDocPdfSnapshot, then publish all pages
    /// atomically. Failure retains the previous accepted document and pages.
    /// This edits a private print copy, never the live editor or its Undo history.
    pub fn set_page_setup(&self, setup: PageSetup) -> Result<(), PrintPreviewError> {
        let result = self.apply_page_setup(setup);
        if let Err(error) = &result {
            self.report(error);
        }
        result
    }
    fn apply_page_setup(&self, setup: PageSetup) -> Result<(), PrintPreviewError> {
        self.editable()?;
        setup::validate(&setup)?;
        let mut document = self
            .state
            .document
            .borrow()
            .clone()
            .ok_or(PrintPreviewError::InvalidSetup)?;
        if !document.model.set_page_setup(setup) {
            return Err(PrintPreviewError::InvalidSetup);
        }
        let accepted = document.model.page_setup();
        let scale = self.snapshot().map_or(1., |s| s.points_per_unit());
        let result = RichDocPdfSnapshot::prepare(
            &document.model,
            document.style.clone(),
            &document.embeds,
            document.objects.clone(),
        )
        .and_then(|snapshot| snapshot.with_points_per_unit(scale));
        match result {
            Ok(snapshot) => {
                *self.state.document.borrow_mut() = Some(document);
                self.publish(snapshot, Some(accepted));
                Ok(())
            }
            Err(e) => {
                let e = PrintPreviewError::from(e);
                self.report(&e);
                Err(e)
            }
        }
    }
}

/// Retained preview commands. Page indices are zero-based. Clones are the
/// same handle.
///
/// Create one up front with [`PrintPreviewHandle::new`] and give it to a
/// preview with [`PrintPreview::with_handle`], or take one from a built
/// preview with [`PrintPreview::handle`].
///
/// - **Before** a preview given this handle mounts, it is inert: commands
///   refuse (`false`, or [`PrintPreviewError::Unavailable`]), reads give no
///   pages (page 0, no snapshot, no setup, no job, no error).
///   [`Self::view_handle`] and [`Self::exported`] are already the camera and
///   event the preview will use.
/// - **On a rebuild**, the new preview given the same handle attaches when it
///   mounts; signals taken before the first attach follow it.
/// - **After teardown**, commands refuse with [`PrintPreviewError::Retired`];
///   native print outcomes remain service-owned.
///
/// The `*_signal()` accessors mint nothing per call: while a preview is
/// attached they return that preview's own signals; before the first attach
/// they return one cached signal per accessor that follows the attach. A
/// signal taken while attached belongs to that preview: after a rebuild, take
/// it again.
#[derive(Clone, Default)]
pub struct PrintPreviewHandle {
    slot: openapp_widget::__private::HandleSlot<State>,
    camera: SceneViewHandle,
    exported: Rc<crate::lazy_event::LazyEvent<Vec<u8>>>,
}
impl PrintPreviewHandle {
    /// A handle with no preview yet: inert until a preview given it with
    /// [`PrintPreview::with_handle`] mounts.
    pub fn new() -> Self {
        Self::default()
    }
    fn control(&self) -> Option<Preview> {
        self.slot.current().map(|state| Preview { state })
    }
    /// Whether an attached preview still exists.
    pub fn is_live(&self) -> bool {
        self.control().is_some_and(|c| c.is_live())
    }
    /// Current page observation.
    pub fn page_signal(&self) -> ReadSignal<usize> {
        self.slot.signal("page", |s| s.page.read_only(), || 0)
    }
    /// Current accepted snapshot; never reconstructed from the display camera.
    pub fn snapshot(&self) -> Option<RichDocPdfSnapshot> {
        self.control()?.snapshot()
    }
    /// Number of accepted physical pages.
    pub fn page_count(&self) -> usize {
        self.control().map_or(0, |c| c.page_count())
    }
    /// Select a page. Invalid indices preserve the current page.
    pub fn select_page(&self, page: usize) -> bool {
        self.control().is_some_and(|c| c.select_page(page))
    }
    /// Advance without wrapping at the end.
    pub fn next_page(&self) -> bool {
        self.control().is_some_and(|c| c.next_page())
    }
    /// Go back without wrapping at the beginning.
    pub fn previous_page(&self) -> bool {
        self.control().is_some_and(|c| c.previous_page())
    }
    /// The SceneView camera; it owns all pan/zoom/fit state. The same before
    /// mount, while mounted and across a rebuild given this handle.
    pub fn view_handle(&self) -> SceneViewHandle {
        self.camera.clone()
    }
    /// Fit the current physical page, following later page/viewport changes.
    pub fn fit_page(&self) -> bool {
        self.camera.fit_content(16.)
    }
    /// Fit page width, following later page/viewport changes.
    pub fn fit_width(&self) -> bool {
        self.camera.fit_width(16.)
    }
    /// 100% means one PDF point per logical pixel, independent of device DPI.
    /// This is an authoring convention, not a claim of calibrated monitor inches.
    pub fn actual_size(&self) -> bool {
        self.camera
            .actual_size(openapp_scene::ScenePixelUnit::Logical)
    }
    /// Existing native per-job outcome, including Pending, Cancelled and Failed.
    pub fn print_job_signal(&self) -> ReadSignal<Option<PrintOutcome>> {
        self.slot
            .signal("print-job", |s| s.outcome.clone(), || None)
    }
    /// Whether the current native job is pending.
    pub fn is_printing(&self) -> bool {
        self.control().is_some_and(|c| c.is_printing())
    }
    /// The last command's refusal or failure, also shown in the status line;
    /// `None` once a later command succeeds. [`PrintPreviewError::Busy`] and
    /// `Retired` refusals are returned by their command and never published
    /// here. Native job failures are carried by [`Self::print_job_signal`].
    pub fn error_signal(&self) -> ReadSignal<Option<PrintPreviewError>> {
        self.slot.signal("error", |s| s.error.read_only(), || None)
    }
    /// Exported PDF bytes. The host owns destination selection and persistence.
    /// A successful encode is not reported as a saved file. The same event
    /// before mount, while mounted and across a rebuild.
    pub fn exported(&self) -> Event<Vec<u8>> {
        self.exported.get()
    }
    /// Encode exactly the accepted preview, independent of current page/zoom.
    /// A failure is retained visibly, as [`Self::export_pdf`]'s is.
    pub fn pdf_bytes(&self) -> Result<Vec<u8>, PrintPreviewError> {
        self.control()
            .ok_or(PrintPreviewError::Unavailable)?
            .pdf_bytes()
    }
    /// Encode and publish bytes through `exported`, retaining any error visibly.
    pub fn export_pdf(&self) -> Result<(), PrintPreviewError> {
        self.control()
            .ok_or(PrintPreviewError::Unavailable)?
            .export_pdf()
    }
    /// Dispatch one frozen PDF through the existing PrintService. Repeated
    /// requests during Pending return the same job, without opening two dialogs.
    pub fn print(&self) -> Result<ReadSignal<PrintOutcome>, PrintPreviewError> {
        self.control()
            .ok_or(PrintPreviewError::Unavailable)?
            .print()
    }
    /// Replace a frozen source atomically. Removes owned page-setup capability.
    /// Pending native jobs refuse replacement. Empty ranges remain explicitly empty.
    /// The only refusals are [`PrintPreviewError::Busy`] (a print job is
    /// pending), `Retired` and, before mount, `Unavailable`: none of them is
    /// shown in the status line or published on [`Self::error_signal`], so
    /// read the result.
    pub fn set_snapshot(&self, snapshot: RichDocPdfSnapshot) -> Result<(), PrintPreviewError> {
        self.control()
            .ok_or(PrintPreviewError::Unavailable)?
            .set_snapshot(snapshot)
    }
    /// Clear unavailable/stale content and prevent export/printing until
    /// replaced. `reason` is the application's own words for the reader
    /// (e.g. "The source document closed"); it is published as
    /// [`PrintPreviewError::Cleared`] and shown in the status line.
    /// A refused clear (a print job is pending, the preview is gone or not
    /// mounted yet) is returned only: nothing is shown or published for it.
    pub fn clear(&self, reason: impl Into<String>) -> Result<(), PrintPreviewError> {
        self.control()
            .ok_or(PrintPreviewError::Unavailable)?
            .clear(reason)
    }
    /// Accepted native setup for owned-document previews; frozen-only sources
    /// have none. Section-specific page setups remain owned by the document.
    pub fn page_setup_signal(&self) -> ReadSignal<Option<PageSetup>> {
        self.slot
            .signal("page-setup", |s| s.setup.read_only(), || None)
    }
    /// Prepare a replacement through RichDocPdfSnapshot, then publish all pages
    /// atomically. Failure retains the previous accepted document and pages.
    /// This edits a private print copy, never the live editor or its Undo history.
    pub fn set_page_setup(&self, setup: PageSetup) -> Result<(), PrintPreviewError> {
        self.control()
            .ok_or(PrintPreviewError::Unavailable)?
            .set_page_setup(setup)
    }
}

/// Print preview composed from native controls, the shared page presenter and
/// SceneView. Requires the `pdf` feature for physical output. It does not own a
/// paginator, PDF renderer, file dialog or platform printing implementation.
///
/// # Keyboard
///
/// With the focus on the page canvas, Page Up and Page Down go to the
/// previous and the next page. Every other key is the canvas's own, a
/// [`SceneView`](openapp_scene::SceneView) with its viewing keys: the arrows
/// pan, `+` and `-` zoom, Home fits the page. Home and End do not go to the
/// first and the last page; the toolbar's page field and the thumbnails do.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct PrintPreview {
    body: crate::Column,
    preview: Preview,
    /// The up-front handle ([`Self::with_handle`]) this preview attaches to
    /// when it mounts.
    attach: Option<PrintPreviewHandle>,
    _observe: openapp_signals::EffectHandle,
}
impl PrintPreview {
    /// View an already accepted immutable physical document; Print hands its
    /// PDF to the application's `service`.
    pub fn new(snapshot: RichDocPdfSnapshot, service: Rc<dyn PrintService>) -> Self {
        Self::build(snapshot, None, service)
    }
    /// The common case: preview `model` with the default export style
    /// ([`RichDocPdfStyle::default`]), the default embed renderers and no
    /// object renderer; Print hands its PDF to the application's `service`
    /// (`Rc::new(PlatformPrintService::new())` for the host printer). Use
    /// [`Self::from_document`] for an app-specific style or renderers.
    ///
    /// # Errors
    /// The document could not be prepared into pages.
    // AP#11-DEFERRED: the common-case door (theme-default style, no embeds or object renderer); the shipped print-preview example styles its pages (page numbers, block gap), so it builds through from_document and the framework has no call site. Intended consumer = an app previewing a document with the default look; pinned by examples/print-preview/tests/misc/defaults.rs.
    pub fn for_document(
        model: &RichDocModel,
        service: Rc<dyn PrintService>,
    ) -> Result<Self, RichDocPdfError> {
        Self::from_document(
            model,
            RichDocPdfStyle::default(),
            &EmbedRendererRegistry::default(),
            None,
            service,
        )
    }
    /// Capture an owned print copy and enable staged paper/margin setup.
    /// Subsequent source/editor changes require explicitly creating a new preview.
    pub fn from_document(
        model: &RichDocModel,
        style: RichDocPdfStyle,
        embeds: &EmbedRendererRegistry,
        objects: Option<Rc<dyn DocObjectRenderer>>,
        service: Rc<dyn PrintService>,
    ) -> Result<Self, RichDocPdfError> {
        let snapshot = RichDocPdfSnapshot::prepare(model, style.clone(), embeds, objects.clone())?;
        Ok(Self::build(
            snapshot,
            Some(Document {
                model: model.clone(),
                style,
                embeds: embeds.clone(),
                objects,
            }),
            service,
        ))
    }
    fn build(
        snapshot: RichDocPdfSnapshot,
        document: Option<Document>,
        service: Rc<dyn PrintService>,
    ) -> Self {
        let setup = document.as_ref().map(|d| d.model.page_setup());
        let job = Signal::new_shared_payload(None::<PrintJob>);
        let source = job.clone();
        let outcome = openapp_signals::derived_with_eq(
            |a, b| a == b,
            move || source.get().map(|job| job.0.get()),
        );
        let preview = Preview {
            state: Rc::new(State {
                alive: Cell::new(true),
                snapshot: Signal::new_shared_payload(Some(snapshot)),
                page: Signal::new(0),
                setup: Signal::new(setup),
                generation: Signal::new(0),
                document: RefCell::new(document),
                camera: RefCell::new(SceneViewHandle::new()),
                camera_epoch: Signal::new(0),
                job,
                outcome,
                error: Signal::new_shared_payload(None),
                service,
                window: Cell::new(None),
                metadata: RefCell::new(PdfMetadata::default()),
                options: Cell::new(PdfOptions::default()),
                fonts: Cell::new(crate::PdfFontPolicy::RejectUnresolved),
                exported: RefCell::new(Rc::new(crate::lazy_event::LazyEvent::new())),
            }),
        };
        let (body, observe) = view::build(preview.clone());
        Self {
            body,
            preview,
            attach: None,
            _observe: observe,
        }
    }
    /// A [`PrintPreviewHandle`] attached to this preview now. Call before
    /// moving the widget into its parent. For a handle that must exist before
    /// the preview (or outlive a rebuild), use [`Self::with_handle`].
    pub fn handle(&self) -> PrintPreviewHandle {
        PrintPreviewHandle {
            slot: openapp_widget::__private::HandleSlot::attached(self.preview.state.clone()),
            camera: self.preview.view_handle(),
            exported: self.preview.state.exported.borrow().clone(),
        }
    }
    /// Attach `handle` to this preview when it mounts. The preview adopts the
    /// handle's camera and export event now, so
    /// [`PrintPreviewHandle::view_handle`] and [`PrintPreviewHandle::exported`]
    /// are the same before mount, while mounted and across a rebuild given the
    /// same handle.
    pub fn with_handle(mut self, handle: &PrintPreviewHandle) -> Self {
        let state = &self.preview.state;
        *state.exported.borrow_mut() = handle.exported.clone();
        *state.camera.borrow_mut() = handle.camera.clone();
        state.camera_epoch.update(|e| *e = e.wrapping_add(1));
        self.attach = Some(handle.clone());
        self
    }
    /// The window the print dialog belongs to, passed to
    /// [`PrintService::print_pdf`]. Only the Linux print portal uses it (the
    /// dialog is parented to that window); macOS and Windows present a
    /// standalone modal panel either way.
    pub fn window(self, window: WindowId) -> Self {
        self.preview.state.window.set(Some(window));
        self
    }
    /// PDF information dictionary, independent of preview appearance.
    pub fn metadata(self, metadata: PdfMetadata) -> Self {
        *self.preview.state.metadata.borrow_mut() = metadata;
        self
    }
    /// PDF writer options and explicit unresolved-font policy.
    pub fn pdf_options(self, options: PdfOptions, fonts: crate::PdfFontPolicy) -> Self {
        self.preview.state.options.set(options);
        self.preview.state.fonts.set(fonts);
        self
    }
    /// Apply authored-unit to physical-point conversion without preparing again.
    pub fn points_per_unit(self, scale: f32) -> Result<Self, RichDocPdfError> {
        if let Some(snapshot) = self.preview.state.snapshot.peek() {
            self.preview
                .state
                .snapshot
                .set(Some(snapshot.with_points_per_unit(scale)?));
        }
        Ok(self)
    }
}
impl PrintPreview {
    /// Attach the up-front handle, if any (called when the preview mounts).
    pub(super) fn attach_handle(&self) {
        if let Some(handle) = &self.attach {
            handle.slot.attach(self.preview.state.clone());
        }
    }
}
impl Drop for PrintPreview {
    fn drop(&mut self) {
        self.preview.state.alive.set(false);
    }
}
/// View an existing prepared PDF document using the shared native page presenter.
///
/// The same widget as [`PrintPreview::new`](crate::PrintPreview::new); Print hands the PDF to the application's print service.
pub fn print_preview(snapshot: RichDocPdfSnapshot, service: Rc<dyn PrintService>) -> PrintPreview {
    PrintPreview::new(snapshot, service)
}
