//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ GREEN SUBSTRATE CORPUS — P4.15.14-a1 driver-independent structural  ║
//! ║ placement (post-solve substrate). Phase 4.15 card P4.15.14-a1        ║
//! ║ (`is_red = false`, SUBSTRATE CARD — said plainly here + in the card).║
//! ║ The per-card corpus that EXTENDS the P4.15.5 shadow-parity harness   ║
//! ║ (`seam_p415_shadow_parity_harness.rs`) per the binding wave rule —   ║
//! ║ a SEPARATE per-card corpus file, NO edit to the harness core, NO     ║
//! ║ edit to any frozen witness. DO NOT delete. DO NOT `#[ignore]`. DO    ║
//! ║ NOT widen the tolerance to absorb a placement defect.               ║
//! ║ Registry: docs/build/phase4.15/INDEX.md (P4.15.14-a1).              ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # What this pins (the driver-independence bar + the `pending_*`-unread seam)
//!
//! P4.15.13 made the connected `ShadowTree` authoritative but kept the old
//! per-container driver RUNNING for ONE reason for the STRUCTURAL / OVERFLOW
//! containers: `Sidebar` / `SplitView` / `DisclosureGroup` / `Toolbar` sourced
//! their CHILD PLACEMENT from the old driver's `parent_size`-staged `pending_*`
//! cells (`pending_content_rect`, `pending_region_rects`, `pending_body_rect`,
//! `pending_own_size`, `pending_child_rects`), read PRE-solve by their
//! `taffy_style_contribution` `StructuralContainer` contribution. Deleting the old driver
//! (P4.15.14-a) removes the SOLE producer of those stages.
//!
//! P4.15.14-a1 gives the four families a FIRST-CLASS, DRIVER-INDEPENDENT
//! placement source: a NEW `Widget::structural_placement(own_solved_size,
//! solved_children)` POST-window-solve hook, called by the structural-placement
//! pass in `ShadowTree::solve` with the box the connected single-solve assigned
//! the container (+ the children's solved sizes, which the `Toolbar` overflow
//! protocol consumes). The geometry functions are UNCHANGED — only their INPUT
//! moves from the staged `parent_size` to the solved box. `taffy_style_contribution` for
//! these four now returns an own-size-only `StructuralContainer` (children
//! EMPTY); the placement is supplied post-solve by the hook.
//!
//! For EACH family this corpus drives the REAL production path
//! (`Runtime::layout` → `ShadowTree::reconcile`/`solve` → the bounds-commit
//! walk) and asserts the committed `bounds_for_test_support()` rects against
//! HAND-COMPUTED contract literals (the SAME contract `par_p415_structural_
//! styles_parity` + `par_p415_toolbar_overflow_parity` pin), TWO ways:
//!
//! - **DRIVER-INDEPENDENT** — the placement is computed from the SOLVED box,
//!   NOT the staged `pending_*`. Proven band-aid-immune by POISONING the
//!   `pending_*` stage (`__poison_pending_for_test`) and re-running the shadow
//!   reconcile+solve: the committed shadow rect stays correct (a fix that
//!   re-read the stale/poisoned stage would surface the garbage rect).
//! - **`pending_*`-UNREAD** — the `structural_pending_read_count_for_test`
//!   counter reads ZERO across every leg (no container sourced its placement
//!   from the staged value as authoritative). The structural twin of a0's
//!   `shadow_captured_leaf_reach_for_test == 0`. This is the seam P4.15.14-a's
//!   deletion of the `pending_*` producer cannot regress.
//!
//! # Mutation resistance (the band-aid-immune clause)
//!
//! Poisoning the `pending_*` stage to a garbage rect must NOT perturb the
//! committed bounds (the placement is driver-independent of the stage). A fix
//! that re-read the stale stage instead of the solved box would surface the
//! poison (whole intrinsic extents away — ≥30px vs the 0.5px tolerance) AND
//! trip the unread counter. A `negative_control` leg corrupts the
//! solved-box-derived placement directly and proves the comparator detects it.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_structural_placement_substrate/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::collections::HashMap;
use std::num::NonZeroU64;

use common::{on_main, test_box, TestBox};
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widget::Widget;
use openapp_widgets::{
    scroll_area, sidebar, spacer_of, CollapsePriority, DisclosureGroup, Orientation, Sidebar,
    SidebarPosition, Splitter, Toolbar,
};

/// Whole-px structural arithmetic; 0.5px absorbs fractional taffy rounding
/// without masking a real divergence (the smallest meaningful structural
/// signal — a dropped region, a missed clamp, a poisoned-stage read — is
/// ≥ 30px). Same value `par_p415_structural_shadow_corpus` uses.
const TOLERANCE_PX: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

fn close(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= TOLERANCE_PX
        && (a.origin.y - b.origin.y).abs() <= TOLERANCE_PX
        && (a.size.width - b.size.width).abs() <= TOLERANCE_PX
        && (a.size.height - b.size.height).abs() <= TOLERANCE_PX
}

fn committed(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .expect("committed bounds present for the substrate leg")
}

fn child_ids(rt: &Runtime, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf = Vec::new();
    if let Some(w) = rt.arena().get(parent) {
        w.children(&mut buf);
    }
    buf
}

/// Shadow committed rect for `id` from a fresh connected reconcile+solve
/// (Producer B), AND the `pending_*`-unread count accumulated during it
/// (reset BEFORE the solve so the count is for THIS pass).
fn shadow_rects_and_unread(rt: &mut Runtime, vp: Size) -> (HashMap<WidgetId, Rect>, usize) {
    rt.reset_structural_pending_read_for_test();
    let rects: HashMap<WidgetId, Rect> = rt.shadow_parity_report_for_test(vp).into_iter().collect();
    let unread = rt.structural_pending_read_count_for_test();
    (rects, unread)
}

// ════════════════════════════════════════════════════════════════════════
// 1. Sidebar — Left/Right × {visible, width-clamped, hidden, mid-animation}.
//    Contract (connected-path animation re-home, 2026-07-07): content at the
//    RENDERED (animated) width — `anim.value()` easing toward the target
//    `visible ? width.clamp(min,max) : 0` — Left x=0, Right
//    x=(parent_w − content_w).max(0), full height. At tween end the
//    rendered width equals the target.
// ════════════════════════════════════════════════════════════════════════

const SB_VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
const SB_WIDTH: f32 = 240.0;
const SB_MIN: f32 = 100.0;
const SB_MAX: f32 = 320.0;
const SB_OVER: f32 = 900.0;
const SB_HALF: f32 = 120.0;

/// Hand-computed content rect contract for a Sidebar at `(pos, target_w)`.
fn sidebar_contract(pos: SidebarPosition, content_w: f32) -> Rect {
    match pos {
        SidebarPosition::Leading => {
            openapp_geo::space::Rect::new(0.0, 0.0, content_w, SB_VIEW.height)
        }
        SidebarPosition::Trailing => openapp_geo::space::Rect::new(
            (SB_VIEW.width - content_w).max(0.0),
            0.0,
            content_w,
            SB_VIEW.height,
        ),
        // `SidebarPosition` is `#[non_exhaustive]`; the corpus drives only
        // Left/Right (the two contract directions). A future variant is a
        // distinct contract this corpus would extend.
        _ => openapp_geo::space::Rect::new(0.0, 0.0, content_w, SB_VIEW.height),
    }
}

fn assert_sidebar_leg(
    rt: &mut Runtime,
    root: WidgetId,
    content: WidgetId,
    expected: Rect,
    label: &str,
) {
    // (1) The committed bounds (SHADOW-authoritative path) match the contract.
    let got = committed(rt, content);
    assert!(
        close(got, expected),
        "[{label}] Sidebar content committed bounds {got:?} must equal the \
         hand-computed target-width contract {expected:?} within {TOLERANCE_PX}px",
    );
    // (2) DRIVER-INDEPENDENT — poison the `pending_*` stage, re-run the shadow
    //     reconcile+solve, the content rect stays correct + unread counter 0.
    if let Some(sb) = rt
        .arena()
        .get(root)
        .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Sidebar<TestBox>>())
    {
        sb.__poison_pending_for_test();
    }
    let (rects, unread) = shadow_rects_and_unread(rt, SB_VIEW);
    let shadow = *rects.get(&content).expect("sidebar content shadow rect");
    assert!(
        close(shadow, expected),
        "[{label}] DRIVER-INDEPENDENT: with `pending_content_rect` POISONED, \
         the connected solve's content rect {shadow:?} must STILL equal the \
         solved-box-derived contract {expected:?} — the placement comes from \
         `structural_placement`(solved box), not the stale stage.",
    );
    assert_eq!(
        unread, 0,
        "[{label}] `pending_*`-UNREAD: the structural-placement pass sourced a \
         placement from the staged `pending_*` value {unread} time(s); on the \
         substrate every family supplies `structural_placement` (read ZERO).",
    );
}

/// Drive the Sidebar's rendered (animated) width to `w` via the
/// deterministic `__p3_11_set_animated_width` seam — the connected-path
/// animation re-home (2026-07-07) makes the COMMITTED content rect follow
/// the rendered width, so end-of-tween legs snap the animation to its
/// target before asserting (the tick-less corpus never advances real
/// animations).
fn drive_rendered_width(rt: &Runtime, root: WidgetId, w: f32) {
    let arena_ref = rt.arena();
    let sb_ref = (arena_ref.get(root).expect("sidebar root present") as &dyn ::std::any::Any)
        .downcast_ref::<Sidebar<TestBox>>()
        .expect("root is the Sidebar under test");
    sb_ref.__p3_11_set_animated_width(w);
}

#[test]
fn sidebar_left_right_visible_clamped_hidden_midanim_substrate() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let mut seed = 0x14A1_0100_u64;
            for (pos, pos_name) in [
                (SidebarPosition::Leading, "Left"),
                (SidebarPosition::Trailing, "Right"),
            ] {
                seed += 1;
                let visible = Signal::new(true);
                let width = Signal::new(SB_WIDTH);
                let mut rt = make_runtime(seed);
                let sb = rt.scope_run(|| {
                    sidebar(test_box(50.0, 40.0))
                        .position(pos)
                        .visible(visible.clone())
                        .resizable_width(width.clone())
                        .resizable_width_range(SB_MIN..=SB_MAX)
                });
                let (root, _h) = rt.insert_dyn_scoped(Box::new(sb));
                rt.set_root(root);
                let content = {
                    rt.layout(SB_VIEW);
                    child_ids(&rt, root)[0]
                };

                // visible / in-range → content at SB_WIDTH.
                assert_sidebar_leg(
                    &mut rt,
                    root,
                    content,
                    sidebar_contract(pos, SB_WIDTH),
                    &format!("Sidebar {pos_name} / visible"),
                );

                // width over max → target clamps to SB_MAX. The first layout
                // ARMS the tween toward the clamped target (connected-path
                // animation re-home, 2026-07-07); drive the rendered width to
                // tween-end, then the committed rect lands at SB_MAX.
                width.set(SB_OVER);
                rt.layout(SB_VIEW);
                drive_rendered_width(&rt, root, SB_MAX);
                rt.layout(SB_VIEW);
                assert_sidebar_leg(
                    &mut rt,
                    root,
                    content,
                    sidebar_contract(pos, SB_MAX),
                    &format!("Sidebar {pos_name} / width clamped"),
                );
                width.set(SB_WIDTH);
                rt.layout(SB_VIEW);
                drive_rendered_width(&rt, root, SB_WIDTH);
                rt.layout(SB_VIEW);

                // hidden → content at zero width once the collapse tween
                // completes.
                visible.set(false);
                rt.layout(SB_VIEW);
                drive_rendered_width(&rt, root, 0.0);
                rt.layout(SB_VIEW);
                assert_sidebar_leg(
                    &mut rt,
                    root,
                    content,
                    sidebar_contract(pos, 0.0),
                    &format!("Sidebar {pos_name} / hidden"),
                );

                // MID-ANIMATION: re-show, snap rendered width to SB_HALF; the
                // committed rect follows the RENDERED (animated) width — the
                // connected-path animation re-home (2026-07-07) places the
                // content at `anim.value()` each solve (the DisclosureGroup
                // `structural_placement` contract; the pre-re-home
                // "target-width + paint clip" shape lost its clip in P3.2.1
                // and its animation was dead code on the connected path).
                // Non-vacuous: rendered (SB_HALF) ≠ target (SB_WIDTH), so a
                // regression back to target-width commit fails this leg.
                visible.set(true);
                rt.layout(SB_VIEW);
                {
                    let arena_ref = rt.arena();
                    let sb_ref = (arena_ref.get(root).expect("sidebar root present")
                        as &dyn ::std::any::Any)
                        .downcast_ref::<Sidebar<TestBox>>()
                        .expect("root is the Sidebar under test");
                    sb_ref.__p3_11_set_animated_width(SB_HALF);
                    let rendered = sb_ref.__p3_11_current_width();
                    assert!(
                        (rendered - SB_HALF).abs() <= TOLERANCE_PX,
                        "mid-animation premise broken: rendered width must be \
                         held at {SB_HALF} (got {rendered}); the leg would be \
                         vacuous if it equalled the {SB_WIDTH} target",
                    );
                }
                rt.layout(SB_VIEW);
                assert_sidebar_leg(
                    &mut rt,
                    root,
                    content,
                    sidebar_contract(pos, SB_HALF),
                    &format!("Sidebar {pos_name} / MID-ANIMATION"),
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 2. SplitView — {H,V} × fraction {0.0,0.3,0.5,1.0} × min-config
//    {none, both-mins, OVER-SUBSCRIBED}. Contract: `compute_split_rects`
//    output (leading-floor-wins over-subscription HELD).
// ════════════════════════════════════════════════════════════════════════

const SV_VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Hand-computed `[leading, trailing]` region contract — the leading-floor-wins
/// clamp re-expressed as literals (NOT a call to `compute_split_rects`).
fn split_contract(
    orient: Orientation,
    frac: f32,
    min_leading: f32,
    min_trailing: f32,
) -> [Rect; 2] {
    let clamp = |raw: f32, extent: f32| -> f32 {
        let upper = (extent - min_trailing).max(min_leading);
        let lower = min_leading.clamp(0.0, extent);
        raw.clamp(lower, upper)
    };
    let f = frac.clamp(0.0, 1.0);
    match orient {
        Orientation::Horizontal => {
            let extent = SV_VIEW.width;
            let lead = clamp(f * extent, extent);
            [
                openapp_geo::space::Rect::new(0.0, 0.0, lead, SV_VIEW.height),
                openapp_geo::space::Rect::new(lead, 0.0, (extent - lead).max(0.0), SV_VIEW.height),
            ]
        }
        Orientation::Vertical => {
            let extent = SV_VIEW.height;
            let lead = clamp(f * extent, extent);
            [
                openapp_geo::space::Rect::new(0.0, 0.0, SV_VIEW.width, lead),
                openapp_geo::space::Rect::new(0.0, lead, SV_VIEW.width, (extent - lead).max(0.0)),
            ]
        }
    }
}

struct SplitCase {
    name: &'static str,
    orient: Orientation,
    min_leading: f32,
    min_trailing: f32,
}

#[test]
fn splitview_h_v_fraction_min_oversubscribed_substrate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cases = [
                SplitCase {
                    name: "H/no-min",
                    orient: Orientation::Horizontal,
                    min_leading: 0.0,
                    min_trailing: 0.0,
                },
                SplitCase {
                    name: "H/both-min",
                    orient: Orientation::Horizontal,
                    min_leading: 120.0,
                    min_trailing: 80.0,
                },
                SplitCase {
                    name: "H/OVER-SUBSCRIBED",
                    orient: Orientation::Horizontal,
                    min_leading: 500.0,
                    min_trailing: 400.0,
                },
                SplitCase {
                    name: "V/both-min",
                    orient: Orientation::Vertical,
                    min_leading: 200.0,
                    min_trailing: 100.0,
                },
            ];
            let mut seed = 0x14A1_0200_u64;
            for case in cases {
                for frac in [0.0_f32, 0.3, 0.5, 1.0] {
                    seed += 1;
                    let fraction = Signal::new(vec![frac, 1.0 - (frac)]);
                    let mut rt = make_runtime(seed);
                    let sv = rt.scope_run(|| {
                        Splitter::new_boxed(vec![
                            (test_box(10.0, 10.0)).into_boxed_widget(),
                            (test_box(10.0, 10.0)).into_boxed_widget(),
                        ])
                        .orientation(case.orient)
                        .sizes(fraction)
                        .mins(vec![case.min_leading, case.min_trailing])
                    });
                    let (root, _h) = rt.insert_dyn_scoped(Box::new(sv));
                    rt.set_root(root);
                    rt.layout(SV_VIEW);
                    let kids = child_ids(&rt, root);
                    assert_eq!(kids.len(), 2, "{}: leading + trailing", case.name);
                    let [lead_c, trail_c] =
                        split_contract(case.orient, frac, case.min_leading, case.min_trailing);
                    let label = format!("SplitView {} frac={frac}", case.name);

                    // (1) committed bounds == contract.
                    assert!(
                        close(committed(&rt, kids[0]), lead_c),
                        "[{label}] leading committed {:?} != contract {lead_c:?}",
                        committed(&rt, kids[0]),
                    );
                    assert!(
                        close(committed(&rt, kids[1]), trail_c),
                        "[{label}] trailing committed {:?} != contract {trail_c:?}",
                        committed(&rt, kids[1]),
                    );

                    // Splitter has no persistent region stage: pin its absence,
                    // then repeat the same solved-box and unread-counter
                    // assertions below.
                    let source = std::fs::read_to_string(
                        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/splitter.rs"),
                    )
                    .unwrap();
                    let tree = syn::parse_file(&source).unwrap();
                    let fields = tree
                        .items
                        .iter()
                        .find_map(|item| match item {
                            syn::Item::Struct(item) if item.ident == "Splitter" => {
                                Some(&item.fields)
                            }
                            _ => None,
                        })
                        .unwrap();
                    assert!(
                        !fields.iter().any(|field| field
                            .ident
                            .as_ref()
                            .is_some_and(|name| name == "pending_region_rects")),
                        "the retired staged-placement producer returned"
                    );
                    let (rects, unread) = shadow_rects_and_unread(&mut rt, SV_VIEW);
                    assert!(
                        close(*rects.get(&kids[0]).expect("lead shadow"), lead_c),
                        "[{label}] DRIVER-INDEPENDENT leading {:?} != {lead_c:?} \
                         without a retained `pending_region_rects` stage",
                        rects.get(&kids[0]),
                    );
                    assert!(
                        close(*rects.get(&kids[1]).expect("trail shadow"), trail_c),
                        "[{label}] DRIVER-INDEPENDENT trailing {:?} != {trail_c:?} \
                         without a retained `pending_region_rects` stage",
                        rects.get(&kids[1]),
                    );
                    assert_eq!(
                        unread, 0,
                        "[{label}] `pending_*`-UNREAD must be ZERO (got {unread})",
                    );
                }
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 3. DisclosureGroup — {collapsed, mid-animation, expanded}. Contract: body
//    at the ANIMATED rendered height, y=HEADER_HEIGHT(32), full width; the
//    group's own committed height = HEADER_HEIGHT + rendered_h.
// ════════════════════════════════════════════════════════════════════════

const DG_VIEW: Size = Size {
    width: 400.0,
    height: 500.0,
};
/// The DisclosureGroup header strip: the Body label's R15 line box + 18
/// (`disclosure_group.rs` `disclosure_header_metrics`), never under 32.
fn header_height() -> f32 {
    32.0_f32.max(crate::common::line_box(crate::common::body_px()) + 18.0)
}

fn assert_disclosure_leg(rt: &mut Runtime, root: WidgetId, body: WidgetId, label: &str) {
    // The animated rendered height the group currently holds (its committed
    // body height + own footprint are functions of it).
    let rendered_h = rt
        .arena()
        .get(root)
        .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<DisclosureGroup>())
        .map(|dg| dg.__current_height_for_test())
        .expect("disclosure root present");
    let body_contract =
        openapp_geo::space::Rect::new(0.0, header_height(), DG_VIEW.width, rendered_h.max(0.0));
    let group_contract = openapp_geo::space::Rect::new(
        0.0,
        0.0,
        DG_VIEW.width,
        header_height() + rendered_h.max(0.0),
    );

    let body_got = committed(rt, body);
    assert!(
        close(body_got, body_contract),
        "[{label}] DisclosureGroup body committed {body_got:?} must equal the \
         animated-height contract {body_contract:?} (rendered_h={rendered_h})",
    );
    let group_got = committed(rt, root);
    assert!(
        close(group_got, group_contract),
        "[{label}] DisclosureGroup own committed {group_got:?} must equal \
         HEADER_HEIGHT + rendered_h contract {group_contract:?}",
    );

    // DRIVER-INDEPENDENT — solve again from the live geometry contract.
    // w3-17 removed the unused DG stages and their poison hook. The conformance
    // absence witness pins that retirement; these box assertions remain live.
    let (rects, unread) = shadow_rects_and_unread(rt, DG_VIEW);
    let body_shadow = *rects.get(&body).expect("body shadow rect");
    let group_shadow = *rects.get(&root).expect("group shadow rect");
    assert!(
        close(body_shadow, body_contract),
        "[{label}] DRIVER-INDEPENDENT body {body_shadow:?} != {body_contract:?} \
         from solved body geometry",
    );
    assert!(
        close(group_shadow, group_contract),
        "[{label}] DRIVER-INDEPENDENT group {group_shadow:?} != {group_contract:?} \
         from solved group geometry",
    );
    assert_eq!(
        unread, 0,
        "[{label}] `pending_*`-UNREAD must be ZERO (got {unread})",
    );
}

#[test]
fn disclosure_collapsed_midanim_expanded_substrate() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(false);
            let mut rt = make_runtime(0x14A1_0300);
            let dg = rt.scope_run(|| {
                DisclosureGroup::new("Section", expanded.clone()).body(test_box(120.0, 90.0))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(dg));
            rt.set_root(root);
            rt.layout(DG_VIEW);
            let body = child_ids(&rt, root)[0];

            // collapsed (rendered_h == 0).
            assert_disclosure_leg(&mut rt, root, body, "DisclosureGroup / collapsed");

            // mid-animation: expand + pin progress to 0.5.
            expanded.set(true);
            rt.layout(DG_VIEW);
            {
                let arena_ref = rt.arena();
                let dg = (arena_ref.get(root).expect("dg present") as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root is DisclosureGroup");
                dg.__set_animation_progress_for_test(0.5);
                let h = dg.__current_height_for_test();
                assert!(
                    h > 0.0,
                    "mid-animation premise broken: rendered_h must be > 0 (got {h})",
                );
            }
            rt.layout(DG_VIEW);
            assert_disclosure_leg(&mut rt, root, body, "DisclosureGroup / MID-ANIMATION");

            // expanded: snap progress to 1.0.
            {
                let arena_ref = rt.arena();
                let dg = (arena_ref.get(root).expect("dg present") as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root is DisclosureGroup");
                dg.__set_animation_progress_for_test(1.0);
            }
            rt.layout(DG_VIEW);
            assert_disclosure_leg(&mut rt, root, body, "DisclosureGroup / expanded");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 4. Toolbar — {all-fit, genuine-overflow, the narrow-children-that-fit G8
//    case}. Contract: fitting children get REAL (non-degenerate) rects from
//    the children's SOLVED widths; overflowed children get Rect::default().
// ════════════════════════════════════════════════════════════════════════

const TB_H: f32 = 44.0;

/// Assert the toolbar's visible children have non-degenerate committed rects
/// (real width > 0, real height), poison the stage + re-solve, and pin the
/// `pending_*`-unread counter at ZERO.
fn assert_toolbar_fitting_children_real(
    rt: &mut Runtime,
    root: WidgetId,
    vp: Size,
    expect_overflow: bool,
    label: &str,
) {
    let kids = child_ids(rt, root);
    assert!(!kids.is_empty(), "[{label}] toolbar must have children");

    // The visible children (those NOT overflowed) must have real rects.
    let (visible, overflowed, indicator) = rt
        .arena()
        .get(root)
        .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
        .map(|tb| tb.overflow_snapshot())
        .expect("toolbar live");
    assert_eq!(
        indicator || !overflowed.is_empty(),
        expect_overflow,
        "[{label}] overflow regime mismatch: expected_overflow={expect_overflow}, \
         got (vis={visible:?}, ovf={overflowed:?}, ind={indicator})",
    );
    for &i in &visible {
        let id = kids[i];
        let r = committed(rt, id);
        assert!(
            r.size.width > TOLERANCE_PX && r.size.height > TOLERANCE_PX,
            "[{label}] visible child #{i} committed a DEGENERATE rect {r:?} — \
             a fitting child must get a REAL placement from its SOLVED width \
             (the G8 substrate). visible={visible:?}",
        );
    }
    for &i in &overflowed {
        let id = kids[i];
        let r = committed(rt, id);
        assert!(
            r.size.width <= TOLERANCE_PX,
            "[{label}] overflowed child #{i} must commit a degenerate (off-screen) \
             rect; got {r:?}",
        );
    }

    // DRIVER-INDEPENDENT — Toolbar has NO staged child-rect stage left to
    // poison (the `pending_child_rects` field was write-only after the
    // P4.15.14-a driver retirement and is deleted); the committed (shadow)
    // visible-child rects are real + the unread counter is 0 by construction
    // of the solved-width placement alone.
    let (rects, unread) = shadow_rects_and_unread(rt, vp);
    for &i in &visible {
        let id = kids[i];
        let r = *rects.get(&id).expect("visible child shadow rect");
        assert!(
            r.size.width > TOLERANCE_PX && r.size.height > TOLERANCE_PX,
            "[{label}] DRIVER-INDEPENDENT: with no staging stage at all, \
             visible child #{i} shadow rect {r:?} must be real (overflow \
             membership + placement from the children's SOLVED widths).",
        );
    }
    assert_eq!(
        unread, 0,
        "[{label}] `pending_*`-UNREAD must be ZERO (got {unread})",
    );
}

#[test]
fn toolbar_all_fit_substrate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Four 60px children in a generous 500px toolbar — all fit.
            let mut tb = Toolbar::new().collapse_priority(CollapsePriority::RightToLeft);
            let mut rt = make_runtime(0x14A1_0400);
            for _ in 0..4 {
                tb = rt.scope_run(|| tb.child(spacer_of(60.0)));
            }
            let vp = Size {
                width: 500.0,
                height: TB_H,
            };
            let (root, _h) = rt.insert_dyn_scoped(Box::new(tb));
            rt.set_root(root);
            rt.layout(vp);
            assert_toolbar_fitting_children_real(&mut rt, root, vp, false, "Toolbar / all-fit");
        });
    });
}

#[test]
fn toolbar_narrow_children_that_fit_stay_real_substrate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Ten 32px children in 500px: real sum 320px FITS — the G8 case.
            // The 80px-per-Regular ESTIMATE would spuriously overflow, but the
            // substrate reads the children's REAL solved widths (32) so they
            // stay inline with REAL bounds.
            let mut tb = Toolbar::new().collapse_priority(CollapsePriority::RightToLeft);
            let mut rt = make_runtime(0x14A1_0410);
            for _ in 0..10 {
                tb = rt.scope_run(|| tb.child(test_box(32.0, 32.0)));
            }
            let vp = Size {
                width: 500.0,
                height: TB_H,
            };
            let (root, _h) = rt.insert_dyn_scoped(Box::new(tb));
            rt.set_root(root);
            rt.layout(vp);
            assert_toolbar_fitting_children_real(
                &mut rt,
                root,
                vp,
                false,
                "Toolbar / narrow-fit (G8)",
            );
        });
    });
}

#[test]
fn toolbar_genuine_overflow_substrate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Eight 80px children in 300px: genuine overflow (RightToLeft drops
            // trailing). The visible children get real rects; overflowed get
            // Rect::default().
            let mut tb = Toolbar::new().collapse_priority(CollapsePriority::RightToLeft);
            let mut rt = make_runtime(0x14A1_0420);
            for _ in 0..8 {
                tb = rt.scope_run(|| tb.child(spacer_of(80.0)));
            }
            let vp = Size {
                width: 300.0,
                height: TB_H,
            };
            let (root, _h) = rt.insert_dyn_scoped(Box::new(tb));
            rt.set_root(root);
            rt.layout(vp);
            assert_toolbar_fitting_children_real(
                &mut rt,
                root,
                vp,
                true,
                "Toolbar / genuine-overflow",
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 5. ScrollArea — content-root solved against the VIEWPORT NODE's SOLVED
//    width (not the staged `pending_viewport_width`).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn scrollarea_content_solved_against_solved_viewport_width_substrate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let vp = Size {
                width: 360.0,
                height: 280.0,
            };
            // A scroll area whose inner content is a stack of fixed boxes; the
            // content root is solved against the viewport's SOLVED width.
            let mut rt = make_runtime(0x14A1_0500);
            let sa = rt.scope_run(|| {
                scroll_area(
                    openapp_widgets::Column::new()
                        .child(test_box(120.0, 100.0))
                        .child(test_box(120.0, 100.0))
                        .child(test_box(120.0, 100.0)),
                )
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(sa));
            rt.set_root(root);
            rt.layout(vp);

            // Drive a fresh connected reconcile+solve (so the scroll-content
            // root is solved against the SOLVED viewport width), then read the
            // content extent (the value the content-size commit hook writes).
            rt.reset_structural_pending_read_for_test();
            let _ = rt.shadow_parity_report_for_test(vp);
            let unread_scroll = rt.structural_pending_read_count_for_test();
            let extents: HashMap<WidgetId, Size> = rt
                .shadow_scroll_content_extents_for_test()
                .into_iter()
                .collect();
            let extent = extents
                .get(&root)
                .copied()
                .expect("scroll content extent present (real-id keyed by scroll widget)");
            // The content root is solved against the viewport's SOLVED width as
            // its cross-axis available space (the stash precedent: solved-width
            // read is authoritative, not the staged `pending_viewport_width` —
            // pinned byte-for-byte by `par_p415_scrollarea_content_root_parity`).
            // The robust observable HERE: the stacked content (3×100px) resolves
            // to a finite, non-degenerate MAIN extent ≥ 300px (NOT a stale/zero
            // staged value collapsing it), and the cross-axis fits WITHIN the
            // solved viewport width (a Column sizes to its content width, ≤ the
            // available 360px — never the unbounded-MaxContent runaway a missing
            // solved-width read would produce).
            assert!(
                extent.height >= 300.0 - TOLERANCE_PX,
                "ScrollArea content extent main-axis {} must cover the stacked \
                 content (3×100px) — the content root solved against a real \
                 (solved) viewport width, not a zeroed/stale staged value.",
                extent.height,
            );
            assert!(
                extent.width > 0.0 && extent.width <= vp.width + TOLERANCE_PX,
                "ScrollArea content extent cross-axis {} must be finite and \
                 within the SOLVED viewport width {} (the content is solved \
                 against the viewport node's solved width, not unbounded).",
                extent.width,
                vp.width,
            );

            // The unread counter is ZERO across the scroll pass too (no
            // structural container sourced a placement from a staged value).
            assert_eq!(
                unread_scroll, 0,
                "ScrollArea leg: `pending_*`-UNREAD must be ZERO (got {unread_scroll})",
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 6. Negative control — corrupting the solved-box-derived placement breaks
//    the comparator (the band-aid-immunity proof for the substrate corpus).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn negative_control_corrupted_split_region_breaks_substrate_comparator() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fraction = Signal::new(vec![0.3, 1.0 - (0.3)]);
            let mut rt = make_runtime(0x14A1_0600);
            let sv = rt.scope_run(|| {
                Splitter::new_boxed(vec![
                    (test_box(10.0, 10.0)).into_boxed_widget(),
                    (test_box(10.0, 10.0)).into_boxed_widget(),
                ])
                .orientation(Orientation::Horizontal)
                .sizes(fraction)
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(sv));
            rt.set_root(root);
            rt.layout(SV_VIEW);
            let kids = child_ids(&rt, root);
            let [lead_c, _trail_c] = split_contract(Orientation::Horizontal, 0.3, 0.0, 0.0);

            // Precondition: leading lands on its contract.
            assert!(
                close(committed(&rt, kids[0]), lead_c),
                "precondition: leading on contract before corruption"
            );

            // Corrupt the leading region's SHADOW node to a frozen wrong rect,
            // run a BARE solve (no reconcile → the one-shot structural pass is
            // disarmed, so the corruption is NOT re-healed) — the comparator
            // must detect the divergence.
            rt.corrupt_shadow_style_for_test(
                kids[0],
                wrong_absolute_style(openapp_geo::space::Rect::new(600.0, 0.0, 50.0, 50.0)),
            );
            rt.root_layout_for_test(SV_VIEW, openapp_widget::RootLayoutTestStep::Finish);
            let rects: HashMap<WidgetId, Rect> =
                rt.shadow_absolute_rects_for_test().into_iter().collect();
            let corrupted = *rects.get(&kids[0]).expect("leading shadow rect");
            assert!(
                !close(corrupted, lead_c),
                "negative control: a corrupted leading region {corrupted:?} must \
                 DIVERGE from the contract {lead_c:?} (the comparator detects it; \
                 a bare solve does not re-heal it — the one-shot pass is disarmed)",
            );

            // Heal: a full reconcile re-arms the structural pass → the
            // solved-box placement is re-derived → parity restored.
            let (healed, unread) = shadow_rects_and_unread(&mut rt, SV_VIEW);
            assert!(
                close(*healed.get(&kids[0]).expect("leading shadow rect"), lead_c),
                "heal: a full reconcile+solve must restore the solved-box placement"
            );
            assert_eq!(unread, 0, "heal leg: unread counter ZERO (got {unread})");
        });
    });
}

/// A frozen Absolute style at a deliberately-wrong rect (the negative-control
/// corruption). Raw `taffy::Style` is acceptable inside the test crate (the
/// same AP#2 discipline the sibling corpora's `corrupt_shadow_style_for_test`
/// calls use).
fn wrong_absolute_style(rect: Rect) -> taffy::Style {
    taffy::Style {
        position: taffy::Position::Absolute,
        inset: taffy::Rect {
            left: taffy::LengthPercentageAuto::length(rect.origin.x),
            top: taffy::LengthPercentageAuto::length(rect.origin.y),
            right: taffy::LengthPercentageAuto::auto(),
            bottom: taffy::LengthPercentageAuto::auto(),
        },
        size: taffy::Size {
            width: taffy::Dimension::length(rect.size.width),
            height: taffy::Dimension::length(rect.size.height),
        },
        ..Default::default()
    }
}
