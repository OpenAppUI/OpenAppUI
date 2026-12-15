//! [`SignalBacktracePane`] — the
//! per-signal backtrace Widget pane, **scrollable via a virtualized
//! `VirtualList` driven by a single-translate scroll viewport**.
//!
//! # Render shape
//!
//! A pinned header strip (`Signal #N — backtrace …`) over a virtualized,
//! newest-first column of `file:line — was → now` rows. Each row corresponds to
//! one [`crate::inner::panes::SignalBacktraceEntry`] from the DevTools ring
//! buffer, projected per the resolved signal id.
//!
//! # Composition
//!
//! REUSES the [`crate::EventLogPane`] pattern — the ring→`VecModel`
//! adapter, the follow-tail reactor, and the cap-toggle surface — adapted to
//! this pane's per-signal projection + pinned header strip:
//!
//! ```text
//!   header strip  (pinned, OUTSIDE the scrolled region)
//!   ┌───────────────────────────────────────────────────────────┐
//!   │  virtual_list(model).row_height(ROW_HEIGHT)                │  ← clip + ONE
//!   │      .scroll(controller).parent_offset_windowing(true)     │    translate(-oy)
//!   └───────────────────────────────────────────────────────────┘
//! ```
//!
//! ONE shared [`openapp_widgets::ScrollController`] drives BOTH the inner
//! `VirtualList`'s visible-window selection AND the SINGLE `translate(-offset)`
//! the pane applies to the rows region. The `parent_offset_windowing(true)` mode
//! drops the `VirtualList`'s own `- oy` self-translate, so the window
//! is selected from the shared offset but the rows are painted at
//! content-absolute Y — the pane (playing the scroll-viewport role) applies the
//! one translate, exactly mirroring the runtime's `paint_subtree` scroll scope
//! (`runtime.rs` `save → clip_rect → translate(-off)`). A held
//! [`openapp_widgets::ScrollArea`] engine sharing the SAME controller owns the
//! wheel / keyboard handling, the per-axis clamp, and the
//! `scroll_area::scroll` trace emit — so a wheel over the pane
//! emits the `scroll_area::scroll` Event with ZERO DevTools-side emit code (the
//! emit lives in `openapp-widgets`, not here).
//!
//! The `VirtualList` is the pane's arena CHILD (its rows are
//! mounted nodes); the pane's scroll declaration takes it as content
//! (`.children()`). Witnesses paint the MOUNTED tree.
//!
//! # Row model — the ring→`VecModel` adapter (B2)
//!
//! The pane retains an `Rc<openapp_model::VecModel<String>>` row model. The
//! formatted row string (the canonical `file:line — was → now` shape via
//! [`format_backtrace_row`]) is the row payload. The model is **seeded ONCE** at
//! construction from the live per-signal projection
//! [`crate::inner::panes::SignalBacktrace::entries`], stored
//! **newest-at-index-0** (mirroring the leaf's `.iter().rev()`), so
//! the `VirtualList` window first-index 0 == newest (LOCKED decision 1 —
//! newest-first). New matching records are pushed INCREMENTALLY (one
//! [`openapp_model::VecModel::insert`] per new record — NOT a per-frame full
//! rebuild) by the paint-time `sync_from_ring`.
//!
//! The model is fed from the ring in the pane's paint (`sync_from_ring`), so
//! the pane keeps its ring-epoch repaint gate (`wants_continuous_repaint`) so
//! ring growth still surfaces — the virtualization win is the O(visible)
//! mounted band, not a reactive-repaint conversion.
//!
//! **Honesty (carried from SCROLL_SCOPE B1):** the win is virtualized PAINT, NOT
//! memory-laziness. The pane still observes the ring to discover new rows
//! (per-signal `entries` scan); it does NOT "only touch ~100 records".
//!
//! # Follow-tail (LOCKED decision 2)
//!
//! Newest-first ⇒ the newest edge is the TOP (`offset.y == 0`). On a new-row
//! push WHILE parked at the newest edge the controller re-pins to the top
//! ([`openapp_widgets::ScrollController::scroll_to_top`]); WHILE scrolled away
//! (`offset.y > 0`) the view is NOT yanked — the row prepended at index 0 shifts
//! content down by one row, so the offset is bumped by EXACTLY `+ROW_HEIGHT` to
//! keep the user on the same old rows. Following resumes when the user scrolls
//! back to `offset.y == 0`.
//!
//! # Cap toggle (LOCKED decision 3 — uncapped by default)
//!
//! There is NO row cap by default: the dev `cap: Signal<Option<usize>>` defaults
//! to `None` (uncapped → the trace ring's own 10k oldest-first FIFO is the only
//! hard bound). A dev opts into a cap via [`SignalBacktracePane::set_cap`]; when
//! `Some(n)` the push hook bounds the model to `n` via
//! [`openapp_model::VecModel::remove`] (the oldest-first FIFO replacing the old
//! `MAX_ROWS` paint cap). [`SignalBacktracePane::row_model`]`().len()` directly
//! reflects the active cap. The header string reflects the cap-toggle state
//! (`recent (all)` when uncapped / `recent {n}` when `Some(n)`), not a fixed
//! cap.
//!
//! # Default signal_id binding
//!
//! The default view is `signal_id = 1` (the first signal any app creates). The default-bound `new()` mount
//! auto-tracks the latest inspected callback or standalone write, falling back
//! to `DEFAULT_SIGNAL_ID = 1`. An explicit `for_signal(id)` is honored verbatim.
//! The `resolved_signal_id` binding feeds the adapter's per-signal filter.
//!
//! # Theme witness
//!
//! Per-row text color reads `ctx.theme.color` per paint. The pane background
//! reads `ctx.theme.background`. PNG goldens pin both light/dark variants.
//!
//! # No-feedback-loop rule
//!
//! Reads ONLY the ring buffer via [`crate::with_current_subscriber`]. No
//! subscription to inspected widget state; the `resolved_signal_id` resolution
//! only reads trace records.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_model::{ListModel, VecModel};
use openapp_signals::{ReadSignal, Signal};
use openapp_text::LaidOutParagraph;
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{virtual_list, ScrollController};

use crate::inner::panes::SignalBacktrace;
use crate::inner::panes_widget::scroll_rows::{RingRowBuffer, SharedRowModel};
use crate::inner::panes_widget::text_elide::elide_to_chars;
use crate::inner::subscriber::RingEpochGate;

// phase6.5-devtools-scroll p6-5-03 — the pre-p6-5-03 `const MAX_ROWS: usize =
// 100` PAINT cap is REMOVED (in lockstep with `content_height_signal_backtrace`
// + the header chrome). The pane now backs a virtualized `VirtualList` over the
// WHOLE per-signal projection (bounded only by the optional dev cap toggle —
// default uncapped, LOCKED decision 3 — and the trace ring's own 10k FIFO), so
// there is no fixed row cap. A dev opts into a cap via `set_cap(Some(n))`.

/// Per-row line height in logical pixels. Shared by the `VirtualList` row
/// template + the follow-tail `+ROW_HEIGHT` prepend bump.
const ROW_HEIGHT: f32 = 18.0;

/// Row text font size.
const FONT_SIZE: f32 = 12.0;

/// Header strip height.
const HEADER_HEIGHT: f32 = 22.0;

/// Inset of the `pane_kit::header` band from the pane `bounds`: the
/// surface margin (4px) plus 4px of rounded-corner clearance, so the
/// square header band sits cleanly inside the surface's rounded top corners.
const HEADER_BAND_INSET: f32 = 8.0;

/// Inner padding.
const PADDING: f32 = 8.0;

/// Default signal id for the view (see module rustdoc).
const DEFAULT_SIGNAL_ID: u64 = 1;

/// Per-VALUE char budget for the `was`/`now` substrings of a backtrace row.
///
/// Same overflow class as the SignalGraph node label (BUG #3): a
/// `Signal<T: Debug>` value is arbitrarily long, and the un-elided row text ran
/// off the pane unbounded. Each value is elided to this many chars (incl. the
/// ellipsis) via [`elide_to_chars`] — single-sourced with `signal_graph.rs`.
/// Generous enough that a normal Debug value renders UNCHANGED.
const VALUE_CHAR_BUDGET: usize = 40;

/// Format ONE [`crate::inner::panes::SignalBacktraceEntry`] into the canonical
/// `file:line — was → now` row string (the module-rustdoc row shape).
/// Shared by the row template + the ring→`VecModel` adapter seed so both produce
/// byte-identical row payloads.
///
/// BUG #3 — the `was`/`now` VALUE substrings are elided to [`VALUE_CHAR_BUDGET`]
/// chars via [`elide_to_chars`] (the SAME char-budget guard the sibling
/// SignalGraph node label uses; single-sourced — see
/// [`crate::inner::panes_widget::text_elide`]) so an arbitrarily-long value can
/// not run the row off the pane.
fn format_backtrace_row(entry: &crate::inner::panes::SignalBacktraceEntry) -> String {
    let file = entry.file.as_deref().unwrap_or("<unknown>");
    let line_str: String = entry
        .line
        .map(|n| n.to_string())
        .unwrap_or_else(|| "<unknown>".to_string());
    let was = entry.value_before.as_deref().unwrap_or("<unknown>");
    let now = entry.value_after.as_deref().unwrap_or("<unknown>");
    format!(
        "{file}:{line_str} — {} → {}",
        elide_to_chars(was, VALUE_CHAR_BUDGET),
        elide_to_chars(now, VALUE_CHAR_BUDGET)
    )
}

/// Signal Backtrace Widget pane — renders recent writes to a chosen signal as a
/// **scrollable, virtualized** vertical list of `file:line — was → now` rows
/// (newest-first, follow-tail, uncapped-by-default with a dev cap toggle), under
/// a pinned header strip.
///
/// # Construction
///
/// Instantiate with [`Self::new`] (binds the auto-tracked default signal) or
/// `Self::for_signal(id)` to bind a specific signal. Both seed the row model
/// once from the live per-signal projection (newest-at-index-0).
pub struct SignalBacktracePane {
    /// The signal id to render backtrace for. `None` = the auto-tracked default
    /// (most-recently-written, else `DEFAULT_SIGNAL_ID` = 1).
    pub signal_id: Option<u64>,
    /// The shared ring→`VecModel` row-buffer substrate (the model + controller +
    /// cap + bounded follow-tail absorption), single-sourced in
    /// [`super::scroll_rows`] and shared with [`super::event_log`]. This pane
    /// supplies only the per-signal projection + the `format_backtrace_row`
    /// formatter; the buffer owns the newest-first / follow-tail / cap /
    /// bounded-sync policy. The inner `VirtualList` reads `buffer.model()`.
    buffer: RingRowBuffer,
    /// The `VirtualList(parent_offset_windowing=true)` over the shared model +
    /// controller until `register_children` makes it the pane's arena child
    /// (its rows are mounted nodes).
    list: RefCell<Option<Box<dyn Widget>>>,
    /// The list's arena id once drained.
    list_id: Cell<Option<WidgetId>>,
    /// The rows' scroll controller (shared with the list); the
    /// runtime drives the wheel and the bar through the pane's declaration.
    scroll: ScrollController,
    bar_parts: crate::inner::chrome_fallback::GraphiteBar,
    /// phase4.7c PART 1 — single-sourced ring-epoch repaint gate (repaint only
    /// when the ring grew; idle ⇒ idle-skip). See [`RingEpochGate`].
    epoch_gate: RingEpochGate,
    projected_signal_id: Cell<u64>,
    selected_entry: Signal<Option<String>>,
    painted_entry_rows: RefCell<Vec<(Rect<Committed>, String)>>,
}

impl SignalBacktracePane {
    /// Construct a SignalBacktracePane bound to the auto-tracked default signal
    /// id (the most-recently-written, else `DEFAULT_SIGNAL_ID` = 1).
    #[must_use]
    pub fn new() -> Self {
        Self::build(None)
    }

    /// Seed the ring→`VecModel` row model once from the live projection for
    /// `signal_id` (or the resolved default), newest-first, build the
    /// `VirtualList` + the shared-controller `ScrollArea` engine, and construct
    /// the pane. Shared by `new` / `for_signal`.
    fn build(signal_id: Option<u64>) -> Self {
        let controller = ScrollController::new();

        // The shared buffer seeds the model ONCE from the per-signal projection
        // (newest-first) + primes the controller content extent. The projection
        // resolves the signal id at call time (so the default-bound `None` case
        // tracks the live ring) and formats the bounded new tail of
        // `SignalBacktrace::entries` — which is filtered to `signal::set` by
        // `BySignalId`, so it is IMMUNE to the EventLog `UserEventsOnly` filter.
        let buffer = RingRowBuffer::new(
            controller.clone(),
            ROW_HEIGHT,
            Box::new(move |sub, absorbed, max_new| {
                signal_backtrace_projection(signal_id, sub, absorbed, max_new)
            }),
        );

        let list = virtual_list(SharedRowModel(buffer.model().clone()), |row: &String, _| {
            BacktraceRowText(row.clone())
        })
        .row_height(ROW_HEIGHT)
        .scroll(controller.clone())
        .parent_offset_windowing(true);

        Self {
            signal_id,
            buffer,
            list: RefCell::new(Some(Box::new(list))),
            list_id: Cell::new(None),
            scroll: controller,
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
            epoch_gate: RingEpochGate::new(),
            projected_signal_id: Cell::new(signal_id.unwrap_or_else(resolve_default_signal_id)),
            selected_entry: Signal::new(None),
            painted_entry_rows: RefCell::new(Vec::new()),
        }
    }

    /// Construct a SignalBacktracePane bound to a specific signal id. Callers
    /// can construct several panes, each pre-bound.
    #[must_use]
    // AP#11-DEFERRED: signal_id-pre-bound constructor reserved for the Phase 5 follow-on "search by signal_id" affordance (the Tabs-header signal_id search box noted at signal_graph.rs:237 + this module's rustdoc). v0.1 mounts the default-bound `SignalBacktracePane::new()` at window_widget.rs; no production caller picks a non-default signal until the search box lands. Mirrors the menu_widget.rs:64 `from_def` convenience-constructor deferral.
    pub fn for_signal(signal_id: u64) -> Self {
        Self::build(Some(signal_id))
    }

    /// The ring→`VecModel` row model (the band-aid-immune cap-toggle observable:
    /// `row_model().len()` reflects the active cap). Newest-at-index-0.
    #[must_use]
    pub fn row_model(&self) -> &Rc<VecModel<String>> {
        self.buffer.model()
    }

    /// Visible row rectangles and their canonical clipboard payload, recorded at paint.
    #[must_use]
    pub fn painted_entry_rows(&self) -> Vec<(Rect<Committed>, String)> {
        self.painted_entry_rows.borrow().clone()
    }

    /// The dev cap-toggle `Signal` (`None` = uncapped, default).
    #[must_use]
    pub fn cap(&self) -> ReadSignal<Option<usize>> {
        self.buffer.cap().read_only()
    }

    /// Toggle the dev row cap. `None` = uncapped; `Some(n)` bounds the model to
    /// its `n` newest rows via oldest-first FIFO (newest-at-index-0 ⇒ drop from
    /// the tail), applied immediately so `row_model().len()` reflects the cap at
    /// once.
    pub fn set_cap(&self, cap: Option<usize>) {
        self.buffer.set_cap(cap);
    }

    /// Push ONE new formatted row into the model (newest-first: a PREPEND at
    /// index 0), running the follow-tail policy + the cap bound.
    ///
    /// The incremental adapter-push entrypoint — one new record → one
    /// `VecModel` insert, NOT a full-ring rebuild. It is also WHERE the
    /// follow-tail policy runs:
    ///
    /// * AT the newest edge (`offset.y == 0`): re-pin to the top so the new
    ///   newest row stays visible.
    /// * SCROLLED away (`offset.y > 0`): do NOT yank the view — bump `offset.y`
    ///   by `+ROW_HEIGHT` so the prepended row shifts content down one row and
    ///   the user stays on the same old rows.
    pub fn push_row(&mut self, row: String) {
        self.buffer.push_row(row);
    }

    /// Incrementally sync the model with the live ring during paint: push any
    /// matching `signal::set` records that arrived since the last sync
    /// (newest-first, BOUNDED to the per-frame batch), so a live pane surfaces
    /// new writes without a per-frame full rebuild.
    fn sync_from_ring(&self) {
        let sid = self.resolved_signal_id();
        if self.projected_signal_id.replace(sid) != sid {
            self.buffer.invalidate_projection();
            self.selected_entry.set(None);
        }
        self.buffer.sync_from_ring();
    }

    /// Resolve which signal id this pane renders a backtrace for.
    ///
    /// An explicitly-pinned id (`for_signal(id)`) is honored verbatim. The
    /// production `new()` mount carries `signal_id == None`; in that case
    /// auto-track the MOST-RECENTLY-WRITTEN signal from the live ring, else fall
    /// back to [`DEFAULT_SIGNAL_ID`] = 1. Read-only (no `Signal::set`) → the
    /// no-feedback-loop rule holds by construction.
    fn resolved_signal_id(&self) -> u64 {
        self.signal_id.unwrap_or_else(resolve_default_signal_id)
    }

    /// The header chrome string, reflecting the cap-toggle state (LOCKED
    /// decision 3): `recent (all)` when uncapped (default), `recent {n}` when a
    /// dev cap is active — NOT a fixed cap (the chrome must not claim a 100-row
    /// cap once the default is uncapped).
    fn header_text(&self, sid: u64) -> String {
        match self.buffer.cap().get() {
            None => format!("Signal #{sid} — backtrace (recent (all))"),
            Some(n) => format!("Signal #{sid} — backtrace (recent {n})"),
        }
    }
}

/// The SignalBacktrace ring projection (the per-pane parameter the shared
/// [`RingRowBuffer`] drives): resolve the signal id at call time (so the
/// default-bound `None` case tracks the live ring) and format the bounded new
/// tail `[absorbed, min(total, absorbed + max_new))` of
/// [`SignalBacktrace::entries`] for that id, oldest-first. The projection is
/// `BySignalId`-filtered (`signal::set` for the resolved id), so it is IMMUNE to
/// the EventLog `UserEventsOnly` framework-instrumentation filter — it must keep
/// showing `signal::set`. Only the bounded tail is formatted.
fn signal_backtrace_projection(
    signal_id: Option<u64>,
    sub: &crate::inner::subscriber::DevToolsSubscriber,
    absorbed: usize,
    max_new: usize,
) -> crate::inner::panes_widget::scroll_rows::RingProjection {
    // `sub` is already locked by the caller (`RingRowBuffer::new`'s
    // `with_current_subscriber`); resolve the default id FROM it — never via
    // `resolve_default_signal_id` (which re-locks the non-reentrant Mutex and
    // deadlocks the DevTools open path).
    let sid = signal_id.unwrap_or_else(|| default_signal_id_from(sub));
    crate::inner::panes_widget::scroll_rows::RingProjection::from_rows(
        sub,
        absorbed,
        max_new,
        SignalBacktrace { signal_id: sid }
            .entries_after(sub, absorbed)
            .map(|(seq, entry)| (seq, format_backtrace_row(&entry))),
    )
}

/// Resolve the default-bound signal id from a subscriber the caller ALREADY
/// holds — prefer the latest callback or standalone write over framework
/// pipeline bookkeeping; fall back to any write, then [`DEFAULT_SIGNAL_ID`].
///
/// Takes `sub` by reference and MUST NOT re-acquire the subscriber lock: the
/// model-seed projection ([`signal_backtrace_projection`]) calls this from
/// INSIDE `RingRowBuffer::new`'s `with_current_subscriber` scope, and the
/// subscriber `Mutex` is non-reentrant — calling `with_current_subscriber`
/// here re-locks the held `Mutex` and DEADLOCKS the open path (the live
/// `signal_id == None` default mount). Read-only → no feedback loop.
fn default_signal_id_from(sub: &crate::inner::subscriber::DevToolsSubscriber) -> u64 {
    // Prefer writes made by inspected widget callbacks over layout/viewport
    // bookkeeping. Window-size synchronization can run after the application's
    // paint and otherwise steals automatic selection on every inspector open.
    // Use trace ancestry, not caller file paths (which are user-controlled).
    let devtools = crate::inner::window::devtools_opened_window_raw();
    let mut app_spans = std::collections::HashMap::new();
    let mut latest = None;
    let mut latest_widget_write = None;
    for record in sub.records() {
        if devtools != 0 && record.origin_window.raw() == devtools {
            continue;
        }
        if record.kind == openapp_trace::TraceKind::SpanEnter {
            let callback = matches!(record.name.as_str(), "widget::paint" | "widget::handle");
            let pipeline = [
                "frame",
                "layout::",
                "paint::",
                "window_size::",
                "scroll_area::",
                "rebuild::",
                "signal::flush",
            ]
            .iter()
            .any(|prefix| record.name.starts_with(prefix));
            let app_origin = callback
                || (!pipeline
                    && record
                        .parent
                        .and_then(|id| app_spans.get(&id).copied())
                        .unwrap_or(true));
            if let Some(id) = record.id {
                app_spans.insert(id, app_origin);
            }
        } else if record.kind == openapp_trace::TraceKind::Event && record.name == "signal::set" {
            let signal_id = record.fields.iter().find_map(|(key, value)| {
                if key == "signal" {
                    if let openapp_trace::OwnedFieldValue::U64(id) = value {
                        return Some(*id);
                    }
                }
                None
            });
            if let Some(id) = signal_id {
                latest = Some(id);
                if record.parent.is_none()
                    || record
                        .parent
                        .is_some_and(|parent| app_spans.get(&parent).copied().unwrap_or(false))
                {
                    latest_widget_write = Some(id);
                }
            }
        }
    }
    latest_widget_write.or(latest).unwrap_or(DEFAULT_SIGNAL_ID)
}

/// Resolve the default-bound signal id when NOT already inside a
/// `with_current_subscriber` scope (the `resolved_signal_id` paint-time read).
/// Acquires the subscriber lock exactly ONCE via [`default_signal_id_from`], so
/// it shares the SAME resolution as the seed path without nesting the lock.
fn resolve_default_signal_id() -> u64 {
    crate::with_current_subscriber(default_signal_id_from).unwrap_or(DEFAULT_SIGNAL_ID)
}

impl Default for SignalBacktracePane {
    fn default() -> Self {
        Self::new()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// BacktraceRowText — a leaf widget that paints ONE `file:line — was → now` row
// string in the console monospace convention. The `VirtualList` row template
// builds one per row in the band (a mounted node, w6-05b2-i).
// ─────────────────────────────────────────────────────────────────────────
struct BacktraceRowText(String);

impl Renderable for BacktraceRowText {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let (_bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        // dr-00 (V2) — elide the `file:line — was → now` row to the row rect so a
        // long crate path no longer hard-cuts at the card edge (the golden showed
        // the paths stopping mid-token, e.g. `… — Size { width`). Route through the
        // shared `pane_kit::elide_to_width` — the ONE elision seam — leaving a
        // right margin clear of the card border.
        let avail = (bounds.size.width - 2.0 * PADDING - 6.0).max(0.0);
        let shown = crate::inner::pane_kit::elide_to_width(&self.0, FONT_SIZE, avail);
        let paragraph = LaidOutParagraph::from_simple_string(
            &shown,
            FONT_SIZE,
            text_color,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter.draw_paragraph(
            &paragraph,
            Point::new(bounds.origin.x + PADDING, bounds.origin.y),
        );
    }
}

impl Widget for BacktraceRowText {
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
        "SignalBacktraceRowText"
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Renderable / Widget for SignalBacktracePane.
// ─────────────────────────────────────────────────────────────────────────

impl SignalBacktracePane {
    /// The rows-region rect — the viewport BELOW the pinned header strip, inset
    /// by `PADDING`. This is the scroll viewport: the held `ScrollArea` engine
    /// hit-tests + clamps against it, and the single translate clips to it.
    fn rows_region<S>(bounds: Rect<S>) -> Rect<S> {
        let top = bounds.origin.y + PADDING + HEADER_HEIGHT;
        let height = (bounds.origin.y + bounds.size.height - PADDING - top).max(0.0);
        Rect::<S> {
            origin: Point::<S>::new(bounds.origin.x, top),
            size: Size {
                width: bounds.size.width,
                height,
            },
        }
    }
}

impl Renderable for SignalBacktracePane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // phase4.7c PART 1 — record the ring epoch we render at (epoch-gate).
        self.epoch_gate.mark_painted();
        // Incrementally absorb any newly-arrived matching ring records into the
        // model (push-per-new-record, NOT a per-frame full rebuild).
        self.sync_from_ring();

        // D9 BINDING — theme-driven background + text colors. AP#15 Part B:
        // coherent fallback — transparent `root_default` bg pairs the dark-grey
        // fallback with LIGHT text so the degraded path clears WCAG AA. See
        // `crate::inner::chrome_fallback::resolve_chrome_paint`.
        let (_bg, text_color) = crate::inner::chrome_fallback::resolve_chrome_paint(&ctx.theme);
        crate::inner::chrome_fallback::paint_pane_surface(ctx, bounds);
        let sid = self.resolved_signal_id();

        // Header strip (pinned, OUTSIDE the scrolled region) — reflects the
        // cap-toggle state, NOT a fixed cap.
        //
        // du-02 — the header is now the shared `pane_kit::header` band
        // (SURFACE_ELEVATED fill + SemiBold title + a HAIRLINE_STRONG bottom
        // rule) instead of a bare paragraph, so this pane's header reads
        // identically to every other migrated pane. Behaviour-preserving: the
        // band is inset to sit inside the surface card and its bottom rule
        // lands exactly at the rows region top (`PADDING + HEADER_HEIGHT`), so
        // the scrolled rows region is UNCHANGED.
        let header_text = self.header_text(sid);
        let header_rect = Rect {
            origin: Point::new(
                bounds.origin.x + HEADER_BAND_INSET,
                bounds.origin.y + HEADER_BAND_INSET,
            ),
            size: Size {
                width: (bounds.size.width - 2.0 * HEADER_BAND_INSET).max(0.0),
                height: HEADER_HEIGHT,
            },
        };
        crate::inner::pane_kit::header(ctx, header_rect, &header_text, None);

        // The scroll viewport (rows region, below the header).
        let rows_rect = Self::rows_region(bounds);

        self.painted_entry_rows.borrow_mut().clear();
        let len = self.buffer.model().len();
        if len == 0 {
            // Empty-state hint row at the top of the rows region (matching the
            // pre-p6-5-03 leaf's single hint).
            let hint_text =
                format!("(no writes captured for signal #{sid}; try interacting with the app)");
            let hint = LaidOutParagraph::from_simple_string(
                &hint_text,
                FONT_SIZE,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter.draw_paragraph(
                &hint,
                Point::new(rows_rect.origin.x + PADDING, rows_rect.origin.y),
            );
            return;
        }

        // The selection band under the list child's rows, in the same scrolled
        // frame the runtime gives the child (`save → clip_rect(rect) →
        // translate(-off)`): the band rides with its row.
        let oy = self.buffer.controller().offset_signal().get().y.max(0.0);
        // w5-104 — the scrolled content paints cut to the declared body through
        // the one door.
        ctx.scrolled(&self.scroll, bounds, |ctx| {
            ctx.painter.translate(0.0, -oy);
            let entries = crate::with_current_subscriber(|sub| {
                SignalBacktrace { signal_id: sid }
                    .entries_after(sub, 0)
                    .take_while(|(seq, _)| *seq < self.buffer.next_sequence())
                    .map(|(_, entry)| entry)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .take(len)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
            let selected = self.selected_entry.get();
            for (index, entry) in entries.iter().enumerate() {
                let row: Rect<Committed> = Rect {
                    origin: Point::new(
                        rows_rect.origin.x,
                        rows_rect.origin.y + index as f32 * ROW_HEIGHT,
                    ),
                    size: Size {
                        width: rows_rect.size.width,
                        height: ROW_HEIGHT,
                    },
                };
                let visible_y = row.origin.y - oy;
                if visible_y + ROW_HEIGHT <= rows_rect.origin.y
                    || visible_y >= rows_rect.origin.y + rows_rect.size.height
                {
                    continue;
                }
                let canonical = entry.to_string();
                if selected.as_ref() == Some(&canonical) {
                    let selection_rect = Rect {
                        origin: Point::new(row.origin.x + 4.0, (row.origin).y),
                        size: Size {
                            width: (row.size.width - 8.0).max(0.0),
                            ..row.size
                        },
                    };
                    ctx.painter.fill_rect(
                        selection_rect,
                        &openapp_paint::Paint::Solid(crate::inner::devtools_palette::ACCENT_MUTED),
                    );
                    ctx.painter.fill_rect(
                        Rect {
                            size: Size {
                                width: 3.0,
                                height: ROW_HEIGHT,
                            },
                            ..selection_rect
                        },
                        &openapp_paint::Paint::Solid(crate::inner::devtools_palette::ACCENT),
                    );
                }
                let clipped_y = visible_y.max(rows_rect.origin.y);
                let clipped_bottom =
                    (visible_y + ROW_HEIGHT).min(rows_rect.origin.y + rows_rect.size.height);
                self.painted_entry_rows.borrow_mut().push((
                    Rect {
                        origin: Point::new((row.origin).x, clipped_y),
                        size: Size {
                            height: clipped_bottom - clipped_y,
                            ..row.size
                        },
                    },
                    canonical,
                ));
            }
            // The row TEXT is the list child's (the runtime paints it on top,
            // inside this pane's viewport scope).
        });
    }
}

impl Widget for SignalBacktracePane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// The scroll engine reads the rows region; its content is the list child.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        super::scroll_rows::declare_rows_viewport(
            mount,
            &self.scroll,
            Self::rows_region,
            |pane: &Self| &pane.buffer,
            openapp_widget::ScrollbarMode::Auto,
            |pane: &Self| &pane.bar_parts,
        )
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.list_id.get() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(list) = self.list.borrow_mut().take() {
            let (id, _) = arena.insert_dyn(list);
            self.list_id.set(Some(id));
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.list_id.get() == Some(id) {
            self.list_id.set(None);
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // The pane fills its parent's width, as its leaf `layout` did
        // (`constraints.max.width`): a measure sees only a DEFINITE proposed
        // width, so a max-content solve (a stack) would size it 0 wide.
        openapp_widget::LayoutStyle::default().with_width(openapp_style::Dimension::Percent(1.0))
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // The pane's own measure, as its leaf `layout` above: it fills the
        // proposed width; its height is the header + the rows' extent, read
        // live (a model change re-solves). Without it the container measures
        // as its list (0 wide when empty).
        let model = Rc::clone(self.buffer.model());
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0).max(0.0),
                height: PADDING
                    + HEADER_HEIGHT
                    + (model.len().max(1) as f32) * ROW_HEIGHT
                    + PADDING,
            })
        }))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // The pane is sized as the MEASURED LEAF it was before its list became
        // a node (`measure_context`); it places its list over the rows region
        // out of flow (see `structural_placement`) — the list never sizes it.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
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
        type Local = openapp_geo::space::Rect<openapp_geo::space::Local>;
        let id = self.list_id.get()?;
        let region = Self::rows_region(Local::new(
            0.0,
            0.0,
            own_solved_size.width,
            own_solved_size.height,
        ));
        // The list spans EXACTLY its row extent (it windows its band from the
        // shared offset): below the last row — and over an empty list — the
        // pointer is the PANE's (its hover / pressed card look), as before.
        let height = self.buffer.model().len() as f32 * ROW_HEIGHT;
        let rect = Local::new(region.origin.x, region.origin.y, region.size.width, height);
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::new(id, rect),
        ]))
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &openapp_platform::UiEvent<Committed>,
    ) -> EventResult {
        use openapp_platform::{MouseButton, UiEvent};
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if let Some((_, entry)) = self.painted_entry_rows.borrow().iter().find(|(rect, _)| {
                pos.x >= rect.origin.x
                    && pos.x < rect.origin.x + rect.size.width
                    && pos.y >= rect.origin.y
                    && pos.y < rect.origin.y + rect.size.height
            }) {
                self.selected_entry.set(Some(entry.clone()));
                return EventResult::Handled;
            }
        }
        if let UiEvent::KeyDown { key, modifiers, .. } = event {
            // U5-3 — Copy through the one EditCommand table (Exact).
            if openapp_platform::EditCommand::from_key(
                key,
                *modifiers,
                openapp_geo::Platform::current(),
            ) == Some(openapp_platform::EditCommand::Copy)
            {
                if let Some(entry) = self.selected_entry.peek() {
                    if openapp_platform::clipboard::Clipboard::set_text(&entry).is_ok() {
                        return EventResult::Handled;
                    }
                }
            }
        }
        // w7-15b — the keyboard scroll is the declaration's `keyboard()` (the
        // wheel and the bar are the runtime's too); the advanced offset
        // re-windows the list.
        openapp_widget::EventResult::Ignored
    }

    /// phase4.7c PART 1 — EPOCH-GATED repaint (retires the `-> true` storm).
    /// This pane feeds its list's model from the live trace ring in its paint
    /// (`sync_from_ring`), so the epoch-gate is its refresh trigger: repaint ONLY
    /// when the trace ring grew since last paint, so an idle DevTools window
    /// idle-skips (ZERO frames) while a real inspected write still refreshes.
    /// Single-sourced via `RingEpochGate`; production wake scheduled by the
    /// `set_devtools_ring_wake_callback` bridge.
    fn wants_continuous_repaint(&self) -> bool {
        self.epoch_gate.wants_repaint() || self.buffer.has_backlog()
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "SignalBacktracePane"
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

#[cfg(test)]
mod automatic_selection_tests {
    use super::default_signal_id_from;
    use crate::DevToolsSubscriber;
    use openapp_trace::{FieldValue, SpanId, Subscriber, Trace};

    fn write(sub: &mut DevToolsSubscriber, id: u64, parent: Option<SpanId>) {
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent,
            fields: &[("signal", FieldValue::U64(id))],
            wall_time_ns: id,
        });
    }

    #[test]
    fn callback_survives_later_pipeline_write_and_standalone_can_replace_it() {
        let mut sub = DevToolsSubscriber::with_capacity(32);
        let callback = SpanId::synthetic(1);
        let pipeline = SpanId::synthetic(2);
        for (id, name) in [(callback, "widget::handle"), (pipeline, "layout::solve")] {
            sub.on_trace(Trace::SpanEnter {
                id,
                parent: None,
                name,
                fields: &[],
                wall_time_ns: 0,
            });
        }
        write(&mut sub, 42, Some(callback));
        write(&mut sub, 99, Some(pipeline));
        assert_eq!(default_signal_id_from(&sub), 42);
        write(&mut sub, 43, None);
        assert_eq!(default_signal_id_from(&sub), 43);
    }

    #[test]
    fn standalone_write_without_callback_is_selected() {
        let mut sub = DevToolsSubscriber::with_capacity(8);
        write(&mut sub, 71, None);
        assert_eq!(default_signal_id_from(&sub), 71);
    }
}
