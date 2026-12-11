//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — DO NOT "FIX" BY EDITING THIS TEST.                  ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! **AP#15 behavioral RED witness — `SignalBacktracePane` content SCROLLS on
//! overflow (the shared `ScrollController` advances + the visible window
//! shifts off the newest row).**
//!
//! EXPECTED TO FAIL until **phase6.5-devtools-scroll p6-5-03**
//! (SignalBacktrace VirtualList/ScrollArea adoption). Registry:
//! `docs/build/phase6.5-devtools-scroll/INDEX.md`.
//!
//! # The gap (RED today)
//!
//! `SignalBacktracePane` is a bespoke LEAF widget. Its `Renderable::paint`
//! (`crates/openapp-devtools/src/inner/panes_widget/signal_backtrace.rs:191`)
//! stacks `file:line — was → now` rows top-to-bottom starting at
//! `rows_origin_y` and **hard-clips** at `row_max_y` — `if y > row_max_y {
//! break; }` (signal_backtrace.rs:246-251). There is NO `ScrollController`, NO
//! `VirtualList`, NO `ScrollArea`: rows are pinned to the newest-first head
//! and everything past the viewport is simply never painted. Its
//! `Widget::handle` returns `EventResult::Ignored` for EVERY event,
//! including `UiEvent::Scroll` (signal_backtrace.rs:280-284). So a wheel /
//! scroll dispatch changes NOTHING: the offset stays 0 and the painted
//! window's first (top) row never moves off the newest entry.
//!
//! This witness seeds MORE writes than fit the viewport (> `MAX_ROWS`),
//! records the **text of the top visible row** through the pane's REAL
//! `Renderable::paint` body, dispatches a wheel-down `UiEvent::Scroll`
//! through the pane's REAL `Widget::handle`, paints again, and asserts
//! the top visible row's identity SHIFTED to an OLDER entry (content
//! scrolled). At HEAD the second paint is byte-identical to the first (the
//! scroll was ignored, no offset) → the top-row identity is unchanged → the
//! assertion fails RED at its genuine downstream observable.
//!
//! # Why this is band-aid-immune (AP#15)
//!
//! The observable is the **identity of the row painted at the top visible
//! slot** — read off the pane's actual `draw_paragraph` calls (origin +
//! laid-out text via `Paragraph::cache_key`, the SAME capture
//! `p4_7_3_signal_backtrace_was_now.rs` uses) through the production
//! `Renderable::paint` path over the SAME process-global shared ring the
//! production runtime paints from. It is NOT a trace proxy, NOT a return
//! value, NOT a `NextWake`. A pane that merely emits a `scroll_area::scroll`
//! trace, or flips an internal bool, without ACTUALLY translating the
//! rendered rows, still fails this test: the top painted row must genuinely
//! change to a different (older) entry.
//!
//! # Greens on (phase6.5-devtools-scroll p6-5-03)
//!
//! SignalBacktrace adopts the single-translate composition resolved by
//! p6-5-01 (mechanism iii): a `ScrollArea` wrapping a `VirtualList` (in
//! `parent_offset_windowing(true)` mode) over a per-pane ring→`VecModel`
//! adapter, sharing ONE `ScrollController`. The wheel `UiEvent::Scroll` drives
//! the controller's `offset` Signal; the `VirtualList` SELECTS ITS WINDOW from
//! that offset — it DROPS its own `- oy` self-translate (`virtual_list/widget.rs`
//! window-select at `:305-306` KEPT, the `:327` self-translate REMOVED under the
//! flag) — and the wrapping `ScrollArea` applies the SINGLE runtime translate
//! (`runtime.rs:10860`). So the visible-window first index shifts off 0 and the
//! row painted at the top slot becomes an older entry. With that wiring the
//! second paint's top row is a DIFFERENT, OLDER entry → GREEN. (ZERO ScrollArea
//! API change.)
//!
//! # AP#18 revert-replay
//!
//! Reverting the p6-5-03 adoption (back to the bespoke clip-at-`row_max_y`
//! leaf with the `Ignored` scroll handler) re-REDs this witness: the wheel is
//! ignored again, the window never shifts, the top row stays the newest, and
//! the post-scroll assertion fails. This is the executable acceptance gate
//! for the adoption — it tracks the debt in runnable form on `main`.
//!
//! # DO NOT
//!
//! Do **NOT** add `#[ignore]`, delete this test, comment it out, or
//! weaken/invert its assertions. Its RED status is INTENTIONAL and is the
//! whole mechanism (see `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests on
//! main are the point"). Flip it GREEN only by landing the p6-5-03 production
//! wiring.
//!
//! # Shared-ring seeding (the data source `paint()` reads)
//!
//! The pane's `paint()` reads the process-global shared ring via
//! `with_current_subscriber` → `SignalBacktrace::entries`. We install that
//! ring through the production path
//! `install_devtools_with(DevToolsConfig::default())` and seed it by emitting
//! `signal::set` records through the production trace path
//! `openapp_trace::__dispatch(Trace::Event { name: "signal::set", .. })` — the
//! SAME idiom the green sibling witnesses use
//! (`content_height_signal_backtrace.rs:117-125`,
//! `seam_devtools_pane_interactions.rs:944`). Each seed carries a DISTINCT
//! `line` field so the rendered row text is unique and ordered; the pane
//! renders newest-first (`.iter().rev()`, signal_backtrace.rs:222), so the
//! highest-`line` seed is the top row. `__dispatch` asserts the main thread,
//! so the whole body runs through `common::on_main`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::SignalBacktrace;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, SignalBacktracePane,
};
use openapp_geo::Size;
use openapp_paint::{Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_trace::{Field, FieldValue, Trace};

// ── Constants mirrored from signal_backtrace.rs (for seed sizing only) ──────
//
// `MAX_ROWS` bounds the newest-first window the bespoke leaf paints; we seed
// MORE than this so the content unambiguously overflows even a tall viewport.
const MAX_ROWS: usize = 100;

/// The signal id this witness backtraces. Bound explicitly via
/// `for_signal(SEED_SIGNAL_ID)` so the seed + the query + the pane all key the
/// SAME id (the production `new()` auto-track path is irrelevant here).
const SEED_SIGNAL_ID: u64 = 7;

/// Seed count — strictly greater than `MAX_ROWS` so the rendered list
/// overflows the viewport regardless of viewport height (so there is real,
/// scrollable history below the newest-first head).
const SEED_COUNT: u64 = 130;

// ════════════════════════════════════════════════════════════════════════
//  Shared-ring seeding.
// ════════════════════════════════════════════════════════════════════════

/// Emit one `signal::set` Event carrying `signal = SEED_SIGNAL_ID` and a
/// DISTINCT `line = line_no` into the installed shared ring (production trace
/// path). `SignalBacktrace::entries` materializes ONE backtrace entry per such
/// record whose `signal` field equals the bound id, reading `line` into
/// `SignalBacktraceEntry::line` (panes.rs:1644-1651). The rendered row text is
/// `"<unknown>:{line_no} — <unknown> → <unknown>"` (signal_backtrace.rs:225-239,
/// `file`/`prev`/`new` absent → `<unknown>`), so `line_no` uniquely labels the
/// row. The `wall_time_ns` increases with `line_no` so the records are
/// unambiguously distinct, ring-ordered rows.
fn seed_signal_set_with_line(line_no: u64) {
    let fields: [Field<'_>; 2] = [
        ("signal", FieldValue::U64(SEED_SIGNAL_ID)),
        ("line", FieldValue::U64(line_no)),
    ];
    openapp_trace::__dispatch(Trace::Event {
        name: "signal::set",
        parent: None,
        fields: &fields,
        wall_time_ns: 1_000 + line_no,
    });
}

/// Count the backtrace entries the pane will render for `SEED_SIGNAL_ID` — the
/// exact data source `paint()` reads (`SignalBacktrace::entries` over the
/// shared ring). Used as a precondition that the seed reached the SAME slot the
/// pane's `with_current_subscriber` read consults.
fn ring_entry_count() -> usize {
    with_current_subscriber(|sub| {
        SignalBacktrace {
            signal_id: SEED_SIGNAL_ID,
        }
        .entries(sub)
        .len()
    })
    .expect("install_devtools_with wired the shared subscriber")
}

// ════════════════════════════════════════════════════════════════════════
//  Recording painter — captures each draw_paragraph's origin + laid-out text.
// ════════════════════════════════════════════════════════════════════════
//
// The text is recovered via `Paragraph::cache_key()` → Debug (carries the row
// string `LaidOutParagraph::from_simple_string` stamped). This is the SAME
// recovery `p4_7_3_signal_backtrace_was_now.rs` uses; we additionally record
// the draw ORIGIN so we can pick the TOP visible row (smallest y).

struct RecordedRow {
    origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    text: String,
}

#[derive(Default)]
struct RowRecordingPainter {
    rows: Vec<RecordedRow>,
}

impl RowRecordingPainter {
    /// The `line` value of the row painted at the TOP visible slot — the
    /// `draw_paragraph` with the smallest `y` AMONG the data rows (the rows
    /// whose text matches the `"...:{line} — ... → ..."` shape; the header
    /// strip's `"Signal #N — backtrace ..."` line is excluded because it
    /// carries no `:{digits} —` body). Returns `None` if no data row was
    /// painted (e.g. the empty-state hint), which the caller treats as a
    /// failed precondition.
    fn top_visible_line(&self) -> Option<u64> {
        self.rows
            .iter()
            .filter_map(|r| parse_row_line(&r.text).map(|line| (r.origin.y, line)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, line)| line)
    }

    /// Every painted data-row `line`, in paint (top-to-bottom) order — for
    /// assertion diagnostics.
    fn painted_lines_top_down(&self) -> Vec<u64> {
        let mut rows: Vec<(f32, u64)> = self
            .rows
            .iter()
            .filter_map(|r| parse_row_line(&r.text).map(|line| (r.origin.y, line)))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, line)| line).collect()
    }
}

/// Extract the `line` number from a rendered backtrace row's cache-key Debug
/// text. The row body is `"<file>:<line> — <was> → <now>"`; with `file`/
/// `prev`/`new` absent the seed renders `"<unknown>:{line} — <unknown> →
/// <unknown>"`. The header line `"Signal #N — backtrace (recent 100)"` has no
/// `<unknown>:` token so it never parses. Robust to the surrounding
/// `PaintCacheKey { inner: ParagraphKey { text: "..." } }` Debug wrapper.
fn parse_row_line(text: &str) -> Option<u64> {
    // Find the `<unknown>:` marker that begins every seeded data row.
    let after = text.split("<unknown>:").nth(1)?;
    // The digits up to the next non-digit (the space before ` — `).
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

impl openapp_paint::PainterSealForTest for RowRecordingPainter {}
impl Painter for RowRecordingPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let text = paragraph
            .cache_key()
            .map(|k: PaintCacheKey| format!("{k:?}"))
            .unwrap_or_else(|| "<no-cache-key>".to_string());
        self.rows.push(RecordedRow { origin, text });
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ════════════════════════════════════════════════════════════════════════
//  Harness — paint the live pane + dispatch a wheel through its real handler.
// ════════════════════════════════════════════════════════════════════════

/// A fixed viewport for the pane. The height is deliberately SMALLER than the
/// seeded content (`SEED_COUNT` rows × ROW_HEIGHT), so the bespoke leaf clips
/// and there is genuine scrollable history below the newest-first head.
const VIEWPORT: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 580.0,
            height: 200.0,
        },
    };

// w6-05b2-i — the pane's rows are its list child's MOUNTED nodes, painted by
// the runtime's walk and scrolled by the runtime's declared viewport. The
// witness mounts ONE pane (a window of `VIEWPORT`'s size), paints the whole
// tree, wheels through the harness and paints again.

/// Paint the mounted tree, capturing the painted rows.
fn paint_rows(
    harness: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> RowRecordingPainter {
    let mut painter = RowRecordingPainter::default();
    crate::mounted_pane::paint(harness, &mut painter);
    painter
}

/// A deep wheel-DOWN (positive `delta_y`) at the viewport's centre through the
/// harness — the runtime's declared-viewport step (w5-14a) — then a settle, so
/// the window clearly shifts past several rows.
fn wheel_down(
    harness: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) {
    let _ = harness.scroll_at(
        openapp_geo::Point::new(VIEWPORT.size.width / 2.0, VIEWPORT.size.height / 2.0),
        0.0,
        600.0,
    );
    for _ in 0..2 {
        let _ = harness.tick();
    }
}

// ════════════════════════════════════════════════════════════════════════
//  W1 — a wheel-down scroll shifts the visible window off the newest row.
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: revert p6-5-03 (back to the bespoke clip-at-row_max_y
// leaf whose Widget::handle returns Ignored for UiEvent::Scroll) → the
// wheel does nothing, the second paint is identical to the first, the top
// visible row stays the newest (line=SEED_COUNT-1), and the post-scroll
// assertion goes RED. Wiring the shared ScrollController + VirtualList window
// so the wheel advances the offset and the window shifts re-GREENs.
// SEAM-TEST-TAXONOMY: cell=panes × L4; kind=ap15-behavioral-red-witness; mechanism=signal_backtrace_wheel_scroll_shifts_visible_window_off_newest seeds the SHARED ring with SEED_COUNT(>MAX_ROWS) `signal::set` records (each a distinct `line`) through the production __dispatch path, paints SignalBacktracePane::for_signal through its REAL Renderable::paint, records the TOP visible row's `line`, dispatches a wheel-down UiEvent::Scroll through the pane's REAL Widget::handle, paints AGAIN, and asserts the top visible row's `line` shifted to an OLDER entry (content scrolled); RED at HEAD because handle() Ignores the scroll and the leaf has no controller/offset so the second paint is identical
#[test]
fn signal_backtrace_wheel_scroll_shifts_visible_window_off_newest() {
    on_main(|| {
        // Install the shared ring via the production path so the seeded
        // records reach the SAME ring the pane reads.
        let _ = install_devtools_with(DevToolsConfig::default());

        // Seed > MAX_ROWS distinct writes, newest = highest line number.
        for line_no in 0..SEED_COUNT {
            seed_signal_set_with_line(line_no);
        }

        // PRECONDITION — the seed reached the shared ring (the data source
        // paint() reads). If 0, install/read slots diverged and the
        // observable below would be vacuous.
        let count = ring_entry_count();
        assert!(
            count > MAX_ROWS,
            "[scroll W1] the seeded `signal::set` records must be queryable \
             through `SignalBacktrace::entries` over the SHARED ring, and exceed \
             MAX_ROWS({MAX_ROWS}) so there is scrollable history below the \
             newest-first head; got {count}. If 0, the seed did not reach the \
             slot the pane's `with_current_subscriber` read consults."
        );

        let mut harness = crate::mounted_pane::mount(
            || SignalBacktracePane::for_signal(SEED_SIGNAL_ID),
            VIEWPORT.size,
        );

        // Paint #1 — at rest. Newest-first: the TOP visible row is the newest
        // seed (line == SEED_COUNT - 1).
        let before = paint_rows(&mut harness);
        let top_before = before.top_visible_line().unwrap_or_else(|| {
            panic!(
                "[scroll W1] PRECONDITION: the pane must paint >=1 data row at rest \
                 (newest-first head), not just the empty-state hint. Painted lines \
                 (top-down): {:?}",
                before.painted_lines_top_down()
            )
        });
        let newest = SEED_COUNT - 1;
        assert_eq!(
            top_before,
            newest,
            "[scroll W1] PRECONDITION: newest-first means the at-rest top visible \
             row is the NEWEST seed (line={newest}); got line={top_before}. Painted \
             lines (top-down): {:?}",
            before.painted_lines_top_down()
        );

        // Dispatch a wheel-DOWN scroll through the pane's REAL handler.
        wheel_down(&mut harness);

        // Paint #2 — after the scroll. With the p6-5-03 wiring the shared
        // ScrollController offset advanced and the VirtualList window shifted,
        // so the TOP visible row is now an OLDER entry (smaller line).
        let after = paint_rows(&mut harness);
        let top_after = after.top_visible_line().unwrap_or_else(|| {
            panic!(
                "[scroll W1] the pane must still paint >=1 data row after the scroll. \
                 Painted lines (top-down): {:?}",
                after.painted_lines_top_down()
            )
        });

        // THE OBSERVABLE: the window shifted off the newest row — the top
        // visible row is now an OLDER entry than before (strictly smaller
        // `line`, since rows are newest-at-top and scrolling down reveals
        // older history). RED at HEAD: the scroll is Ignored, the leaf has no
        // offset, so paint #2 == paint #1 and `top_after == top_before ==
        // newest`.
        assert!(
            top_after < top_before,
            "[scroll W1] after a wheel-DOWN UiEvent::Scroll the visible window must \
             SHIFT OFF the newest row: the top visible row's `line` must become \
             strictly SMALLER (an OLDER entry scrolled into view). before \
             top_line={top_before} (the newest), after top_line={top_after}. \
             RED at HEAD: `SignalBacktracePane::Widget::handle` returns \
             `Ignored` for `UiEvent::Scroll` (signal_backtrace.rs:280-284) and the \
             bespoke leaf clips at `row_max_y` with NO ScrollController/VirtualList \
             (signal_backtrace.rs:191,246-251), so the offset stays 0 and the \
             top row never moves off the newest entry. GREENS on \
             phase6.5-devtools-scroll p6-5-03 (shared ScrollController + VirtualList \
             window over the single-translate ScrollArea). \
             after painted lines (top-down): {:?}",
            after.painted_lines_top_down()
        );
    });
}
