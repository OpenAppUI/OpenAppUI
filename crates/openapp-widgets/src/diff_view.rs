//! Read-only comparison composed from CodeArea and the shared line diff engine.
use crate::{button, code_area_shared, column, row, text, CodeAreaHandle, Column};
use openapp_signals::{EffectHandle, MaybeSignal, ReadSignal, Signal};
use openapp_text::{
    Decoration, DecorationKind, DiffComparison, DiffError, DiffOptions, SharedTextModel, TextModel,
};
use openapp_widget::{Accessible, Renderable, Sizable, Widget};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

/// Which read-only presentation is shown.
///
/// `SideBySide` shows the two documents in linked panes and `Unified` one merged document; set with [`DiffViewHandle::set_presentation`](crate::DiffViewHandle::set_presentation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffPresentation {
    /// Aligned original and modified editors.
    #[default]
    SideBySide,
    /// Unified text with explicit +/- change markers.
    Unified,
}
impl openapp_signals::ReflexiveEq for DiffPresentation {}
/// Published comparison state, updated through the normal signal flush.
///
/// `Ready` carries the comparison and the other variants say why there is none; read it from [`DiffViewHandle::state_signal`](crate::DiffViewHandle::state_signal).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffState {
    /// A cancellable comparison is running.
    Pending,
    /// A comparison of both current sources.
    Ready(Arc<DiffComparison>),
    /// An explicit resource or computation failure.
    Failed(DiffError),
    /// A large comparison requires a driving executor.
    ExecutorRequired,
    /// The user cancelled this comparison.
    Cancelled,
}
openapp_geo::reflexive_eq!(DiffState);
struct State<L: TextModel + 'static, R: TextModel + 'static> {
    left: SharedTextModel<L>,
    right: SharedTextModel<R>,
    options: Signal<DiffOptions>,
    comparison: Signal<DiffState>,
    active: Signal<Option<usize>>,
    presentation: Signal<DiffPresentation>,
    unified: SharedTextModel<openapp_text::GapBuffer>,
    left_decorations: Signal<Vec<Decoration>>,
    right_decorations: Signal<Vec<Decoration>>,
    accepted: Cell<Option<(u64, u64)>>,
    refresh: Signal<u64>,
    job: RefCell<Option<openapp_async::CancelHandle>>,
    request: Cell<u64>,
    left_view: CodeAreaHandle<L>,
    right_view: CodeAreaHandle<R>,
    unified_view: CodeAreaHandle<openapp_text::GapBuffer>,
}
impl<L: TextModel + 'static, R: TextModel + 'static> State<L, R> {
    fn invalidate(&self) {
        self.accepted.set(None);
        self.comparison.set(DiffState::Pending);
        self.active.set_if_changed(None);
        self.left_decorations.set(Vec::new());
        self.right_decorations.set(Vec::new());
        self.unified.replace_model(openapp_text::GapBuffer::new());
    }
    fn publish(&self, result: Result<DiffComparison, DiffError>) {
        match result {
            Ok(result) => {
                self.accepted
                    .set(Some((self.left.revision(), self.right.revision())));
                use openapp_style::{ColorRole, ThemeColor};
                let decorations = |original: bool| {
                    result
                        .hunks
                        .iter()
                        .map(|h| {
                            Decoration::new(
                                if original {
                                    h.original_bytes.clone()
                                } else {
                                    h.modified_bytes.clone()
                                },
                                DecorationKind::Background(ThemeColor::RoleAlpha(
                                    if original {
                                        ColorRole::Error
                                    } else {
                                        ColorRole::Success
                                    },
                                    0x30,
                                )),
                            )
                        })
                        .collect()
                };
                self.left_decorations.set(decorations(true));
                self.right_decorations.set(decorations(false));
                self.unified
                    .replace_model(openapp_text::GapBuffer::from(result.unified.clone()));
                self.comparison.set(DiffState::Ready(Arc::new(result)));
            }
            Err(error) => self.comparison.set(DiffState::Failed(error)),
        }
    }
}
/// The shared comparison state a [`DiffViewHandle`] drives once attached.
pub(crate) struct DiffControl<L: TextModel + 'static, R: TextModel + 'static> {
    state: Rc<State<L, R>>,
}
impl<L: TextModel + 'static, R: TextModel + 'static> Clone for DiffControl<L, R> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> DiffControl<L, R> {
    /// State of the latest requested source revisions.
    pub fn state_signal(&self) -> ReadSignal<DiffState> {
        self.state.comparison.read_only()
    }
    /// Current selected change, as a zero-based hunk index.
    pub fn active_hunk_signal(&self) -> ReadSignal<Option<usize>> {
        self.state.active.read_only()
    }
    /// Replace comparison policy and recompute through the existing source effect.
    pub fn set_options(&self, options: DiffOptions) {
        self.state.options.set_if_changed(options);
    }
    /// Switch presentations without rebuilding or replacing the source documents.
    pub fn set_presentation(&self, presentation: DiffPresentation) {
        self.state.presentation.set_if_changed(presentation);
    }
    /// Request a new comparison, for example after installing an executor.
    pub fn refresh(&self) {
        self.state.refresh.update(|n| *n = n.wrapping_add(1));
    }
    /// Cancel worker and reject any late completion.
    pub fn cancel(&self) {
        self.state
            .request
            .set(self.state.request.get().wrapping_add(1));
        self.state.job.borrow_mut().take();
        self.state.invalidate();
        self.state.comparison.set(DiffState::Cancelled);
    }
    /// Select and reveal a hunk using the existing editors' byte/line APIs.
    pub fn select_hunk(&self, index: usize) -> bool {
        if self.state.accepted.get()
            != Some((self.state.left.revision(), self.state.right.revision()))
        {
            return false;
        }
        let DiffState::Ready(comparison) = self.state.comparison.peek() else {
            return false;
        };
        let Some(hunk) = comparison.hunks.get(index) else {
            return false;
        };
        self.state.active.set_if_changed(Some(index));
        self.state.left_view.select(hunk.original_bytes.clone());
        self.state.right_view.select(hunk.modified_bytes.clone());
        self.state.left_view.scroll_to_visual_row(hunk.rows.start);
        self.state.right_view.scroll_to_visual_row(hunk.rows.start);
        self.state.unified_view.select(hunk.unified_bytes.clone());
        let unified = &comparison.unified;
        let line =
            openapp_text::LineIndex::from_text(unified).line_of_byte(hunk.unified_bytes.start);
        self.state.unified_view.scroll_to_line(line);
        true
    }
    /// Reveal the next change, wrapping after the last.
    pub fn next_hunk(&self) -> bool {
        let DiffState::Ready(c) = self.state.comparison.peek() else {
            return false;
        };
        if c.hunks.is_empty() {
            return false;
        }
        self.select_hunk(
            self.state
                .active
                .peek()
                .map_or(0, |i| (i + 1) % c.hunks.len()),
        )
    }
    /// Reveal the previous change, wrapping before the first.
    pub fn previous_hunk(&self) -> bool {
        let DiffState::Ready(c) = self.state.comparison.peek() else {
            return false;
        };
        if c.hunks.is_empty() {
            return false;
        }
        self.select_hunk(self.state.active.peek().map_or(c.hunks.len() - 1, |i| {
            if i == 0 {
                c.hunks.len() - 1
            } else {
                i - 1
            }
        }))
    }
    /// Original editor handle, retaining CodeArea's application-command semantics.
    pub fn original_editor(&self) -> CodeAreaHandle<L> {
        self.state.left_view.clone()
    }
    /// Modified editor handle; selection/copy remain native editor operations.
    pub fn modified_editor(&self) -> CodeAreaHandle<R> {
        self.state.right_view.clone()
    }
}
/// A read-only comparison using native editor children and source owners.
/// Sources can still be changed by application commands through SharedTextModel.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct DiffView<L: TextModel + 'static, R: TextModel + 'static> {
    body: Column,
    summary: MaybeSignal<String>,
    state: Rc<State<L, R>>,
    /// The up-front handle this view attaches to when it mounts.
    handle: Option<DiffViewHandle<L, R>>,
    _observe: EffectHandle,
    _scroll: openapp_widget::VerticalScrollLink,
}
impl<L: TextModel + 'static, R: TextModel + 'static> DiffView<L, R> {
    /// Build in an ordinary widget construction session. Small inputs use the
    /// same bounded engine directly; larger inputs use the installed executor.
    /// Without a driving executor, large inputs report ExecutorRequired.
    pub fn new(left: SharedTextModel<L>, right: SharedTextModel<R>) -> Self {
        let comparison = Signal::new(DiffState::Pending);
        let accepted = Cell::new(None);
        let left_projection = comparison.clone();
        let right_projection = comparison.clone();
        let left_decorations = Signal::new(Vec::new());
        let right_decorations = Signal::new(Vec::new());
        let left_editor = code_area_shared(left.clone())
            .read_only(true)
            .accessibility_label(MaybeSignal::computed(|| {
                crate::bundled_i18n::tr!("diff-original").into_owned()
            }))
            .line_projection(MaybeSignal::computed(move || match left_projection.get() {
                DiffState::Ready(c) => c.original_projection.clone(),
                _ => openapp_text::LineProjection::identity(),
            }))
            .decorations(left_decorations.clone());
        let right_editor = code_area_shared(right.clone())
            .read_only(true)
            .accessibility_label(MaybeSignal::computed(|| {
                crate::bundled_i18n::tr!("diff-modified").into_owned()
            }))
            .line_projection(MaybeSignal::computed(move || {
                match right_projection.get() {
                    DiffState::Ready(c) => c.modified_projection.clone(),
                    _ => openapp_text::LineProjection::identity(),
                }
            }))
            .decorations(right_decorations.clone());
        let left_view = left_editor.handle();
        let right_view = right_editor.handle();
        let scroll = left_view
            .controller()
            .link_vertical(&right_view.controller());
        let unified = SharedTextModel::new(openapp_text::GapBuffer::new());
        let unified_editor = code_area_shared(unified.clone())
            .read_only(true)
            .accessibility_label(MaybeSignal::computed(|| {
                crate::bundled_i18n::tr!("diff-unified").into_owned()
            }));
        let unified_view = unified_editor.handle();
        let state = Rc::new(State {
            left,
            right,
            options: Signal::new(DiffOptions::default()),
            comparison,
            active: Signal::new(None),
            presentation: Signal::new(DiffPresentation::SideBySide),
            unified,
            left_decorations,
            right_decorations,
            accepted,
            refresh: Signal::new(0),
            job: RefCell::new(None),
            request: Cell::new(0),
            left_view,
            right_view,
            unified_view,
        });
        let weak = Rc::downgrade(&state);
        let observe = openapp_signals::guarded_root_effect(move || {
            let Some(state) = weak.upgrade() else { return };
            let lrev = state.left.revision_signal().get();
            let rrev = state.right.revision_signal().get();
            let options = state.options.get();
            let _ = state.refresh.get();
            state.job.borrow_mut().take();
            state.request.set(state.request.get().wrapping_add(1));
            let request = state.request.get();
            state.invalidate();
            let size = state
                .left
                .borrow_untracked()
                .len()
                .0
                .saturating_add(state.right.borrow_untracked().len().0);
            if size > options.max_bytes {
                state.publish(Err(DiffError::InputTooLarge));
                return;
            }
            if size > 64 * 1024 && !openapp_async::local_tasks_supported() {
                state.comparison.set(DiffState::ExecutorRequired);
                return;
            }
            let left = state.left.text_view().with(str::to_owned);
            let right = state.right.text_view().with(str::to_owned);
            if size <= 64 * 1024 {
                state.publish(openapp_text::compare_lines(
                    &left,
                    &right,
                    &options,
                    &|| false,
                ));
                return;
            }
            let completion = Rc::downgrade(&state);
            let expected_options = options.clone();
            let task = openapp_async::spawn_local(async move {
                let result = openapp_async::unblock_cancellable(move |cancel| {
                    openapp_text::compare_lines(&left, &right, &options, &|| cancel.is_cancelled())
                })
                .await;
                if let Some(state) = completion.upgrade() {
                    if state.request.get() == request
                        && state.left.revision() == lrev
                        && state.right.revision() == rrev
                        && state.options.peek() == expected_options
                    {
                        state.publish(result);
                    }
                }
            })
            .cancel_on_drop();
            *state.job.borrow_mut() = Some(task);
        });
        let handle = DiffControl {
            state: state.clone(),
        };
        let previous_state = state.comparison.clone();
        let previous = button(MaybeSignal::computed(|| {
            crate::bundled_i18n::tr!("diff-previous").into_owned()
        }));
        let previous = previous.disabled(MaybeSignal::computed(
            move || !matches!(previous_state.get(),DiffState::Ready(c)if !c.hunks.is_empty()),
        ));
        let h = handle.clone();
        previous.clicked().listen(move |_| {
            h.previous_hunk();
        });
        let next_state = state.comparison.clone();
        let next = button(MaybeSignal::computed(|| {
            crate::bundled_i18n::tr!("diff-next").into_owned()
        }));
        let next = next.disabled(MaybeSignal::computed(
            move || !matches!(next_state.get(),DiffState::Ready(c)if !c.hunks.is_empty()),
        ));
        let h = handle.clone();
        next.clicked().listen(move |_| {
            h.next_hunk();
        });
        let cancel_state = state.comparison.clone();
        let cancel = button(MaybeSignal::computed(|| {
            crate::bundled_i18n::tr!("diff-cancel").into_owned()
        }));
        let cancel = cancel.disabled(MaybeSignal::computed(move || {
            !matches!(cancel_state.get(), DiffState::Pending)
        }));
        let h = handle.clone();
        cancel.clicked().listen(move |_| h.cancel());
        let summary_state = state.clone();
        let summary = MaybeSignal::computed(move || match summary_state.comparison.get() {
            DiffState::Pending => crate::bundled_i18n::tr!("diff-pending").into_owned(),
            DiffState::ExecutorRequired => {
                crate::bundled_i18n::tr!("diff-executor-required").into_owned()
            }
            DiffState::Cancelled | DiffState::Failed(DiffError::Cancelled) => {
                crate::bundled_i18n::tr!("diff-cancelled").into_owned()
            }
            DiffState::Failed(DiffError::InputTooLarge) => {
                crate::bundled_i18n::tr!("diff-size-limit").into_owned()
            }
            DiffState::Failed(DiffError::WorkLimit) => {
                crate::bundled_i18n::tr!("diff-work-limit").into_owned()
            }
            DiffState::Ready(c) => {
                if let Some((i, h)) = summary_state
                    .active
                    .get()
                    .and_then(|i| c.hunks.get(i).map(|h| (i, h)))
                {
                    crate::bundled_i18n::tr!(
                        "diff-hunk-summary",
                        current = (i + 1) as u64,
                        total = c.hunks.len() as u64,
                        original = range_label(&h.original),
                        modified = range_label(&h.modified)
                    )
                    .into_owned()
                } else {
                    crate::bundled_i18n::tr!("diff-change-count", count = c.hunks.len() as u64)
                        .into_owned()
                }
            }
        });
        // TabPanel retains both page subtrees and owns visibility, focus and
        // accessibility participation through the existing mounted mapping path.
        let tabs = crate::tab_panel(state.presentation.clone())
            .tab(
                DiffPresentation::SideBySide,
                MaybeSignal::computed(|| {
                    crate::bundled_i18n::tr!("diff-side-by-side").into_owned()
                }),
                row()
                    .child(left_editor.fill())
                    .child(right_editor.fill())
                    .fill(),
            )
            .tab(
                DiffPresentation::Unified,
                MaybeSignal::computed(|| crate::bundled_i18n::tr!("diff-unified").into_owned()),
                unified_editor.fill(),
            )
            .fill();
        let body = column()
            .fill()
            .child(row().child(previous).child(next).child(cancel))
            .child(text(summary.clone()).selectable(true))
            .child(tabs);
        Self {
            body,
            summary,
            state,
            handle: None,
            _observe: observe,
            _scroll: scroll,
        }
    }
    /// A [`DiffViewHandle`] attached to this view now: observation, policies
    /// and navigation without writable state. For a handle that must exist
    /// before the view (or outlive a rebuild), use [`Self::with_handle`].
    pub fn handle(&self) -> DiffViewHandle<L, R> {
        DiffViewHandle {
            slot: openapp_widget::__private::HandleSlot::attached(Rc::new(DiffControl {
                state: self.state.clone(),
            })),
        }
    }
    /// Attach `handle` to this view when it mounts (see [`DiffViewHandle`]
    /// for the before/after-mount contract).
    pub fn with_handle(mut self, handle: &DiffViewHandle<L, R>) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

/// Retained read-only observation and navigation for a comparison view.
///
/// Create one up front with [`DiffViewHandle::new`] and give it to a view with
/// [`DiffView::with_handle`](crate::DiffView::with_handle), or take one from a
/// built view with [`DiffView::handle`](crate::DiffView::handle).
///
/// - **Before** a view given this handle mounts, it is inert: commands do
///   nothing (navigation returns `false`), the state reads
///   [`DiffState::Pending`] with no active hunk, and the editor handles are
///   unattached [`CodeAreaHandle`]s.
/// - **On a rebuild**, the new view given the same handle attaches when it
///   mounts: commands reach it, and signals taken before the first attach
///   follow it.
/// - **After unmount**, the handle keeps the last view's state; nothing it
///   does reaches the live tree.
///
/// The `*_signal()` accessors are cheap and safe to call anywhere, a computed
/// closure included, and mint nothing per call: while a widget is attached
/// they return that widget's own signals (read immediately); before the first
/// attach they return one cached signal per accessor that follows the attach.
/// A signal taken while attached belongs to that widget: after a rebuild,
/// take it again.
pub struct DiffViewHandle<L: TextModel + 'static, R: TextModel + 'static> {
    slot: openapp_widget::__private::HandleSlot<DiffControl<L, R>>,
}
impl<L: TextModel + 'static, R: TextModel + 'static> Clone for DiffViewHandle<L, R> {
    fn clone(&self) -> Self {
        Self {
            slot: self.slot.clone(),
        }
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> Default for DiffViewHandle<L, R> {
    fn default() -> Self {
        Self::new()
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> DiffViewHandle<L, R> {
    /// A handle with no view yet: inert until a view given it with
    /// [`DiffView::with_handle`](crate::DiffView::with_handle) mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
        }
    }
    fn control(&self) -> Option<Rc<DiffControl<L, R>>> {
        self.slot.current()
    }
    /// State of the latest requested source revisions.
    pub fn state_signal(&self) -> ReadSignal<DiffState> {
        self.slot
            .signal("state", |c| c.state_signal(), || DiffState::Pending)
    }
    /// Current selected change, as a zero-based hunk index.
    pub fn active_hunk_signal(&self) -> ReadSignal<Option<usize>> {
        self.slot
            .signal("active-hunk", |c| c.active_hunk_signal(), || None)
    }
    /// Replace comparison policy and recompute through the existing source effect.
    pub fn set_options(&self, options: DiffOptions) {
        if let Some(c) = self.control() {
            c.set_options(options);
        }
    }
    /// Switch presentations without rebuilding or replacing the source documents.
    pub fn set_presentation(&self, presentation: DiffPresentation) {
        if let Some(c) = self.control() {
            c.set_presentation(presentation);
        }
    }
    /// Request a new comparison, for example after installing an executor.
    pub fn refresh(&self) {
        if let Some(c) = self.control() {
            c.refresh();
        }
    }
    /// Cancel worker and reject any late completion.
    pub fn cancel(&self) {
        if let Some(c) = self.control() {
            c.cancel();
        }
    }
    /// Select and reveal a hunk using the existing editors' byte/line APIs.
    pub fn select_hunk(&self, index: usize) -> bool {
        self.control().is_some_and(|c| c.select_hunk(index))
    }
    /// Reveal the next change, wrapping after the last.
    pub fn next_hunk(&self) -> bool {
        self.control().is_some_and(|c| c.next_hunk())
    }
    /// Reveal the previous change, wrapping before the first.
    pub fn previous_hunk(&self) -> bool {
        self.control().is_some_and(|c| c.previous_hunk())
    }
    /// Original editor handle, retaining CodeArea's application-command semantics.
    pub fn original_editor(&self) -> CodeAreaHandle<L> {
        self.control()
            .map_or_else(CodeAreaHandle::new, |c| c.original_editor())
    }
    /// Modified editor handle; selection/copy remain native editor operations.
    pub fn modified_editor(&self) -> CodeAreaHandle<R> {
        self.control()
            .map_or_else(CodeAreaHandle::new, |c| c.modified_editor())
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> Renderable for DiffView<L, R> {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(ctx, bounds)
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> Widget for DiffView<L, R> {
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(ctx, bounds);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.body.forget_child(id);
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        self.body.disabled_source()
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Generic)
                .with_name(Some(self.summary.get()))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_live_region(Some(openapp_a11y::AxLiveRegion::Polite)),
                ),
        )
    }
    fn type_name(&self) -> &'static str {
        "DiffView"
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        Widget::children(&self.body, out)
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.body.register_children(arena)
    }
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        if let Some(handle) = &self.handle {
            handle.slot.attach(Rc::new(DiffControl {
                state: self.state.clone(),
            }));
        }
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.body.layout_style_resolved(cascade)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> Sizable for DiffView<L, R> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        self.body.sizing()
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        self.body.sizing_mut()
    }
}
/// Compare two shared text owners in a read-only composed widget.
///
/// The same widget as [`DiffView::new`](crate::DiffView::new); both documents stay the caller's and the view never edits them.
pub fn diff_view<L: TextModel + 'static, R: TextModel + 'static>(
    original: SharedTextModel<L>,
    modified: SharedTextModel<R>,
) -> DiffView<L, R> {
    DiffView::new(original, modified)
}

impl<L: TextModel + 'static, R: TextModel + 'static> Drop for DiffView<L, R> {
    fn drop(&mut self) {
        self.state
            .request
            .set(self.state.request.get().wrapping_add(1));
        self.state.job.borrow_mut().take();
    }
}

fn range_label(range: &std::ops::Range<usize>) -> String {
    if range.is_empty() {
        crate::bundled_i18n::tr!("diff-empty-range", line = range.start as u64).into_owned()
    } else {
        crate::bundled_i18n::tr!(
            "diff-line-range",
            start = (range.start + 1) as u64,
            end = range.end as u64
        )
        .into_owned()
    }
}

impl<L: TextModel + 'static, R: TextModel + 'static> openapp_style::Styleable for DiffView<L, R> {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        self.body.style_slots()
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        self.body.style_slots_mut()
    }
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        self.body.supports(target)
    }
}
impl<L: TextModel + 'static, R: TextModel + 'static> Accessible for DiffView<L, R> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        self.body.ax_decl_mut()
    }
}
