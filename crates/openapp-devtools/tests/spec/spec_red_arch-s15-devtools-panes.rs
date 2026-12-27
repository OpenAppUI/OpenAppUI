//! HARD-RED architecture-conformance guards for shard
//! `arch-s15-devtools-panes`.
//!
//! These tests pin DOCUMENTED-but-MISSING / DOCUMENTED-but-DIVERGENT
//! Phase 4 DevTools-pane behaviors for `openapp-devtools` per
//! `docs/ARCHITECTURE.md` §15.5 ("The DevTools window — five views")
//! and `docs/CRATES.md` Crate 0c. Each test COMPILES today and FAILS
//! today; each turns GREEN when the documented feature is implemented.
//!
//! # Mechanism per finding
//!
//! Most findings are `missing`/`partial` where the *spec'd piece* (a
//! click-drill handler, a struct field, a column, a `#[track_caller]`
//! attribute, a `signal::set`-before-cascade listing) is ABSENT from
//! the crate today — so it cannot be named in compiling code without
//! breaking the whole crate test build. Those use a **SOURCE-PRESENCE**
//! guard: read the crate's `src/` tree via `std::fs` and assert the
//! documented symbol/structure substring is present.
//!
//! One finding (C13 — the five-pane LOC budget) is a pure constraint
//! over file sizes; it is a **behavioral** test that counts source
//! lines and asserts the documented `~1,500 LOC (~300 each)` budget.
//!
//! These tests are deliberately NOT gated behind `--features devtools`.
//! A filesystem scan needs no crate symbols and no feature, so the
//! guards run under the default `cargo test --workspace` feature set
//! (which does NOT enable `devtools`) — they never silently skip. A
//! `#[cfg(feature = "devtools")]` behavioral test would compile to
//! nothing under the default workspace test bar and thus never be RED.
//!
//! Comment-stripping (`strip_line_comments`) ensures a symbol mentioned
//! ONLY in a rustdoc/`//` comment (e.g. the module rustdoc that says
//! "drill-in is not part of this card" or "the trace pipeline does not
//! carry was/now payload") does NOT false-green the guard — only a real
//! code-level token counts.

use std::fs;
use std::path::Path;

// Shared signals-runtime worker-thread router + the P4.4.0 production-shape
// pixel/structure-witness harness (`common::flame_witness`). The C3 guard
// below (reconciled P4.7.1, disposition (a)) is BEHAVIORAL: it drives a real
// drilled frame through `new_pane_harness` on the singleton worker thread
// via `on_main` — exactly like the co-located card witness
// (`p4_7_1_flame_drill_child_filter.rs`) and the C8 behavioral guard
// (`spec_red_arch-s15-devtools-window-views_2.rs`). `common/mod.rs` is
// std-only + `#![allow(dead_code)]`, so the module compiles under the
// default build even though its harness is only used under
// `--features devtools,widget-body`.
#[allow(unused_imports)]
use crate::common;

/// Path to a source file relative to this crate's manifest dir
/// (`crates/openapp-devtools/`).
fn crate_path(rel: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// Read one source file under the crate manifest dir.
fn read_crate_file(rel: &str) -> String {
    let path = crate_path(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

/// Strip `//`-style line comments so a symbol/phrase mentioned only in
/// a doc-comment does NOT false-green a source-presence guard. Only a
/// real code-level token survives.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Concatenate every `.rs` file under `crates/openapp-devtools/src/`
/// (recursively), comments stripped, so a source-presence assertion
/// greens regardless of which module the implementer picks.
fn devtools_src_concat_stripped() -> String {
    let src_root = crate_path("src");
    let mut out = String::new();
    let mut stack = vec![src_root];
    while let Some(dir) = stack.pop() {
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|e| panic!("read_dir {} failed: {e}", dir.display()));
        for entry in entries {
            let entry = entry.expect("dir entry readable");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let body = fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("read {} failed: {e}", path.display()));
                out.push_str(&strip_line_comments(&body));
                out.push('\n');
            }
        }
    }
    out
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED → RECONCILED (P4.7.1, disposition (a)): Flame-graph click
// drills in by filtering the ring to the clicked span's children — ARCH
// docs/ARCHITECTURE.md §15.5 (grep `^\*\*Frame Flame Graph\.\*\*`; live
// L6150; the guard historically cited L5810 pre-async-fold drift).
//
// Finding C3 (status: missing→shipped, kind: behavior). §15.5 "Frame
// Flame Graph": "Click a span to drill in (filter the ring to that
// span's children)."
//
// ## Why this guard is BEHAVIORAL, not a source-token scan (staff
// ## decision, P4.7.1)
//
// The drill-in child-filter BEHAVIOR already shipped in P4.4.2 and
// already passes its production-shape pixel/structure witnesses
// (`p4_4_2_reference_line_and_drill_in.rs`,
// `p4_7_1_flame_drill_child_filter.rs`). `flame_graph.rs` filters the
// rendered ring to `{focus + transitive children}` via an `in_subtree`
// predicate (live ~`:523-540`); `drill_into` / `drill_out` /
// `focused_span` are live (P4.4.2).
//
// The PRIOR C3 guard was a comment-stripped SOURCE-PRESENCE scan
// asserting `code.contains("children") || code.contains("child_spans")`.
// It was RED for ONE narrow reason that is a GUARD DEFECT, not a code
// gap: the working subtree filter names its predicate `in_subtree`, and
// the word "children" survives only in `//`/`///` comments — so the
// token-scan greened ONLY if correct production code were RENAMED to
// satisfy a grep. Pinning a symbol SPELLING (not a behavior) is exactly
// the guard shape the project treats as a defect.
//
// **Staff decision (P4.7.1): RETIRE the source-token scan and re-author
// C3 to assert the BEHAVIOR** — drive a real dispatched MouseDown at a
// painted flame bar's center through the production-shape harness
// (`HeadlessHarness::new → WidgetApp::draw → Runtime::tick`, NEVER
// `open_secondary_window`) and assert the NEXT painted frame narrows the
// rendered bar set to EXACTLY the focused span's subtree (strict
// equality + no-foreign-bar-leak + focus-bar-present) and
// `focused_span() == Some(focus)`. No production symbol is renamed;
// `flame_graph.rs` is left exactly as P4.4.2 shipped it. This converts
// C3 from a symbol-spelling grep into a regression-pinning behavior
// guard (it goes RED only if the drill child-filter is reverted).
//
// Mirrors the C8 behavioral shape
// (`spec_red_arch-s15-devtools-window-views_2.rs`): a fn-level
// `#[cfg(all(feature = "devtools", feature = "widget-body"))]` gate (the
// features `common::flame_witness` needs) keeps the surrounding
// source-presence guards (C7/C9/C11/C13/C14/C15/C16) compiling under the
// default `cargo test` build, while this fn runs the real driven frame
// on the signals-runtime worker thread via `common::on_main`. The
// co-located card witness fn
// `c3_child_filter_token_present_in_live_flame_graph_code`
// (`p4_7_1_flame_drill_child_filter.rs`) is reconciled the SAME way
// (behavior-assert) so guard and witness agree.
// ─────────────────────────────────────────────────────────────────────
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[test]
fn arch_s15_c3_flame_graph_click_drills_into_span_children() {
    use openapp_devtools::FrameFlameGraphPane;

    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{EventResult, Modifiers, MouseButton, Point, WindowId};
    use openapp_trace::SpanId;
    use openapp_widget::WidgetApp;

    use common::flame_witness::new_pane_harness;
    use common::on_main;

    // Borrow the root `FrameFlameGraphPane` (the App root in
    // `new_pane_harness`) — the arena-downcast surface the P4.4.2 / P4.7.1
    // witnesses use to read the painted topology.
    fn with_pane<R>(
        harness: &HeadlessHarness<WidgetApp>,
        f: impl FnOnce(&FrameFlameGraphPane) -> R,
    ) -> R {
        let runtime = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("WidgetApp::new always seeds the MAIN runtime");
        let arena = runtime.arena();
        let root = runtime.root().expect("WidgetApp::new always pins a root");
        let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
            .downcast_ref::<FrameFlameGraphPane>()
            .expect("the pane-render harness root IS a FrameFlameGraphPane");
        f(pane)
    }

    on_main(|| {
        // Stable real trace durations avoid tiny-bar collapse changing the
        // painted identity set between the full view and the drilled view.
        let _clock = openapp_trace::__freeze_clock_for_test(1_000_000, 1_000_000);
        // Production-shape drive: pane-as-root harness, frame_window=2 +
        // ≥3 ticks so `collect` returns a WIDE completed frame whose
        // subtree we can drill (the P4.4.0/P4.4.2 setup). NEVER
        // open_secondary_window.
        let mut harness = new_pane_harness(2);
        for _ in 0..4 {
            let _ = harness.tick();
        }

        // Observe completed frames without capturing the inspector's own
        // paint, matching the production DevToolsScopeGuard boundary. The
        // former latest-frame snapshot was taken while that same frame was
        // still being painted, so a later child appeared on the drill tick.
        // Freeze only tracing; input, signal writes, layout and painting still
        // run through the real runtime and the exact subtree assertions stay.
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        // A clean idle tick can retain the old in-flight painted-bar cache.
        // Explicitly dirty the real pane before refreshing the snapshot.
        harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("pane runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = harness.tick();

        // Read the rendered topology the production paint produced.
        let detailed = with_pane(&harness, |p| p.painted_bars_detailed());
        assert!(
            detailed.len() >= 2,
            "[C3 behavior] the driven harness must paint a multi-bar frame \
             so a non-leaf drill target exists; got {} bars",
            detailed.len()
        );

        // Drill focus = the MOST-RECENT `frame` bar (a non-leaf with a
        // known transitive subtree that survives a re-tick).
        let focus_id: SpanId = detailed
            .iter()
            .filter(|b| b.name == "frame")
            .map(|b| b.id)
            .max_by_key(|id| id.as_u64())
            .expect("[C3 behavior] a `frame` bar must be painted");

        // EXPECTED subtree = focus + all transitive descendants present in
        // the painted set (the §15.5 "that span's children").
        let mut expected: Vec<SpanId> = vec![focus_id];
        let mut changed = true;
        while changed {
            changed = false;
            for b in &detailed {
                if let Some(parent) = b.parent {
                    if expected.contains(&parent) && !expected.contains(&b.id) {
                        expected.push(b.id);
                        changed = true;
                    }
                }
            }
        }
        let expected_subtree_size = expected.len();
        assert!(
            expected_subtree_size >= 2,
            "[C3 behavior] the focus frame must have ≥1 child so 'children' \
             is a non-trivial set; subtree size = {expected_subtree_size}"
        );

        // Drill via a real dispatched MouseDown at the focus bar's painted
        // center — the production click path (Widget::handle hit-tests
        // the recorded rects).
        let focus_rect = detailed
            .iter()
            .find(|b| b.id == focus_id)
            .expect("focus bar painted")
            .rect;
        let focus_rect = crate::common::flame_native::committed_rect(&harness, focus_rect);
        let cx = focus_rect.origin.x + focus_rect.size.width / 2.0;
        let cy = focus_rect.origin.y + focus_rect.size.height / 2.0;

        assert_eq!(
            with_pane(&harness, |p| p.focused_span()),
            None,
            "[C3 behavior] pre-drill focus must be None"
        );

        let result = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(cx, cy),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "ARCH §15.5 mandates a click on a flame bar DRILLS IN. A \
             dispatched MouseDown at the frame bar's center ({cx:.1},{cy:.1}) \
             must be Handled; got {result:?}."
        );
        assert_eq!(
            with_pane(&harness, |p| p.focused_span()),
            Some(focus_id),
            "[C3 behavior] the dispatched click must focus the frame bar's \
             SpanId (id={})",
            focus_id.as_u64()
        );

        // Re-paint with the child filter applied (one production tick).
        let _ = harness.tick();

        // RENDERED FACT (the band-aid-immune AP#15 observable): the painted
        // set is EXACTLY the focused span's children (subtree) — strict
        // equality, not "fewer". This is §15.5 "filter the ring to that
        // span's children" asserted at the rendered layer, NOT a
        // `focused_span()`-flipped proxy and NOT a source-token scan.
        let drilled = with_pane(&harness, |p| p.painted_bars_snapshot());
        let drilled_ids: Vec<u64> = drilled.iter().map(|(id, _)| id.as_u64()).collect();
        assert_eq!(
            drilled.len(),
            expected_subtree_size,
            "ARCH §15.5 mandates clicking a flame-graph span DRILLS IN by \
             filtering the rendered ring to that span's CHILDREN. After \
             drilling into span id={}, the PAINTED bar set must equal EXACTLY \
             that span's subtree — expected {expected_subtree_size} bars, \
             rendered {}. Painted ids = {drilled_ids:?}; expected subtree = \
             {:?}.",
            focus_id.as_u64(),
            drilled.len(),
            expected.iter().map(|id| id.as_u64()).collect::<Vec<_>>()
        );
        for (id, _) in &drilled {
            assert!(
                expected.contains(id),
                "[C3 behavior] painted bar id={} is NOT in the focused \
                 subtree — the child filter leaked a foreign bar. Painted \
                 ids = {drilled_ids:?}",
                id.as_u64()
            );
        }
        assert!(
            drilled.iter().any(|(id, _)| *id == focus_id),
            "[C3 behavior] the focus span's own bar (id={}) must render in \
             the drilled view",
            focus_id.as_u64()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Repaint Chain shows the `signal::set` events emitted before
// the cascade-starting ancestor — ARCH docs/ARCHITECTURE.md §15.5 L5814
//
// Finding C7 (status: partial, kind: behavior). §15.5 "Repaint Chain":
// "Click any `widget::paint` span → walk its parent chain → see the
// `effect::run` or `event::dispatch` ancestor that started the cascade
// → see the `signal::set` events emitted BEFORE it."
//
// Today `repaint_chain.rs` + `DirtyDiff::walk_ancestors` (panes.rs)
// only flag an ancestor row that ITSELF emitted a signal::set (appends
// " -> signal#N (root cause)"). There is NO step that, having found the
// cascade-starting `effect::run` / `event::dispatch` ancestor, surfaces
// the `signal::set` events emitted BEFORE that ancestor. We pin the
// documented `effect::run`/`event::dispatch` cascade-root recognition
// in code (the spec's named cascade starters), which the current row
// walker never names.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c7_repaint_chain_surfaces_signal_sets_before_cascade_root() {
    // The pane that renders the chain — and that must recognize the
    // cascade-starting ancestor and list the signal::set events emitted
    // BEFORE it — is `repaint_chain.rs`. (We scope to this file alone:
    // `event::dispatch` appears in panes.rs only for the UNRELATED
    // HitTestPane query, so scanning panes.rs would false-green.)
    // Comments stripped so the module rustdoc does not green this.
    let code = strip_line_comments(&read_crate_file("src/inner/panes_widget/repaint_chain.rs"));
    // The spec names the cascade-starting ancestor as `effect::run` OR
    // `event::dispatch` — the repaint pane must recognize one of these
    // to anchor "the signal::set events emitted before it".
    let recognizes_cascade_root = code.contains("effect::run") || code.contains("event::dispatch");
    // AND it must surface the signal::set events emitted BEFORE the
    // cascade root — a distinct list (not the per-ancestor `signal#N`
    // tag the current walker appends). A faithful implementation carries
    // a "preceding"/"before"/"emitted_before" collection of writes.
    let lists_preceding_writes = code.contains("preceding")
        || code.contains("emitted_before")
        || code.contains("signal_sets_before")
        || code.contains("writes_before")
        || code.contains("before_cascade");
    assert!(
        recognizes_cascade_root && lists_preceding_writes,
        "ARCH §15.5 L5814 mandates the Repaint Chain identify the `effect::run` or \
         `event::dispatch` ancestor that STARTED the cascade and then show the `signal::set` \
         events emitted BEFORE it. repaint_chain.rs neither names a cascade-root span kind \
         (`effect::run`/`event::dispatch`) nor surfaces a list of the signal writes emitted \
         before that ancestor — it only appends a per-row `signal#N` tag for ancestors that \
         themselves emitted a write. Present: recognizes_cascade_root={recognizes_cascade_root}, \
         lists_preceding_writes={lists_preceding_writes}. Recognize the cascade root + list \
         the preceding signal::set writes to green this."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Hit-Test Replay shows the click POINT (not just a hop
// count) — ARCH docs/ARCHITECTURE.md §15.5 L5816
//
// Finding C9 (status: partial, kind: behavior). §15.5 "Hit-Test
// Replay": "Shows the CLICK POINT, the propagation path (parent chain
// of `widget::handle` spans), and which `widget::handle` returned
// `Handled`."
//
// Today `PointerDispatch` (panes.rs) carries NO click-point field, and
// `hit_test_replay.rs` renders one-line rows '@<wall>ns kind=<kind>
// hops=<N> handled_by=<sid>'. The propagation path is shown only as a
// COUNT (hops=N), and the click point is not shown at all — there is no
// position field to render. Pin the click-point field on the query
// struct (the spec'd "click point"). Comments stripped so doc mentions
// of "click point" in module rustdoc do not green this.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c9_hit_test_replay_carries_and_shows_click_point() {
    let panes = strip_line_comments(&read_crate_file("src/inner/panes.rs"));
    // A click point needs a positional field on the dispatch record —
    // canonically `position` / `point` / `click_point` of a Point-ish
    // type. None exists on PointerDispatch today.
    let has_point_field = panes.contains("click_point")
        || panes.contains("position:")
        || panes.contains("point:")
        || panes.contains("pos:");
    assert!(
        has_point_field,
        "ARCH §15.5 L5816 mandates the Hit-Test Replay pane show the CLICK POINT. \
         `PointerDispatch` in crates/openapp-devtools/src/inner/panes.rs carries only \
         wall_time_ns / kind / parent / propagation_path / handled_by — NO click-point \
         (position) field — so hit_test_replay.rs can render only `hops=N`, never the \
         actual click coordinate. Add a click-point field (e.g. `position: Point`) and \
         render it to green this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Signal Backtrace shows value-before + value-after — ARCH
// docs/ARCHITECTURE.md §15.5 L5818
//
// Finding C11 (status: partial, kind: behavior). §15.5 "Signal
// Backtrace": "Shows recent writes with `wall_time_ns`, parent span
// (which event/effect was running), value-before, value-after."
//
// Today `SignalBacktraceEntry` (panes.rs) carries signal_id /
// wall_time_ns / parent / file / line — but NO value-before or
// value-after fields. `signal_backtrace.rs`'s own rustdoc admits "the
// trace pipeline does not carry was/now payload". Pin the
// value-before/value-after fields on the entry struct. Comments
// stripped so the "was → now" doc mentions do not green this.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c11_signal_backtrace_carries_value_before_and_after() {
    let panes = strip_line_comments(&read_crate_file("src/inner/panes.rs"));
    // The documented "value-before / value-after" needs two fields on
    // SignalBacktraceEntry. Accept the canonical spellings.
    let has_before = panes.contains("value_before")
        || panes.contains("was:")
        || panes.contains("old_value")
        || panes.contains("before:");
    let has_after = panes.contains("value_after")
        || panes.contains("now:")
        || panes.contains("new_value")
        || panes.contains("after:");
    assert!(
        has_before && has_after,
        "ARCH §15.5 L5818 mandates the Signal Backtrace pane show value-BEFORE and \
         value-AFTER for each write. `SignalBacktraceEntry` in crates/openapp-devtools/src/\
         inner/panes.rs carries no before/after value fields (signal_backtrace.rs admits \
         'the trace pipeline does not carry was/now payload'). Present: \
         value_before={has_before}, value_after={has_after}. Add the before/after value \
         fields (and carry them through the trace pipeline) to green this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C13: five view panes total ~2,100 LOC — CRATES.md Crate 0c LOC
// Estimate L344.
//
// Finding C13 (status: constraint). docs/CRATES.md Crate 0c LOC
// Estimate: "~2,100 for the 5 view panes — the FrameFlameGraph pane
// carries the P4.7.14 four-mode classic Brendan-Gregg flame graph at
// ~650; the other four ~300 each". The original ~1,500 (~300 each)
// estimate predated the P4.7.14 flame redesign; it was RAISED in
// LOCKSTEP with the doc when the FrameFlameGraph pane legitimately grew
// to carry the four-mode flame + selector. A hard per-pane LOC ceiling
// is a weak proxy — this guard exists ONLY to catch a pane BALLOONING
// past the documented design, never to cap real feature growth.
//
// BEHAVIORAL constraint test: count source lines (no feature-gated
// symbol; pure std::fs) and assert the documented budget. A +20%
// tolerance band keeps the guard from flapping on small edits while
// still failing if a pane balloons well past the documented size.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c13_five_view_panes_within_loc_budget() {
    const PANES: [&str; 5] = [
        "src/inner/panes_widget/flame_graph.rs",
        "src/inner/panes_widget/dirty_diff.rs",
        "src/inner/panes_widget/repaint_chain.rs",
        "src/inner/panes_widget/hit_test_replay.rs",
        "src/inner/panes_widget/signal_backtrace.rs",
    ];
    let total: usize = PANES
        .iter()
        .map(|rel| read_crate_file(rel).lines().count())
        .sum();
    // Documented budget: ~2,500 total (FrameFlameGraph ~650 for the
    // four-mode flame + selector, SignalBacktrace ~720 carrying the
    // Phase 6.5 VirtualList scroll + ring→VecModel adapter + follow-tail
    // + cap-toggle — the same scroll substrate EventLog gained, raised in
    // lockstep with CRATES.md Crate 0c L344 — the other three ~300–650).
    // Allow a +20% tolerance band so the guard tolerates faithful
    // implementation + minor growth, yet fails if a pane balloons well
    // past the documented design. The band is in rustfmt's layout: the
    // format of 2026-11-05 alone took the five files from 2,863 to 3,144
    // lines (+10%, no code change), so the band scales with it (3,000 ->
    // 3,300).
    const BUDGET_WITH_TOLERANCE: usize = 3_300;
    assert!(
        total <= BUDGET_WITH_TOLERANCE,
        "CRATES.md Crate 0c L344 budgets the five DevTools view panes at ~2,500 LOC \
         (FrameFlameGraph ~650, SignalBacktrace ~720 for the Phase 6.5 VirtualList scroll, \
         the other three ~300–650). The five pane files total {total} \
         LOC — over the {BUDGET_WITH_TOLERANCE} tolerance ceiling (2,500 + 20%). A pane has \
         ballooned past the documented design; factor heavy logic into the layout/paint \
         helpers, or — if the growth is a deliberate feature — raise the CRATES.md budget in \
         lockstep with this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Dirty Diff shows the triggering signal::set in a separate
// (right) column — CRATES.md Crate 0c Test Strategy #5 L325
//
// Finding C14 (status: partial, kind: behavior). docs/CRATES.md Crate
// 0c Test Strategy #5: "Dirty Diff pane lists X's `widget::paint` span
// with the triggering `signal::set` event in the RIGHT COLUMN."
//
// Today `dirty_diff.rs` renders a vertical group — a widget header line
// followed by INDENTED child rows ('    triggered by signal#Y') below
// it. There is no separate right column: the triggering signal is an
// indented row beneath the widget header, not a dedicated column. Pin a
// right-column layout marker (a distinct x-origin / column geometry for
// the signal side). Comments stripped.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c14_dirty_diff_shows_signal_in_right_column() {
    let code = strip_line_comments(&read_crate_file("src/inner/panes_widget/dirty_diff.rs"));
    // A right-column layout needs a distinct horizontal origin for the
    // signal side — a column-x constant/geometry. Today the signal rows
    // are drawn at `bounds.origin.x + PADDING` (same x as the widget
    // header), merely indented via the row text's leading spaces.
    let has_right_column = code.contains("right_column")
        || code.contains("signal_column")
        || code.contains("column_x")
        || code.contains("col_x")
        || code.contains("right_col");
    assert!(
        has_right_column,
        "CRATES.md Crate 0c Test Strategy #5 (L325) mandates the Dirty Diff pane show the \
         triggering `signal::set` in a SEPARATE RIGHT COLUMN alongside the widget's \
         `widget::paint` span. crates/openapp-devtools/src/inner/panes_widget/dirty_diff.rs \
         renders the triggering signal as an INDENTED ROW below the widget header (same \
         x-origin, leading-space indent) — there is no right-column geometry. Add a distinct \
         signal column (separate x-origin) to green this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Repaint Chain renders the `derived::recompute` causality
// link — CRATES.md Crate 0c Test Strategy #3 L320
//
// Finding C15 (status: partial, kind: behavior). docs/CRATES.md Crate
// 0c Test Strategy #3: the Repaint Chain renders the causality chain
// `widget::paint(text)` ← `derived::recompute` ← `signal::set` ←
// `event::dispatch(button)`. The `derived::recompute` link is the
// load-bearing middle hop (a memo/derived recomputation).
//
// Today `grep` across the whole panes_widget tree + panes.rs finds ZERO
// occurrences of `derived::recompute` — the repaint chain renders only
// generic ancestor rows from whatever span names happen to be in the
// ring; the specific derived::recompute link is never named or
// surfaced. Pin the `derived::recompute` token in code. Comments
// stripped (none mention it anyway).
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c15_repaint_chain_renders_derived_recompute_link() {
    let code = strip_line_comments(&devtools_src_concat_stripped());
    assert!(
        code.contains("derived::recompute"),
        "CRATES.md Crate 0c Test Strategy #3 (L320) mandates the Repaint Chain render the \
         causality chain `widget::paint(text)` <- `derived::recompute` <- `signal::set` <- \
         `event::dispatch(button)`. The `derived::recompute` link appears NOWHERE in \
         crates/openapp-devtools/src/ — the repaint-chain walker renders only generic \
         ancestor rows and never recognizes/surfaces the derived-recompute hop. Emit/name \
         the `derived::recompute` link in the chain to green this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Signal Backtrace uses `#[track_caller]`-captured call-site
// locations — CRATES.md Crate 0c Test Strategy #7 L327
//
// Finding C16 (status: partial, kind: behavior). docs/CRATES.md Crate
// 0c Test Strategy #7: "Signal Backtrace pane shows 5 `signal::set`
// events with `#[track_caller]`-captured locations and the parent
// event/effect span for each."
//
// Today the location is captured via macro-synthesized `file!()` /
// `line!()` fields, NOT `#[track_caller]` — panes.rs rustdoc explicitly
// states `#[track_caller]` was NOT added and re-uses file!()/line!()
// instead. Pin a real `#[track_caller]` attribute in code. Comments
// stripped so the panes.rs rustdoc mentions of `#[track_caller]` (which
// are all in `///` doc comments) do NOT green this.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c16_signal_backtrace_uses_track_caller() {
    let code = strip_line_comments(&devtools_src_concat_stripped());
    assert!(
        code.contains("#[track_caller]") || code.contains("track_caller]"),
        "CRATES.md Crate 0c Test Strategy #7 (L327) mandates the Signal Backtrace capture \
         call-site locations via `#[track_caller]`. crates/openapp-devtools/src/ uses only \
         macro-synthesized file!()/line!() fields — no real `#[track_caller]` attribute \
         exists in code (panes.rs admits the attribute was NOT added). Capture the call \
         site via `#[track_caller]` to green this guard."
    );
}
