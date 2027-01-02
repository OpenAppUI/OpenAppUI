//! A native board of kanban cards on one ItemRows owner and the runtime's typed drag/drop.
mod model;
use crate::document_session::DocumentSession;
use crate::{column, row, text, Column, Property, PropertyError, PropertyErrorKind};
use model::error;
pub use model::{
    KanbanCard, KanbanCardId, KanbanColumn, KanbanColumnId, KanbanDocument, KanbanMove,
};
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{EffectHandle, MaybeSignal, ReadSignal, Signal};
use openapp_widget::{
    Accessible, EventCtx, EventResult, Renderable, Sizable, Styled, UiEvent, Widget,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Node {
    Header(KanbanColumnId),
    Card(KanbanCardId),
    Empty(KanbanColumnId),
}
impl Node {
    fn ax_key(&self) -> u64 {
        match *self {
            Self::Header(id) => id.get() * 3,
            Self::Card(id) => id.get() * 3 + 1,
            Self::Empty(id) => id.get() * 3 + 2,
        }
    }
}
#[derive(Clone)]
struct Drag {
    owner: Weak<State>,
    card: KanbanCardId,
    revision: u64,
}
type CardTemplate = Rc<dyn Fn(KanbanCardId, ReadSignal<Option<KanbanCard>>) -> Box<dyn Widget>>;
type MovePolicy = Rc<dyn Fn(&KanbanDocument, KanbanMove) -> Result<(), PropertyError>>;
#[derive(Clone, Copy)]
struct Metrics {
    width: f32,
    card: f32,
    header: f32,
    gap: f32,
}
impl Metrics {
    fn lane_width(self) -> f32 {
        self.width + self.gap
    }
    fn pitch(self) -> f32 {
        self.card + self.gap
    }
    fn cards_top(self) -> f32 {
        self.header + self.gap
    }
}
struct State {
    alive: Cell<bool>,
    edit: DocumentSession<KanbanDocument>,
    /// The document observer's validation verdict. Layout READS it; only the
    /// observer validates (and reports the error), never the layout pass.
    valid: Signal<bool>,
    selected: Signal<Option<KanbanCardId>>,
    status: Signal<String>,
    gate: std::rc::Rc<crate::editor::EditGate>,
    policy: RefCell<Option<MovePolicy>>,
    template: RefCell<Option<CardTemplate>>,
    width: Cell<f32>,
    height: Cell<f32>,
    metrics: Cell<Metrics>,
    rows: openapp_widget::ItemRows<Node>,
    targets: RefCell<HashMap<KanbanCardId, crate::button::ButtonActivation>>,
    bounds: openapp_widget::GeometryBounds,
    focus: RefCell<Option<openapp_widget::FocusRequester>>,
    pending_focus: Cell<Option<KanbanCardId>>,
    active: Cell<Option<(KanbanCardId, u64)>>,
    /// The mounted surface: a reveal goes through its enclosing viewport.
    mounted: Cell<Option<openapp_widget::MountedNode>>,
}
impl State {
    fn admit(&self, doc: &KanbanDocument, movement: KanbanMove) -> Result<(), PropertyError> {
        if !self.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "kanban-retired"));
        }
        self.edit.property.check_access()?;
        if self.gate.is_read_only() {
            return Err(error(PropertyErrorKind::ReadOnly, "kanban-read-only"));
        }
        doc.admits(movement)?;
        if let Some(policy) = self.policy.borrow().as_ref() {
            policy(doc, movement)?;
        }
        Ok(())
    }
    fn command(&self, movement: KanbanMove, expected: Option<u64>) -> Result<bool, PropertyError> {
        let result = (|| {
            if !self.alive.get() {
                return Err(error(PropertyErrorKind::Retired, "kanban-retired"));
            }
            let source = self.edit.source()?;
            if expected.is_some_and(|revision| source.revision != revision) {
                return Err(error(PropertyErrorKind::Stale, "kanban-conflict"));
            }
            self.admit(&source, movement)?;
            self.edit.edit(|next| next.place(movement))
        })();
        match &result {
            Ok(changed) => {
                self.selected.set_if_changed(Some(movement.card));
                if *changed {
                    let doc = self.edit.source()?;
                    let title = doc
                        .cards
                        .iter()
                        .find(|c| c.id == movement.card)
                        .map(|c| c.title.clone())
                        .unwrap_or_default();
                    let lane = doc
                        .columns
                        .iter()
                        .find(|c| c.id == movement.column)
                        .map(|c| c.title.clone())
                        .unwrap_or_default();
                    self.status.set(
                        crate::bundled_i18n::tr!("kanban-moved", item = title, column = lane)
                            .into_owned(),
                    );
                    self.reveal(movement.card);
                }
            }
            Err(e) => {
                if self.alive.get() {
                    self.edit.property.report_error(e.clone());
                }
            }
        }
        result
    }
    fn focus_card(&self, card: KanbanCardId) {
        self.pending_focus.set(Some(card));
        self.selected.set_if_changed(Some(card));
        self.reveal(card);
        self.restore_focus();
    }
    fn restore_focus(&self) {
        if let Some(card) = self.pending_focus.get() {
            if let Some(id) = self
                .targets
                .borrow()
                .get(&card)
                .and_then(|t| t.focus_target())
            {
                if let Some(focus) = *self.focus.borrow() {
                    focus.request(id);
                }
                self.pending_focus.set(None);
            }
        }
    }
    fn card_rect(&self, doc: &KanbanDocument, id: KanbanCardId) -> Option<Rect<Local>> {
        let card = doc.cards.iter().find(|c| c.id == id)?;
        let col = doc.columns.iter().position(|c| c.id == card.column)?;
        let index = doc
            .cards
            .iter()
            .filter(|c| c.column == card.column)
            .position(|c| c.id == id)?;
        let m = self.metrics.get();
        Some(Rect::new(
            col as f32 * m.lane_width(),
            m.cards_top() + index as f32 * m.pitch(),
            m.width,
            m.card,
        ))
    }
    fn content_size(&self, doc: &KanbanDocument) -> Size {
        let m = self.metrics.get();
        let count = doc
            .columns
            .iter()
            .map(|c| doc.cards.iter().filter(|card| card.column == c.id).count())
            .max()
            .unwrap_or(0);
        Size {
            width: (doc.columns.len() as f32 * m.lane_width() - m.gap).max(0.),
            height: m.cards_top() + (count as f32 * m.pitch()).max(m.header),
        }
    }
    fn reveal(&self, card: KanbanCardId) {
        let Ok(doc) = self.edit.source() else { return };
        let (Some(rect), Some(node)) = (self.card_rect(&doc, card), self.mounted.get()) else {
            return;
        };
        // `card_rect` counts columns from the reading edge; the surface's own
        // space is physical, so a right-to-left board mirrors the column.
        let x = match self.bounds.direction() {
            Some(LayoutDirection::Rtl) => {
                (self.content_size(&doc).width - rect.origin.x - rect.size.width).max(0.)
            }
            _ => rect.origin.x,
        };
        node.reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ));
    }
    fn placement(
        &self,
        drag: &Drag,
        pos: Point<Local>,
    ) -> Option<(KanbanMove, openapp_widget::DropPlacement)> {
        if !std::ptr::eq(self, drag.owner.as_ptr()) {
            return None;
        }
        let doc = self.edit.source().ok()?;
        if doc.revision != drag.revision {
            return None;
        }
        let m = self.metrics.get();
        let size = self.content_size(&doc);
        let x = if self.bounds.direction().unwrap_or(LayoutDirection::Ltr) == LayoutDirection::Rtl {
            size.width - pos.x
        } else {
            pos.x
        };
        if !x.is_finite() || !pos.y.is_finite() || x < 0. || pos.y < 0. {
            return None;
        }
        let index = (x / m.lane_width()).floor() as usize;
        let lane = doc.columns.get(index)?;
        if x - index as f32 * m.lane_width() > m.width {
            return None;
        }
        let cards = doc
            .cards
            .iter()
            .filter(|c| c.column == lane.id)
            .collect::<Vec<_>>();
        let geometry = openapp_widget::ItemGeometry::uniform(m.cards_top(), m.pitch());
        let position = geometry.position_clamped(Point::new(x, pos.y), cards.len());
        let (before, indicator) = if let Some(i) = position {
            let rect = self.card_rect(&doc, cards[i].id)?;
            let physical = self
                .bounds
                .direction()
                .unwrap_or(LayoutDirection::Ltr)
                .visual(Rect::new(0., 0., size.width, size.height), rect);
            let indicator = Rect::new(
                physical.origin.x,
                physical.origin.y,
                physical.size.width,
                physical.size.height,
            );
            if pos.y < rect.origin.y + rect.size.height / 2. {
                (
                    Some(cards[i].id),
                    openapp_widget::DropPlacement::Before(indicator),
                )
            } else {
                (
                    cards.get(i + 1).map(|c| c.id),
                    openapp_widget::DropPlacement::After(indicator),
                )
            }
        } else {
            let rect = self
                .bounds
                .direction()
                .unwrap_or(LayoutDirection::Ltr)
                .visual(
                    Rect::new(0., 0., size.width, size.height),
                    Rect::new(
                        index as f32 * m.lane_width(),
                        m.cards_top(),
                        m.width,
                        m.card,
                    ),
                );
            (
                None,
                openapp_widget::DropPlacement::Before(Rect::new(
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                )),
            )
        };
        let movement = KanbanMove {
            card: drag.card,
            column: lane.id,
            before,
        };
        self.admit(&doc, movement).ok()?;
        Some((movement, indicator))
    }
    fn action(self: &Rc<Self>, id: KanbanCardId, movement: KanbanMove) {
        if self.command(movement, None).is_ok() {
            self.focus_card(id);
        }
    }
    /// The move `action` asks for `id` within its own lane, or `None` when it
    /// would leave the lane's order as it is (the first kanban card up or to
    /// the top, the last kanban card down or to the bottom) or the kanban card
    /// is gone.
    fn relative_move(
        doc: &KanbanDocument,
        id: KanbanCardId,
        action: Relative,
    ) -> Option<KanbanMove> {
        let card = doc.cards.iter().find(|c| c.id == id)?;
        let lane = doc
            .cards
            .iter()
            .filter(|c| c.column == card.column)
            .map(|c| c.id)
            .collect::<Vec<_>>();
        let i = lane.iter().position(|key| *key == id)?;
        let before = match action {
            Relative::Up | Relative::Top if i == 0 => return None,
            Relative::Down | Relative::Bottom if i + 1 == lane.len() => return None,
            Relative::Up => lane.get(i - 1).copied(),
            Relative::Down => lane.get(i + 2).copied(),
            Relative::Top => lane.first().copied(),
            Relative::Bottom => None,
        };
        Some(KanbanMove {
            card: id,
            column: card.column,
            before,
        })
    }
    fn relative(self: &Rc<Self>, id: KanbanCardId, action: Relative) {
        let Ok(doc) = self.edit.source() else { return };
        if let Some(movement) = Self::relative_move(&doc, id, action) {
            self.action(id, movement);
        }
    }
}
#[derive(Clone, Copy)]
enum Relative {
    Up,
    Down,
    Top,
    Bottom,
}
/// Commands and observations over the original board document.
///
/// Create one up front with [`KanbanBoardHandle::new`] and give it to a board
/// with [`KanbanBoard::with_handle`](crate::KanbanBoard::with_handle), or take
/// one from a built board with [`KanbanBoard::handle`](crate::KanbanBoard::handle).
///
/// - **Before** a board given this handle mounts, it is inert: commands refuse
///   with [`PropertyErrorKind::Unavailable`](crate::PropertyErrorKind::Unavailable),
///   `select` returns `false`, and the signals read no selection and no error.
/// - **On a rebuild**, the new board given the same handle attaches when it
///   mounts; signals and events taken before the first attach follow it.
/// - **After unmount**, the handle keeps the last board, which refuses as retired.
///
/// The `*_signal()` accessors mint nothing per call: attached, they return the
/// board's own signals; before the first attach, one cached signal per accessor
/// that follows the attach. A signal taken while attached belongs to that
/// board: after a rebuild, take it again.
#[derive(Clone)]
pub struct KanbanBoardHandle {
    slot: openapp_widget::__private::HandleSlot<State>,
    applied: Rc<crate::property_inspector::HandleEvent<KanbanDocument>>,
    /// The board's viewport controller: a board given this handle adopts it,
    /// so it is the same controller before mount, mounted and after a rebuild.
    scroll: openapp_widget::ScrollController,
}
impl Default for KanbanBoardHandle {
    fn default() -> Self {
        Self::new()
    }
}
impl KanbanBoardHandle {
    /// A handle with no board yet: inert until a board given it with
    /// [`KanbanBoard::with_handle`](crate::KanbanBoard::with_handle) mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            applied: crate::property_inspector::HandleEvent::new(),
            scroll: openapp_widget::ScrollController::new(),
        }
    }
    fn attach(&self, state: &Rc<State>) {
        self.slot.attach(state.clone());
        let source = state.clone();
        self.applied.follow(Rc::as_ptr(state) as usize, move || {
            source.edit.property.applied()
        });
    }
    fn state(&self) -> Result<Rc<State>, PropertyError> {
        self.slot
            .current()
            .ok_or_else(crate::property_inspector::unattached_handle_error)
    }
    /// Read the current authoritative board, not a per-column mirror.
    pub fn document(&self) -> Result<KanbanDocument, PropertyError> {
        let state = self.state()?;
        if !state.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "kanban-retired"));
        }
        state.edit.source()
    }
    /// Apply one current-source placement through validation and host compare/apply.
    pub fn move_card(&self, movement: KanbanMove) -> Result<bool, PropertyError> {
        self.state()?.command(movement, None)
    }
    /// Refuse a placement if the source changed since it was prepared.
    pub fn move_card_at_revision(
        &self,
        movement: KanbanMove,
        revision: u64,
    ) -> Result<bool, PropertyError> {
        self.state()?.command(movement, Some(revision))
    }
    /// Select a current kanban card and scroll it into view. `true` means it
    /// is now the selection; `false` means the board has no such kanban card,
    /// or no board is attached. Keyboard focus stays where it is (the editor of
    /// a kanban card keeps it).
    pub fn select(&self, id: KanbanCardId) -> bool {
        let Ok(state) = self.state() else {
            return false;
        };
        if self
            .document()
            .is_ok_and(|d| d.cards.iter().any(|c| c.id == id))
        {
            state.selected.set_if_changed(Some(id));
            state.reveal(id);
            true
        } else {
            false
        }
    }
    /// Observe the current kanban card identity.
    pub fn selected_signal(&self) -> ReadSignal<Option<KanbanCardId>> {
        self.slot
            .signal("selected", |s| s.selected.read_only(), || None)
    }
    /// One event per effective document commit, for host history/persistence integration.
    pub fn applied(&self) -> openapp_signals::Event<KanbanDocument> {
        match self.slot.current() {
            Some(state) => state.edit.property.applied(),
            None => self.applied.event(),
        }
    }
    /// The board's viewport controller, also used by scrollbars/wheel/reveal.
    /// A board given this handle adopts it, so it is the same controller before
    /// mount (inert: no viewport yet), while mounted and across a rebuild.
    pub fn controller(&self) -> openapp_widget::ScrollController {
        self.scroll.clone()
    }
    /// Native mounted kanban card roots, for identity/virtualization regression checks.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn mounted_cards_for_test(&self) -> Vec<(KanbanCardId, WidgetId)> {
        let Some(state) = self.slot.current() else {
            return Vec::new();
        };
        state
            .edit
            .document()
            .cards
            .iter()
            .filter_map(|c| state.rows.row_of(&Node::Card(c.id)).map(|id| (c.id, id)))
            .collect()
    }
    /// The shared session's error observation; `None` while there is nothing to report.
    pub fn error_signal(&self) -> ReadSignal<Option<PropertyError>> {
        self.slot
            .signal("error", |s| s.edit.property.error_signal(), || None)
    }
}
/// Native board of kanban cards. One keyed owner preserves visible kanban card subtrees across lanes.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct KanbanBoard {
    body: Column,
    /// The children after the scroll area, appended with it at insert.
    tail: Option<Vec<Box<dyn Widget>>>,
    /// The viewport controller: the board's own, or the one of the handle
    /// given with [`Self::with_handle`].
    scroll: openapp_widget::ScrollController,
    state: Rc<State>,
    handle: Option<KanbanBoardHandle>,
    _observe: EffectHandle,
}
impl KanbanBoard {
    /// Construct in a window build session from an application-owned document.
    /// # Errors
    /// Refuses duplicate/out-of-range IDs or missing column references.
    pub fn new(
        source: impl Into<openapp_signals::SignalBinding<KanbanDocument>>,
    ) -> Result<Self, PropertyError> {
        Self::from_property(Property::bound(
            "kanban-document",
            crate::bundled_i18n::live_message("kanban-title"),
            source,
        ))
    }
    /// Use existing atomic, validated property callbacks for persistence/undo.
    /// # Errors
    /// Refuses an invalid initial document.
    pub fn from_property(property: Property<KanbanDocument>) -> Result<Self, PropertyError> {
        let edit = DocumentSession::new(property, KanbanDocument::validate)?;
        let state = Rc::new(State {
            alive: Cell::new(true),
            edit,
            // `DocumentSession::new` refused an invalid initial document.
            valid: Signal::new(true),
            selected: Signal::new(None),
            status: Signal::new(String::new()),
            gate: crate::editor::EditGate::new(),
            policy: RefCell::new(None),
            template: RefCell::new(None),
            width: Cell::new(280.),
            height: Cell::new(192.),
            metrics: Cell::new(Metrics {
                width: 280.,
                card: 192.,
                header: 48.,
                gap: 12.,
            }),
            rows: openapp_widget::ItemRows::with_focus_tracking(Some(Node::ax_key)),
            targets: Default::default(),
            bounds: Default::default(),
            focus: RefCell::new(None),
            pending_focus: Cell::new(None),
            active: Cell::new(None),
            mounted: Cell::new(None),
        });
        let weak = Rc::downgrade(&state);
        let observe = openapp_signals::guarded_root_effect({
            let weak = weak.clone();
            move || {
                let Some(s) = weak.upgrade() else { return };
                s.edit.property.sync_if_clean();
                let doc = s.edit.document();
                let valid = s.edit.validate_current();
                s.valid.set_if_changed(valid);
                if !valid {
                    return;
                }
                if s.selected
                    .peek()
                    .is_some_and(|id| !doc.cards.iter().any(|c| c.id == id))
                {
                    s.selected.set_if_changed(None);
                }
                if s.active.get().is_some_and(|(_, r)| r != doc.revision) {
                    s.active.set(None);
                }
            }
        });
        // The scroll area joins the body when the board is inserted, so a
        // handle given with `with_handle` supplies its controller first.
        let body = column()
            .gap(openapp_style::SpacingStep::Sm)
            .fill()
            .child(text(crate::bundled_i18n::live_message("kanban-title")));
        let tail: Vec<Box<dyn Widget>> = vec![
            crate::form_error_summary(state.edit.property.error_text()).into_boxed_widget(),
            text(state.status.clone())
                .live_region(openapp_a11y::AxLiveRegion::Polite)
                .into_boxed_widget(),
        ];
        Ok(Self {
            body,
            tail: Some(tail),
            scroll: openapp_widget::ScrollController::new(),
            state,
            handle: None,
            _observe: observe,
        })
    }
    /// Configure fixed lane width; invalid values retain the current setting.
    pub fn column_width(self, width: f32) -> Self {
        if width.is_finite() && width >= 180. {
            self.state.width.set(width)
        }
        self
    }
    /// Uniform kanban card height, scaled with accessibility text size; minimum 120.
    pub fn card_height(self, height: f32) -> Self {
        if height.is_finite() && height >= 120. {
            self.state.height.set(height)
        }
        self
    }
    /// Disable moves reactively while preserving selection and reading.
    pub fn read_only(self, read_only: impl Into<MaybeSignal<bool>>) -> Self {
        self.state.gate.set_read_only(read_only.into());
        self
    }
    /// Additional pure admission policy. Host property apply still owns the atomic write.
    pub fn move_policy(
        self,
        policy: impl Fn(&KanbanDocument, KanbanMove) -> Result<(), PropertyError> + 'static,
    ) -> Self {
        *self.state.policy.borrow_mut() = Some(Rc::new(policy));
        self
    }
    /// Supply ordinary native content keyed by ID. The read-only projection follows
    /// current payloads; captured snapshots do not update. Persistent drafts belong
    /// to application data when a kanban card leaves the virtualized mounting window.
    pub fn card_template<W: Widget + 'static>(
        self,
        template: impl Fn(KanbanCardId, ReadSignal<Option<KanbanCard>>) -> W + 'static,
    ) -> Self {
        *self.state.template.borrow_mut() = Some(Rc::new(move |id, card| {
            template(id, card).into_boxed_widget()
        }));
        self
    }
    /// A [`KanbanBoardHandle`] attached to this board now. For a handle that
    /// must exist before the board (or outlive a rebuild), use [`Self::with_handle`].
    pub fn handle(&self) -> KanbanBoardHandle {
        let handle = KanbanBoardHandle {
            scroll: self.scroll.clone(),
            ..KanbanBoardHandle::new()
        };
        handle.attach(&self.state);
        handle
    }
    /// Attach `handle` to this board when it mounts (see [`KanbanBoardHandle`]
    /// for the before/after-mount contract). The board scrolls with the
    /// handle's [`KanbanBoardHandle::controller`] from now on.
    pub fn with_handle(mut self, handle: &KanbanBoardHandle) -> Self {
        self.scroll = handle.scroll.clone();
        self.handle = Some(handle.clone());
        self
    }
}
impl Drop for KanbanBoard {
    fn drop(&mut self) {
        self.state.alive.set(false);
    }
}
/// Construct a board using the existing native input and drag/drop pipeline.
/// # Errors
/// Refuses an invalid initial board document.
pub fn kanban_board(
    source: impl Into<openapp_signals::SignalBinding<KanbanDocument>>,
) -> Result<KanbanBoard, PropertyError> {
    KanbanBoard::new(source)
}

struct KanbanSurface {
    state: Rc<State>,
    scroll: openapp_widget::ScrollController,
    sizing: openapp_widget::LayoutStyle,
}
impl Sizable for KanbanSurface {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Renderable for KanbanSurface {
    fn paint(&self, _: &mut openapp_widget::PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for KanbanSurface {
    fn type_name(&self) -> &'static str {
        "KanbanSurface"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.state.bounds))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.into_layout_style()
    }
    fn mount(&self, m: &openapp_widget::MountCtx<'_>) {
        self.state.rows.bind(m);
        *self.state.focus.borrow_mut() = m.focus_requester();
        self.state.mounted.set(Some(m.mounted_node()));
        let (resolve, commit, enter, leave) = (
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.state),
        );
        let declaration = openapp_widget::DropDecl::new(move |drag: Drag, pos| {
            if let Some(s) = commit.upgrade() {
                if let Some((movement, _)) = s.placement(&drag, pos) {
                    let _ = s.command(movement, Some(drag.revision));
                }
            }
        })
        .resolve(move |drag, pos| {
            let s = resolve.upgrade()?;
            let result = s.placement(drag, pos)?;
            Some(result.1)
        })
        // Edge scrolling during the drag is the runtime's: the nearest
        // enclosing viewport, its axes and its clamped controller.
        .autoscroll(true);
        m.drop_target(openapp_widget::__private::drop_hover_hooks(
            declaration,
            Rc::new(move |drag: &Drag| {
                if let Some(s) = enter.upgrade() {
                    s.active.set(Some((drag.card, drag.revision)));
                }
            }),
            Rc::new(move || {
                if let Some(s) = leave.upgrade() {
                    s.active.set(None);
                }
            }),
        ));
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.state.rows.children(out)
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.state.rows.forget(id)
    }
    fn prepare_geometry(&self, _c: &openapp_widget::GeometryCtx<'_>, _: Rect<Committed>) {
        self.state.restore_focus();
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let scale = crate::typography::content_scale().max(1.);
        self.state.metrics.set(Metrics {
            width: self.state.width.get() * scale,
            card: self.state.height.get() * scale,
            header: 48. * scale,
            gap: 12. * scale,
        });
        let doc = self.state.edit.document();
        let mut size = self.state.content_size(&doc);
        // A board narrower than its viewport still spans it, so its lanes
        // start at the viewport's reading start: the right edge under RTL.
        size.width = size
            .width
            .max(self.scroll.viewport_size_signal().get().width);
        Some(Box::new(move |_| openapp_widget::Measured::new(size)))
    }
    fn structural_placement(
        &self,
        direction: LayoutDirection,
        _: &openapp_style::ComputedStyle,
        size: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let doc = self.state.edit.document();
        let m = self.state.metrics.get();
        if !self.state.valid.get() {
            let state: openapp_widget::RowState<Node> = Rc::new(|_| Default::default());
            let template: openapp_widget::RowTemplate<Node> =
                Rc::new(|_, _| Box::new(crate::spacer()));
            self.state.rows.want(Vec::new(), Some(0), &state, &template);
            return Some(openapp_widget::StructuralPlacement::new(Vec::new()));
        }
        let offset = self.scroll.offset_signal().get();
        let viewport = self.scroll.viewport_size_signal().get();
        let focused = self.state.rows.focused_keys();
        let vertical = openapp_layout::rows::FixedRows::new(m.pitch());
        let mut nodes = Vec::new();
        let mut rects = HashMap::new();
        for (column_index, column) in doc.columns.iter().enumerate() {
            let x = column_index as f32 * m.lane_width();
            let header = Node::Header(column.id);
            // ScrollController offsets are logical, including in RTL.
            let horizontal = x + m.width >= offset.x - m.lane_width()
                && x <= offset.x + viewport.width + m.lane_width();
            let cards = doc
                .cards
                .iter()
                .filter(|card| card.column == column.id)
                .collect::<Vec<_>>();
            if horizontal {
                nodes.push(header);
                rects.insert(header, Rect::new(x, 0., m.width, m.header));
            }
            if cards.is_empty() && horizontal {
                let key = Node::Empty(column.id);
                nodes.push(key);
                rects.insert(key, Rect::new(x, m.cards_top(), m.width, m.header));
            }
            let window = vertical.visible(
                cards.len(),
                (offset.y - m.cards_top()).max(0.),
                viewport.height + m.header,
            );
            let band = openapp_widget::ItemRows::<Node>::band(window, cards.len());
            for (i, card) in cards.iter().enumerate() {
                let pin = focused.contains(&Node::Card(card.id))
                    || self.state.pending_focus.get() == Some(card.id)
                    || self.state.active.get().is_some_and(|(id, _)| id == card.id);
                if (horizontal && band.contains(&i)) || pin {
                    let key = Node::Card(card.id);
                    nodes.push(key);
                    rects.insert(
                        key,
                        Rect::new(x, m.cards_top() + i as f32 * m.pitch(), m.width, m.card),
                    );
                }
            }
        }
        self.state
            .targets
            .borrow_mut()
            .retain(|id, _| nodes.contains(&Node::Card(*id)));
        let weak = Rc::downgrade(&self.state);
        let template: openapp_widget::RowTemplate<Node> = Rc::new(move |key, _| {
            let Some(s) = weak.upgrade() else {
                return Box::new(crate::spacer());
            };
            match *key {
                Node::Header(id) => Box::new(
                    text({
                        let weak = weak.clone();
                        MaybeSignal::computed(move || {
                            weak.upgrade().map_or_else(String::new, |s| {
                                s.edit
                                    .document()
                                    .columns
                                    .iter()
                                    .find(|c| c.id == id)
                                    .map(|c| c.title.clone())
                                    .unwrap_or_default()
                            })
                        })
                    })
                    .font_weight(openapp_style::FontWeight::Bold)
                    // A longer one would lie on the title of the next column.
                    .max_lines(2)
                    .truncation(crate::TruncationMode::Ellipsis),
                ),
                Node::Empty(_) => Box::new(
                    crate::container()
                        .body(text(crate::bundled_i18n::live_message("kanban-empty")))
                        .padding(12.),
                ),
                Node::Card(id) => build_card(&s, id),
            }
        });
        let state: openapp_widget::RowState<Node> = Rc::new(|_| Default::default());
        self.state.rows.want(nodes, Some(0), &state, &template);
        Some(openapp_widget::StructuralPlacement::new(
            self.state.rows.placements(|key| {
                rects
                    .get(key)
                    .map(|r| direction.visual(Rect::new(0., 0., size.width, size.height), *r))
            }),
        ))
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        let UiEvent::KeyDown { key, modifiers, .. } = event else {
            return EventResult::Ignored;
        };
        if *modifiers != openapp_platform::Modifiers::NONE {
            return EventResult::Ignored;
        }
        let current = self.state.targets.borrow().iter().find_map(|(id, button)| {
            (button.focus_target() == ctx.target() && ctx.target().is_some()).then_some(*id)
        });
        let Some(id) = current else {
            return EventResult::Ignored;
        };
        let doc = self.state.edit.document();
        let Some(card) = doc.cards.iter().find(|c| c.id == id) else {
            return EventResult::Ignored;
        };
        let keys = doc
            .cards
            .iter()
            .filter(|c| c.column == card.column)
            .map(|c| c.id)
            .collect::<Vec<_>>();
        use crate::row_cursor::{RowCursor, RowStep};
        let key = ctx.direction().horizontal_key(key);
        if let Some(step) = RowStep::for_axis_key(&key, openapp_geo::Orientation::Vertical) {
            let next = Cell::new(Some(id));
            let cursor = RowCursor::bind(|_| next.get(), |k| next.set(k), false);
            cursor.step(keys.as_slice(), step, 1, |_| true);
            if let Some(id) = next.get() {
                self.state.focus_card(id)
            }
            return EventResult::Handled;
        }
        if let Some(step) = RowStep::for_axis_key(&key, openapp_geo::Orientation::Horizontal) {
            let columns = doc.columns.iter().map(|c| c.id).collect::<Vec<_>>();
            let next = Cell::new(Some(card.column));
            let cursor = RowCursor::bind(|_| next.get(), |k| next.set(k), false);
            cursor.step(columns.as_slice(), step, 1, |index| {
                doc.cards.iter().any(|c| c.column == columns[index])
            });
            let lane = doc
                .cards
                .iter()
                .filter(|c| Some(c.column) == next.get())
                .collect::<Vec<_>>();
            let index = keys
                .iter()
                .position(|k| *k == id)
                .unwrap_or(0)
                .min(lane.len().saturating_sub(1));
            if let Some(card) = lane.get(index) {
                self.state.focus_card(card.id)
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}
fn build_card(state: &Rc<State>, id: KanbanCardId) -> Box<dyn Widget> {
    let weak = Rc::downgrade(state);
    let projection = openapp_signals::derived_with_eq(|a: &Option<KanbanCard>, b| a == b, {
        let weak = weak.clone();
        move || {
            weak.upgrade()
                .and_then(|s| s.edit.document().cards.iter().find(|c| c.id == id).cloned())
        }
    });
    let select = crate::button({
        let weak = weak.clone();
        MaybeSignal::computed(move || {
            weak.upgrade().map_or_else(String::new, |s| {
                s.edit
                    .document()
                    .cards
                    .iter()
                    .find(|c| c.id == id)
                    .map(|c| c.title.clone())
                    .unwrap_or_default()
            })
        })
    })
    .variant(crate::ButtonVariant::Toolbar)
    .accessibility_label({
        let weak = weak.clone();
        MaybeSignal::computed(move || {
            let Some(s) = weak.upgrade() else {
                return String::new();
            };
            let doc = s.edit.document();
            let Some(card) = doc.cards.iter().find(|c| c.id == id) else {
                return String::new();
            };
            let column = doc
                .columns
                .iter()
                .find(|c| c.id == card.column)
                .map(|c| c.title.clone())
                .unwrap_or_default();
            crate::bundled_i18n::tr!(
                "kanban-card-name",
                item = card.title.clone(),
                column = column
            )
            .into_owned()
        })
    });
    state.targets.borrow_mut().insert(id, select.activation());
    select.clicked().listen({
        let weak = weak.clone();
        move |_| {
            if let Some(s) = weak.upgrade() {
                s.selected.set_if_changed(Some(id));
            }
        }
    });
    let source = openapp_widget::DragSourceDecl::new({
        let weak = weak.clone();
        move |_| {
            let s = weak.upgrade();
            Drag {
                owner: weak.clone(),
                card: id,
                revision: s
                    .and_then(|s| s.edit.source().ok())
                    .map_or(0, |d| d.revision),
            }
        }
    })
    .allowed({
        let weak = weak.clone();
        move || {
            weak.upgrade().is_some_and(|s| {
                s.edit.source().is_ok_and(|d| {
                    d.cards.iter().find(|c| c.id == id).is_some_and(|c| {
                        s.admit(
                            &d,
                            KanbanMove {
                                card: id,
                                column: c.column,
                                before: Some(id),
                            },
                        )
                        .is_ok()
                    })
                })
            })
        }
    });
    let grip = crate::container()
        .body(text("⠿").accessibility_hidden())
        .width(28.)
        .height(32.)
        .drag_source(source);
    let content = if let Some(template) = state.template.borrow().as_ref() {
        template(id, projection.clone())
    } else {
        Box::new(
            text(MaybeSignal::computed(move || {
                projection.get().map(|c| c.description).unwrap_or_default()
            }))
            .max_lines(2),
        )
    };
    let items = openapp_signals::derived_with_eq(|_: &Vec<MenuItem>, _| false, {
        let weak = weak.clone();
        move || {
            let Some(s) = weak.upgrade() else {
                return Vec::new();
            };
            let doc = s.edit.document();
            doc.columns
                .iter()
                .map(|column| {
                    let target = column.id;
                    let sink = openapp_signals::Event::new();
                    let weak = weak.clone();
                    sink.listen(move |_| {
                        if let Some(s) = weak.upgrade() {
                            s.action(
                                id,
                                KanbanMove {
                                    card: id,
                                    column: target,
                                    before: None,
                                },
                            )
                        }
                    });
                    MenuItem::item(column.title.clone(), None, "kanban.move", sink).enabled(
                        s.admit(
                            &doc,
                            KanbanMove {
                                card: id,
                                column: target,
                                before: None,
                            },
                        )
                        .is_ok(),
                    )
                })
                .collect()
        }
    });
    let before_items = openapp_signals::derived_with_eq(|_: &Vec<MenuItem>, _| false, {
        let weak = weak.clone();
        move || {
            let Some(s) = weak.upgrade() else {
                return Vec::new();
            };
            let doc = s.edit.document();
            doc.cards
                .iter()
                .filter(|card| card.id != id)
                .map(|card| {
                    let movement = KanbanMove {
                        card: id,
                        column: card.column,
                        before: Some(card.id),
                    };
                    let sink = openapp_signals::Event::new();
                    let weak = weak.clone();
                    sink.listen(move |_| {
                        if let Some(s) = weak.upgrade() {
                            s.action(id, movement)
                        }
                    });
                    let column = doc
                        .columns
                        .iter()
                        .find(|c| c.id == card.column)
                        .map(|c| c.title.clone())
                        .unwrap_or_default();
                    MenuItem::item(
                        crate::bundled_i18n::tr!(
                            "kanban-card-name",
                            item = card.title.clone(),
                            column = column
                        )
                        .into_owned(),
                        None,
                        "kanban.before",
                        sink,
                    )
                    .enabled(s.admit(&doc, movement).is_ok())
                })
                .collect()
        }
    });
    let mut menu = vec![
        MenuItem::submenu_dynamic(crate::bundled_i18n::live_message("kanban-to-column"), items),
        MenuItem::submenu_dynamic(
            crate::bundled_i18n::live_message("kanban-before"),
            before_items,
        ),
    ];
    for (key, action) in [
        ("kanban-up", Relative::Up),
        ("kanban-down", Relative::Down),
        ("kanban-top", Relative::Top),
        ("kanban-bottom", Relative::Bottom),
    ] {
        let sink = openapp_signals::Event::new();
        sink.listen({
            let weak = weak.clone();
            move |_| {
                if let Some(s) = weak.upgrade() {
                    s.relative(id, action)
                }
            }
        });
        // Offered only while it would change the order and the board admits it.
        let offered = openapp_signals::derived({
            let weak = weak.clone();
            move || {
                weak.upgrade().is_some_and(|s| {
                    let doc = s.edit.document();
                    State::relative_move(&doc, id, action)
                        .is_some_and(|movement| s.admit(&doc, movement).is_ok())
                })
            }
        });
        menu.push(
            MenuItem::item(
                crate::bundled_i18n::live_message(key),
                None,
                "kanban.position",
                sink,
            )
            .enabled_when(offered),
        );
    }
    let moves = crate::menu_button(MenuDef::new(
        crate::bundled_i18n::live_message("kanban-move"),
        menu,
    ))
    .disabled({
        let weak = weak.clone();
        MaybeSignal::computed(move || {
            weak.upgrade().is_none_or(|s| {
                let doc = s.edit.document();
                s.gate.is_read_only()
                    || doc.cards.iter().find(|c| c.id == id).is_none_or(|c| {
                        c.locked
                            || doc
                                .columns
                                .iter()
                                .any(|lane| lane.id == c.column && lane.locked)
                    })
            })
        })
    });
    Box::new(
        crate::container()
            .body(
                column()
                    .gap(openapp_style::SpacingStep::Sm)
                    .child(row().child(grip).child(select))
                    .child(content)
                    .child(moves),
            )
            .padding(12.)
            .background({
                let weak = weak.clone();
                MaybeSignal::computed(move || {
                    if weak.upgrade().is_some_and(|s| s.selected.get() == Some(id)) {
                        openapp_style::ThemeColor::from(openapp_style::ColorRole::Selection)
                            .with_opacity(40)
                    } else {
                        openapp_style::ThemeColor::from(openapp_style::ColorRole::Surface)
                    }
                })
            })
            .corner_radius(openapp_style::RadiusStep::Lg)
            .clip_content()
            .accessibility_label({
                let weak = weak.clone();
                MaybeSignal::computed(move || {
                    weak.upgrade().map_or_else(String::new, |s| {
                        if s.selected.get() == Some(id) {
                            crate::bundled_i18n::message("kanban-selected")
                        } else {
                            crate::bundled_i18n::message("kanban-card")
                        }
                    })
                })
            }),
    )
}

impl openapp_widget::Renderable for KanbanBoard {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(c, b)
    }
}
impl openapp_widget::Widget for KanbanBoard {
    fn mount(&self, _mount: &openapp_widget::MountCtx<'_>) {
        if let Some(handle) = &self.handle {
            handle.attach(&self.state);
        }
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.body.style_properties()
    }
    fn prepare_geometry(
        &self,
        c: &openapp_widget::GeometryCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.prepare_geometry(c, b)
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.body.ax_decl()
    }
    fn children(&self, o: &mut Vec<openapp_geo::WidgetId>) {
        openapp_widget::Widget::children(&self.body, o)
    }
    fn register_children(&mut self, a: &mut openapp_widget::WidgetArena) {
        if let Some(tail) = self.tail.take() {
            let area = crate::scroll_area(KanbanSurface {
                state: self.state.clone(),
                scroll: self.scroll.clone(),
                sizing: Default::default(),
            })
            .horizontal(true)
            .with_controller(self.scroll.clone())
            .fill()
            .min_height(0.);
            let mut body = std::mem::replace(&mut self.body, column()).child(area);
            for child in tail {
                body = body.child(child);
            }
            self.body = body;
        }
        self.body.register_children(a)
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
}
impl openapp_widget::Sizable for KanbanBoard {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl openapp_style::Styleable for KanbanBoard {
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
impl openapp_widget::Accessible for KanbanBoard {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        openapp_widget::Accessible::ax_decl_mut(&mut self.body)
    }
}
