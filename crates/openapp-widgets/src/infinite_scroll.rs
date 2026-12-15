//! A loading presentation over any existing scrolling collection. No sentinel
//! records, model mirrors, network client or second viewport are introduced.
use crate::{Column, PagedCollection, ScrollController};
use openapp_model::{ListModel, PageSide};
use openapp_signals::{EffectHandle, Signal};
use openapp_widget::{Accessible, Sizable, Widget};
use std::{
    cell::{Cell, RefCell},
    hash::Hash,
    rc::Rc,
};

/// Collection content with a permanently reachable native loading/status footer.
/// The view owns its demand observer; the separately supplied paging scope owns
/// requests. A bounded initial autofill prevents an endless short-page scan.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct InfiniteScroll {
    body: Column,
    observer: RefCell<Option<EffectHandle>>,
    install: Box<dyn Fn() -> EffectHandle>,
    paused: Signal<bool>,
    distance: Rc<Cell<f32>>,
    allowance: Rc<Cell<usize>>,
}
/// A scrolling collection that carries its own [`ScrollController`]:
/// [`crate::ListView`] (and so [`crate::CollectionView`]) and
/// [`crate::TableView`]. [`infinite_scroll`] reads the controller from it.
pub trait ScrollableContent: Widget + Sizable + scrollable_content_sealed::Sealed {
    /// The collection's own viewport controller.
    fn controller(&self) -> ScrollController;
}
mod scrollable_content_sealed {
    pub trait Sealed {}
}
impl<M, W, K> scrollable_content_sealed::Sealed for crate::ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
}
impl<M, W, K> ScrollableContent for crate::ListView<M, W, K>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
{
    fn controller(&self) -> ScrollController {
        crate::ListView::controller(self).clone()
    }
}
impl<M, K> scrollable_content_sealed::Sealed for crate::TableView<M, K>
where
    M: crate::TableViewSource,
    M::Item: Clone + 'static,
    M::ColumnId: Send,
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
}
impl<M, K> ScrollableContent for crate::TableView<M, K>
where
    M: crate::TableViewSource,
    M::Item: Clone + 'static,
    M::ColumnId: Send,
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    fn controller(&self) -> ScrollController {
        crate::TableView::controller(self).clone()
    }
}
/// Compose a ListView, TableView or CollectionView with a shared paging
/// controller; loading follows the collection's own viewport. Give content a
/// bounded/fill height. For content that is not itself the scrolling
/// collection (two views sharing one viewport), use [`infinite_scroll_with`].
pub fn infinite_scroll<Q, T, K, C, E>(
    content: impl ScrollableContent,
    paging: PagedCollection<Q, T, K, C, E>,
) -> InfiniteScroll
where
    Q: Clone + 'static,
    T: Clone + 'static,
    K: Clone + Eq + Hash + 'static,
    C: Clone + Eq + Hash + 'static,
    E: Clone + Send + 'static,
{
    let scroll = content.controller();
    infinite_scroll_with(content, paging, scroll)
}
/// Compose any content with a shared paging controller, loading as `scroll`
/// approaches the end: the form for several views that share one
/// ScrollController. Give content a bounded/fill height.
pub fn infinite_scroll_with<Q, T, K, C, E>(
    content: impl Widget + Sizable,
    paging: PagedCollection<Q, T, K, C, E>,
    scroll: ScrollController,
) -> InfiniteScroll
where
    Q: Clone + 'static,
    T: Clone + 'static,
    K: Clone + Eq + Hash + 'static,
    C: Clone + Eq + Hash + 'static,
    E: Clone + Send + 'static,
{
    let paused = Signal::new(false);
    let distance = Rc::new(Cell::new(1.0));
    let allowance = Rc::new(Cell::new(2usize));
    let status = crate::text::text_fn({
        let paging = paging.clone();
        let paused = paused.clone();
        move || {
            let model = paging.model();
            let loaded = model.loaded_items();
            let count = if let Some(total) = model.total() {
                crate::bundled_i18n::tr!(
                    "paging-loaded-total",
                    loaded = loaded as u64,
                    total = total as u64
                )
                .into_owned()
            } else {
                crate::bundled_i18n::tr!("paging-loaded", loaded = loaded as u64).into_owned()
            };
            let state = match paging.phase_signal().get() {
                openapp_widget::TaskPhase::Running
                    if paging.side_signal().get() == PageSide::Before =>
                {
                    crate::bundled_i18n::tr!("paging-loading-before")
                }
                openapp_widget::TaskPhase::Running => crate::bundled_i18n::tr!("paging-loading"),
                openapp_widget::TaskPhase::Failed
                    if matches!(
                        paging.state_signal().get(),
                        openapp_widget::TaskState::Failed(crate::PageError::Admission(
                            openapp_model::PageAdmissionError::RetentionBlocked
                        ))
                    ) =>
                {
                    crate::bundled_i18n::tr!("paging-retention-blocked")
                }
                openapp_widget::TaskPhase::Failed | openapp_widget::TaskPhase::Interrupted => {
                    crate::bundled_i18n::tr!("paging-failed")
                }
                openapp_widget::TaskPhase::Retired => crate::bundled_i18n::tr!("paging-retired"),
                openapp_widget::TaskPhase::Cancelled => {
                    crate::bundled_i18n::tr!("paging-cancelled")
                }
                _ if model.exhausted() && model.beginning() => {
                    crate::bundled_i18n::tr!("paging-end")
                }
                _ if model.limited() => crate::bundled_i18n::tr!("paging-limit"),
                _ if paused.get() || !paging.automatic_allowed_signal().get() => {
                    crate::bundled_i18n::tr!("paging-paused")
                }
                _ => crate::bundled_i18n::tr!("paging-more"),
            };
            if model.discarded_items() > 0 {
                let window =
                    crate::bundled_i18n::tr!("paging-retained", retained = model.len() as u64)
                        .into_owned();
                format!("{count}. {window}. {state}")
            } else {
                format!("{count}. {state}")
            }
        }
    })
    .live_region(openapp_a11y::AxLiveRegion::Polite);
    let more = crate::button(openapp_widget::MaybeSignal::computed({
        let paging = paging.clone();
        move || {
            if paging.side_signal().get() == PageSide::After
                && matches!(
                    paging.phase_signal().get(),
                    openapp_widget::TaskPhase::Failed | openapp_widget::TaskPhase::Interrupted
                )
            {
                crate::bundled_i18n::tr!("paging-retry").into_owned()
            } else {
                crate::bundled_i18n::tr!("paging-load-more").into_owned()
            }
        }
    }))
    .disabled(openapp_widget::MaybeSignal::computed({
        let paging = paging.clone();
        move || {
            let phase = paging.phase_signal().get();
            let retry = paging.side_signal().get() == PageSide::After
                && matches!(
                    phase,
                    openapp_widget::TaskPhase::Failed | openapp_widget::TaskPhase::Interrupted
                );
            paging.pending_signal().get()
                || phase == openapp_widget::TaskPhase::Retired
                || (!retry && (paging.model().exhausted() || paging.model().limited()))
        }
    }));
    more.clicked().listen({
        let paging = paging.clone();
        move |_| {
            if paging.side_signal().peek() == PageSide::After
                && matches!(
                    paging.phase_signal().peek(),
                    openapp_widget::TaskPhase::Failed | openapp_widget::TaskPhase::Interrupted
                )
            {
                paging.retry();
            } else {
                paging.load_more();
            }
        }
    });
    let pause = crate::button(openapp_widget::MaybeSignal::computed({
        let paused = paused.clone();
        let paging = paging.clone();
        move || {
            if paused.get() || !paging.automatic_allowed_signal().get() {
                crate::bundled_i18n::tr!("paging-resume").into_owned()
            } else {
                crate::bundled_i18n::tr!("paging-pause").into_owned()
            }
        }
    }));
    pause.clicked().listen({
        let paused = paused.clone();
        let paging = paging.clone();
        move |_| {
            let empty_page = !paging.automatic_allowed_signal().peek();
            if paused.peek() || empty_page {
                paused.set(false);
                if empty_page
                    && paging.phase_signal().peek() == openapp_widget::TaskPhase::Succeeded
                {
                    if paging.side_signal().peek() == PageSide::Before {
                        paging.load_before();
                    } else {
                        paging.load_more();
                    }
                }
            } else {
                paused.set(true);
            }
        }
    });
    let earlier = openapp_widget::show(
        {
            let paging = paging.clone();
            move || paging.model().bidirectional()
        },
        {
            let paging = paging.clone();
            move || {
                let label = paging.clone();
                let button = crate::button(openapp_widget::MaybeSignal::computed(move || {
                    if label.side_signal().get() == PageSide::Before
                        && matches!(
                            label.phase_signal().get(),
                            openapp_widget::TaskPhase::Failed
                                | openapp_widget::TaskPhase::Interrupted
                        )
                    {
                        crate::bundled_i18n::tr!("paging-retry-before").into_owned()
                    } else {
                        crate::bundled_i18n::tr!("paging-load-before").into_owned()
                    }
                }))
                .disabled(openapp_widget::MaybeSignal::computed({
                    let paging = paging.clone();
                    move || {
                        let retry = paging.side_signal().get() == PageSide::Before
                            && matches!(
                                paging.phase_signal().get(),
                                openapp_widget::TaskPhase::Failed
                                    | openapp_widget::TaskPhase::Interrupted
                            );
                        paging.pending_signal().get()
                            || paging.phase_signal().get() == openapp_widget::TaskPhase::Retired
                            || (!retry && (paging.model().beginning() || paging.model().limited()))
                    }
                }));
                button.clicked().listen({
                    let paging = paging.clone();
                    move |_| {
                        if paging.side_signal().peek() == PageSide::Before
                            && matches!(
                                paging.phase_signal().peek(),
                                openapp_widget::TaskPhase::Failed
                                    | openapp_widget::TaskPhase::Interrupted
                            )
                        {
                            paging.retry();
                        } else {
                            paging.load_before();
                        }
                    }
                });
                button
            }
        },
    );
    let body = crate::column()
        .min_height(0.0)
        .gap(8.0)
        .child(earlier)
        .child(content.fill().min_height(0.0))
        .child(
            crate::column()
                .gap(8.0)
                .child(status)
                .child(crate::row().gap(8.0).child(more).child(pause)),
        );
    let install = {
        let (paused, distance, allowance) = (paused.clone(), distance.clone(), allowance.clone());
        Box::new(move || {
            let (paging, scroll, paused, distance) = (
                paging.clone(),
                scroll.clone(),
                paused.clone(),
                distance.clone(),
            );
            let allowance = allowance.clone();
            let remaining = Cell::new([0usize, allowance.get()]);
            let motion = Cell::new(PageSide::After);
            let last_side = Cell::new(PageSide::After);
            let last_pages = Cell::new(paging.model().accepted_pages());
            let was_paused = Cell::new(paused.peek());
            let last_scroll = Cell::new(scroll.user_scroll_signal().peek());
            let last_y = Cell::new(scroll.offset_signal().peek().y);
            openapp_signals::guarded_effect(move || {
                let requested = paging.side_signal().get();
                if last_side.replace(requested) != requested {
                    motion.set(requested);
                }
                let offset = scroll.offset_signal().get();
                let viewport = scroll.viewport_size_signal().get();
                let content = scroll.content_size_signal().get();
                let user = scroll.user_scroll_signal().get();
                if user != last_scroll.replace(user) && offset.y != last_y.get() {
                    let side = if offset.y < last_y.get() {
                        PageSide::Before
                    } else {
                        PageSide::After
                    };
                    motion.set(side);
                    let mut credits = remaining.get();
                    credits[if side == PageSide::Before { 0 } else { 1 }] = allowance.get();
                    remaining.set(credits);
                }
                last_y.set(offset.y);
                let pages = paging.model().accepted_pages();
                if pages < last_pages.replace(pages) {
                    motion.set(PageSide::After);
                    remaining.set([0, allowance.get()]);
                }
                let paused_now = paused.get();
                if was_paused.replace(paused_now) && !paused_now {
                    remaining.set([0, allowance.get()]);
                }
                let phase = paging.phase_signal().get();
                if phase == openapp_widget::TaskPhase::Idle {
                    paging.load_more();
                    return;
                }
                if paused_now
                    || paging.pending_signal().get()
                    || !paging.automatic_allowed_signal().get()
                    || phase != openapp_widget::TaskPhase::Succeeded
                    || paging.model().limited()
                {
                    return;
                }
                let side = motion.get();
                let slot = if side == PageSide::Before { 0 } else { 1 };
                let near = match side {
                    PageSide::Before => {
                        !paging.model().beginning() && offset.y <= viewport.height * distance.get()
                    }
                    PageSide::After => {
                        !paging.model().exhausted()
                            && content.height - offset.y - viewport.height
                                <= viewport.height * distance.get()
                    }
                };
                if viewport.height > 0.0 && remaining.get()[slot] > 0 && near {
                    let mut credits = remaining.get();
                    credits[slot] -= 1;
                    remaining.set(credits);
                    match side {
                        PageSide::Before => {
                            paging.load_before();
                        }
                        PageSide::After => {
                            paging.load_more();
                        }
                    }
                }
            })
        }) as Box<dyn Fn() -> EffectHandle>
    };
    InfiniteScroll {
        body,
        observer: RefCell::new(None),
        install,
        paused,
        distance,
        allowance,
    }
}
impl InfiniteScroll {
    /// Disable automatic continuation. Initial load and native Load more remain.
    pub fn manual(self, manual: bool) -> Self {
        self.paused.set(manual);
        self
    }
    /// Distance from end in viewport heights. Nonfinite/negative values become 0.
    pub fn prefetch_viewports(self, distance: f32) -> Self {
        self.distance
            .set(openapp_geo::finite_or(distance, 0.0).max(0.0));
        self
    }
    /// Maximum automatic continuation pages without new forward user scrolling.
    pub fn autofill_pages(self, pages: usize) -> Self {
        self.allowance.set(pages);
        self
    }
}
impl openapp_widget::Renderable for InfiniteScroll {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        openapp_widget::Renderable::paint(&self.body, c, b)
    }
}
impl Widget for InfiniteScroll {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.body.mount(mount);
        *self.observer.borrow_mut() = Some((self.install)());
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        Widget::children(&self.body, out)
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.body.register_children(arena)
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.body.forget_child(id)
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn layout_style_resolved(
        &self,
        c: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.body.layout_style_resolved(c)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.body.taffy_style_contribution()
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
}
impl Sizable for InfiniteScroll {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        self.body.sizing()
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        self.body.sizing_mut()
    }
}
impl Accessible for InfiniteScroll {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        self.body.ax_decl_mut()
    }
}
impl openapp_style::Styleable for InfiniteScroll {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots(&self.body)
    }
    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        openapp_style::Styleable::style_slots_mut(&mut self.body)
    }
    fn supports(&self, t: openapp_style::StyleTarget) -> bool {
        openapp_style::Styleable::supports(&self.body, t)
    }
}
