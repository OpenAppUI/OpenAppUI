//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ AP#15 GREEN SEAM (is_red = false — SAYING SO per the phase-4.8    ║
//! ║ greenability ruling). Mutation-resistant gate for Phase 4.15      ║
//! ║ card P4.15.11 (Toolbar overflow re-solve protocol).              ║
//! ║ This file is GREEN at the phase4.15-taffy merge HEAD and MUST     ║
//! ║ STAY GREEN through and after P4.15.11: it pins the no-oscillation║
//! ║ contract any real-measured-width overflow re-solve protocol must  ║
//! ║ preserve. A clean behavioral RED is INFEASIBLE for this gap       ║
//! ║ pre-execution: today's overflow decision is a PURE FUNCTION over  ║
//! ║ per-frame constants (`Toolbar::layout` feeds fixed per-kind       ║
//! ║ width estimates into `decide_overflow`,                           ║
//! ║ `crates/openapp-widgets/src/toolbar.rs:981-1024` + `:651-738`),   ║
//! ║ so a no-oscillation assertion cannot fail before the re-solve     ║
//! ║ protocol exists — there is nothing that CAN loop or flip-flop     ║
//! ║ yet. DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken any         ║
//! ║ assertion to absorb a protocol defect — a P4.15.11 protocol that ║
//! ║ needs ANY weakening here violates its convergence contract.       ║
//! ║ Registry: docs/build/phase4.15/INDEX.md (Toolbar overflow         ║
//! ║ ScrollArea separate-root, Toolbar overflow protocol,              ║
//! ║ protocol; card P4.15.11).                                         ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The gap (file:line, re-derived at the phase4.15-taffy merge HEAD)
//!
//! `Toolbar`'s overflow decision runs on ESTIMATED widths: every
//! Regular child is assumed `DEFAULT_REGULAR_CHILD_WIDTH` (80px)
//! regardless of its real measure
//! (`crates/openapp-widgets/src/toolbar.rs:995-1003`). The REAL
//! arena-side measures DO get computed each frame —
//! `Toolbar::__lay_out_children` calls
//! `compute_child_layouts_from_arena` — and are then DISCARDED
//! (`toolbar.rs:1295-1313`, "the pre-measured sizes are DISCARDED; the
//! call is load-bearing only for the SA32 span/stamp contract").
//!
//! Phase 4.15 card P4.15.11 feeds the REAL measured widths into the
//! overflow decision. That introduces the classic toolbar-overflow
//! feedback loop: showing the indicator reserves
//! `OVERFLOW_BUTTON_WIDTH` (32px, `toolbar.rs:294`) + one gap, which
//! can change which children fit, which can change whether the
//! indicator is needed. A naive protocol oscillates (indicator on →
//! child dropped → everything fits → indicator off → child re-admitted
//! → overflow → indicator on → ...). Per the P4.15.11 design ruling,
//! P4.15.11 bounds the protocol at ONE re-solve with an explicit
//! convergence argument; this guard pins the OBSERVABLE half of that
//! contract at the seam that exists today.
//!
//! # Why GREEN, not RED (the phase-4.8 ruling applied)
//!
//! The defect this guards against (overflow-set oscillation across
//! identical-input frames) is structurally impossible at this HEAD:
//! `decide_overflow` is deterministic and its inputs are per-frame
//! constants. The two honest RED candidates both fail AP#15: a
//! re-solve-counter assertion cannot compile (the protocol and its
//! counter accessor do not exist at this HEAD, and the witness MUST
//! compile now), and asserting on the discarded real measures would be
//! a trace proxy, not a genuine downstream observable. Per the
//! phase-4.8 greenability ruling this card therefore gates on a
//! MUTATION-RESISTANT GREEN SEAM: every test below drives the REAL
//! production path end-to-end and pins a property that a correct
//! bounded protocol preserves and a looping / flip-flopping /
//! non-deterministic one breaks.
//!
//! # The production path driven (end-to-end, no proxies)
//!
//! `Runtime::layout(viewport)` (`crates/openapp-widget/src/runtime.rs:5414`)
//! -> root walk -> `Toolbar::layout` (`toolbar.rs:981`, populates
//! `overflow_state` via `decide_overflow`) ->
//! `Toolbar::__lay_out_children` (`toolbar.rs:1273`, commits per-child
//! rects from the decision) -> the per-runtime `WidgetBounds` sidecar.
//! Observables: (a) the decision sets read through the sanctioned
//! production-snapshot hatch `Toolbar::overflow_snapshot()`
//! (`toolbar.rs:622` — the same cached state paint and hit-test
//! consume), and (b) SIDECAR BOUNDS EQUALITY across frames via
//! `Runtime::bounds_for_test_support()` — the genuine downstream
//! effect (what the user sees: where children actually land).
//!
//! # Non-vacuity under the nothing-dirty skip gate (orchestrator
//! # ruling 4)
//!
//! `Runtime::layout` has a C61 clean-subtree cache-hit path: a widget
//! whose `layout_dirty` bit is clear AND whose constraints match the
//! previous frame reuses its prior rect and SKIPS `widget.layout()`
//! (`runtime.rs:5418-5435`). An unforced "two identical frames"
//! assertion would therefore be vacuous (frame 2 never recomputes).
//! This guard owns the force-dirty redesign:
//!
//! 1. Frames 2..N are FORCED via
//!    `WidgetArena::mark_layout_dirty_for_test`
//!    (`crates/openapp-widget/src/arena.rs:1425`, __test-support gated)
//!    on the toolbar AND every child, so `Toolbar::layout` +
//!    `decide_overflow` genuinely re-run with unchanged inputs.
//! 2. The A/B/A round-trip test is the LIVENESS CONTROL: frame B at a
//!    wide viewport must CHANGE the sets (proving the snapshot/bounds
//!    read path reflects the most recent pass, killing any residual
//!    vacuity), and frame A' back at the narrow viewport must
//!    reproduce frame A exactly (idempotent re-solve across an input
//!    round-trip — the width change defeats the constraint cache by
//!    construction, no dirty-bit semantics relied upon).
//!
//! # The knife-edge fixture (the only candidate oscillation point)
//!
//! The fixture pins a child whose REAL width is exactly 40px
//! (`spacer_of(40.0)` — a fixed-width leaf, `spacer.rs:51`), i.e.
//! exactly `OVERFLOW_BUTTON_WIDTH` (32) + one gap (8): the indicator
//! reserve boundary. Dropping it frees 48px (width + gap) while the
//! indicator consumes 40px — re-admission needs the freed reserve
//! PLUS the residual slack to cover 48px, and the knife-edge widths
//! below separate those quantities by exactly 1px. A protocol that
//! forgets the gap term in the reserve, flips the `<=` boundary, or
//! re-admits after reserving, lands on the other side of that 1px and
//! trips the exact-set assertions. Today the runtime-path decision
//! uses the 80px estimate for this child; post-P4.15.11 the real 40px
//! flows in and the SAME assertions (which are regime-independent by
//! design — see each test's notes) keep holding only if the protocol
//! is stable at the boundary.
//!
//! # Mutation resistance (what trips this guard)
//!
//! - A P4.15.11 protocol that oscillates or loops: frames with
//!   unchanged inputs publish different visible/overflowed sets →
//!   test 1 fails; bounds differ across frames → test 1 fails.
//! - A protocol with iteration-order / hidden-state nondeterminism:
//!   repeated evaluation diverges → test 3's 16-shot determinism loop
//!   fails.
//! - A protocol that publishes a non-fitting state (the oscillation
//!   seed — a decision whose visible run + indicator reserve exceeds
//!   the usable width forces a second re-solve): test 3's
//!   ground-truth fit invariant fails.
//! - A protocol that loses a child from BOTH sets (or lists one
//!   twice) while flip-flopping: the partition invariant in test 1
//!   fails.
//! - A regression that makes the snapshot/bounds read path serve
//!   stale state: the A/B/A control's inequality leg fails.
//!
//! # Post-P4.15.11 extension (bounded re-solve counter)
//!
//! The P4.15.11 observable includes "the protocol's re-solve counter
//! <= 1 per pass". That accessor does not exist at this HEAD, so the
//! counter leg is an EXTENSION TASK ON CARD P4.15.11 (add a fourth
//! test asserting the counter, alongside — never instead of — the
//! assertions below). Extending is in-contract; weakening is not.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{button, spacer_of, toolbar, ButtonVariant, CollapsePriority, Toolbar};

/// Mirrors `toolbar.rs:294` `OVERFLOW_BUTTON_WIDTH` (private). If the
/// production constant moves, the knife-edge math below stops being a
/// knife-edge and the exact-set assertions in test 3 trip — by design:
/// the fixture must be re-derived in lockstep with the constant.
const INDICATOR_RESERVE_PX: f32 = 32.0;

/// Mirrors `toolbar.rs:292` `DEFAULT_TOOLBAR_GAP` (private; the `gap`
/// setter was DELETED in P4.13-fix2, so the default is the only value
/// a Toolbar can have). Same lockstep rationale as above.
const GAP_PX: f32 = 8.0;

/// The straddle child's real width: exactly the indicator reserve
/// (32px) + one gap (8px). See the module header's knife-edge section.
const STRADDLE_CHILD_PX: f32 = INDICATOR_RESERVE_PX + GAP_PX; // 40.0

/// Narrow viewport for the runtime-path tests. Overflow is engaged
/// under BOTH width regimes:
/// - estimate regime (this HEAD): 5 Regular children x 80 + 4 gaps x 8
///   = 432 > 320;
/// - real-measure regime (post-P4.15.11): the four fixed spacers alone
///   contribute 100+100+100+40 = 340, + 4 gaps = 372 > 320 for ANY
///   button measure B >= 0.
const NARROW_W: f32 = 320.0;

/// Wide viewport for the A/B/A liveness control. All-fit under BOTH
/// regimes: estimates total 432 <= 1600; real total B + 372 <= 1600
/// for any sane button measure (B would need to exceed 1228px — a
/// three-glyph toolbar button cannot measure 1228px under any font
/// the suite ships).
const WIDE_W: f32 = 1600.0;

/// Build the P4.15.11 fixture toolbar.
///
/// Child real widths are PINNED via fixed-width `spacer_of` leaves
/// (Regular-kind toolbar children) except one real `Button` kept at
/// index 0 so the run exercises an interactive, text-measured child
/// through `compute_child_layouts_from_arena`. The button sits FIRST
/// because `CollapsePriority::RightToLeft` (the default, set
/// explicitly here) pulls TRAILING children into overflow first — the
/// unpinned button width therefore never decides WHICH child drops,
/// only the all-fit threshold (bounded in the constants above).
///
/// Index map: 0 = button("New") (real width unpinned, estimate 80),
/// 1..=3 = spacer_of(100) (real 100, estimate 80),
/// 4 = spacer_of(40) — THE STRADDLE CHILD (real 40 = reserve + gap,
/// estimate 80). All five are `ToolbarChildKind::Regular`
/// (`toolbar.rs:463-468` — `.child()` always pushes Regular), so the
/// decision's visible/overflowed lists partition 0..5 exactly.
fn straddle_fixture() -> Toolbar {
    toolbar()
        .collapse_priority(CollapsePriority::RightToLeft)
        .child(button("New").variant(ButtonVariant::Toolbar))
        .child(spacer_of(100.0))
        .child(spacer_of(100.0))
        .child(spacer_of(100.0))
        .child(spacer_of(STRADDLE_CHILD_PX))
}

/// Mount the fixture into a fresh per-test runtime. Returns
/// `(runtime, toolbar_id)`.
fn mount(window_seed: u64) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(window_seed).expect("non-zero window id"),
    ));
    let tb: Box<dyn Widget> = rt.scope_run(|| Box::new(straddle_fixture()));
    let (toolbar_id, _) = rt.insert_dyn_scoped(tb);
    rt.set_root(toolbar_id);
    (rt, toolbar_id)
}

fn viewport(width: f32) -> Size {
    Size {
        width,
        height: Toolbar::stock_bar_height_for_test(),
    }
}

/// Read the production overflow decision off the live arena-mounted
/// Toolbar (the same cached `overflow_state` that paint + the popup
/// click path consume — `toolbar.rs:1106`, `:1205`).
fn decision(rt: &Runtime, toolbar_id: WidgetId) -> (Vec<usize>, Vec<usize>, bool) {
    rt.arena()
        .get(toolbar_id)
        .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
        .map(|tb| tb.overflow_snapshot())
        .expect("toolbar must be live in the arena")
}

/// Toolbar + per-child WidgetIds, in declaration order.
fn fixture_ids(rt: &Runtime, toolbar_id: WidgetId) -> Vec<WidgetId> {
    let mut ids = vec![toolbar_id];
    // Keep all five item ids and verify the one internal overflow chip through
    // the shared fixture helper.
    let kids = common::toolbar_declared_children(&rt.arena(), toolbar_id);
    assert_eq!(
        kids.len(),
        5,
        "fixture self-check: 5 registered children expected"
    );
    ids.extend(kids);
    ids
}

/// Committed sidecar bounds for the given ids — the genuine
/// downstream observable (overflowed children get `Rect::default()`
/// per `toolbar.rs:1369-1372`, so equality covers them too).
fn committed_bounds(
    rt: &Runtime,
    ids: &[WidgetId],
) -> Vec<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>> {
    let bounds = rt.bounds_for_test_support();
    ids.iter().map(|id| bounds.get(*id)).collect()
}

/// Ruling-4 force-dirty: flip `layout_dirty` on every fixture widget
/// so the next `Runtime::layout` call genuinely re-runs
/// `Toolbar::layout` + `decide_overflow` instead of taking the C61
/// clean-subtree cache-hit (`runtime.rs:5418-5435`).
fn force_layout_dirty(rt: &Runtime, ids: &[WidgetId]) {
    for id in ids {
        assert!(
            rt.arena().mark_layout_dirty_for_test(*id),
            "force-dirty must find a live sidecar entry for {id:?} — \
             if this fails the non-vacuity redesign is broken, not the \
             protocol"
        );
    }
}

/// Regime-independent partition invariant: every Regular child index
/// appears in EXACTLY one of (visible, overflowed). A flip-flopping
/// protocol that loses (or double-lists) a child mid-oscillation
/// trips this regardless of which width regime computed the sets.
fn assert_partitions_all_children(visible: &[usize], overflowed: &[usize]) {
    let mut all: Vec<usize> = visible.iter().chain(overflowed.iter()).copied().collect();
    all.sort_unstable();
    assert_eq!(
        all,
        (0..5).collect::<Vec<usize>>(),
        "visible {visible:?} + overflowed {overflowed:?} must partition \
         the 5 Regular children exactly"
    );
}

// ─── Test 1 — the P4.15.11 observable, literally ──────────────────────
//
// Consecutive FORCED frames with unchanged inputs publish identical
// visible/overflowed index sets AND identical committed sidecar
// bounds. Four forced re-frames generalize "two consecutive frames"
// (frame 2 alone is the stated observable; 3..5 catch period-2
// oscillations that happen to realign on even frames).
//
// Regime note: NOTHING here pins WHICH children drop — only that the
// answer is frame-stable and that overflow is engaged at NARROW_W
// (true under both the estimate regime and the post-P4.15.11
// real-measure regime; see the NARROW_W docs). The witness therefore
// stays GREEN across the authority flip unless the protocol
// oscillates.

// SEAM-TEST-TAXONOMY: cell=D4×L6; kind=guard; mechanism=p415-e5-toolbar-overflow-set-stability-across-forced-frames
#[test]
fn forced_reframes_with_unchanged_inputs_publish_identical_sets_and_bounds() {
    on_main(|| {
        let (mut rt, toolbar_id) = mount(7001);

        // Frame 1 — cold compute (no prev bounds, no cache to hit).
        rt.layout(viewport(NARROW_W));
        let ids = fixture_ids(&rt, toolbar_id);
        let (vis1, ovf1, ind1) = decision(&rt, toolbar_id);
        let bounds1 = committed_bounds(&rt, &ids);

        // Fixture regime pin — overflow MUST be engaged, otherwise
        // the equality assertions below would be exercising the
        // trivial all-fit branch. Robust under both width regimes
        // (see NARROW_W docs); the indicator is Popup-mode so it
        // shows whenever anything overflowed.
        assert!(
            ind1 && !ovf1.is_empty(),
            "fixture must sit in the overflow regime at {NARROW_W}px; \
             got indicator={ind1}, overflowed={ovf1:?} — if this fails \
             the FIXTURE drifted, fix the fixture, not the assertion"
        );
        assert_partitions_all_children(&vis1, &ovf1);
        // Every fixture widget must have committed bounds this frame.
        assert!(
            bounds1.iter().all(Option::is_some),
            "frame 1 must commit a rect for toolbar + all 5 children; \
             got {bounds1:?}"
        );

        // Frames 2..=5 — FORCED recomputes, inputs unchanged.
        for frame in 2..=5 {
            force_layout_dirty(&rt, &ids);
            rt.layout(viewport(NARROW_W));
            let (vis_n, ovf_n, ind_n) = decision(&rt, toolbar_id);
            assert_eq!(
                (&vis_n, &ovf_n, ind_n),
                (&vis1, &ovf1, ind1),
                "[overflow no-oscillation] frame {frame} recomputed the \
                 overflow decision with UNCHANGED inputs and published \
                 a DIFFERENT answer than frame 1 — the overflow \
                 re-solve is oscillating / flip-flopping"
            );
            let bounds_n = committed_bounds(&rt, &ids);
            assert_eq!(
                bounds_n, bounds1,
                "[overflow no-oscillation] frame {frame} committed different \
                 sidecar bounds than frame 1 with unchanged inputs — \
                 children are visibly jumping between frames"
            );
            assert_partitions_all_children(&vis_n, &ovf_n);
        }
    });
}

// ─── Test 2 — A/B/A liveness control (ruling-4 non-vacuity) ────────────
//
// Frame B at WIDE_W must CHANGE the published sets (all-fit, no
// indicator — robust under both regimes), proving the snapshot and
// bounds read paths reflect the most recent pass: if test 1's
// equalities were holding because layout silently skipped, this
// inequality leg could not pass. Frame A' back at NARROW_W must
// reproduce frame A exactly: the re-solve is a function of its
// inputs, idempotent across an input round-trip. The width change
// defeats the C61 constraint cache by construction, so this control
// holds even if dirty-bit semantics change under the migration.

// SEAM-TEST-TAXONOMY: cell=D4×L6; kind=guard; mechanism=p415-e5-toolbar-overflow-aba-roundtrip-liveness-control
#[test]
fn aba_width_roundtrip_changes_then_exactly_restores_the_decision() {
    on_main(|| {
        let (mut rt, toolbar_id) = mount(7002);

        // Frame A — narrow, overflow engaged.
        rt.layout(viewport(NARROW_W));
        let ids = fixture_ids(&rt, toolbar_id);
        let (vis_a, ovf_a, ind_a) = decision(&rt, toolbar_id);
        let bounds_a = committed_bounds(&rt, &ids);
        assert!(
            ind_a && !ovf_a.is_empty(),
            "frame A must overflow at {NARROW_W}px; got indicator={ind_a}, \
             overflowed={ovf_a:?}"
        );

        // Frame B — wide, everything fits. LIVENESS: the sets MUST
        // change, or the read path is serving stale state and every
        // equality in this file is vacuous.
        rt.layout(viewport(WIDE_W));
        let (vis_b, ovf_b, ind_b) = decision(&rt, toolbar_id);
        assert!(
            !ind_b && ovf_b.is_empty() && vis_b.len() == 5,
            "[overflow liveness] frame B at {WIDE_W}px must publish the \
             all-fit decision (5 visible, none overflowed, no \
             indicator); got visible={vis_b:?}, overflowed={ovf_b:?}, \
             indicator={ind_b} — the snapshot read path is not \
             reflecting the most recent layout pass"
        );

        // Frame A' — back to narrow. Exact restoration: same sets,
        // same committed bounds as frame A.
        rt.layout(viewport(NARROW_W));
        let (vis_a2, ovf_a2, ind_a2) = decision(&rt, toolbar_id);
        let bounds_a2 = committed_bounds(&rt, &ids);
        assert_eq!(
            (&vis_a2, &ovf_a2, ind_a2),
            (&vis_a, &ovf_a, ind_a),
            "[overflow idempotence] returning to {NARROW_W}px must reproduce \
             frame A's decision exactly — a path-dependent re-solve \
             (decision depends on the PREVIOUS frame's state, the \
             oscillation precondition) breaks here"
        );
        assert_eq!(
            bounds_a2, bounds_a,
            "[overflow idempotence] frame A' committed bounds must equal \
             frame A's"
        );
    });
}

// ─── Test 3 — knife-edge reserve-boundary determinism + fit ────────────
//
// Drives `Toolbar::decide_overflow` — the EXACT production decision
// body `Renderable::layout` consumes (`toolbar.rs:1004-1012`) —
// through the sanctioned `__decide_overflow` snapshot hatch with
// EXPLICIT real widths, because the runtime estimate path cannot
// express the knife-edge at this HEAD (it hardcodes 80px per Regular
// child). Widths `[100, 100, 40]` with the 40px straddle child last:
//
// - W = 256.0 — the EXACT all-fit boundary (100+100+40 + 2 gaps =
//   256 <= 256): everything visible, NO indicator. Pins the `<=`
//   boundary semantics (`toolbar.rs:677`).
// - W = 255.0 — 1px below: overflow engages, reserve = 32 + 8 = 40,
//   budget = 215; RtL drops the straddle child (256 - 40 - 8 = 208
//   <= 215): visible [0,1], overflowed [2], indicator ON.
//   Re-admission geometry: slack = 255 - (208 + 40) = 7; slack +
//   freed reserve (40) = 47 < 48 = child + gap. Re-admitting the
//   child CANNOT fit, by exactly 1px — the published state is a
//   fixed point, and the assertion below proves the fixture really
//   sits on that knife-edge (so a constants drift that blunts the
//   guard is caught here, not silently absorbed).
//
// Both decisions are evaluated 16 times — identical every time. A
// future protocol that keeps `decide_overflow` as its inner solve
// must keep all of this true; one that replaces it must consciously
// re-derive this guard ON THE CARD (never weaken it in passing).

// SEAM-TEST-TAXONOMY: cell=D4×L6; kind=guard; mechanism=p415-e5-toolbar-knife-edge-indicator-reserve-fixed-point
#[test]
fn knife_edge_reserve_boundary_decision_is_a_deterministic_fixed_point() {
    on_main(|| {
        let widths = [100.0_f32, 100.0, STRADDLE_CHILD_PX];
        // Default-config toolbar (gap 8, padding 0, Popup, RtL) with
        // three Regular children so `__decide_overflow` sees matching
        // `child_kinds`.
        let tb = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .collapse_priority(CollapsePriority::RightToLeft)
                .child(spacer_of(widths[0]))
                .child(spacer_of(widths[1]))
                .child(spacer_of(widths[2]))
        });

        let sum: f32 = widths.iter().sum();
        let total_gap = GAP_PX * (widths.len() as f32 - 1.0);
        let all_fit_boundary = sum + total_gap; // 256.0 exactly
        assert_eq!(all_fit_boundary, 256.0, "fixture arithmetic self-check");

        // (a) EXACT boundary — all fit, `<=` semantics.
        let (vis, ovf, ind) = tb.__decide_overflow(&widths, all_fit_boundary);
        assert_eq!(
            (vis.as_slice(), ovf.as_slice(), ind),
            (&[0usize, 1, 2][..], &[][..], false),
            "[overflow boundary] at EXACTLY the all-fit width ({all_fit_boundary}px) \
             every child is visible and no indicator shows — the `<=` \
             fit check at toolbar.rs:677 defines this boundary"
        );

        // (b) 1px below — the straddle child drops; published state
        //     must FIT (the convergence invariant: a published
        //     decision whose inline run + reserve exceeds the usable
        //     width is the seed state of an oscillation, because any
        //     honest re-solve must then change it).
        let narrow = all_fit_boundary - 1.0; // 255.0
        let (vis, ovf, ind) = tb.__decide_overflow(&widths, narrow);
        assert_eq!(
            (vis.as_slice(), ovf.as_slice(), ind),
            (&[0usize, 1][..], &[2usize][..], true),
            "[overflow knife-edge] 1px under the boundary, RightToLeft must \
             drop exactly the straddle child (idx 2, 40px = reserve + \
             gap) and show the indicator"
        );
        // Ground-truth fit recomputation (NOT the algorithm's own
        // running sum): visible run + inter-child gaps + indicator
        // reserve (button + leading gap) must fit the usable width.
        let visible_run: f32 =
            vis.iter().map(|&i| widths[i]).sum::<f32>() + GAP_PX * (vis.len() as f32 - 1.0);
        let inline_total = visible_run + INDICATOR_RESERVE_PX + GAP_PX;
        assert!(
            inline_total <= narrow,
            "[overflow convergence] published decision must FIT: visible run \
             {visible_run} + indicator reserve {} = {inline_total} > \
             usable {narrow}",
            INDICATOR_RESERVE_PX + GAP_PX
        );
        // Knife-edge self-proof: re-admitting the dropped child must
        // NOT fit (slack + freed reserve < child + gap), and only by
        // the designed 1px margin — the fixture genuinely sits on the
        // oscillation candidate point.
        let slack = narrow - inline_total; // 7.0
        let freed_if_indicator_removed = INDICATOR_RESERVE_PX + GAP_PX; // 40.0
        let readmission_cost = STRADDLE_CHILD_PX + GAP_PX; // 48.0
        assert!(
            slack + freed_if_indicator_removed < readmission_cost,
            "[overflow fixture pin] re-admission must be impossible: slack \
             {slack} + freed reserve {freed_if_indicator_removed} must \
             stay under re-admission cost {readmission_cost}; if this \
             fails the knife-edge geometry drifted and the guard went \
             toothless"
        );
        assert!(
            (readmission_cost - (slack + freed_if_indicator_removed) - 1.0).abs() < f32::EPSILON,
            "[overflow fixture pin] the knife-edge margin must be exactly 1px \
             (got {})",
            readmission_cost - (slack + freed_if_indicator_removed)
        );

        // (c) 16-shot determinism at both widths — a protocol with
        //     hidden state or iteration-order nondeterminism diverges
        //     somewhere in here.
        for shot in 0..16 {
            let at_boundary = tb.__decide_overflow(&widths, all_fit_boundary);
            assert_eq!(
                (
                    at_boundary.0.as_slice(),
                    at_boundary.1.as_slice(),
                    at_boundary.2
                ),
                (&[0usize, 1, 2][..], &[][..], false),
                "[overflow determinism] boundary decision diverged on shot {shot}"
            );
            let below = tb.__decide_overflow(&widths, narrow);
            assert_eq!(
                (below.0.as_slice(), below.1.as_slice(), below.2),
                (&[0usize, 1][..], &[2usize][..], true),
                "[overflow determinism] knife-edge decision diverged on shot {shot}"
            );
        }
    });
}

// ─── Test 4 — bounded ONE re-solve counter (P4.15.11 gate #2) ──────────
//
// THE IN-CONTRACT EXTENSION named by the module header's "Post-P4.15.11
// extension" section: the P4.15.11 bounded-re-solve protocol exposes a
// re-solve counter (`Toolbar::__overflow_resolve_count`, fed by
// `Toolbar::resolve_overflow_from_solved_widths`), and the bounded-ONE
// convergence contract (ADR §(c) branch (i)) is that the counter is
// `<= 1` PER PASS — `0` when the no-reserve probe (pass A) fits outright,
// `1` when the bounded ONE re-solve (pass B — reserve the indicator + drop
// per priority) is required. This test is ADDED ALONGSIDE tests 1–3 (never
// instead of them): tests 1–3 pin the no-oscillation / idempotence /
// knife-edge fixed-point observable that ANY correct protocol preserves;
// THIS test pins the literal bounded-ONE count the protocol's own
// convergence argument promises.
//
// Driven through `resolve_overflow_from_solved_widths` with EXPLICIT
// real solved widths (the same regime-independent style as test 3's
// `__decide_overflow` hatch), because the runtime estimate path cannot
// express real widths at this HEAD. The widths are the REAL ones a
// connected solve would report — the protocol reads them, runs the pure
// `decide_overflow` core, and records the re-solve count.
//
// Mutation resistance: a protocol that re-solves MORE than once (a true
// feedback loop that re-enters the budget loop after reserving, or
// iterates to a fixed point) overshoots `1` and trips the `<= 1` bound;
// a protocol that never bounds the re-solve (the oscillation seed) would
// record a count > 1 here.

// SEAM-TEST-TAXONOMY: cell=D4×L6; kind=guard; mechanism=p415-11-toolbar-bounded-one-resolve-counter
#[test]
fn bounded_resolve_counter_is_zero_when_pass_a_fits_and_one_on_overflow() {
    on_main(|| {
        // ── Regime A — everything fits at the no-reserve probe (pass A):
        //    ZERO re-solves. Three 80px children at a generous width.
        let fits = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .collapse_priority(CollapsePriority::RightToLeft)
                .child(spacer_of(80.0))
                .child(spacer_of(80.0))
                .child(spacer_of(80.0))
        });
        let widths_fit = [80.0_f32, 80.0, 80.0];
        let r = fits.resolve_overflow_from_solved_widths_for_test(&widths_fit, 1200.0);
        assert_eq!(
            (
                r.visible.as_slice(),
                r.overflowed.as_slice(),
                r.show_indicator
            ),
            (&[0usize, 1, 2][..], &[][..], false),
            "[bounded-resolve] pass A must publish the all-fit decision at \
             1200px for three 80px children"
        );
        assert_eq!(
            r.resolves, 0,
            "[bounded-resolve] when the no-reserve probe (pass A) fits, the \
             protocol performs ZERO re-solves — got {}",
            r.resolves
        );
        assert_eq!(
            fits.__overflow_resolve_count(),
            0,
            "[bounded-resolve] the counter accessor must reflect the last \
             resolve's count (0 on the all-fit path)"
        );

        // ── Regime B — overflow engages: the bounded ONE re-solve (pass B).
        //    EXACTLY one re-solve, never more (the bounded-ONE contract).
        let overflows = openapp_widget::build_arena::paint_build(|| {
            toolbar()
                .collapse_priority(CollapsePriority::RightToLeft)
                .child(spacer_of(80.0))
                .child(spacer_of(80.0))
                .child(spacer_of(80.0))
                .child(spacer_of(80.0))
                .child(spacer_of(80.0))
        });
        let widths_ovf = [80.0_f32, 80.0, 80.0, 80.0, 80.0];
        let r = overflows.resolve_overflow_from_solved_widths_for_test(&widths_ovf, 200.0);
        assert!(
            r.show_indicator && !r.overflowed.is_empty(),
            "[bounded-resolve] regime B must engage overflow at 200px for \
             five 80px children; got visible={:?}, overflowed={:?}, \
             indicator={}",
            r.visible,
            r.overflowed,
            r.show_indicator
        );
        assert_eq!(
            r.resolves, 1,
            "[bounded-resolve] when pass A does not fit, the protocol performs \
             EXACTLY ONE bounded re-solve (pass B) — the ADR §(c) branch (i) \
             convergence contract is `re-solves <= 1` per pass; got {}. A \
             protocol that re-enters the budget loop after reserving (the \
             oscillation seed) overshoots this bound.",
            r.resolves
        );
        assert!(
            overflows.__overflow_resolve_count() <= 1,
            "[bounded-resolve] the bounded-ONE contract: the counter accessor \
             must never exceed 1 per pass — got {}",
            overflows.__overflow_resolve_count()
        );

        // ── Idempotence of the count: re-running the SAME inputs must
        //    reproduce the SAME count (a path-dependent re-solve count is
        //    the oscillation precondition the convergence argument forbids).
        let r2 = overflows.resolve_overflow_from_solved_widths_for_test(&widths_ovf, 200.0);
        assert_eq!(
            r2.resolves, 1,
            "[bounded-resolve] re-running the overflow regime with unchanged \
             inputs must reproduce the SAME bounded-ONE count (1); got {}",
            r2.resolves
        );
        // And the membership is identical across the re-run (no oscillation
        // in the protocol's own published set under repeated invocation).
        assert_eq!(
            (r2.visible, r2.overflowed, r2.show_indicator),
            (r.visible, r.overflowed, r.show_indicator),
            "[bounded-resolve] the protocol's published membership must be \
             idempotent under repeated invocation with unchanged inputs"
        );
    });
}
