//! Native appointment views over checked civil time and DocumentSession.
mod editor;
mod surface;
use crate::document_session::DocumentSession;
use crate::schedule_model::{apply_edit, date_key, error, zone_error};
pub use crate::schedule_model::{
    project_schedule, resolve_schedule_local, ScheduleCoverage, ScheduleDocument, ScheduleEdit,
    ScheduleEvent, ScheduleEventId, ScheduleFold, ScheduleMode, ScheduleProjection, ScheduleRange,
    ScheduleSegment, ScheduleWindow,
};
use crate::{column, text, Column, Property, PropertyError, PropertyErrorKind};
pub use openapp_civil::CivilTimeZone;
use openapp_civil::{CalendarDate, DateTime, Time};
use openapp_signals::{EffectHandle, MaybeSignal, ReadSignal, Signal};
use openapp_widget::{Accessible, Sizable, Widget};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
};
use surface::{Layout, Node, ScheduleSurface};
/// Raw local editor state. Gaps/folds remain here until Apply resolves them;
/// the authoritative document never stores an unresolved local clock.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleDraft {
    /// Original occurrence metadata; only title and checked range are edited.
    pub event: ScheduleEvent,
    /// Raw start clock, validated rather than normalized on Apply.
    pub start: DateTime,
    /// Raw end clock; all-day uses its date as an exclusive end.
    pub end: DateTime,
    /// All-day civil dates instead of timed instants.
    pub all_day: bool,
    /// Explicit choice for a repeated start clock.
    pub start_fold: ScheduleFold,
    /// Explicit choice for a repeated end clock.
    pub end_fold: ScheduleFold,
    /// Expected authoritative document revision.
    pub revision: u64,
}
impl ScheduleDraft {
    /// Seed a raw editor; accepting it still goes through checked commands.
    pub fn new(event: ScheduleEvent, start: DateTime, end: DateTime, revision: u64) -> Self {
        let all_day = matches!(event.range, ScheduleRange::AllDay(..));
        Self {
            event,
            start,
            end,
            all_day,
            start_fold: ScheduleFold::RequireChoice,
            end_fold: ScheduleFold::RequireChoice,
            revision,
        }
    }
}
type Policy = Rc<dyn Fn(&ScheduleDocument, &ScheduleEdit) -> Result<(), PropertyError>>;
struct State {
    edit: DocumentSession<ScheduleDocument>,
    alive: Cell<bool>,
    anchor: Signal<CalendarDate>,
    zone: Signal<CivilTimeZone>,
    mode: Signal<ScheduleMode>,
    selected: Signal<Option<ScheduleEventId>>,
    editor_open: Signal<bool>,
    creating: Signal<Option<ScheduleEventId>>,
    next_id: Cell<u64>,
    gate: std::rc::Rc<crate::editor::EditGate>,
    policy: RefCell<Option<Policy>>,
    projection: ReadSignal<Result<Arc<ScheduleProjection>, PropertyError>>,
    /// The projection's window, minted once for every handle.
    window: ReadSignal<Option<ScheduleWindow>>,
    editor: RefCell<Option<Property<ScheduleDraft>>>,
    preview: RefCell<Option<(ScheduleDocument, ScheduleEdit)>>,
    /// The viewport controller: the scheduler's own, or the one of the handle
    /// given with `with_handle` (replaced only before insert).
    scroll: RefCell<openapp_widget::ScrollController>,
    rows: openapp_widget::ItemRows<Node>,
    bounds: openapp_widget::GeometryBounds,
    layout: RefCell<Option<Rc<Layout>>>,
    layout_key: RefCell<Option<surface::LayoutKey>>,
    targets: RefCell<HashMap<Node, crate::button::ButtonActivation>>,
    pending_focus: Cell<Option<ScheduleEventId>>,
    focus: RefCell<Option<openapp_widget::FocusRequester>>,
    active: Cell<Option<(ScheduleEventId, u64)>>,
    /// The format-locale override ([`SchedulerView::locale`]); `None` follows the app.
    locale: RefCell<Option<crate::Locale>>,
    /// The mounted surface: a reveal goes through its enclosing viewport.
    mounted: Cell<Option<openapp_widget::MountedNode>>,
    status: Signal<String>,
    snap: Cell<i64>,
    hour_height: Cell<f32>,
}
impl State {
    /// The locale dates, times and durations format in: the builder's
    /// override, else the app's format locale (read subscribing).
    fn label_locale(&self) -> crate::Locale {
        crate::numeric_domain::format_locale(&self.locale.borrow())
    }
    fn check(
        &self,
        doc: &ScheduleDocument,
        edit: &ScheduleEdit,
        revision: Option<u64>,
    ) -> Result<(), PropertyError> {
        if !self.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "schedule-retired"));
        }
        self.edit.property.check_access()?;
        if self.gate.is_read_only() {
            return Err(error(PropertyErrorKind::ReadOnly, "schedule-read-only"));
        }
        if revision.is_some_and(|r| r != doc.revision) {
            return Err(error(PropertyErrorKind::Stale, "schedule-conflict"));
        }
        if !self.projection.get()?.complete {
            return Err(error(PropertyErrorKind::Unavailable, "schedule-incomplete"));
        }
        let mut next = doc.clone();
        apply_edit(&mut next, edit, &self.zone.peek())?;
        if let Some(policy) = self.policy.borrow().as_ref() {
            policy(&next, edit)?
        }
        Ok(())
    }
    fn command(&self, edit: ScheduleEdit, revision: Option<u64>) -> Result<bool, PropertyError> {
        let result = (|| {
            if self.preview.borrow().is_some() {
                return Err(error(PropertyErrorKind::Busy, "schedule-finish-edit"));
            }
            let source = self.edit.source()?;
            self.check(&source, &edit, revision)?;
            self.edit
                .edit(|next| apply_edit(next, &edit, &self.zone.peek()))
        })();
        match &result {
            Ok(true) => self
                .status
                .set(crate::bundled_i18n::message("schedule-applied")),
            Err(e) => self.edit.property.report_error(e.clone()),
            _ => {}
        }
        result
    }
    fn select(&self, id: ScheduleEventId) -> Result<(), PropertyError> {
        if !self.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "schedule-retired"));
        }
        if self
            .editor
            .borrow()
            .as_ref()
            .is_some_and(Property::is_dirty)
        {
            return Err(error(PropertyErrorKind::Busy, "schedule-finish-edit"));
        }
        if !self.edit.source()?.events.iter().any(|e| e.id == id) {
            return Err(error(PropertyErrorKind::Missing, "schedule-missing"));
        }
        self.creating.set_if_changed(None);
        self.selected.set_if_changed(Some(id));
        self.editor_open.set_if_changed(true);
        if let Some(editor) = self.editor.borrow().as_ref() {
            editor.cancel()
        }
        self.reveal(id);
        Ok(())
    }
    fn reveal(&self, id: ScheduleEventId) {
        if let Some(layout) = self.layout.borrow().as_ref() {
            if let Some((_, rect)) = layout
                .placements
                .iter()
                .find(|(key, _)| matches!(key,Node::Event(event,_) if *event==id))
            {
                if let Some(node) = self.mounted.get() {
                    node.reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ));
                }
            }
        }
    }
    fn focus_event(&self, id: ScheduleEventId) {
        self.pending_focus.set(Some(id));
        self.reveal(id);
        self.restore_focus()
    }
    fn restore_focus(&self) {
        if let Some(id) = self.pending_focus.get() {
            // An appointment shown on several days takes focus on its first one.
            let target = self
                .targets
                .borrow()
                .iter()
                .filter_map(|(key, value)| match key {
                    Node::Event(event, date) if *event == id => value
                        .focus_target()
                        .map(|target| ((date.year, date.month, date.day), target)),
                    _ => None,
                })
                .min_by_key(|(date, _)| *date)
                .map(|(_, target)| target);
            if let Some(target) = target {
                if let Some(focus) = *self.focus.borrow() {
                    focus.request(target)
                }
                self.pending_focus.set(None);
            }
        }
    }
}
/// Commands and read-only observations shared by every scheduler mode.
///
/// Create one up front with [`SchedulerViewHandle::new`] and give it to a
/// scheduler with [`SchedulerView::with_handle`](crate::SchedulerView::with_handle),
/// or take one from a built scheduler with [`SchedulerView::handle`](crate::SchedulerView::handle).
///
/// - **Before** a scheduler given this handle mounts, it is inert: fallible
///   commands refuse with [`PropertyErrorKind::Unavailable`](crate::PropertyErrorKind::Unavailable),
///   the others do nothing, and the signals read: no selection, week mode,
///   anchor 1970-01-01, zone UTC, the unavailable projection, no window and no error.
/// - **On a rebuild**, the new scheduler given the same handle attaches when it
///   mounts; signals and events taken before the first attach follow it.
/// - **After unmount**, the handle keeps the last scheduler, which refuses as retired.
///
/// The `*_signal()` accessors mint nothing per call: attached, they return the
/// scheduler's own signals; before the first attach, one cached signal per
/// accessor that follows the attach. A signal taken while attached belongs to
/// that scheduler: after a rebuild, take it again.
#[derive(Clone)]
pub struct SchedulerViewHandle {
    slot: openapp_widget::__private::HandleSlot<State>,
    applied: Rc<crate::property_inspector::HandleEvent<ScheduleDocument>>,
    /// The scheduler's viewport controller: a scheduler given this handle
    /// adopts it, so it is the same controller before mount, mounted and
    /// after a rebuild.
    scroll: openapp_widget::ScrollController,
}
impl Default for SchedulerViewHandle {
    fn default() -> Self {
        Self::new()
    }
}
impl SchedulerViewHandle {
    /// A handle with no scheduler yet: inert until a scheduler given it with
    /// [`SchedulerView::with_handle`](crate::SchedulerView::with_handle) mounts.
    pub fn new() -> Self {
        Self {
            slot: openapp_widget::__private::HandleSlot::new(),
            applied: crate::property_inspector::HandleEvent::new(),
            scroll: openapp_widget::ScrollController::new(),
        }
    }
    /// A handle attached to `state` now (the scheduler's own controls).
    fn attached_to(state: &Rc<State>) -> Self {
        let handle = Self {
            scroll: state.scroll(),
            ..Self::new()
        };
        handle.attach(state);
        handle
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
    /// The attached state, for the scheduler's own controls (always attached).
    fn st(&self) -> Rc<State> {
        self.slot
            .current()
            .expect("the scheduler's own handle is attached at construction")
    }
    /// Current authoritative document; never a separate event store.
    pub fn document(&self) -> Result<ScheduleDocument, PropertyError> {
        let state = self.state()?;
        if !state.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "schedule-retired"));
        }
        state.edit.source()
    }
    /// Apply one occurrence edit to the current document, whatever its
    /// revision. `Ok(false)` means the edit changed nothing. To refuse an edit
    /// prepared against an older document, use
    /// [`edit_at_revision`](Self::edit_at_revision).
    pub fn edit(&self, edit: ScheduleEdit) -> Result<bool, PropertyError> {
        let state = self.state()?;
        state.command(edit, None)
    }
    /// [`edit`](Self::edit), refused as [`PropertyErrorKind::Stale`](crate::PropertyErrorKind::Stale)
    /// unless the document is still at `revision`.
    pub fn edit_at_revision(
        &self,
        edit: ScheduleEdit,
        revision: u64,
    ) -> Result<bool, PropertyError> {
        let state = self.state()?;
        state.command(edit, Some(revision))
    }
    /// Preview through the existing DocumentSession. One base/revision remains
    /// fixed across previews; commit/cancel settles the whole gesture once.
    pub fn preview(&self, edit: ScheduleEdit) -> Result<(), PropertyError> {
        let state = self.state()?;
        let starting = state.preview.borrow().is_none();
        let result: Result<(), PropertyError> = (|| {
            let base = if starting {
                let source = state.edit.source()?;
                state.check(&source, &edit, Some(source.revision))?;
                let base = state.edit.begin()?;
                *state.preview.borrow_mut() = Some((base.clone(), edit.clone()));
                base
            } else {
                state.preview.borrow().as_ref().unwrap().0.clone()
            };
            state.check(&base, &edit, Some(base.revision))?;
            state
                .edit
                .preview(&base, |doc| apply_edit(doc, &edit, &state.zone.peek()))?;
            if let Some((_, last)) = state.preview.borrow_mut().as_mut() {
                *last = edit;
            }
            Ok(())
        })();
        if let Err(e) = &result {
            if starting {
                state.preview.borrow_mut().take();
                state.edit.cancel();
            }
            state.edit.property.report_error(e.clone());
        }
        result
    }
    /// Commit all previews as one revision/application occurrence.
    pub fn commit_preview(&self) -> Result<bool, PropertyError> {
        let state = self.state()?;
        if !state.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "schedule-retired"));
        }
        let Some((base, last)) = state.preview.borrow_mut().take() else {
            return Ok(false);
        };
        let result = (|| {
            let source = state.edit.source()?;
            state.check(&source, &last, Some(base.revision))?;
            state.edit.commit()
        })();
        if let Err(e) = &result {
            state.edit.cancel();
            state.edit.property.report_error(e.clone());
        }
        result
    }
    /// Discard the DocumentSession preview, preserving authoritative data.
    pub fn cancel_preview(&self) {
        let Some(state) = self.slot.current() else {
            return;
        };
        state.preview.borrow_mut().take();
        state.edit.cancel()
    }
    /// Select/reveal an original occurrence ID in all three modes.
    pub fn select(&self, id: ScheduleEventId) -> Result<(), PropertyError> {
        let state = self.state()?;
        state.select(id)
    }
    /// Selected occurrence ID, independent of a cross-midnight segment.
    pub fn selection_signal(&self) -> ReadSignal<Option<ScheduleEventId>> {
        self.slot
            .signal("selection", |s| s.selected.read_only(), || None)
    }
    /// Shared mode observation.
    pub fn mode_signal(&self) -> ReadSignal<ScheduleMode> {
        self.slot
            .signal("mode", |s| s.mode.read_only(), || ScheduleMode::Week)
    }
    /// Select Agenda, Day or Week; source instants/dates do not change.
    pub fn set_mode(&self, mode: ScheduleMode) {
        let Some(state) = self.slot.current() else {
            return;
        };
        if state.alive.get() {
            state.mode.set_if_changed(mode);
            if let Some(Node::Event(id, _)) = state.rows.focused_keys().first() {
                state.pending_focus.set(Some(*id));
            }
        }
    }
    /// Checked anchor date navigation.
    pub fn set_anchor(&self, date: CalendarDate) -> Result<(), PropertyError> {
        let state = self.state()?;
        if !state.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "schedule-retired"));
        }
        project_schedule(
            &state.edit.source()?,
            date,
            state.mode.peek(),
            &state.zone.peek(),
        )?;
        state.anchor.set_if_changed(date);
        state.scroll().scroll_to_top();
        Ok(())
    }
    /// Anchor date shared with the native CalendarView/DatePicker.
    pub fn anchor_signal(&self) -> ReadSignal<CalendarDate> {
        self.slot.signal(
            "anchor",
            |s| s.anchor.read_only(),
            || CalendarDate::from_ymd(1970, 1, 1),
        )
    }
    /// Change presentation zone without changing authoritative occurrence ranges.
    pub fn set_display_zone(&self, zone: CivilTimeZone) -> Result<(), PropertyError> {
        let state = self.state()?;
        if !state.alive.get() {
            return Err(error(PropertyErrorKind::Retired, "schedule-retired"));
        }
        project_schedule(
            &state.edit.source()?,
            state.anchor.peek(),
            state.mode.peek(),
            &zone,
        )?;
        if state
            .editor
            .borrow()
            .as_ref()
            .is_some_and(Property::is_dirty)
        {
            return Err(error(PropertyErrorKind::Busy, "schedule-finish-edit"));
        }
        state.zone.set_if_changed(zone);
        if let Some(editor) = state.editor.borrow().as_ref() {
            editor.cancel()
        }
        Ok(())
    }
    /// Current display zone.
    pub fn display_zone_signal(&self) -> ReadSignal<CivilTimeZone> {
        self.slot.signal(
            "zone",
            |s| s.zone.read_only(),
            || CivilTimeZone::named("UTC").expect("UTC resolves without a zone database"),
        )
    }
    /// Immutable checked visible projection; also useful for nonvisual consumers.
    pub fn projection_signal(&self) -> ReadSignal<Result<Arc<ScheduleProjection>, PropertyError>> {
        self.slot.signal(
            "projection",
            |s| s.projection.clone(),
            || Err(crate::property_inspector::unattached_handle_error()),
        )
    }
    /// Host async loaders capture this semantic identity and their source revision.
    /// Recheck both before publishing completion; cancellation alone is insufficient.
    pub fn window_signal(&self) -> ReadSignal<Option<ScheduleWindow>> {
        self.slot.signal("window", |s| s.window.clone(), || None)
    }
    /// Whether a loader result still belongs to the requested window/revision.
    pub fn accepts_window(&self, window: &ScheduleWindow, revision: u64) -> bool {
        let Some(state) = self.slot.current() else {
            return false;
        };
        state.alive.get()
            && state
                .edit
                .source()
                .is_ok_and(|doc| doc.revision == revision)
            && state.projection.get().is_ok_and(|p| p.window == *window)
    }
    /// Start a checked raw native creation draft with a fresh monotonic ID.
    pub fn begin_create(&self) -> Result<ScheduleEventId, PropertyError> {
        let state = self.state()?;
        if state.gate.is_read_only() {
            return Err(error(PropertyErrorKind::ReadOnly, "schedule-read-only"));
        }
        if !state.projection.get()?.complete {
            return Err(error(PropertyErrorKind::Unavailable, "schedule-incomplete"));
        }
        if state
            .editor
            .borrow()
            .as_ref()
            .is_some_and(Property::is_dirty)
        {
            return Err(error(PropertyErrorKind::Busy, "schedule-finish-edit"));
        }
        let source = state.edit.source()?;
        let next = state.next_id.get().max(
            source
                .events
                .iter()
                .map(|e| e.id.get())
                .max()
                .unwrap_or(0)
                .saturating_add(1),
        );
        if next > (u64::MAX - 9) / 9 {
            return Err(error(PropertyErrorKind::Limit, "schedule-limit"));
        }
        state.next_id.set(next + 1);
        state.selected.set_if_changed(None);
        state.creating.set(Some(ScheduleEventId::new(next)));
        state.editor_open.set_if_changed(true);
        if let Some(editor) = state.editor.borrow().as_ref() {
            editor.cancel()
        }
        Ok(ScheduleEventId::new(next))
    }
    /// Native raw editor session. Apply resolves zones and shares edit admission.
    pub fn editor(&self) -> Option<Property<ScheduleDraft>> {
        let state = self.slot.current()?;
        if state.alive.get() {
            state.editor.borrow().clone()
        } else {
            None
        }
    }
    /// The scheduler's two-axis viewport controller. A scheduler given this
    /// handle adopts it, so it is the same controller before mount (inert: no
    /// viewport yet), while mounted and across a rebuild.
    pub fn controller(&self) -> openapp_widget::ScrollController {
        self.scroll.clone()
    }
    /// Existing Property applied occurrence, for application persistence/history.
    pub fn applied(&self) -> openapp_signals::Event<ScheduleDocument> {
        match self.slot.current() {
            Some(state) => state.edit.property.applied(),
            None => self.applied.event(),
        }
    }
    /// Existing document error observation; `None` while there is nothing to report.
    pub fn error_signal(&self) -> ReadSignal<Option<PropertyError>> {
        self.slot
            .signal("error", |s| s.edit.property.error_signal(), || None)
    }
    /// Mounted native segment roots, for virtualization/identity tests.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn mounted_events_for_test(
        &self,
    ) -> Vec<(ScheduleEventId, CalendarDate, openapp_geo::WidgetId)> {
        let Some(state) = self.slot.current() else {
            return vec![];
        };
        let Ok(p) = state.projection.get() else {
            return vec![];
        };
        p.segments
            .iter()
            .filter_map(|segment| {
                state
                    .rows
                    .row_of(&Node::Event(segment.event, segment.date))
                    .map(|row| (segment.event, segment.date, row))
            })
            .collect()
    }
}
/// Agenda/day/week appointment editing. Explicit occurrences and all-day ranges
/// share native controls, one projection, one selection and one document session.
///
/// # Keyboard
///
/// With an appointment focused, Up and Down move to the previous and next
/// appointment of the visible window. Each appointment is one stop, in the
/// order the window shows them: by day, all-day appointments before timed
/// ones. An appointment that spans several days is a stop on its first
/// visible day only, and focus lands on that day's tile.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct SchedulerView {
    body: Column,
    /// The children after the scroll area, appended with it at insert.
    tail: Option<Vec<Box<dyn Widget>>>,
    state: Rc<State>,
    handle: Option<SchedulerViewHandle>,
    _observe: EffectHandle,
}
impl SchedulerView {
    /// Construct a checked scheduler over caller-owned authoritative data.
    pub fn new(
        source: impl Into<openapp_signals::SignalBinding<ScheduleDocument>>,
        anchor: CalendarDate,
        zone: CivilTimeZone,
    ) -> Result<Self, PropertyError> {
        Self::from_property(
            Property::bound(
                "schedule-document",
                crate::bundled_i18n::live_message("schedule-title"),
                source,
            ),
            anchor,
            zone,
        )
    }
    /// Integrate a host's existing compare/apply, validation and undo pipeline.
    pub fn from_property(
        property: Property<ScheduleDocument>,
        anchor: CalendarDate,
        zone: CivilTimeZone,
    ) -> Result<Self, PropertyError> {
        let edit = DocumentSession::new(property, ScheduleDocument::validate)?;
        project_schedule(&edit.source()?, anchor, ScheduleMode::Week, &zone)?;
        let anchor = Signal::new(anchor);
        let zone = Signal::new(zone);
        let mode = Signal::new(ScheduleMode::Week);
        let projection = openapp_signals::derived_with_eq(
            |a: &Result<Arc<ScheduleProjection>, PropertyError>, b| a == b,
            {
                let accepted = edit.property.clone();
                let draft = edit.property.draft_cell();
                let anchor = anchor.clone();
                let zone = zone.clone();
                let mode = mode.clone();
                move || {
                    match accepted.current() {
                        crate::PropertyValueState::Value(_) => {}
                        crate::PropertyValueState::Unavailable(reason) => {
                            return Err(PropertyError::new(PropertyErrorKind::Unavailable, reason))
                        }
                        crate::PropertyValueState::Mixed => {
                            return Err(error(PropertyErrorKind::Unavailable, "schedule-loading"))
                        }
                    }
                    project_schedule(&draft.get(), anchor.get(), mode.get(), &zone.get())
                        .map(Arc::new)
                }
            },
        );
        let next_id = edit
            .source()?
            .events
            .iter()
            .map(|e| e.id.get())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let state = Rc::new(State {
            edit,
            alive: Cell::new(true),
            anchor,
            zone,
            mode,
            window: openapp_signals::derived_with_eq(|a: &Option<ScheduleWindow>, b| a == b, {
                let projection = projection.clone();
                move || projection.get().ok().map(|p| p.window.clone())
            }),
            projection,
            selected: Signal::new(None),
            editor_open: Signal::new(false),
            creating: Signal::new(None),
            next_id: Cell::new(next_id),
            gate: crate::editor::EditGate::new(),
            policy: RefCell::new(None),
            editor: RefCell::new(None),
            preview: RefCell::new(None),
            scroll: RefCell::new(openapp_widget::ScrollController::new()),
            rows: openapp_widget::ItemRows::with_focus_tracking(None),
            bounds: Default::default(),
            layout: RefCell::new(None),
            layout_key: RefCell::new(None),
            targets: RefCell::new(HashMap::new()),
            pending_focus: Cell::new(None),
            focus: RefCell::new(None),
            active: Cell::new(None),
            locale: RefCell::new(None),
            mounted: Cell::new(None),
            status: Signal::new(String::new()),
            snap: Cell::new(900),
            hour_height: Cell::new(72.),
        });
        let weak = Rc::downgrade(&state);
        let observe = openapp_signals::guarded_root_effect({
            let weak = weak.clone();
            move || {
                let Some(s) = weak.upgrade() else { return };
                s.edit.property.sync_if_clean();
                let doc = s.edit.document();
                if s.active.get().is_some_and(|(_, r)| r != doc.revision) {
                    s.active.set(None);
                }
                if let Some(editor) = s.editor.borrow().as_ref() {
                    editor.sync_if_clean();
                }
            }
        });
        let handle = SchedulerViewHandle::attached_to(&state);
        let editor = editor::build(&handle);
        let controls = editor::controls(&handle);
        let status = MaybeSignal::computed({
            let weak = weak.clone();
            move || {
                weak.upgrade()
                    .map_or_else(String::new, |s| match s.projection.get() {
                        Ok(p) if !p.complete => p.status.clone(),
                        Err(e) => e.message().to_owned(),
                        _ => s.status.get(),
                    })
            }
        });
        let body = column()
            .fill()
            .gap(8.)
            .accessibility_label(crate::bundled_i18n::live_message("schedule-title"))
            .child(controls);
        // The scroll area joins the body when the scheduler is inserted, so a
        // handle given with `with_handle` supplies its controller first.
        let tail: Vec<Box<dyn Widget>> = vec![
            editor.into_boxed_widget(),
            crate::form_error_summary(state.edit.property.error_text()).into_boxed_widget(),
            text(status)
                .live_region(openapp_a11y::AxLiveRegion::Polite)
                .into_boxed_widget(),
        ];
        Ok(Self {
            body,
            tail: Some(tail),
            state,
            handle: None,
            _observe: observe,
        })
    }
    /// A [`SchedulerViewHandle`] attached to this scheduler now. For a handle
    /// that must exist before the scheduler (or outlive a rebuild), use
    /// [`Self::with_handle`].
    pub fn handle(&self) -> SchedulerViewHandle {
        SchedulerViewHandle::attached_to(&self.state)
    }
    /// Attach `handle` to this scheduler when it mounts (see
    /// [`SchedulerViewHandle`] for the before/after-mount contract).
    pub fn with_handle(mut self, handle: &SchedulerViewHandle) -> Self {
        *self.state.scroll.borrow_mut() = handle.scroll.clone();
        self.handle = Some(handle.clone());
        self
    }
    /// Refuse edits reactively; reading, selection and navigation remain available.
    pub fn read_only(self, value: impl Into<MaybeSignal<bool>>) -> Self {
        self.state.gate.set_read_only(value.into());
        self
    }
    /// Host booking/capacity validation, before the existing atomic apply.
    pub fn edit_policy(
        self,
        policy: impl Fn(&ScheduleDocument, &ScheduleEdit) -> Result<(), PropertyError> + 'static,
    ) -> Self {
        *self.state.policy.borrow_mut() = Some(Rc::new(policy));
        self
    }
    /// Format dates, times and durations in `locale` instead of the app's
    /// format locale. An override: the view then does not follow a live
    /// locale switch.
    // AP#11-DEFERRED: locale override for displayed dates and times (the format-locale builder every formatting widget carries); the shipped examples follow the app's format locale, so the framework has no call site. Intended consumer = an app pinning one SchedulerView to a fixed locale.
    pub fn locale(self, locale: crate::Locale) -> Self {
        *self.state.locale.borrow_mut() = Some(locale);
        self
    }
    /// Elapsed-second gesture snap, independent of exact native editors.
    pub fn snap_seconds(self, seconds: i64) -> Self {
        if (1..=86400).contains(&seconds) {
            self.state.snap.set(seconds)
        }
        self
    }
    /// Elapsed-hour height in logical pixels, scaled for accessibility text.
    pub fn hour_height(self, height: f32) -> Self {
        if height.is_finite() && (24. ..=240.).contains(&height) {
            self.state.hour_height.set(height)
        }
        self
    }
}
impl Drop for SchedulerView {
    fn drop(&mut self) {
        if self.state.preview.borrow_mut().take().is_some() {
            self.state.edit.cancel();
        }
        self.state.alive.set(false);
    }
}
/// Construct the same SchedulerView implementation.
///
/// An invalid document, anchor or zone is refused with a [`PropertyError`](crate::PropertyError); see [`SchedulerView::new`](crate::SchedulerView::new).
pub fn scheduler_view(
    source: impl Into<openapp_signals::SignalBinding<ScheduleDocument>>,
    anchor: CalendarDate,
    zone: CivilTimeZone,
) -> Result<SchedulerView, PropertyError> {
    SchedulerView::new(source, anchor, zone)
}

impl openapp_widget::Renderable for SchedulerView {
    fn paint(
        &self,
        c: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.body.paint(c, b)
    }
}
impl openapp_widget::Widget for SchedulerView {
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
            let scroll = self.state.scroll();
            let area = crate::scroll_area(ScheduleSurface {
                state: self.state.clone(),
                sizing: Default::default(),
            })
            .horizontal(true)
            .with_controller(scroll)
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
impl openapp_widget::Sizable for SchedulerView {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing(&self.body)
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        openapp_widget::Sizable::sizing_mut(&mut self.body)
    }
}
impl openapp_style::Styleable for SchedulerView {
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
impl openapp_widget::Accessible for SchedulerView {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        openapp_widget::Accessible::ax_decl_mut(&mut self.body)
    }
}
