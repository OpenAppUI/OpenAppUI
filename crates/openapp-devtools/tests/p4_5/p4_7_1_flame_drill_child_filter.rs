//! **P4.7.1 — AP#15 witness: flame-graph click-drill child-filter
//! BEHAVIOR (ARCH §15.5, grep `^\*\*Frame Flame Graph\.\*\*`; live L6150 —
//! "Click a span to drill in (filter the ring to that span's
//! children)").**
//!
//! # What this card actually changes — and why both fns are BEHAVIORAL
//!
//! P4.7.1 is a **NEAR-DONE leftover** (INDEX finding F5) re-scoped by a
//! **staff decision** into a **guard-honesty cleanup, not a feature
//! card**. The drill-in *behavior* — click a flame bar → focus its span →
//! re-paint filtered to that span's transitive subtree, and a "← Back"
//! chip → drill-out → full window — ALREADY shipped in P4.4.2 and is
//! ALREADY proven by the production-shape pixel/structure witnesses in
//! `p4_4_2_reference_line_and_drill_in.rs` (all GREEN at HEAD). The
//! `in_subtree` filter (`flame_graph.rs`, live ~`:523-540`) already
//! renders EXACTLY `{focus + its transitive children}`.
//!
//! The C3 conformance guard
//! `arch_s15_c3_flame_graph_click_drills_into_span_children`
//! (`spec_red_arch-s15-devtools-panes.rs`) was RED at HEAD for ONE narrow
//! reason that is a **GUARD DEFECT, not a code gap**: its `filters_children`
//! predicate (`code.contains("children") || code.contains("child_spans")`)
//! was a comment-stripped SOURCE-PRESENCE scan, and the working subtree
//! filter names its predicate `in_subtree` (the word "children" survives
//! only in `//` / `///` comments). That token-scan greened ONLY if correct
//! production code were RENAMED to satisfy a grep — pinning a symbol
//! SPELLING, not a behavior.
//!
//! ## Staff decision (P4.7.1): RETIRE the source-token scan; assert the
//! ## BEHAVIOR. NO production rename.
//!
//! Because the behavior already ships GREEN and the only gap was a guard
//! token-scan, the right fix is to **fix the guard**, not rename correct
//! production code. The C3 guard is re-authored to drive the real drill-in
//! and assert the rendered child set (disposition (a)); `flame_graph.rs`
//! is left BYTE-FOR-BYTE as P4.4.2 shipped it (`in_subtree` is **not**
//! renamed). Per the card's reconcile box (§2), the co-located witness fn
//! that previously mirrored the token-scan is reconciled the SAME way so
//! guard and witness AGREE.
//!
//! This file therefore ships TWO BEHAVIORAL fns, both asserting the
//! rendered painted-bar set on a production-shape driven frame — neither a
//! source-token scan, neither a "the span fired" proxy:
//!
//!   * [`c3_child_filter_token_present_in_live_flame_graph_code`] —
//!     reconciled (disposition (a)) from the old comment-stripped
//!     source-presence scan into a **behavioral** assertion that drives a
//!     real dispatched MouseDown at a painted flame bar's center and
//!     asserts the next painted frame narrows the rendered bar set to
//!     EXACTLY the focused span's subtree (strict equality +
//!     no-foreign-bar-leak + focus-bar-present) and
//!     `focused_span() == Some(focus)`. This is identical in mechanism to
//!     the re-authored C3 guard, so the two AGREE. (The fn name is kept for
//!     traceability to the card; its mechanism is now behavioral.)
//!   * [`drill_into_renders_exactly_focused_span_children`] — the
//!     **rendered-structure** witness (unchanged). It drives a
//!     production-shape frame (`HeadlessHarness::new → WidgetApp::draw →
//!     Runtime::tick`, never `open_secondary_window`), drills into a known
//!     multi-child span, and asserts the PAINTED bar set equals EXACTLY
//!     `{focus + its children}` — a rendered fact. It is GREEN at HEAD (the
//!     behavior already works); it is the regression net proving the guard
//!     reconciliation perturbed NO rendered output. This is the AP#15
//!     band-aid-immune acceptance gate (§4 of the card).
//!
//! Both fns are GREEN at HEAD because the behavior shipped in P4.4.2: this
//! card adds an HONEST guard, not new behavior. They go RED only if the
//! drill child-filter is reverted (their regression value).
//!
//! No `open_secondary_window` anywhere (documented single-runtime blind
//! spot). Both witnesses ride the same proven P4.4.0/P4.4.2
//! production-shape harness.

#![forbid(unsafe_code)]

use openapp_devtools::FrameFlameGraphPane;
use openapp_geo::Rect;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Modifiers, MouseButton, Point, WindowId};
use openapp_trace::SpanId;
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::new_pane_harness;
use common::on_main;

// ─────────────────────────────────────────────────────────────────────────
// Shared production-shape drill harness — used by BOTH behavioral fns
// below. Drives `HeadlessHarness::new → WidgetApp::draw → Runtime::tick`
// (the proven P4.4.0/P4.4.2 seam); NEVER `open_secondary_window`.
// ─────────────────────────────────────────────────────────────────────────

/// Borrow the root `FrameFlameGraphPane` (the App root in
/// `new_pane_harness`) and run `f` against it — the arena-downcast surface
/// the P4.4.2 witnesses use.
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

fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ═══════════════════════════════════════════════════════════════════════
// (1) THE C3-RECONCILED WITNESS — BEHAVIORAL (P4.7.1, disposition (a)).
//     Re-authored from the old comment-stripped source-token scan into a
//     behavioral assertion IDENTICAL IN MECHANISM to the re-authored C3
//     guard (`spec_red_arch-s15-devtools-panes.rs`), so guard and witness
//     AGREE per the card's reconcile box (§2). Drives a real dispatched
//     MouseDown at a painted flame bar's center and asserts the next
//     painted frame narrows the rendered bar set to EXACTLY the focused
//     span's subtree — never a source-token scan, never "the span fired".
//     The fn name is kept for card traceability; its mechanism is now
//     behavioral. GREEN at HEAD (behavior shipped P4.4.2); RED only if the
//     drill child-filter is reverted.
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=behavior-guard (C3 reconciled, disposition (a)); mechanism=c3_child_filter_token_present_in_live_flame_graph_code via production-shape drive (HeadlessHarness::new → WidgetApp::draw → Runtime::tick) + dispatched MouseDown at the latest `frame` bar's center + re-tick — asserts the PAINTED bar set narrows to EXACTLY {focus + its transitive children} and focused_span()==Some(focus), NOT a source token and NOT a span firing; reconciled SAME-WAY as the C3 guard so the two agree (no production rename of `in_subtree`)
#[test]
fn c3_child_filter_token_present_in_live_flame_graph_code() {
    on_main(|| {
        // Stable trace durations prevent timing-dependent tiny-bar collapse
        // from changing the painted identity set when the view drills in.
        let _clock = openapp_trace::__freeze_clock_for_test(1_000_000, 1_000_000);
        // Precondition: the drill SURFACE (drill_into / drill_out /
        // focused_span) landed in P4.4.2 and is what this behavior exercises.
        // A driven pre-drill frame with `focused_span() == None` asserts the
        // surface is live BEFORE the click — if a future change removed the
        // drill state, the dispatched-click drill below would fail LOUDLY
        // here rather than silently flipping the guard's meaning.
        let mut harness = new_pane_harness(2);
        for _ in 0..4 {
            let _ = harness.tick();
        }
        assert_eq!(
            with_pane(&harness, |p| p.focused_span()),
            None,
            "[P4.7.1 precondition] the drill surface (focused_span) must be \
             live and start un-focused — it landed in P4.4.2 and the C3 \
             drill behavior exercises it."
        );

        // Read the rendered topology and pick the latest `frame` bar (a
        // non-leaf with a known transitive subtree that survives a re-tick).
        // Observe completed captured frames under the same self-trace
        // suppression used by the production inspector. Otherwise this
        // snapshot can omit a child emitted later in its own in-flight frame.
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        // A clean idle tick can retain the old in-flight painted-bar cache.
        // Explicitly dirty the real pane before refreshing the snapshot.
        harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("pane runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = harness.tick();
        let detailed = with_pane(&harness, |p| p.painted_bars_detailed());
        assert!(
            detailed.len() >= 2,
            "[P4.7.1 — C3 behavior] the driven harness must paint a \
             multi-bar frame so a non-leaf drill target exists; got {} bars",
            detailed.len()
        );
        let focus_id: SpanId = detailed
            .iter()
            .filter(|b| b.name == "frame")
            .map(|b| b.id)
            .max_by_key(|id| id.as_u64())
            .expect("[P4.7.1 — C3 behavior] a `frame` bar must be painted");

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
            "[P4.7.1 — C3 behavior] the focus frame must have ≥1 child so \
             'children' is a non-trivial set; subtree size = \
             {expected_subtree_size}"
        );

        // Drill via a real dispatched MouseDown at the focus bar's painted
        // center — the production click path (Widget::handle hit-tests
        // the recorded rects).
        let focus_rect = detailed
            .iter()
            .find(|b| b.id == focus_id)
            .expect("focus bar painted")
            .rect;
        let (cx, cy) = rect_center(crate::common::flame_native::committed_rect(
            &harness, focus_rect,
        ));
        let result = harness.dispatch_event(&{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "[P4.7.1 — ARCH §15.5] a MouseDown at the frame bar's center \
             ({cx:.1},{cy:.1}) must DRILL IN (Handled). Got {result:?}."
        );
        assert_eq!(
            with_pane(&harness, |p| p.focused_span()),
            Some(focus_id),
            "[P4.7.1 — C3 behavior] the dispatched click must focus the \
             frame bar's SpanId (id={})",
            focus_id.as_u64()
        );

        // Re-paint with the child filter applied (one production tick).
        let _ = harness.tick();

        // RENDERED FACT (the band-aid-immune AP#15 observable): the painted
        // set is EXACTLY the focused span's children (subtree) — strict
        // equality. This is §15.5 "filter the ring to that span's children"
        // asserted at the rendered layer, the SAME assertion the reconciled
        // C3 guard makes — never a source-token scan, never a
        // `focused_span()`-flipped proxy.
        let drilled = with_pane(&harness, |p| p.painted_bars_snapshot());
        let drilled_ids: Vec<u64> = drilled.iter().map(|(id, _)| id.as_u64()).collect();
        assert_eq!(
            drilled.len(),
            expected_subtree_size,
            "[P4.7.1 — ARCH §15.5] after drilling into span id={}, the \
             PAINTED bar set must equal EXACTLY that span's children \
             (subtree) — expected {expected_subtree_size} bars, rendered {}. \
             Painted ids = {drilled_ids:?}; expected subtree = {:?}.",
            focus_id.as_u64(),
            drilled.len(),
            expected.iter().map(|id| id.as_u64()).collect::<Vec<_>>()
        );
        for (id, _) in &drilled {
            assert!(
                expected.contains(id),
                "[P4.7.1 — C3 behavior] painted bar id={} is NOT in the \
                 focused subtree — the child filter leaked a foreign bar. \
                 Painted ids = {drilled_ids:?}",
                id.as_u64()
            );
        }
        assert!(
            drilled.iter().any(|(id, _)| *id == focus_id),
            "[P4.7.1 — C3 behavior] the focus span's own bar (id={}) must \
             render in the drilled view",
            focus_id.as_u64()
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// (2) THE RENDERED-STRUCTURE WITNESS — production-shape pixel/structure
//     witness (the AP#15 band-aid-immune acceptance gate, §4). GREEN at
//     HEAD (behavior already works); the regression net proving the C3
//     reconciliation perturbed NO rendered output. It is NOT a RED
//     diagnostic — this card delivers no NEW behavior, so there is nothing
//     for it to be RED against; it goes RED only if the drill child-filter
//     is reverted.
// ═══════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=structure-witness (acceptance gate / regression net, GREEN-at-HEAD); mechanism=drill_into_renders_exactly_focused_span_children via production-shape drive (HeadlessHarness::new → WidgetApp::draw → Runtime::tick) + dispatched MouseDown at a known multi-child bar's center + re-tick — asserts the PAINTED bar set equals EXACTLY {focus + its transitive children} and focused_span()==Some(focus), NOT a span firing; pins the §15.5 child-filter semantics the reconciled C3 guard leans on so the green is earned
#[test]
fn drill_into_renders_exactly_focused_span_children() {
    on_main(|| {
        // Stable trace durations prevent timing-dependent tiny-bar collapse
        // from changing the painted identity set when the view drills in.
        let _clock = openapp_trace::__freeze_clock_for_test(1_000_000, 1_000_000);
        // Production-shape drive: pane-as-root harness, frame_window=2 +
        // ≥3 ticks so `collect` returns a WIDE completed frame whose
        // sub-tree we can drill (the P4.4.0/P4.4.2 setup). Never
        // open_secondary_window.
        let mut harness = new_pane_harness(2);
        for _ in 0..4 {
            let _ = harness.tick();
        }

        // Read the rendered topology the production paint produced. We
        // assert against the PAINTED structure (`painted_bars_detailed`),
        // never a recomputed geometry or a synthesized collect tree.
        // Observe completed captured frames under the same self-trace
        // suppression used by the production inspector. Otherwise this
        // snapshot can omit a child emitted later in its own in-flight frame.
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        // A clean idle tick can retain the old in-flight painted-bar cache.
        // Explicitly dirty the real pane before refreshing the snapshot.
        harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("pane runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = harness.tick();
        let detailed = with_pane(&harness, |p| p.painted_bars_detailed());
        assert!(
            detailed.len() >= 2,
            "[P4.7.1 regression net] the driven harness must paint a \
             multi-bar frame so a non-leaf drill target exists; got {} \
             bars",
            detailed.len()
        );

        // Choose the MOST-RECENT `frame` bar as the drill focus: it is a
        // non-leaf with a known transitive subtree, and being the latest
        // frame it survives a re-tick (which advances the producer +
        // window). A focus from an OLDER frame would roll out of the
        // window on re-paint.
        let latest_frame_id: SpanId = detailed
            .iter()
            .filter(|b| b.name == "frame")
            .map(|b| b.id)
            .max_by_key(|id| id.as_u64())
            .expect("[P4.7.1 regression net] a `frame` bar must be painted");

        // Compute the EXPECTED subtree = focus + all transitive descendants
        // present in the painted set (the §15.5 "that span's children").
        let mut expected: Vec<SpanId> = vec![latest_frame_id];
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
            "[P4.7.1 regression net] the focus frame must have ≥1 child so \
             'children' is a non-trivial set; subtree size = \
             {expected_subtree_size}"
        );

        // Drill via a real dispatched MouseDown at the focus bar's painted
        // center — the production click path (Widget::handle hit-tests
        // the recorded rects). The center of the wide `frame` bar's own row
        // resolves to the frame bar (its children nest in rows BELOW it).
        let focus_rect = detailed
            .iter()
            .find(|b| b.id == latest_frame_id)
            .expect("focus bar painted")
            .rect;
        let (cx, cy) = rect_center(crate::common::flame_native::committed_rect(
            &harness, focus_rect,
        ));

        assert_eq!(
            with_pane(&harness, |p| p.focused_span()),
            None,
            "[P4.7.1 regression net] pre-drill focus must be None"
        );

        let result = harness.dispatch_event(&{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            result,
            EventResult::Handled,
            "[P4.7.1 regression net] a MouseDown at the frame bar's center \
             ({cx:.1},{cy:.1}) must drill in (Handled). Got {result:?}."
        );
        assert_eq!(
            with_pane(&harness, |p| p.focused_span()),
            Some(latest_frame_id),
            "[P4.7.1 regression net] the dispatched click must focus the \
             frame bar's SpanId (id={})",
            latest_frame_id.as_u64()
        );

        // Re-paint with the child filter applied (one production tick).
        let _ = harness.tick();

        // RENDERED FACT: the painted set is EXACTLY the focused span's
        // children (subtree) — strict equality, not "fewer". This is the
        // §15.5 "filter the ring to that span's children" asserted at the
        // rendered layer; the token the card lands names exactly this set.
        let drilled = with_pane(&harness, |p| p.painted_bars_snapshot());
        let drilled_ids: Vec<u64> = drilled.iter().map(|(id, _)| id.as_u64()).collect();
        assert_eq!(
            drilled.len(),
            expected_subtree_size,
            "[P4.7.1 regression net — ARCH §15.5 L6077] after drilling into \
             span id={}, the PAINTED bar set must equal EXACTLY that span's \
             children (subtree) — expected {expected_subtree_size} bars, \
             rendered {}. Painted ids = {drilled_ids:?}; expected subtree = \
             {:?}. (Behavior already correct at HEAD; this binds the card's \
             'subtree walk byte-for-byte equivalent' claim so the rename \
             cannot perturb the rendered child set.)",
            latest_frame_id.as_u64(),
            drilled.len(),
            expected.iter().map(|id| id.as_u64()).collect::<Vec<_>>()
        );
        // Every painted bar is in the focused subtree (no foreign bar leaks
        // in) and the focus bar itself renders.
        for (id, _) in &drilled {
            assert!(
                expected.contains(id),
                "[P4.7.1 regression net] painted bar id={} is NOT in the \
                 focused subtree — the child filter leaked a foreign bar. \
                 Painted ids = {drilled_ids:?}",
                id.as_u64()
            );
        }
        assert!(
            drilled.iter().any(|(id, _)| *id == latest_frame_id),
            "[P4.7.1 regression net] the focus span's own bar (id={}) must \
             render in the drilled view",
            latest_frame_id.as_u64()
        );
    });
}
