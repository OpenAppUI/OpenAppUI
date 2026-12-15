//! [`EventLogPane`] — the
//! chronological event log Widget pane, **scrollable via a virtualized
//! `VirtualList` inside a single-translate `ScrollArea`**.
//!
//! # Composition
//!
//! The pane is a STRUCTURAL CONTAINER that hosts one child subtree:
//!
//! ```text
//! scroll_area( fill_width_host( virtual_list(model)
//!                                   .row_height(ROW_HEIGHT)
//!                                   .scroll(controller)
//!                                   .parent_offset_windowing(true) ) )
//!     .with_controller(controller)
//! ```
//!
//! ONE shared [`openapp_widgets::ScrollController`] drives BOTH the inner
//! `VirtualList`'s visible-window selection AND the wrapping `ScrollArea`'s
//! SINGLE runtime `translate(-offset)` (the runtime applies it once at
//! `paint_subtree`). The `parent_offset_windowing(true)` mode drops
//! the `VirtualList`'s own `- oy` self-translate, so the two never
//! double-translate. The `ScrollArea` owns the scrollbar overlay, the wheel /
//! keyboard handling, and the `scroll_area::scroll` trace emit — so a wheel
//! over the pane emits the gate-mandated `scroll_area::scroll`
//! Event with ZERO DevTools-side emit code.
//!
//! # Row model — the ring→`VecModel` adapter (B2)
//!
//! Each pane retains an `Rc<openapp_model::VecModel<String>>` row model. The
//! formatted row string (the human row, `event_log_view::RowContext::row_text`) is
//! the row payload. The model is **seeded ONCE** at construction from the live
//! Event Log projection `event_log_view::visible_records` (the inspected
//! app(s)' events — the `UserEventsOnly` ORIGIN-window complement of the
//! DevTools window — minus the dispatch companion its input
//! rows fold in, and minus pointer motion unless the header's "Pointer motion"
//! toggle shows it; the status-bar count is the same projection),
//! re-seeded whole when that toggle flips, stored
//! **newest-at-index-0** (mirroring the leaf's
//! `.iter().rev()`), so the `VirtualList` window first-index 0 == newest
//! (LOCKED decision 1 — newest-first). New events are pushed INCREMENTALLY
//! (one [`openapp_model::VecModel::push`] per new matching record — NOT a
//! per-frame full rebuild), BOUNDED per frame to a small batch (BUG #2 Part 2);
//! the `VirtualList`'s `register_children` `Subscription` marks paint-dirty on
//! each `ListChange`, which RETIRES the old `wants_continuous_repaint()->true`
//! full-ring-scan-per-frame redraw in favor of reactive repaint-on-change.
//!
//! The shared model + controller + cap + bounded follow-tail absorption live in
//! [`super::scroll_rows::RingRowBuffer`] (de-duplicated with the sibling
//! [`super::signal_backtrace`] pane); this pane supplies only the EventLog
//! formatter + projection.
//!
//! **Honesty (carried from SCROLL_SCOPE B1):** the win is virtualized PAINT, NOT
//! memory-laziness. The pane still observes the ring to discover new rows; it
//! does NOT "only touch ~100 records".
//!
//! # Follow-tail (LOCKED decision 2)
//!
//! Newest-first ⇒ the newest edge is the TOP (`offset.y == 0`). The policy is
//! the scroll engine's: the pane's ScrollArea declares
//! `anchor_leading` over the buffer's cumulative prepend height, so WHILE
//! parked at the newest edge the view stays at the top (the newest row shows),
//! and WHILE scrolled away (`offset.y > 0`) the view is NOT yanked — the engine
//! moves the offset by EXACTLY the rows prepended × `ROW_HEIGHT` at its next
//! commit, keeping the user on the same old rows. Following resumes when the
//! user scrolls back to `offset.y == 0`.
//!
//! # Cap toggle (LOCKED decision 3 — uncapped by default)
//!
//! There is NO row cap by default: the dev `cap: Signal<Option<usize>>` defaults
//! to `None` (uncapped → the trace ring's own 10k oldest-first FIFO is the only
//! hard bound). A dev opts into a cap via [`EventLogPane::set_cap`]; when
//! `Some(n)` the push hook bounds the model to `n` via
//! [`openapp_model::VecModel::remove`]`(0)` (the oldest-first FIFO replacing the
//! old `MAX_ROWS` paint cap). [`EventLogPane::row_model`]`().len()` directly
//! reflects the active cap.
//!
//! # `EventLogPaneWidget` paint span (gate `pane_paints` dimension)
//!
//! The adopted pane's `paint()` emits a `widget::paint` `SpanEnter` carrying the
//! field `widget_kind="EventLogPaneWidget"`, MIRRORING the `FpsOverlay` precedent
//! (`overlays.rs`). This is REQUIRED because the cross-cut gate's
//! `count_widget_paint_with_kind` helper filters on field `widget_kind`, whereas
//! the runtime's automatic `widget::paint` span carries field `type_name`.
//!
//! # Theme witness
//!
//! Per-row text color reads `ctx.theme.color` per paint; the pane background
//! reads `ctx.theme.background` (via `chrome_fallback::paint_pane_surface`).
//!
//! # No-feedback-loop rule
//!
//! Reads ONLY the ring buffer via [`crate::with_current_subscriber`]. No
//! subscription to inspected widget state.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_model::{FilteredListModel, ListModel, Selection, SelectionMode, VecModel};
use openapp_signals::ReadSignal;
use openapp_signals::Signal;
use openapp_text::LaidOutParagraph;
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{scroll_area, virtual_list, ScrollController, ScrollbarMode};

use crate::inner::event_log_view::{
    event_log_setting, visible_records, EventLogSetting, LogShown, RowContext,
};
use crate::inner::panes_widget::scroll_rows::{RingProjection, RingRowBuffer};

/// Per-row line height in logical pixels (matches body font_size 14pt +
/// 4pt leading per the macOS HIG monospace-line convention). Shared by the
/// `VirtualList` row template + the leading anchor's per-row unit.
const ROW_HEIGHT: f32 = 18.0;

/// Body font size for row text. Mirrors the 12pt "monospace dev-tools
/// console" convention used by Safari Web Inspector + Chrome DevTools'
/// Console panel.
const FONT_SIZE: f32 = 12.0;

/// The width the header's "Pointer motion" toggle takes at the band's
/// right end.
const MOTION_TOGGLE_WIDTH: f32 = 140.0;

/// The width the header's "Framework" toggle (the framework's own
/// signal writes) takes, left of the "Pointer motion" toggle.
const FRAMEWORK_TOGGLE_WIDTH: f32 = 114.0;

/// The header's two toggles' widths in a pane `width` wide: the motion toggle
/// first, the framework toggle in what remains (0 when nothing does).
fn toggle_widths(width: f32) -> (f32, f32) {
    let band = (width - 8.0).max(0.0);
    let motion = MOTION_TOGGLE_WIDTH.min(band);
    (motion, FRAMEWORK_TOGGLE_WIDTH.min(band - motion))
}

/// A row's text inset inside its row: the rows sit inside the
/// pane surface ([`crate::inner::chrome_fallback::pane_card_rows`], 5 px in from the
/// pane), so the text keeps its place 8 px in from the pane.
const ROW_TEXT_INSET: f32 = 3.0;

/// EventLog Widget pane — renders the events from the DevTools ring buffer as a
/// **scrollable, virtualized** vertical list of text rows (newest-first,
/// follow-tail, uncapped-by-default with a dev cap toggle).
///
/// # Construction
///
/// - [`Self::new`] — owns a fresh [`ScrollController`].
/// - [`Self::with_scroll`] — share an externally-owned [`ScrollController`]
///   (the seam the follow-tail `at_newest_edge` derives from).
///
/// Both seed the row model once from the live ring (newest-at-index-0).
///
/// # Lifecycle
///
/// The pane is constructed + arena-registered once at DevTools-window startup.
/// Its child `ScrollArea(VirtualList)` subtree is migrated into the arena by
/// [`Renderable`]/[`Widget::register_children`]; the runtime's `paint_subtree`
/// walk paints it with the single scroll translate. New events are pushed into
/// the model via [`Self::push_row`] (or synced from the ring during paint).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct EventRow {
    sequence: Option<usize>,
    pub(super) text: String,
}
impl EventRow {
    /// Resolve live contents by append identity so a coalesced tail or an
    /// eviction between paint and Copy cannot yield stale clipboard data.
    /// The text is the row as the log shows it.
    pub(super) fn current_text(&self) -> Option<String> {
        match self.sequence {
            Some(sequence) => crate::with_current_subscriber(|sub| {
                sub.activity_record_at(sequence)
                    .map(|record| RowContext::new(sub).row_text(sequence, record))
            })
            .flatten(),
            None => Some(self.text.clone()),
        }
    }

    /// The row's selection key: its record's append sequence (stable
    /// while a coalesced tail rewrites its text), or the text of a row pushed
    /// without a record.
    pub(super) fn key(&self) -> EventRowKey {
        match self.sequence {
            Some(sequence) => EventRowKey::Record(sequence),
            None => EventRowKey::Unrecorded(self.text.clone()),
        }
    }
}

/// The Event Log selection's key ([`EventRow::key`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum EventRowKey {
    /// A row with a ring record: its append sequence.
    Record(usize),
    /// A row pushed without a record: its text.
    Unrecorded(String),
}

/// The selected rows of `rows`, in display order (newest first).
pub(super) fn selected_rows<M: ListModel<Item = EventRow> + ?Sized>(
    rows: &M,
    selection: &Selection<EventRowKey>,
) -> Vec<EventRow> {
    if selection.is_empty() {
        return Vec::new();
    }
    (0..rows.len())
        .filter_map(|i| rows.item(i))
        .filter(|row| selection.contains(&row.key()))
        .collect()
}

/// What Copy puts on the clipboard for `rows`: each row as the log
/// shows it now, one per line; `None` when no row resolves.
pub(super) fn copy_text(rows: &[EventRow]) -> Option<String> {
    let lines: Vec<String> = rows.iter().filter_map(EventRow::current_text).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The Export button's document: a JSON array with one structured
/// record per row (session time, kind, name, summary, fields as an object of
/// typed values — [`RowContext::export_record`]). A row whose record has left
/// the kept activity (or a row pushed without one) exports its shown text as
/// `{"summary": …}`.
pub(super) fn export_document(rows: &[EventRow]) -> String {
    let summary = |row: &EventRow| {
        format!(
            "{{\"summary\":\"{}\"}}",
            crate::inner::panes::json_escape(&row.text)
        )
    };
    let records = crate::with_current_subscriber(|sub| {
        let context = RowContext::new(sub);
        rows.iter()
            .map(|row| {
                row.sequence
                    .and_then(|sequence| {
                        sub.activity_record_at(sequence)
                            .map(|record| context.export_record(sequence, record))
                    })
                    .unwrap_or_else(|| summary(row))
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_else(|| rows.iter().map(summary).collect());
    format!("[{}]\n", records.join(",\n"))
}

struct EventSourceRows {
    model: Rc<VecModel<String>>,
    sequences: Rc<RefCell<std::collections::VecDeque<Option<usize>>>>,
}
impl ListModel for EventSourceRows {
    type Item = EventRow;
    fn len_untracked(&self) -> usize {
        self.model.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<EventRow> {
        self.model.item_untracked(index).map(|text| EventRow {
            sequence: self.sequences.borrow().get(index).copied().flatten(),
            text,
        })
    }
}

impl openapp_model::ModelPublisher for EventSourceRows {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.model.notifier()
    }
}

struct FilteredRows(Rc<dyn ListModel<Item = EventRow>>);
impl ListModel for FilteredRows {
    type Item = EventRow;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<EventRow> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for FilteredRows {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// Virtualized event console with reactive search and platform-backed actions.
pub struct EventLogPane {
    query: Signal<String>,
    refresh_filter: Box<dyn Fn()>,
    filtered: Rc<FilteredRows>,
    last_query: RefCell<String>,
    normalized_query: Rc<RefCell<String>>,
    /// The selected rows, keyed: a click selects one, Shift+click the
    /// range from the anchor, Cmd (Ctrl) +click toggles one — the framework's
    /// one row-click routine (`openapp_widgets::press_row`).
    selection: Signal<Selection<EventRowKey>>,
    actions: RefCell<Option<Box<dyn Widget>>>,
    actions_id: Cell<Option<WidgetId>>,
    search_id: Cell<Option<WidgetId>>,
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The shared ring→`VecModel` row-buffer substrate (the model + controller +
    /// cap + bounded follow-tail absorption), single-sourced in
    /// [`super::scroll_rows`] and shared with [`super::signal_backtrace`]. This
    /// pane supplies only the EventLog formatter + projection; the buffer owns
    /// the newest-first / follow-tail / cap / bounded-sync policy.
    buffer: RingRowBuffer,
    /// The `scroll_area(fill_width_host(virtual_list(..)))` child subtree,
    /// taken into the arena at `register_children`. `None` afterward.
    child: RefCell<Option<Box<dyn Widget>>>,
    /// The minted arena id of the `ScrollArea` child, post-registration.
    child_id: Cell<Option<WidgetId>>,
    /// The shared log setting (pointer motion, framework
    /// signals) the projection reads.
    setting: Rc<EventLogSetting>,
    /// The setting the rows were last projected with.
    projected: Cell<LogShown>,
    /// The header's "Pointer motion" toggle, taken into the arena at
    /// `register_children`.
    motion_toggle: RefCell<Option<Box<dyn Widget>>>,
    motion_toggle_id: Cell<Option<WidgetId>>,
    /// The header's "Framework" toggle (the framework's own signal
    /// writes), likewise.
    framework_toggle: RefCell<Option<Box<dyn Widget>>>,
    framework_toggle_id: Cell<Option<WidgetId>>,
}

/// The selected rows of one or more Event Log panes over the same ring
/// (see [`EventLogPane::sharing`]).
#[derive(Clone)]
pub(crate) struct EventLogSelection(Signal<Selection<EventRowKey>>);

impl EventLogSelection {
    pub(crate) fn new() -> Self {
        Self(Signal::new(Selection::new(
            SelectionMode::MultipleWithModifier,
        )))
    }
}

impl EventLogPane {
    /// Construct an `EventLogPane` owning a fresh [`ScrollController`].
    ///
    /// Seeds the row model once from the live ring (newest-at-index-0) and
    /// builds the `scroll_area(fill_width_host(virtual_list(..)))` child.
    #[must_use]
    pub fn new() -> Self {
        Self::with_scroll(ScrollController::new())
    }

    /// Construct an `EventLogPane` sharing an externally-owned
    /// [`ScrollController`].
    ///
    /// This is the controller-bearing follow-tail constructor: the pane derives
    /// `at_newest_edge` from this exact `controller.offset` Signal (newest-first
    /// ⇒ at the newest edge iff `offset.y == 0`), and the wrapping `ScrollArea`
    /// single-translates from the SAME controller, so the offset drives both
    /// windowing and the runtime translate.
    #[must_use]
    pub fn with_scroll(controller: ScrollController) -> Self {
        Self::build(controller, EventLogSelection::new())
    }

    /// An Event Log over a `selection` other Event Logs share (the
    /// DevTools window's wide and narrow Input workspaces: a resize across
    /// the breakpoint keeps the selected rows).
    #[must_use]
    pub(crate) fn sharing(selection: &EventLogSelection) -> Self {
        Self::build(ScrollController::new(), selection.clone())
    }

    fn build(controller: ScrollController, selection: EventLogSelection) -> Self {
        // The shared buffer seeds the model ONCE from the EventLog projection
        // (newest-first) + primes the controller content extent. The projection
        // formats the bounded new tail `[absorbed, absorbed+max_new)` of
        // `EventLog::entries` (the `UserEventsOnly` ORIGIN-window complement —
        // every attributed window except the DevTools window; P4.7c Option B).
        let setting = event_log_setting();
        let projection_setting = Rc::clone(&setting);
        let buffer = RingRowBuffer::new(
            controller.clone(),
            ROW_HEIGHT,
            Box::new(move |sub, absorbed, max_new| {
                event_log_projection(sub, absorbed, max_new, projection_setting.shown_untracked())
            }),
        );
        let motion_toggle = Box::new(openapp_widgets::checkbox(
            "Pointer motion".to_string(),
            setting.motion_signal(),
        )) as Box<dyn Widget>;
        let framework_toggle = Box::new(openapp_widgets::checkbox(
            "Framework".to_string(),
            setting.framework_signal(),
        )) as Box<dyn Widget>;

        let query = Signal::new(String::new());
        let normalized_query = Rc::new(RefCell::new(String::new()));
        let query_for_filter = normalized_query.clone();
        let predicate = move |row: &EventRow| {
            row.text
                .to_lowercase()
                .contains(query_for_filter.borrow().as_str())
        };
        let filtered_model = Rc::new(FilteredListModel::new(
            Rc::new(EventSourceRows {
                model: buffer.model().clone(),
                sequences: buffer.sequence_map(),
            }),
            predicate,
        ));
        // The predicate reads `normalized_query` (a cell, not a signal), so the
        // pane re-applies the filter when it rewrites the query.
        let refresh_model = filtered_model.clone();
        let refresh_filter: Box<dyn Fn()> = Box::new(move || refresh_model.refilter());
        let filtered = Rc::new(FilteredRows(filtered_model));
        let view_query = normalized_query.clone();
        buffer.set_visible_view(
            filtered.clone(),
            Rc::new(move |row| row.to_lowercase().contains(view_query.borrow().as_str())),
        );
        let selection = selection.0;
        let actions = Box::new(super::event_log_actions::EventLogActions::new(
            query.clone(),
            selection.clone(),
            filtered.clone(),
        )) as Box<dyn Widget>;
        let child = build_scroll_child(
            filtered.clone(),
            controller,
            buffer.leading_inserted(),
            selection.clone(),
        );

        Self {
            query,
            refresh_filter,
            filtered,
            selection,
            last_query: RefCell::new(String::new()),
            normalized_query,
            actions: RefCell::new(Some(actions)),
            actions_id: Cell::new(None),
            search_id: Cell::new(None),
            geometry_bounds: Default::default(),
            buffer,
            child: RefCell::new(Some(child)),
            child_id: Cell::new(None),
            projected: Cell::new(setting.shown_untracked()),
            setting,
            motion_toggle: RefCell::new(Some(motion_toggle)),
            motion_toggle_id: Cell::new(None),
            framework_toggle: RefCell::new(Some(framework_toggle)),
            framework_toggle_id: Cell::new(None),
        }
    }

    /// The ring→`VecModel` row model (the band-aid-immune cap-toggle observable:
    /// `row_model().len()` reflects the active cap). Newest-at-index-0.
    #[must_use]
    pub fn row_model(&self) -> &Rc<VecModel<String>> {
        self.buffer.model()
    }

    /// The dev cap-toggle `Signal` (`None` = uncapped, default). Reading it
    /// here lets tests / dev affordances observe the current cap.
    #[must_use]
    pub fn cap(&self) -> ReadSignal<Option<usize>> {
        self.buffer.cap().read_only()
    }

    /// Toggle the dev row cap. `None` = uncapped (the ring's own 10k FIFO is
    /// the only bound); `Some(n)` bounds the model to its `n` newest rows via
    /// oldest-first FIFO, applied immediately so `row_model().len()` reflects
    /// the cap at once.
    pub fn set_cap(&self, cap: Option<usize>) {
        self.buffer.set_cap(cap);
    }

    /// Push ONE new formatted row into the model (newest-first: a PREPEND at
    /// index 0), running the follow-tail policy + the cap bound.
    ///
    /// This is the incremental adapter-push entrypoint — one new record → one
    /// `VecModel` insert, NOT a full-ring rebuild. It is also WHERE the
    /// follow-tail policy runs:
    ///
    /// * AT the newest edge (`offset.y == 0`): the view stays at the top, so
    ///   the new newest row is visible.
    /// * SCROLLED away (`offset.y > 0`): the view is not yanked — the scroll
    ///   area's leading anchor moves `offset.y` by `+ROW_HEIGHT` at its next
    ///   commit, so the user stays on the same old rows.
    pub fn push_row(&mut self, row: String) {
        self.buffer.push_row(row);
    }

    /// Incrementally sync the model with the live ring during paint: push any
    /// trace records that arrived since the last sync (newest-first, BOUNDED to
    /// the per-frame batch), so a live pane surfaces new events without a
    /// per-frame full rebuild.
    fn sync_from_ring(&self) {
        let query = self.query.get();
        if *self.last_query.borrow() != query {
            *self.normalized_query.borrow_mut() = query.to_lowercase();
            (self.refresh_filter)();
            *self.last_query.borrow_mut() = query;
            self.clear_selection();
            self.buffer.controller().scroll_to_top();
            self.buffer.refresh_view_extent();
        }
        // D-11 / D-04 — a header toggle changes the projection itself:
        // rebuild the rows from it at once. A tracked read, so flipping a
        // toggle repaints this pane.
        let shown = self.setting.shown();
        if self.projected.replace(shown) != shown {
            self.clear_selection();
            self.buffer.reseed();
        }
        let generation = self.buffer.reset_generation();
        self.buffer.sync_from_ring();
        if generation != self.buffer.reset_generation() {
            self.clear_selection();
        } else if !self.selection.peek().is_empty() {
            // A selected row the log no longer shows (evicted, filtered out)
            // leaves the selection; no other row takes its place.
            let shown: std::collections::HashSet<EventRowKey> = (0..self.filtered.len())
                .filter_map(|i| self.filtered.item(i))
                .map(|row| row.key())
                .collect();
            Selection::retain_present(&self.selection, |key: &EventRowKey| shown.contains(key));
        }
    }

    fn clear_selection(&self) {
        self.selection.update_if_changed(|s| s.clear());
    }

    /// A left press on display row `index` (or below the rows):
    /// through the framework's one row-click routine, over the shown rows.
    fn press_row(&self, index: usize, modifiers: openapp_platform::Modifiers) {
        let Some(row) = self.filtered.item(index) else {
            // Below the last row: a plain press clears the selection.
            if !modifiers.shift && !modifiers.accelerator_class() {
                self.clear_selection();
            }
            return;
        };
        let order = openapp_model::OrderSnapshot::indexed(
            (0..self.filtered.len())
                .map(|i| self.filtered.item(i).map(|row| row.key()))
                .collect(),
        );
        openapp_widgets::press_row(&self.selection, row.key(), modifiers, order);
    }

    /// Case-insensitive substring search over the formatted event rows.
    pub fn search_query(&self) -> ReadSignal<String> {
        self.query.read_only()
    }

    /// **Test-support writer** (the query is read-only outside tests) —
    /// stands in for typing into the pane's search field.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_search_query_for_test(&self, query: String) {
        self.query.set(query);
    }

    /// The visible filtered rows, newest first. Selection and export use this view.
    pub fn visible_rows(&self) -> Vec<String> {
        (0..self.filtered.len())
            .filter_map(|i| self.filtered.item(i).map(|row| row.text))
            .collect()
    }

    /// The JSON document the Export button writes (newest first):
    /// one structured record per event — the selected rows when any are
    /// selected, else every visible row.
    pub fn export_json(&self) -> String {
        export_document(&export_rows(&*self.filtered, &self.selection.peek()))
    }
}

/// The EventLog ring projection (the per-pane parameter the shared
/// [`RingRowBuffer`] drives): the bounded new tail `[absorbed, …)` of the ONE
/// Event Log projection ([`visible_records`] — the inspected app's activity,
/// pointer motion and framework signals per the log setting; the
/// status bar counts the same
/// records), each rendered as a row for people, oldest-first.
/// Only the bounded tail is rendered, never the whole projection each frame.
///
/// The DevTools window id to exclude is read at projection time from
/// [`devtools_opened_window_raw`](crate::inner::window::devtools_opened_window_raw)
/// — N-window-general and always current (the window may not have opened when
/// this pane was constructed; reading at projection time, not construction time,
/// avoids capturing a stale `0`).
fn event_log_projection(
    sub: &crate::inner::subscriber::DevToolsSubscriber,
    absorbed: usize,
    max_new: usize,
    shown: LogShown,
) -> RingProjection {
    let devtools_window = crate::inner::window::devtools_opened_window_raw();
    let context = RowContext::new(sub);
    RingProjection::from_activity_rows(
        sub,
        absorbed,
        max_new,
        visible_records(sub, devtools_window, shown)
            .filter(|(seq, _)| *seq >= absorbed)
            .map(|(seq, record)| (seq, context.row_text(seq, record))),
    )
}

/// The rows Export writes: the selection, or every shown row when
/// nothing is selected.
pub(super) fn export_rows<M: ListModel<Item = EventRow> + ?Sized>(
    rows: &M,
    selection: &Selection<EventRowKey>,
) -> Vec<EventRow> {
    if selection.is_empty() {
        (0..rows.len()).filter_map(|i| rows.item(i)).collect()
    } else {
        selected_rows(rows, selection)
    }
}

impl Default for EventLogPane {
    fn default() -> Self {
        Self::new()
    }
}

/// Build the `scroll_area(fill_width_host(virtual_list(..)))` child subtree.
///
/// The inner `VirtualList` runs in `parent_offset_windowing(true)` mode
/// over the shared `model` + `controller`; the `FillWidthHost` gives it a
/// DEFINITE width (a bare `virtual_list` as ScrollArea content solves
/// `MaxContent×MaxContent` and `VirtualList::measure_context` reports
/// `width.unwrap_or(0.0)` → zero width → the runtime's `skip_self` damage filter
/// skips its paint, so NO rows paint). The wrapping `ScrollArea` shares the SAME
/// `controller` (`.with_controller`) so the single runtime translate + the
/// scrollbar overlay + the B3 `scroll_area::scroll` wheel trace all live on it.
fn build_scroll_child(
    model: Rc<FilteredRows>,
    controller: ScrollController,
    leading_inserted: openapp_signals::ReadSignal<f64>,
    selection: Signal<Selection<EventRowKey>>,
) -> Box<dyn Widget> {
    // The rows' extent for the host (a clone of the shared model).
    let rows = Rc::clone(&model);
    // The per-row template: one row string → a monospace console paragraph,
    // painted at the row rect's top-left inset.
    let list = virtual_list(model, move |row: &EventRow, _| {
        RowText(row.clone(), selection.clone())
    })
    .row_height(ROW_HEIGHT)
    .scroll(controller.clone())
    .parent_offset_windowing(true);

    let host = FillWidthHost::new(
        Box::new(list) as Box<dyn Widget>,
        Rc::new(move || rows.len() as f32 * ROW_HEIGHT),
    );

    Box::new(crate::inner::chrome_fallback::graphite_scrollbar(
        scroll_area(host)
            .with_controller(controller)
            // w7-15b (D4) — a prepend keeps a scrolled-away reader on the same
            // rows; at the top the newest shows (the engine's anchor).
            .anchor_leading(leading_inserted)
            .show_scrollbar(ScrollbarMode::Auto),
    )) as Box<dyn Widget>
}

// ─────────────────────────────────────────────────────────────────────────
// RowText — a leaf widget that paints ONE row string in the console
// monospace convention. The `VirtualList` row template builds one per visible
// row (stack-local; never enters the arena).
// ─────────────────────────────────────────────────────────────────────────
struct RowText(EventRow, Signal<Selection<EventRowKey>>);

impl Renderable for RowText {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if self.1.get().contains(&self.0.key()) {
            ctx.painter.fill_rect(
                bounds,
                &openapp_paint::Paint::Solid(crate::inner::devtools_palette::ACCENT_MUTED),
            );
        }
        let (_bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        // du-10 (V2) — elide each console row to its width so a long event line
        // no longer hard-cuts mid-word at the card edge. The row keeps the
        // pane's own 12px console font (kept over the kit's 13px `row` to
        // preserve the log's density — the maker's choice per the card), and
        // the elision goes through the SAME `pane_kit::elide_to_width` mechanism
        // the kit rows use, so no row can forget it.
        let avail =
            (bounds.size.width - ROW_TEXT_INSET - crate::inner::pane_kit::ROW_RIGHT_PAD).max(0.0);
        let shown = crate::inner::pane_kit::elide_to_width(&self.0.text, FONT_SIZE, avail);
        let paragraph = LaidOutParagraph::from_simple_string(
            &shown,
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(
            &paragraph,
            Point::new(bounds.origin.x + ROW_TEXT_INSET, bounds.origin.y),
        );
    }
}

impl Widget for RowText {
    // U5-1 a3 — one fixed-height row that fills its width.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        super::size_door::fill_width_measure(|| ROW_HEIGHT)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EventLogRowText"
    }
}

// ─────────────────────────────────────────────────────────────────────────
// FillWidthHost — gives the inner `VirtualList` a DEFINITE width inside the
// `ScrollArea` (the production analogue of the witnesses' `WidthHost`). It is a
// single-child structural container that reports the content root's definite
// proposed width (the vertical-only ScrollArea solves its content at the
// viewport width) + the rows' height, so the otherwise-zero-width scroll
// content paints its rows — and the ScrollArea's declaration commits that
// solved extent (w5-14b).
// ─────────────────────────────────────────────────────────────────────────
struct FillWidthHost {
    /// The inline child (the `VirtualList`), drained into the arena at
    /// `register_children`.
    inline: RefCell<Option<Box<dyn Widget>>>,
    /// The minted arena id of the child.
    child_id: Cell<Option<WidgetId>>,
    /// The rows' content height (the model extent), read live.
    rows_height: Rc<dyn Fn() -> f32>,
}

impl FillWidthHost {
    fn new(child: Box<dyn Widget>, rows_height: Rc<dyn Fn() -> f32>) -> Self {
        Self {
            inline: RefCell::new(Some(child)),
            child_id: Cell::new(None),
            rows_height,
        }
    }
}

impl Renderable for FillWidthHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Pure structural host — paints nothing itself; the runtime walks its
        // VirtualList child.
    }
}

impl Widget for FillWidthHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EventLogFillWidthHost"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child_id.get() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id.set(Some(id));
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.child_id.get() == Some(id) {
            self.child_id.set(None);
        }
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // The content root's proposed width is DEFINITE — the vertical-only
        // ScrollArea solves its content at the viewport width — so the host
        // fills it on the first frame; the height is the rows' extent, read
        // live on every measure call (a model change re-solves).
        let rows_height = Rc::clone(&self.rows_height);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let proposed = input.width;
            let size = {
                Size {
                    width: proposed.unwrap_or(0.0).max(0.0),
                    height: rows_height().max(0.0),
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Place the VirtualList at the host's full content rect: the host's
        // definite width (so its rows paint) and the FULL rows height (so the
        // VirtualList windows + the ScrollArea sees overflow).
        let width = own_solved_size.width;
        let height = (self.rows_height)().max(own_solved_size.height);
        // The header belongs outside the scrolling content. This host must
        // preserve the complete row extent so the final rows remain reachable.
        let children = self
            .child_id
            .get()
            .map(|id| {
                vec![StructuralChildPlacement::new(
                    id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local> {
                        origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                            0.0, 0.0,
                        ),
                        size: Size { width, height },
                    },
                )]
            })
            .unwrap_or_default();
        Some(StructuralPlacement::new(children).with_own_size(Size { width, height }))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable / Widget for EventLogPane (the structural-container
// pane hosting the ScrollArea child).
// ─────────────────────────────────────────────────────────────────────────

impl Renderable for EventLogPane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Incrementally absorb any newly-arrived ring records into the model
        // (push-per-new-record, NOT a per-frame full rebuild), so a live pane
        // surfaces new events.
        self.sync_from_ring();

        // The `widget_kind="EventLogPaneWidget"` paint span (gate `pane_paints`
        // dimension) — MIRRORS the `FpsOverlay` precedent (`overlays.rs`). The
        // runtime's automatic `widget::paint` span carries field `type_name`
        // (== this pane's `type_name()`), NOT `widget_kind`, which the gate's
        // `count_widget_paint_with_kind` helper filters on — so the pane emits
        // its own `widget_kind` span here.
        let paint_span = openapp_trace::span_enter!(
            "widget::paint",
            "widget_kind" => "EventLogPaneWidget",
        );

        // Paint the pane's OWN surface card (the live-UI "instrument" body
        // background + border) BEFORE the runtime descends into the ScrollArea
        // child. Three reasons this is the pane's own paint body, not the
        // child's:
        //   1. Product correctness — a DevTools console pane reads as one
        //      bordered card; the virtualized rows render ON TOP of it, and the
        //      `resolve_chrome_paint` SURFACE+TEXT_PRIMARY pair clears WCAG AA
        //      so the row text stays legible against this fill (the
        //      p4_9_11 data-bearing contrast contract).
        //   2. No-surface-loss — the runtime measures `fill_pixel_count` as a
        //      per-WIDGET delta around each `paint()` body; the rows are
        //      attributed to the child `EventLogRowText`, so without the pane
        //      filling its own body the pane contributes ZERO fill pixels and
        //      the p4_7_9b no-surface-loss witness (which keys on
        //      `EventLogPane`'s own fill) sees a dropped surface.
        //   3. It is the SAME surface the pre-p6-5-02 leaf painted (the card is
        //      not new behavior — only the rows moved into the VirtualList).
        crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);

        // du-10 — the pane now carries a shared `pane_kit::header` band
        // (SURFACE_ELEVATED + AA title) at the top of its card; the scrolling
        // console rows are inset BELOW it (see `structural_placement`).
        let header_band = Rect {
            origin: Point::new(bounds.origin.x + 4.0, bounds.origin.y + 4.0),
            size: Size {
                width: (bounds.size.width - 8.0).max(0.0),
                height: crate::inner::pane_kit::HEADER_HEIGHT,
            },
        };
        // D-11 / D-04 — the band's right end holds the two toggles.
        let (motion_w, framework_w) = toggle_widths(bounds.size.width);
        crate::inner::pane_kit::header_with_actions(
            ctx,
            header_band,
            "Event Log",
            None,
            motion_w + framework_w,
        );

        // The pane paints no ROW content itself — the runtime's `paint_subtree`
        // walk descends into the registered `ScrollArea` child (which clips +
        // single-translates the VirtualList and paints the scrollbar overlay)
        // and the rows render on top of the surface card just filled.
        openapp_trace::span_exit!(paint_span);
    }
}

impl Widget for EventLogPane {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn wants_continuous_repaint(&self) -> bool {
        self.buffer.has_backlog()
    }
    fn find_focus_target(&self) -> Option<WidgetId> {
        self.search_id.get()
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        use openapp_platform::{MouseButton, UiEvent};
        match event {
            // U5-3 — Copy through the one EditCommand table (Exact).
            UiEvent::KeyDown { key, modifiers, .. }
                if openapp_platform::EditCommand::from_key(
                    key,
                    *modifiers,
                    openapp_geo::Platform::current(),
                ) == Some(openapp_platform::EditCommand::Copy) =>
            {
                // D-03 — every selected row, newest first, one per line.
                let rows = selected_rows(&*self.filtered, &self.selection.peek());
                if copy_text(&rows)
                    .is_some_and(|text| openapp_platform::Clipboard::set_text(&text).is_ok())
                {
                    return EventResult::Handled;
                }
            }
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                modifiers,
                ..
            } => {
                let local_pos = self.geometry_bounds.to_local(*pos);
                let pos = &local_pos;
                let bounds = self
                    .geometry_bounds
                    .local()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
                let top = bounds.origin.y
                    + 4.0
                    + crate::inner::pane_kit::HEADER_HEIGHT
                    + super::event_log_actions::HEIGHT;
                if pos.y >= top
                    && pos.y < bounds.origin.y + bounds.size.height
                    && pos.x >= bounds.origin.x
                    && pos.x < bounds.origin.x + bounds.size.width
                {
                    let offset = self.buffer.controller().offset_signal().peek().y;
                    let index = ((pos.y - top + offset) / ROW_HEIGHT).floor() as usize;
                    self.press_row(index, *modifiers);
                }
            }
            _ => {}
        }
        EventResult::Ignored
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        // NOTE: the runtime's automatic `widget::paint` span carries this as
        // `type_name`. The gate's `widget_kind` dimension is greened by the
        // SEPARATE `widget_kind="EventLogPaneWidget"` span in `paint()` above,
        // not by this string (kept "EventLogPane" to avoid churning the many
        // structural witnesses that key on it).
        "EventLogPane"
    }

    /// Focusable so the shell's Cmd+6 (switch to Input + focus EventLog)
    /// lands keyboard focus here and it survives the tab-ring rebuild.
    fn is_focusable(&self) -> bool {
        true
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.actions_id.get() {
            out.push(id);
        }
        if let Some(id) = self.motion_toggle_id.get() {
            out.push(id);
        }
        if let Some(id) = self.framework_toggle_id.get() {
            out.push(id);
        }
        if let Some(id) = self.child_id.get() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(actions) = self.actions.borrow_mut().take() {
            let (id, _) = arena.insert_dyn(actions);
            let mut ids = Vec::new();
            arena.structural_children(id, &mut ids);
            self.search_id.set(ids.first().copied());
            self.actions_id.set(Some(id));
        }
        if let Some(toggle) = self.motion_toggle.borrow_mut().take() {
            let (id, _) = arena.insert_dyn(toggle);
            self.motion_toggle_id.set(Some(id));
        }
        if let Some(toggle) = self.framework_toggle.borrow_mut().take() {
            let (id, _) = arena.insert_dyn(toggle);
            self.framework_toggle_id.set(Some(id));
        }
        // Drain the `ScrollArea(FillWidthHost(VirtualList))` child into the
        // arena (post-order: `insert_dyn` recursively registers the subtree).
        if let Some(child) = self.child.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id.set(Some(id));
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.child_id.get() == Some(id) {
            self.child_id.set(None);
        }
        if self.motion_toggle_id.get() == Some(id) {
            self.motion_toggle_id.set(None);
        }
        if self.framework_toggle_id.get() == Some(id) {
            self.framework_toggle_id.set(None);
        }
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // The pane is a structural container: it FILLS the box DevToolsRoot's
        // extra-surface band assigns it (`own_size: None`) and places its
        // ScrollArea child at that full rect (see `structural_placement`).
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let child_id = self.child_id.get()?;
        let header_inset =
            4.0 + crate::inner::pane_kit::HEADER_HEIGHT + super::event_log_actions::HEIGHT;
        // Card w6-05a — the scrolled rows sit INSIDE the pane's card (its
        // border, clear of its rounded bottom corners): a hovered row's band
        // never crosses the card, and the bar sits inside the border.
        let rows = crate::inner::chrome_fallback::pane_card_rows(
            Rect::new(0.0, 0.0, own_solved_size.width, own_solved_size.height),
            header_inset,
        );

        let mut children = vec![StructuralChildPlacement::new(child_id, rows)];
        if let Some(id) = self.actions_id.get() {
            children.push(StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    4.0 + crate::inner::pane_kit::HEADER_HEIGHT,
                    own_solved_size.width,
                    super::event_log_actions::HEIGHT,
                ),
            ));
        }
        // D-11 — the motion toggle sits at the header band's right end (the
        // band is inset 4 px in the card; `header_with_actions` keeps the
        // title clear); D-04 — the framework toggle left of it.
        let (motion_w, framework_w) = toggle_widths(own_solved_size.width);
        if let Some(id) = self.framework_toggle_id.get() {
            children.push(StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    (own_solved_size.width - 4.0 - motion_w - framework_w).max(0.0),
                    4.0,
                    framework_w,
                    crate::inner::pane_kit::HEADER_HEIGHT,
                ),
            ));
        }
        if let Some(id) = self.motion_toggle_id.get() {
            let width = motion_w;
            children.push(StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    (own_solved_size.width - 4.0 - width).max(0.0),
                    4.0,
                    width,
                    crate::inner::pane_kit::HEADER_HEIGHT,
                ),
            ));
        }
        Some(StructuralPlacement::new(children))
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // P4.27d migrates the full per-row AccessKit tree.
        None
    }
}
