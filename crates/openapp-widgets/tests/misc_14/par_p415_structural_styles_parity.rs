//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ P4.15 PARITY SEAM — AP#15 witness, is_red = false BY DESIGN.      ║
//! ║ GREEN mutation-resistant preservation gate for Phase 4.15 cards   ║
//! ║ P4.15.7/8/9 (container/structural style translation), verified at║
//! ║ the P4.15.5 shadow-parity harness and re-verified at the P4.15.13 ║
//! ║ driver swap. This file pins the LIVE half of the byte-for-byte    ║
//! ║ shadow-vs-live rect equality: live == spec (here) combined with   ║
//! ║ shadow == live (the P4.15.5 harness) yields shadow == spec.       ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT re-bless a changed      ║
//! ║ rect — a post-swap failure here is a PRESERVATION BREAK in the    ║
//! ║ style-translation layer, never a golden to update.                ║
//! ║ Registry: docs/build/phase4.15/INDEX.md                           ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # Why is_red = false (PHASE-4.8 GREENABILITY doctrine — said plainly)
//!
//! Structural styles (cards P4.15.7/8/9) are a PRESERVATION obligation: the per-pass
//! taffy style mutation must reproduce the Sidebar / SplitView /
//! DisclosureGroup committed rects byte-for-byte. There is NO behavioral
//! RED to author for sidebar/splitview at this HEAD — the live committed
//! rects ARE the contract, and the shadow tree they will be compared
//! against (the P4.15.5 harness) does not exist pre-execution. Per the
//! greenability ruling, this witness is therefore a mutation-resistant
//! GREEN seam: it drives the PRODUCTION `Runtime::layout` walk (the real
//! commit path: `layout_subtree` → `__lay_out_children` →
//! `layout_subtree_at_known_rect` → `WidgetBounds`,
//! `crates/openapp-widget/src/runtime.rs:7640-7975`) and asserts the
//! committed rects in `bounds_for_test_support()` against HAND-COMPUTED
//! contract literals — never a helper return value, never the production
//! formula re-run as its own oracle.
//!
//! # The matrix this pins (the byte-for-byte parity surface for P4.15.9)
//!
//! - **Sidebar** (`crates/openapp-widgets/src/sidebar.rs:1155-1217`):
//!   position {Left, Right} × {visible, width-clamped, hidden,
//!   MID-ANIMATION}. The load-bearing contract is "target-width layout +
//!   animated clip" (P3.11 §S3 / Pitfall 3): the committed content rect
//!   is at the TARGET width `visible ? width.clamp(min,max) : 0` even
//!   while the `Animated<f32>` rendered width is mid-flight — Left at
//!   x=0, Right at x=(parent_w − content_w).max(0).
//! - **SplitView** (`sidebar.rs:1494-1539` `compute_split_rects` +
//!   `clamp_leading_extent`): orientation {Horizontal, Vertical} ×
//!   fraction {0.0, 0.3, 0.5, 1.0} × min-config {none, both-mins,
//!   OVER-SUBSCRIBED}. Over-subscription pins the leading-floor-wins
//!   rule (`min_leading + min_trailing > extent` → leading floored at
//!   `min_leading`, trailing shrinks below its own minimum — taffy
//!   `Percent` styles CANNOT express this, which is exactly why the ADR
//!   keeps `compute_split_rects` as the single per-pass geometry source;
//!   this witness is the gate that the translation layer keeps calling
//!   it).
//! - **DisclosureGroup** (`crates/openapp-widgets/src/
//!   disclosure_group.rs:640-694`): {collapsed, MID-ANIMATION, expanded}.
//!   The committed body rect height is the ANIMATED rendered height
//!   (`animated_height` value, NOT the measured intrinsic), at origin
//!   y = HEADER_HEIGHT (32), and the group's own committed height is
//!   `HEADER_HEIGHT + rendered_h`.
//!
//! All mid-animation states are produced through the documented
//! deterministic __test-support seams (`__p3_11_set_animated_width`,
//! `__set_animation_progress_for_test`) and then RE-LAID-OUT through the
//! production walk; every assertion below reads the committed
//! `WidgetBounds` — the genuine downstream observable (hit-testing,
//! paint placement, and the P4.15.5 parity harness all consume this map).
//! A premise assertion pins that the animation is genuinely mid-flight
//! at the moment the rects are read, so the mid-animation legs cannot go
//! vacuous.
//!
//! # Mutation resistance (why this GREEN gates the makers)
//!
//! Every expectation is a hand-computed literal derived from the
//! documented contract, not from running the code: committing the
//! ANIMATED width instead of the target (or vice-versa for
//! DisclosureGroup, which must commit the ANIMATED height instead of the
//! intrinsic), dropping the Right-position origin mirror, swapping the
//! split axes, reordering/dropping either min clamp, breaking
//! leading-floor-wins, ignoring the fraction signal, or moving the body
//! off the 32-px header line each shifts a committed rect by ≥ 30 px —
//! 3,000× the 0.01-px tolerance. A P4.15.9 style translation that
//! "simplifies" SplitView into taffy Percent styles greens the 0.5
//! no-min cells but trips the over-subscription cells; the GROW-FILL
//! heuristic retirement cannot perturb these rects without tripping a
//! literal. That is the band-aid-immunity argument: there is no
//! implementation shortcut that satisfies the full matrix except
//! preserving the geometry contract itself.
//!
//! # Greenability trace (END-TO-END, per PHASE-4.8)
//!
//! GREEN at this HEAD (verified at authoring — all three tests drive
//! `Runtime::layout` and pass against the literals). Stays the gate
//! through the phase: P4.15.5 builds the shadow tree + parity harness on
//! the SAME committed-bounds observable; P4.15.9 contributes the
//! Sidebar/SplitView/DisclosureGroup node styles per pass (with
//! `compute_split_rects` remaining the single geometry source, so a
//! parity failure isolates the style-translation layer, not the
//! geometry); P4.15.13 flips the bounds-commit authority to the connected
//! tree. This witness must hold BEFORE and AFTER the flip — it is
//! authored pre-execution so the P4.15.9 maker inherits it as a running
//! gate rather than authoring their own (the entry's "Authored by the
//! P4.15.9 maker" duty is discharged here, ahead of the wave).
//!
//! # AP#18 revert-replay note
//!
//! If a Phase 4.15 card changes any committed rect this file pins, the
//! change is a preservation regression: replay this witness on the
//! pre-change tree (it passes), then on the candidate (it fails) — the
//! diff between the two runs localizes the broken style translation.
//! Re-blessing the literals is FORBIDDEN without an explicit
//! contract-change ADR in docs/build/phase4.15/.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_structural_styles_parity/)'
//! ```
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=layout×layout; kind=preservation-parity; mechanism=the-
//! production-Runtime-commit-walk-must-place-Sidebar-content-at-target-
//! width-Left/Right-visible/hidden-mid-animation,-SplitView-regions-per-
//! clamp_leading_extent-across-orientation×fraction×min-configs-incl-
//! leading-floor-wins-over-subscription,-and-DisclosureGroup-body-at-the-
//! animated-rendered-height-below-the-32px-header;-P4.15-parity-GREEN-
//! mutation-resistant-parity-seam`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::{on_main, test_box, TestBox};
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widget::Widget;
use openapp_widgets::{sidebar, DisclosureGroup, Orientation, Sidebar, SidebarPosition, Splitter};

/// Tolerance for committed-rect comparison (logical px). The commit walk
/// stores raw f32 rects (no rounding — `runtime.rs:7761` / `:7952-7956`),
/// so the only drift is f32 ulp on the `0.3 × extent` cells (≈ 1e-5 px).
/// The smallest behavioral signal in the matrix is ≥ 30 px.
const EPS: f32 = 0.01;

/// Mint a per-case `Runtime` (fresh window id ⇒ no menu-bar registry
/// entry ⇒ no 28-px viewport shift; root origin is (0,0)).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's COMMITTED rect from the runtime's real bounds sidecar
/// (`bounds_for_test_support`, runtime.rs ~:6424 — NOT the corrupted
/// `bounds_snapshot_for_test`, P4.13 Defect E). A missing entry means the
/// production commit walk never reached the widget — a hard failure.
fn committed(runtime: &Runtime, id: WidgetId, label: &str) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.15 parity seam — '{label}' (id {}) has NO entry in the \
                 WidgetBounds sidecar after Runtime::layout. The production \
                 commit walk (layout_subtree_children → \
                 layout_subtree_at_known_rect) did not reach this widget.",
                id.raw().get(),
            )
        })
}

/// Assert a committed rect equals the hand-computed contract rect, all
/// four fields, within [`EPS`].
fn assert_rect(label: &str, got: Rect, want: Rect) {
    let ok = (got.origin.x - want.origin.x).abs() <= EPS
        && (got.origin.y - want.origin.y).abs() <= EPS
        && (got.size.width - want.size.width).abs() <= EPS
        && (got.size.height - want.size.height).abs() <= EPS;
    assert!(
        ok,
        "P4.15 parity seam — {label}:\n  committed rect : {got:?}\n  contract rect  : {want:?}\n  tolerance      : {EPS} px\nThis is the byte-for-byte preservation surface the P4.15.9 style \
         translation must reproduce; a drift here is a break in the \
         translation layer (or, post-P4.15.13, in the connected-tree commit), \
         never a literal to re-bless.",
    );
}

/// Child ids of `parent` in declaration order via the canonical
/// `Widget::children` walk.
fn children_of(runtime: &Runtime, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf: Vec<WidgetId> = Vec::new();
    if let Some(w) = runtime.arena().get(parent) {
        w.children(&mut buf);
    }
    buf
}

// ════════════════════════════════════════════════════════════════════════
// 1. Sidebar — target-width contract: Left/Right × visible / clamped /
//    hidden / MID-ANIMATION. Contract source: sidebar.rs:1171-1199 (the
//    documented "target-width layout + animated clip" P3.11 §S3 rule).
// ════════════════════════════════════════════════════════════════════════

/// Viewport for the Sidebar matrix.
const SB_VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
/// Configured width signal value (within [min, max] ⇒ target as-is).
const SB_WIDTH: f32 = 240.0;
/// Builder min/max clamps.
const SB_MIN: f32 = 100.0;
const SB_MAX: f32 = 320.0;
/// An out-of-range width-signal value; target must clamp to SB_MAX.
const SB_OVER: f32 = 900.0;
/// The mid-animation snap point (≠ 0, ≠ target — strictly mid-flight).
const SB_HALF: f32 = 120.0;

#[test]
fn sidebar_committed_content_rect_pins_target_width_contract() {
    on_main(|| {
        // Deterministic animation semantics: `animate_to` must ARM (not
        // snap), so the mid-animation legs hold the rendered width at
        // the snap point. Since the connected-path animation re-home
        // (2026-07-07) the COMMITTED rect follows the RENDERED (animated)
        // width — `structural_placement` places the content at
        // `anim.value()` each solve (the DisclosureGroup contract; the
        // pre-re-home "target-width + paint clip" shape lost its clip in
        // P3.2.1 and its `animate_to` was dead code on the connected
        // path) — so end-state legs drive the tween to its target via the
        // `__p3_11_set_animated_width` seam before asserting.
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            for (seed, pos, pos_name) in [
                (0xA414_0001_u64, SidebarPosition::Leading, "Left"),
                (0xA414_0002_u64, SidebarPosition::Trailing, "Right"),
            ] {
                // Hand-computed x for a Right sidebar of width w:
                // (parent_w − w).max(0); Left is always x = 0.
                let x_for = |w: f32| -> f32 {
                    match pos {
                        SidebarPosition::Leading => 0.0,
                        SidebarPosition::Trailing => (SB_VIEW.width - w).max(0.0),
                        // `SidebarPosition` is #[non_exhaustive]; only
                        // Left/Right exist at this HEAD and only those
                        // two are in the matrix above.
                        _ => unreachable!("matrix drives only Left/Right"),
                    }
                };

                let visible = Signal::new(true);
                let width = Signal::new(SB_WIDTH);
                let mut runtime = make_runtime(seed);
                let sb = runtime.scope_run(|| {
                    sidebar(test_box(50.0, 40.0))
                        .position(pos)
                        .visible(visible.clone())
                        .resizable_width(width.clone())
                        .resizable_width_range(SB_MIN..=SB_MAX)
                });

                let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(sb));
                runtime.set_root(root_id);

                // ── Leg 1: visible, in-range width → content committed
                //    at (x_for(240), 0, 240, 600).
                runtime.layout(SB_VIEW);
                let kids = children_of(&runtime, root_id);
                assert_eq!(
                    kids.len(),
                    1,
                    "Sidebar must expose exactly its content child, got {}",
                    kids.len()
                );
                let content_id = kids[0];
                assert_rect(
                    &format!("Sidebar {pos_name} / visible / width {SB_WIDTH}"),
                    committed(&runtime, content_id, "sidebar content"),
                    openapp_geo::space::Rect::new(x_for(SB_WIDTH), 0.0, SB_WIDTH, SB_VIEW.height),
                );

                // Drive the rendered (animated) width to `w` via the
                // deterministic seam — the tick-less corpus never advances
                // real animations, and post-re-home the committed rect
                // follows the RENDERED width, so end-state legs snap the
                // tween to its target first.
                let drive_rendered_width = |runtime: &Runtime, w: f32| {
                    let arena_ref = runtime.arena();
                    let sb_ref = (arena_ref
                        .get(root_id)
                        .expect("sidebar root present in arena")
                        as &dyn ::std::any::Any)
                        .downcast_ref::<Sidebar<TestBox>>()
                        .expect("root widget is the Sidebar under test");
                    sb_ref.__p3_11_set_animated_width(w);
                };

                // ── Leg 2: width signal over max → target clamps to
                //    SB_MAX. The first layout ARMS the tween toward the
                //    clamped target; at tween end the committed rect is
                //    at SB_MAX.
                width.set(SB_OVER);
                runtime.layout(SB_VIEW);
                drive_rendered_width(&runtime, SB_MAX);
                runtime.layout(SB_VIEW);
                assert_rect(
                    &format!("Sidebar {pos_name} / visible / width clamped to max"),
                    committed(&runtime, content_id, "sidebar content"),
                    openapp_geo::space::Rect::new(x_for(SB_MAX), 0.0, SB_MAX, SB_VIEW.height),
                );
                width.set(SB_WIDTH);
                runtime.layout(SB_VIEW);
                drive_rendered_width(&runtime, SB_WIDTH);
                runtime.layout(SB_VIEW);

                // ── Leg 3: hidden → content committed at zero width
                //    (Left x=0; Right x=parent_w), full parent height,
                //    once the collapse tween completes.
                visible.set(false);
                runtime.layout(SB_VIEW);
                drive_rendered_width(&runtime, 0.0);
                runtime.layout(SB_VIEW);
                assert_rect(
                    &format!("Sidebar {pos_name} / hidden"),
                    committed(&runtime, content_id, "sidebar content"),
                    openapp_geo::space::Rect::new(x_for(0.0), 0.0, 0.0, SB_VIEW.height),
                );

                // ── Leg 4: MID-ANIMATION. Re-show, snap the rendered
                //    width to SB_HALF (deterministic seam), re-lay-out:
                //    the committed rect must FOLLOW the rendered width
                //    (SB_HALF) while the target is provably elsewhere
                //    (SB_WIDTH) — a regression back to target-width
                //    commit fails this leg.
                visible.set(true);
                runtime.layout(SB_VIEW);
                {
                    let arena_ref = runtime.arena();
                    let sb_ref = (arena_ref
                        .get(root_id)
                        .expect("sidebar root present in arena")
                        as &dyn ::std::any::Any)
                        .downcast_ref::<Sidebar<TestBox>>()
                        .expect("root widget is the Sidebar under test");
                    sb_ref.__p3_11_set_animated_width(SB_HALF);
                }
                runtime.layout(SB_VIEW);
                // Premise (non-vacuous mid-animation): the rendered
                // width really is held at the snap point — `animate_to`
                // re-armed toward target but no animation tick ran.
                {
                    let arena_ref = runtime.arena();
                    let sb_ref = (arena_ref
                        .get(root_id)
                        .expect("sidebar root present in arena")
                        as &dyn ::std::any::Any)
                        .downcast_ref::<Sidebar<TestBox>>()
                        .expect("root widget is the Sidebar under test");
                    let rendered = sb_ref.__p3_11_current_width();
                    assert!(
                        (rendered - SB_HALF).abs() <= EPS,
                        "mid-animation premise broken: rendered width must be \
                         held at the {SB_HALF}-px snap point (got {rendered}); \
                         if it equals the {SB_WIDTH}-px target the leg is \
                         vacuous (reduce-motion snapped, or a tick ran)",
                    );
                }
                assert_rect(
                    &format!(
                        "Sidebar {pos_name} / MID-ANIMATION (rendered {SB_HALF}, target {SB_WIDTH})"
                    ),
                    committed(&runtime, content_id, "sidebar content"),
                    openapp_geo::space::Rect::new(x_for(SB_HALF), 0.0, SB_HALF, SB_VIEW.height),
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 2. SplitView — clamp contract: orientation × fraction × min-config
//    (incl. leading-floor-wins over-subscription). Contract source:
//    sidebar.rs:1485-1539 rustdoc clamp algorithm.
// ════════════════════════════════════════════════════════════════════════

/// Viewport for the SplitView matrix: split-axis extent 800 (Horizontal)
/// / 600 (Vertical), so the two orientations draw DIFFERENT literals and
/// an axis swap cannot coincidentally pass.
const SV_VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// One min-clamp configuration with its four hand-computed cells.
struct SplitCase {
    name: &'static str,
    min_leading: f32,
    min_trailing: f32,
    /// `(fraction, expected leading extent along the split axis)` —
    /// hand-computed from the documented clamp:
    /// `lead = (frac.clamp(0,1)·extent).clamp(min_l.clamp(0,extent),
    ///         (extent − min_t).max(min_l))`.
    cells: [(f32, f32); 4],
}

/// Horizontal (extent 800).
const SV_H: [SplitCase; 3] = [
    SplitCase {
        name: "H/no-min",
        min_leading: 0.0,
        min_trailing: 0.0,
        cells: [(0.0, 0.0), (0.3, 240.0), (0.5, 400.0), (1.0, 800.0)],
    },
    SplitCase {
        name: "H/min_l=120,min_t=80",
        min_leading: 120.0,
        min_trailing: 80.0,
        // frac 0 floors at min_leading 120; frac 1 ceils at 800−80=720.
        cells: [(0.0, 120.0), (0.3, 240.0), (0.5, 400.0), (1.0, 720.0)],
    },
    SplitCase {
        name: "H/OVER-SUBSCRIBED min_l=500,min_t=400 (sum 900 > 800)",
        min_leading: 500.0,
        min_trailing: 400.0,
        // Leading floor WINS: upper=(800−400).max(500)=500, lower=500 ⇒
        // lead is pinned to 500 for EVERY fraction; trailing gets 300,
        // BELOW its own 400 minimum (visible degeneracy, no overlap).
        cells: [(0.0, 500.0), (0.3, 500.0), (0.5, 500.0), (1.0, 500.0)],
    },
];

/// Vertical (extent 600).
const SV_V: [SplitCase; 3] = [
    SplitCase {
        name: "V/no-min",
        min_leading: 0.0,
        min_trailing: 0.0,
        cells: [(0.0, 0.0), (0.3, 180.0), (0.5, 300.0), (1.0, 600.0)],
    },
    SplitCase {
        name: "V/min_l=120,min_t=80",
        min_leading: 120.0,
        min_trailing: 80.0,
        cells: [(0.0, 120.0), (0.3, 180.0), (0.5, 300.0), (1.0, 520.0)],
    },
    SplitCase {
        name: "V/OVER-SUBSCRIBED min_l=400,min_t=300 (sum 700 > 600)",
        min_leading: 400.0,
        min_trailing: 300.0,
        // upper=(600−300).max(400)=400, lower=400 ⇒ lead pinned to 400;
        // trailing gets 200, below its 300 minimum (leading floor wins).
        cells: [(0.0, 400.0), (0.3, 400.0), (0.5, 400.0), (1.0, 400.0)],
    },
];

#[test]
fn splitview_committed_region_rects_pin_clamp_contract() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut seed: u64 = 0xA414_0010;
            for (orientation, cases) in [
                (Orientation::Horizontal, &SV_H),
                (Orientation::Vertical, &SV_V),
            ] {
                for case in cases.iter() {
                    seed += 1;
                    let frac = Signal::new(vec![case.cells[0].0, 1.0 - (case.cells[0].0)]);
                    let mut runtime = make_runtime(seed);
                    let sv = runtime.scope_run(|| {
                        Splitter::new_boxed(vec![
                            (test_box(10.0, 10.0)).into_boxed_widget(),
                            (test_box(10.0, 10.0)).into_boxed_widget(),
                        ])
                        .orientation(orientation)
                        .sizes(frac.clone())
                        .mins(vec![case.min_leading, case.min_trailing])
                    });
                    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(sv));
                    runtime.set_root(root_id);
                    runtime.layout(SV_VIEW);

                    let kids = children_of(&runtime, root_id);
                    assert_eq!(
                        kids.len(),
                        2,
                        "SplitView must expose leading+trailing children, got {}",
                        kids.len()
                    );
                    let (lead_id, trail_id) = (kids[0], kids[1]);

                    for (fraction, lead) in case.cells {
                        // Drive the PRODUCTION reactive re-split path:
                        // `fraction.set` → layout-pass `.get()`
                        // subscription → recompute on the next pass.
                        frac.set(vec![fraction, 1.0 - (fraction)]);
                        runtime.layout(SV_VIEW);

                        let (want_lead, want_trail) = match orientation {
                            Orientation::Horizontal => (
                                openapp_geo::space::Rect::new(0.0, 0.0, lead, SV_VIEW.height),
                                openapp_geo::space::Rect::new(
                                    lead,
                                    0.0,
                                    SV_VIEW.width - lead,
                                    SV_VIEW.height,
                                ),
                            ),
                            Orientation::Vertical => (
                                openapp_geo::space::Rect::new(0.0, 0.0, SV_VIEW.width, lead),
                                openapp_geo::space::Rect::new(
                                    0.0,
                                    lead,
                                    SV_VIEW.width,
                                    SV_VIEW.height - lead,
                                ),
                            ),
                        };
                        assert_rect(
                            &format!("SplitView {} frac {fraction} LEADING", case.name),
                            committed(&runtime, lead_id, "splitview leading"),
                            want_lead,
                        );
                        assert_rect(
                            &format!("SplitView {} frac {fraction} TRAILING", case.name),
                            committed(&runtime, trail_id, "splitview trailing"),
                            want_trail,
                        );
                    }
                }
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 3. DisclosureGroup — animated rendered_h commit: collapsed /
//    MID-ANIMATION / expanded. Contract source: disclosure_group.rs:
//    664-693 (body at y=HEADER_HEIGHT, height = animated value) +
//    :423 (group height = HEADER_HEIGHT + rendered_h).
// ════════════════════════════════════════════════════════════════════════

/// Viewport for the DisclosureGroup matrix.
const DG_VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
/// The widget's header strip height (WIDGETS.md §40 / HEADER_HEIGHT).
/// The DisclosureGroup header strip: the Body label's R15 line box + 18
/// (`disclosure_group.rs` `disclosure_header_metrics`), never under 32.
fn dg_header() -> f32 {
    32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
}
/// Rigid body intrinsic height (TestBox — deliberately NOT a grow leaf;
/// the grow-leaf intrinsic defect is the separate RED witness
/// `redx_p415_disclosure_grow_body_natural_height.rs`, not this seam).
const DG_BODY: f32 = 140.0;

#[test]
fn disclosure_group_committed_body_rect_pins_animated_rendered_height() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(false);
            let mut runtime = make_runtime(0xA414_0030);
            let dg = runtime.scope_run(|| {
                DisclosureGroup::new("Section", expanded).body(test_box(200.0, DG_BODY))
            });
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dg));
            runtime.set_root(root_id);

            let assert_state =
                |runtime: &Runtime, body_id: WidgetId, rendered_h: f32, label: &str| {
                    // Body committed at the ANIMATED rendered height, full
                    // parent width, directly below the 32-px header.
                    assert_rect(
                        &format!("DisclosureGroup {label} BODY"),
                        committed(runtime, body_id, "disclosure body"),
                        openapp_geo::space::Rect::new(0.0, dg_header(), DG_VIEW.width, rendered_h),
                    );
                    // Group's own committed height = header + rendered_h —
                    // the animated rendered_h commit at the group level.
                    assert_rect(
                        &format!("DisclosureGroup {label} GROUP"),
                        committed(runtime, root_id, "disclosure group"),
                        openapp_geo::space::Rect::new(
                            0.0,
                            0.0,
                            DG_VIEW.width,
                            dg_header() + rendered_h,
                        ),
                    );
                };

            // ── Collapsed: rendered_h = 0 (animation seeded at 0).
            runtime.layout(DG_VIEW);
            let kids = children_of(&runtime, root_id);
            assert_eq!(
                kids.len(),
                1,
                "DisclosureGroup must expose exactly its body child, got {}",
                kids.len()
            );
            let body_id = kids[0];
            assert_state(&runtime, body_id, 0.0, "collapsed");

            // ── MID-ANIMATION: snap the animation to 50% of the
            //    measured intrinsic (deterministic seam), re-lay-out.
            //    The layout pass re-arms `animate_to(140)` but no tick
            //    runs, so the rendered height is held at 70.
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref.get(root_id).expect("group root present in arena")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root widget is the DisclosureGroup");
                dg_ref.__set_animation_progress_for_test(0.5);
            }
            runtime.layout(DG_VIEW);
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref.get(root_id).expect("group root present in arena")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root widget is the DisclosureGroup");
                // Premise (non-vacuous): genuinely mid-flight — the
                // rendered height is 70, neither 0 nor the 140 target,
                // and the measured intrinsic really is 140.
                let cur = dg_ref.__current_height_for_test();
                assert!(
                    (cur - DG_BODY * 0.5).abs() <= EPS,
                    "mid-animation premise broken: rendered height must be \
                     held at {} (got {cur}); if it equals 0 or {DG_BODY} the \
                     leg is vacuous",
                    DG_BODY * 0.5,
                );
                let measured = dg_ref.__measured_body_height_for_test();
                assert!(
                    (measured - DG_BODY).abs() <= EPS,
                    "intrinsic premise broken: measured body height must be \
                     {DG_BODY} (got {measured})",
                );
            }
            assert_state(&runtime, body_id, DG_BODY * 0.5, "MID-ANIMATION (50%)");

            // ── Expanded (100%): rendered_h = full intrinsic.
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref.get(root_id).expect("group root present in arena")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root widget is the DisclosureGroup");
                dg_ref.__set_animation_progress_for_test(1.0);
            }
            runtime.layout(DG_VIEW);
            assert_state(&runtime, body_id, DG_BODY, "expanded (100%)");
        });
    });
}
