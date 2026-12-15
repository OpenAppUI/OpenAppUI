//! **P4.7.11 — §15.8 programmatic dump API: AP#15 RED witness.**
//!
//! Card: `docs/build/phase4.7/cards/p4-7-11-dump-api.md`. Closes the §15.8
//! dump-trio guards (C21–C26 in
//! `spec_red_arch-s15-devtools-window-views_1.rs`) and proves the trio
//! replays the **live ring** non-degenerately — the binding acceptance.
//!
//! # The spec-gap this pins (RED at HEAD)
//!
//! At HEAD (`681f177`) the three free functions
//! `dump_recent_traces(n_frames: usize) -> String`,
//! `dump_widget_tree(window: WindowId) -> String`, and
//! `dump_signal_graph() -> String` **do not exist anywhere** in
//! `crates/openapp-devtools/src/` (`grep -rn 'dump_recent\|dump_widget\|
//! dump_signal' src/` → zero hits). They live only as a commented FUTURE
//! sketch in `docs/ARCHITECTURE.md` §15.8 (live L6106–L6126). So this test
//! **does not compile against the public crate path** at HEAD (the symbols
//! `openapp_devtools::{dump_recent_traces, dump_widget_tree,
//! dump_signal_graph}` are absent) — it is RED for THIS card's documented
//! spec-gap (missing trio), not an unrelated failure. It goes GREEN only
//! when the trio lands AND replays the ring non-degenerately.
//!
//! # Pixel-/structure-witness BINDING (governs every assertion here)
//!
//! This card has **no pane / no painted pixel** — the user-observable
//! surface is the **dump string a bug reporter pastes**. The binding
//! "rendered fact" is therefore the **replayed dump text**, asserted
//! non-degenerate + structurally correct, populated from the ring via the
//! **REAL producer** on a **production-shape drive**
//! (`install_devtools` → `WidgetApp::draw` → `Runtime::tick`, via the
//! P4.4.0 [`common::flame_witness`] harness — the same drive that fills the
//! live shared ring with genuine `frame` / `widget::paint` /
//! `layout::solve` / `layout::commit` / `signal::set` records). NEVER a hand-synthesized
//! `Trace` (this file has zero `on_trace` / `__alloc_span_id` /
//! `Trace::SpanEnter` hits), NEVER `HeadlessHarness::open_secondary_window`
//! (documented blind spot). An empty or one-line dump FAILS the
//! multi-line / tree / cross-filter assertions — a test that passes while
//! the dump is broken/degenerate is INVALID; this one cannot.
//!
//! # async::panic tolerance (D3 — the async §15.3 vocabulary now exists)
//!
//! The async runtime (Crate 16) now emits an `async::panic` **Event**
//! (`docs/ARCHITECTURE.md` §15, live L5838 / L5848) into the SAME shared ring,
//! on the main thread. These witnesses MUST NOT break if such a record is in
//! the ring: every assertion keys on the **presence** of a named line
//! (`name=frame` / `name=widget::paint` / `name=signal::set`), NEVER on an
//! exact line **count** or a **closed name-set**. (a) Test 1 requires `>= 2`
//! lines and that every line matches the `format_event_log_line` shape — an
//! `async::panic` line renders as `[<wall_ns>] kind=… name=async::panic {…}`,
//! which still matches that shape, so it cannot false-fail Test 1. (b) Tests 2
//! and 3 filter to `widget::*` spans / `signal::*` events respectively, so an
//! `async::panic` Event is excluded by the dump's own filter and cannot leak
//! into either tree. The driven harness below never spawns an async task, so in
//! practice no `async::panic` record is produced here — but the assertions are
//! written to tolerate one regardless.
//!
//! # Test 4 (AC-5 uninstalled sentinel) lives in a SEPARATE binary
//!
//! The fourth witness — each `dump_*` returns the documented non-empty sentinel
//! (no panic) when **no** subscriber is installed — CANNOT run in this binary:
//! `SHARED_SUBSCRIBER` is a process-global `OnceLock` (`subscriber.rs:315`), so
//! once Tests 1–3 call `install_devtools` the slot is non-null for the rest of
//! the process. Per the card §5 Test-4 directive ("its own file … so the
//! process subscriber slot starts null"), AC-5 is authored as the standalone
//! companion binary `p4_7_11_dump_api_null_slot.rs`, which never installs
//! DevTools.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::{guarded_effect, EffectHandle, Signal};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// The trio under test. RED at HEAD: these symbols do not exist, so this
// `use` does not resolve and the test binary does not compile until the
// card lands the three free functions on the public crate path
// (`lib.rs:69-74` re-export block).
use openapp_devtools::{
    dump_recent_traces, dump_signal_graph, dump_widget_tree, install_devtools_with, DevToolsConfig,
};

// ════════════════════════════════════════════════════════════════════════
//  A production-shape inspected root that fills the ring with the real
//  producer spans the three dumps replay — modeled on the P4.4.6b
//  `CrossPaneRoot` fixture (the only proven full-chain producer harness).
//
//  - Writes a `dirty_src` signal DURING paint (peek+set, no subscription →
//    no feedback loop). **P4.15.17 / ADR §(g):** the connected one-solve-per-
//    root driver does NOT invoke `Renderable::layout`, so the layout-body
//    write no longer fires; the live write is the paint-body one. Each frame
//    lands `frame → paint::pass → widget::paint → signal::set`, the layout
//    phase emits the per-root `layout::solve` (+ per-node `layout::commit` on
//    a cold frame) under `layout::pass` — so the ring carries genuine `frame`,
//    `layout::solve`/`layout::commit`, `widget::paint` spans AND `signal::set`
//    events with REAL parents (signal.rs:269, the production `Signal::set`
//    producer). This feeds dump_recent_traces (multiline replay),
//    dump_widget_tree (widget-span tree), and dump_signal_graph (signal
//    tree under its parent cascade span).
//  - Handles MouseDown → writes a second signal in-handler so an in-tick
//    `signal::set` lands under the live frame's dispatch span (AC-4 parent).
// ════════════════════════════════════════════════════════════════════════
struct DumpProducerRoot {
    dirty_src: Signal<u32>,
    click_src: Signal<u32>,
    _effect: EffectHandle,
}

impl DumpProducerRoot {
    fn new() -> Self {
        let dirty_src = Signal::new(0u32);
        let click_src = Signal::new(0u32);
        // Subscribes to `click_src` so writing it marks the effect dirty;
        // its body is a pure read → no cascade, no feedback loop.
        let read_handle = click_src.clone();
        let eff = guarded_effect(move || {
            let _ = read_handle.get();
        });
        Self {
            dirty_src,
            click_src,
            _effect: eff,
        }
    }

    fn bump_dirty(&self) {
        let next = self.dirty_src.peek().wrapping_add(1);
        self.dirty_src.set(next);
    }
}

impl Renderable for DumpProducerRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // `signal::set` parent = the live `widget::paint` span. Fill so the
        // paint pass has a real `widget::paint` span with work under `frame`.
        self.bump_dirty();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for DumpProducerRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            // In-tick write under the live `frame` (when driven via the
            // harness's in-tick event drain): a `signal::set` whose parent
            // is the `event::dispatch` span on the frame chain (AC-4).
            let next = self.click_src.peek().wrapping_add(1);
            self.click_src.set(next);
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "DumpProducerRoot"
    }
}

/// Production-shape producer harness: installs the shared ring via
/// [`install_devtools`] (so the trio's `with_current_subscriber` read sees
/// the SAME ring the driven frame writes to) and roots a
/// [`DumpProducerRoot`]. Mirrors P4.4.6b `cross_pane_producer`.
fn dump_producer() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = WidgetApp::new(|| WidgetApp::root(DumpProducerRoot::new()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// One `format_event_log_line` line carries `kind=` and `name=` after the
/// `[<wall_ns>]` prefix (panes.rs:1062-1065). True iff `line` matches that
/// shape (used to prove the dump is the real per-line replay, not a stub).
fn is_event_log_line(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with('[') && t.contains("kind=") && t.contains("name=")
}

/// Leading-whitespace width of `line` (the tree indent depth proxy).
fn indent_width(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

// ════════════════════════════════════════════════════════════════════════
//  Test 1 — dump_recent_traces non-degenerate multiline replay (AC-2, the
//  binding witness). The full ring → format_event_log_line → string chain
//  over REAL producer records.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dump_recent_traces_replays_driven_frame_as_multiline_text() {
    on_main(|| {
        let mut producer = dump_producer();
        // Warmup + measured ticks (the first frame carries registration-time
        // side-effects; subsequent ones land the steady-state span tree).
        let _ = producer.tick();
        let _ = producer.tick();
        let _ = producer.tick();

        let dump = dump_recent_traces(60);

        // Non-degenerate: ≥2 `\n`-separated lines (an empty/one-line dump
        // fails — that is the green-but-broken shape this witness forbids).
        let lines: Vec<&str> = dump.lines().filter(|l| !l.trim().is_empty()).collect();
        assert!(
            lines.len() >= 2,
            "[P4.7.11 AC-2] dump_recent_traces(60) over a REAL driven frame must return ≥2 \
             format_event_log_line lines, got {} line(s):\n{dump}",
            lines.len()
        );

        // Every line is the real per-line replay shape `[<wall_ns>] kind=… name=… {…}`.
        assert!(
            lines.iter().all(|l| is_event_log_line(l)),
            "[P4.7.11 AC-2] every dump line must match format_event_log_line \
             (`[<wall_ns>] kind=… name=…`); offending dump:\n{dump}"
        );

        // The driven frame's real producer spans are present: a `frame`
        // SpanEnter line AND a `widget::paint` line (proves the dump replays
        // the live ring, not a synthesized record formatted in isolation).
        assert!(
            lines.iter().any(|l| l.contains("name=frame")),
            "[P4.7.11 AC-2] dump must contain a `name=frame` line from the driven frame:\n{dump}"
        );
        assert!(
            lines.iter().any(|l| l.contains("name=widget::paint")),
            "[P4.7.11 AC-2] dump must contain a `name=widget::paint` line from the driven \
             frame's paint pass:\n{dump}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Test 2 — dump_widget_tree: widget-span indented tree + window header,
//  excludes signal::set (AC-3).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dump_widget_tree_indents_widget_spans_with_window_header() {
    on_main(|| {
        let mut producer = dump_producer();
        let _ = producer.tick();
        let _ = producer.tick();
        let _ = producer.tick();

        let dump = dump_widget_tree(WindowId::MAIN);
        let lines: Vec<&str> = dump.lines().collect();

        // Header carries the `window` arg (the U5(b) resolution: the window
        // id is rendered into the report header). `WindowId::MAIN.raw() == 1`;
        // the format is Fluid (`window=1` or `window=WindowId(1)`), so assert
        // the `window=` annotation AND the id digit `1` appear in a header line.
        let header = lines
            .iter()
            .find(|l| l.contains("window="))
            .unwrap_or_else(|| {
                panic!(
                    "[P4.7.11 AC-3] dump_widget_tree must emit a header line carrying the \
                 `window=` annotation:\n{dump}"
                )
            });
        assert!(
            header.contains('1'),
            "[P4.7.11 AC-3] the `window=` header must carry WindowId::MAIN's id (1); \
             header was: {header:?}"
        );

        // Body contains the driven frame's widget spans rendered as a TREE:
        // ≥1 `widget::paint`/`layout::commit` line whose leading-whitespace
        // indent is strictly greater than the minimum indent in the dump
        // (i.e. it nests under a parent — a real tree, not a flat list).
        //
        // **P4.15.17 / ADR §(g).** The layout-phase span in the dump is now
        // `layout::solve` (per-root) / `layout::commit` (per-node), NOT the
        // retired `widget::layout`. The cold first frame emits `layout::commit`
        // lines; this ALSO exercises the gate-#5 `dump.rs` prefix-widen — the
        // commit span name lacks the `widget::` prefix, so it only appears in
        // the dump because the filter was widened to the `layout::` namespace.
        let min_indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| indent_width(l))
            .min()
            .unwrap_or(0);
        let nested_widget = lines.iter().any(|l| {
            (l.contains("name=widget::paint")
                || l.contains("name=layout::commit")
                || l.contains("name=layout::solve"))
                && indent_width(l) > min_indent
        });
        assert!(
            nested_widget,
            "[P4.7.11 AC-3] dump_widget_tree must indent ≥1 `widget::paint`/`layout::commit`/\
             `layout::solve` line deeper than the dump's minimum indent (a real tree, not a flat \
             list):\n{dump}"
        );
        // Gate-#5 prefix-widen evidence: the ADR §(g) `layout::` namespace span
        // (which lacks the `widget::` prefix) MUST appear in the dump — proving
        // `dump.rs`'s filter was widened from a bare `starts_with("widget::")`.
        assert!(
            lines
                .iter()
                .any(|l| l.contains("name=layout::solve") || l.contains("name=layout::commit")),
            "[P4.7.11 AC-3 / P4.15.17 gate-#5] dump_widget_tree must include the ADR §(g) \
             `layout::solve`/`layout::commit` span(s) — if absent, the `dump.rs` \
             `starts_with(\"widget::\")` prefix was NOT widened to `layout::` and the layout \
             spans are silently dropped:\n{dump}"
        );

        // It is the WIDGET tree — no `signal::set` line leaks in.
        assert!(
            !lines.iter().any(|l| l.contains("name=signal::set")),
            "[P4.7.11 AC-3] dump_widget_tree must NOT contain a `signal::set` line \
             (that is dump_signal_graph's surface):\n{dump}"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Test 3 — dump_signal_graph: real signal::set grouped/indented under its
//  parent cascade span, excludes widget::paint (AC-4).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn dump_signal_graph_groups_real_signal_set_under_parent() {
    on_main(|| {
        let mut producer = dump_producer();
        // Warmup layout so the center MouseDown hit-tests a widget, then
        // drive the click via the in-tick event drain (Seam A) so the
        // handler's `signal::set` fires UNDER the live frame's dispatch span
        // with a REAL parent (signal.rs:269 is the production producer).
        let _ = producer.tick();
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        producer.tick_with_events(std::slice::from_ref(&ev));
        let _ = producer.tick();

        let dump = dump_signal_graph();
        let lines: Vec<&str> = dump.lines().collect();

        // ≥1 real `signal::set` Event line is present (the layout/paint/handler
        // writes all emit through the production `Signal::set`).
        let signal_lines: Vec<&&str> = lines
            .iter()
            .filter(|l| l.contains("name=signal::set"))
            .collect();
        assert!(
            !signal_lines.is_empty(),
            "[P4.7.11 AC-4] dump_signal_graph must contain ≥1 `name=signal::set` line from \
             the real producer writes driven through the frame:\n{dump}"
        );

        // Grouped/indented under a parent header: ≥1 `signal::set` line is
        // indented deeper than the dump's minimum indent (a parent header
        // sits at the shallow level; the writes nest under it — a tree).
        let min_indent = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| indent_width(l))
            .min()
            .unwrap_or(0);
        let nested_signal = signal_lines.iter().any(|l| indent_width(l) > min_indent);
        assert!(
            nested_signal,
            "[P4.7.11 AC-4] dump_signal_graph must indent ≥1 `signal::set` line under its \
             parent cascade span (a tree, not a flat list):\n{dump}"
        );

        // It is the SIGNAL tree — no `widget::paint` line leaks in.
        assert!(
            !lines.iter().any(|l| l.contains("name=widget::paint")),
            "[P4.7.11 AC-4] dump_signal_graph must NOT contain a `widget::paint` line \
             (that is dump_widget_tree's surface):\n{dump}"
        );
    });
}

// ===========================================================================
// !! INTENTIONAL RED — AP#15 rendered-text witness (the §15.8 dump trio) !!
//
// EXPECTED TO FAIL until Phase 4.7 card P4.7.11 lands the §15.8 dump trio.
// (Currently QUARANTINED under the file-level `#![cfg(any())]` above because
// the trio's symbols are absent on the re-baseline base and would break the
// build; the P4.7.11 maker REMOVES the `#![cfg(any())]` line on landing, at
// which point this becomes a live, un-#[ignore]'d RED→GREEN witness.)
//
// GAP: crates/openapp-devtools/src/ — the three free functions
//   `dump_recent_traces(n_frames: usize) -> String`,
//   `dump_widget_tree(window: WindowId) -> String`, and
//   `dump_signal_graph() -> String` DO NOT EXIST anywhere under `src/`
//   (`grep -rn 'dump_recent\|dump_widget\|dump_signal' src/` → zero hits).
//   They live only as a commented FUTURE sketch in `docs/ARCHITECTURE.md`
//   §15.8 (live L6106–L6126). ARCH §15.8 heads it "DEFERRED (NOT YET BUILT)"
//   and CRATES.md Crate 0c L306 classes the guards as Phase-4 backlog; the
//   staff PULL-IN (INDEX L57–L58, F10) makes the build obligation real.
//
// WHY RED: with the trio absent, the `use openapp_devtools::{dump_recent_traces,
//   dump_signal_graph, dump_widget_tree, …}` import does not resolve, so the
//   binary does not COMPILE against the symbols (the spec-gap this card pins).
//   When the trio lands, the witness drives a PRODUCTION-SHAPE frame
//   (`install_devtools` → `WidgetApp::draw` → `Runtime::tick` via
//   `HeadlessHarness`) so the shared ring fills with REAL producer records,
//   then asserts the REAL rendered fact — the replayed dump TEXT:
//     T1  `dump_recent_traces(60)` → ≥2 `format_event_log_line` lines, each
//         `[<wall_ns>] kind=… name=…`, including a `name=frame` AND a
//         `name=widget::paint` line drawn from the driven frame.
//     T2  `dump_widget_tree(MAIN)` → `window=` header + ≥1 `widget::*` line
//         indented strictly deeper than the dump's min indent, NO `signal::set`.
//     T3  `dump_signal_graph()`  → ≥1 `name=signal::set` line indented under
//         its parent cascade span, NO `widget::paint`.
//   The observable is the rendered dump STRING (the bug-report artifact), NOT a
//   return-value / trace-fired / NextWake proxy: a degenerate empty/one-line or
//   wrong-filtered dump FAILS. It goes GREEN only when the trio lands AND
//   replays the live ring non-degenerately.
//   (T4 — the uninstalled-sentinel arm, AC-5 — is the standalone companion
//   binary `p4_7_11_dump_api_null_slot.rs`; see the module-doc note above.)
//
// AP#18 REVERT-REPLAY: after P4.7.11 greens this, reverting the
//   `dump.rs` ring-replay body (e.g. returning `String::new()` / a one-line
//   stub / a hand-formatted single record, or dropping the `widget::*` /
//   `signal::*` filter) MUST turn this witness RED again. If it stays GREEN
//   after such a revert, the witness has decoupled from the real
//   ring→`format_event_log_line` replay and must be repaired, not the
//   production code.
//
// DO NOT delete or `#[ignore]` this test. It is a frozen AP#15 witness — the
//   binding acceptance proof above the C21–C26 source-presence floor. Removing
//   or ignoring it silently drops the §15.8 non-degenerate-dump contract.
//
// REGISTRY: docs/build/phase4.7/INDEX.md (card P4.7.11).
// ===========================================================================
