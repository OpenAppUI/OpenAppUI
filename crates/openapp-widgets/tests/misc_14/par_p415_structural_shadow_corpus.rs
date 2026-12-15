//! GREEN MUTATION-RESISTANT SEAM — Phase 4.15 card P4.15.9 (structural
//! containers). The per-card STRUCTURAL corpus extension of the P4.15.5
//! shadow-parity harness (`seam_p415_shadow_parity_harness.rs`), added as
//! its OWN file per the binding INDEX §Wave-3 overlap rule (per-card
//! corpus file, NO harness-core edits, NO edits to another card's corpus).
//!
//! **is_red = false BY DESIGN** (Phase-4.8 greenability ruling, SAYING
//! SO). P4.15.9 is a shadow-side MECHANISM SWAP whose contract is
//! rect-IDENTICAL resolved geometry: the three structural containers
//! (`Sidebar`, `SplitView`, `DisclosureGroup`) express their per-pass
//! measured/animated child geometry as shadow-node style mutations
//! (`TaffyStyleContribution::StructuralContainer` → absolutely-placed
//! child nodes), so the connected shadow solve REPRODUCES the live
//! driver's committed `WidgetBounds` byte-for-byte. There is no
//! behavioral RED here (the structural committed rects ARE the contract —
//! the live half is pinned by `par_p415_structural_styles_parity.rs`; the
//! G7 grow-body cap-leak RED `redx_p415_disclosure_grow_body_natural_height.rs`
//! greens at the P4.15.13 swap, NOT here). There are therefore **NO
//! expected-divergence ledger entries for the structural corpus** — every
//! structural widget's shadow absolute rect must equal its committed
//! `WidgetBounds` rect within tolerance.
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the tolerance or
//! shrink the fixture matrix.
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! ## The two producers (the P4.15.5 harness pattern, structural corpus)
//!
//! Producer A (authoritative) is `Runtime::layout(viewport)` — the live
//! per-container structural driver (`Sidebar::__lay_out_children`
//! target-width content rect / `SplitView::__lay_out_children` →
//! `compute_split_rects` regions / `DisclosureGroup::__lay_out_children`
//! animated body rect), per-widget rects read from the committed
//! `WidgetBounds` via `bounds_for_test_support()`.
//!
//! Producer B (the shadow) is the per-window CONNECTED `taffy::TaffyTree`,
//! reconciled by `crate::shadow::ShadowTree` with structural styles sourced
//! from each widget's `Widget::taffy_style_contribution` `StructuralContainer`
//! contribution (P4.15.9) — the container's own size + each child stamped
//! `position: Absolute` + `inset { left, top }` + `size: Length × Length`
//! reproducing the parent-local rect the live `__lay_out_children` computed.
//! One `compute_layout_with_measure` on the shadow root, then an
//! absolute-rect accumulation walk — the exact solve shape the P4.15.13
//! driver swap makes authoritative.
//!
//! ## What this pins (the full structural matrix)
//!
//! Sidebar: `{Left, Right}` × `{visible, width-clamped, hidden,
//! MID-ANIMATION}` — the content child lands at the TARGET width
//! (`visible ? width.clamp(min,max) : 0`) even while the animated rendered
//! width is mid-flight (target-width layout + animated clip); Left at x=0,
//! Right at `(parent_w − content_w).max(0)`.
//!
//! SplitView: `{H,V}` × fraction `{0.0, 0.3, 0.5, 1.0}` × min-config
//! `{no-min, both-min, OVER-SUBSCRIBED}` — the two regions land on
//! `compute_split_rects` output. The load-bearing cells are the
//! OVER-SUBSCRIBED ones (leading floored at `min_leading`, trailing shrinks
//! below its own minimum) — a taffy `Percent` translation greens the 0.5
//! no-min cells but TRIPS these, the band-aid-immunity argument for keeping
//! `compute_split_rects` as the geometry source.
//!
//! DisclosureGroup: `{collapsed, MID-ANIMATION, expanded}` — the body lands
//! at the ANIMATED rendered height (NOT the measured intrinsic) at
//! `y = HEADER_HEIGHT`; the group's own node carries `HEADER_HEIGHT +
//! rendered_h`.
//!
//! ## Mutation resistance (negative controls)
//!
//! Corrupting one structural shadow style must break parity. (1) Swap a
//! SplitView region's absolute inset (place leading where trailing belongs)
//! → both regions diverge from the committed split. (2) Stretch a Sidebar
//! content node to viewport width (drop the target-width `Length`) → the
//! content overflows its committed rect.
//!
//! A comparator that is hardwired-empty, drops a channel, or inflates the
//! tolerance fails these. Healing (a full reconcile re-stamps the style
//! from `taffy_style_contribution`) restores parity.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_structural_shadow_corpus/)'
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
use openapp_widgets::{sidebar, DisclosureGroup, Orientation, Sidebar, SidebarPosition, Splitter};

/// Whole-px structural arithmetic on both producers; 0.5px absorbs
/// fractional taffy rounding on the `0.3 × extent` cells without masking a
/// real divergence (the smallest meaningful structural signal — a dropped
/// region, a missed clamp, a target-vs-animated width swap — is ≥ 30px).
const TOLERANCE_PX: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

#[derive(Debug)]
#[allow(dead_code)] // fields exist for the {:#?} failure dump
struct Divergence {
    widget: u64,
    committed: Rect,
    shadow: Option<Rect>,
    max_drift_px: f32,
}

fn drift(a: Rect, b: Rect) -> f32 {
    (a.origin.x - b.origin.x)
        .abs()
        .max((a.origin.y - b.origin.y).abs())
        .max((a.size.width - b.size.width).abs())
        .max((a.size.height - b.size.height).abs())
}

/// Per-widget shadow-vs-committed compare over the FULL committed bounds
/// map (Producer A). Empty == parity. A committed widget with NO shadow
/// node is an infinite-drift divergence (a reconciler that drops a
/// structural subtree cannot pass by omission).
fn parity_report(
    committed: &HashMap<WidgetId, Rect>,
    shadow: &HashMap<WidgetId, Rect>,
    tolerance: f32,
) -> Vec<Divergence> {
    let mut report = Vec::new();
    let mut ids: Vec<WidgetId> = committed.keys().copied().collect();
    ids.sort_by_key(|w| w.raw().get());
    for wid in ids {
        let c = committed[&wid];
        match shadow.get(&wid) {
            None => report.push(Divergence {
                widget: wid.raw().get(),
                committed: c,
                shadow: None,
                max_drift_px: f32::INFINITY,
            }),
            Some(s) => {
                let d = drift(c, *s);
                if d > tolerance {
                    report.push(Divergence {
                        widget: wid.raw().get(),
                        committed: c,
                        shadow: Some(*s),
                        max_drift_px: d,
                    });
                }
            }
        }
    }
    report
}

/// Snapshot the committed bounds for `root` + its `children()` ids.
fn committed_map(runtime: &Runtime, root: WidgetId, kids: &[WidgetId]) -> HashMap<WidgetId, Rect> {
    let b = runtime.bounds_for_test_support();
    let mut m = HashMap::new();
    m.insert(root, b.get(root).expect("structural root bounds committed"));
    for k in kids {
        m.insert(*k, b.get(*k).expect("structural child bounds committed"));
    }
    m
}

fn children_of(runtime: &Runtime, parent: WidgetId) -> Vec<WidgetId> {
    let mut buf = Vec::new();
    if let Some(w) = runtime.arena().get(parent) {
        w.children(&mut buf);
    }
    buf
}

/// Reconcile + solve the shadow tree at `viewport`, return its absolute
/// rects keyed by widget id.
fn shadow_map(runtime: &mut Runtime, viewport: Size) -> HashMap<WidgetId, Rect> {
    runtime
        .shadow_parity_report_for_test(viewport)
        .into_iter()
        .collect()
}

/// Assert empty parity at the current arena state for `root` + children.
fn assert_parity(runtime: &mut Runtime, root: WidgetId, viewport: Size, label: &str) {
    let kids = children_of(runtime, root);
    assert!(
        !kids.is_empty(),
        "{label}: fixture must have structural children (vacuity guard)"
    );
    let committed = committed_map(runtime, root, &kids);
    assert_eq!(
        committed.len(),
        kids.len() + 1,
        "{label}: committed bounds must cover the structural root + every \
         child"
    );
    let shadow = shadow_map(runtime, viewport);
    let report = parity_report(&committed, &shadow, TOLERANCE_PX);
    assert!(
        report.is_empty(),
        "{label}: the connected shadow structural solve must match the live \
         driver's committed WidgetBounds within {TOLERANCE_PX}px (NO \
         expected-divergence for the structural corpus). Diverged:\n\
         {report:#?}\n\
         (Producer A = Runtime::layout / structural __lay_out_children; \
         Producer B = one compute_layout_with_measure on the connected \
         shadow root, structural style from Widget::taffy_style_contribution \
         StructuralContainer.)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// 1. Sidebar — Left/Right × visible / clamped / hidden / MID-ANIMATION.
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

#[test]
fn sidebar_shadow_matches_live_left_right_visible_clamped_hidden_midanim() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let mut seed = 0xA415_0900_u64;
            for (pos, pos_name) in [
                (SidebarPosition::Leading, "Left"),
                (SidebarPosition::Trailing, "Right"),
            ] {
                seed += 1;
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
                let (root, _h) = runtime.insert_dyn_scoped(Box::new(sb));
                runtime.set_root(root);

                // visible / in-range
                runtime.layout(SB_VIEW);
                assert_parity(
                    &mut runtime,
                    root,
                    SB_VIEW,
                    &format!("Sidebar {pos_name} / visible"),
                );

                // width over max → target clamps to SB_MAX (also a mid-anim
                // pin: rendered animating 240→320, committed at the target).
                width.set(SB_OVER);
                runtime.layout(SB_VIEW);
                assert_parity(
                    &mut runtime,
                    root,
                    SB_VIEW,
                    &format!("Sidebar {pos_name} / width clamped"),
                );
                width.set(SB_WIDTH);
                runtime.layout(SB_VIEW);

                // hidden → content at zero width (Left x=0; Right x=parent_w).
                visible.set(false);
                runtime.layout(SB_VIEW);
                assert_parity(
                    &mut runtime,
                    root,
                    SB_VIEW,
                    &format!("Sidebar {pos_name} / hidden"),
                );

                // MID-ANIMATION: re-show, snap rendered width to SB_HALF, the
                // committed (and shadow) rect stays at the TARGET width.
                visible.set(true);
                runtime.layout(SB_VIEW);
                {
                    let arena_ref = runtime.arena();
                    let sb_ref = (arena_ref.get(root).expect("sidebar root present")
                        as &dyn ::std::any::Any)
                        .downcast_ref::<Sidebar<TestBox>>()
                        .expect("root is the Sidebar under test");
                    sb_ref.__p3_11_set_animated_width(SB_HALF);
                    let rendered = sb_ref.__p3_11_current_width();
                    assert!(
                        (rendered - SB_HALF).abs() <= TOLERANCE_PX,
                        "mid-animation premise broken: rendered width must be \
                         held at {SB_HALF} (got {rendered}); the corpus leg \
                         would be vacuous if it equalled the {SB_WIDTH} target",
                    );
                }
                runtime.layout(SB_VIEW);
                assert_parity(
                    &mut runtime,
                    root,
                    SB_VIEW,
                    &format!("Sidebar {pos_name} / MID-ANIMATION"),
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 2. SplitView — {H,V} × fraction × min-config (incl. over-subscription).
// ════════════════════════════════════════════════════════════════════════

const SV_VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};

struct SplitCase {
    name: &'static str,
    min_leading: f32,
    min_trailing: f32,
    fractions: [f32; 4],
}

const SV_H: [SplitCase; 3] = [
    SplitCase {
        name: "H/no-min",
        min_leading: 0.0,
        min_trailing: 0.0,
        fractions: [0.0, 0.3, 0.5, 1.0],
    },
    SplitCase {
        name: "H/both-min",
        min_leading: 120.0,
        min_trailing: 80.0,
        fractions: [0.0, 0.3, 0.5, 1.0],
    },
    SplitCase {
        name: "H/OVER-SUBSCRIBED(500,400)",
        min_leading: 500.0,
        min_trailing: 400.0,
        fractions: [0.0, 0.3, 0.5, 1.0],
    },
];

const SV_V: [SplitCase; 3] = [
    SplitCase {
        name: "V/no-min",
        min_leading: 0.0,
        min_trailing: 0.0,
        fractions: [0.0, 0.3, 0.5, 1.0],
    },
    SplitCase {
        name: "V/both-min",
        min_leading: 120.0,
        min_trailing: 80.0,
        fractions: [0.0, 0.3, 0.5, 1.0],
    },
    SplitCase {
        name: "V/OVER-SUBSCRIBED(400,300)",
        min_leading: 400.0,
        min_trailing: 300.0,
        fractions: [0.0, 0.3, 0.5, 1.0],
    },
];

#[test]
fn splitview_shadow_matches_live_orientation_fraction_minconfig() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut seed = 0xA415_0910_u64;
            for (orientation, cases) in [
                (Orientation::Horizontal, &SV_H),
                (Orientation::Vertical, &SV_V),
            ] {
                for case in cases.iter() {
                    seed += 1;
                    let frac = Signal::new(vec![case.fractions[0], 1.0 - (case.fractions[0])]);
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
                    let (root, _h) = runtime.insert_dyn_scoped(Box::new(sv));
                    runtime.set_root(root);
                    for fraction in case.fractions {
                        frac.set(vec![fraction, 1.0 - (fraction)]);
                        runtime.layout(SV_VIEW);
                        assert_parity(
                            &mut runtime,
                            root,
                            SV_VIEW,
                            &format!("SplitView {} frac {fraction}", case.name),
                        );
                    }
                }
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 3. DisclosureGroup — collapsed / MID-ANIMATION / expanded.
// ════════════════════════════════════════════════════════════════════════

const DG_VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const DG_BODY: f32 = 140.0;

#[test]
fn disclosure_group_shadow_matches_live_collapsed_midanim_expanded() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let expanded = Signal::new(false);
            let mut runtime = make_runtime(0xA415_0930);
            let dg = runtime.scope_run(|| {
                DisclosureGroup::new("Section", expanded).body(test_box(200.0, DG_BODY))
            });
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(dg));
            runtime.set_root(root);

            // collapsed: rendered_h = 0.
            runtime.layout(DG_VIEW);
            assert_parity(&mut runtime, root, DG_VIEW, "DisclosureGroup / collapsed");

            // MID-ANIMATION: snap to 50% of the measured intrinsic.
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref.get(root).expect("group root present")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root is the DisclosureGroup");
                dg_ref.__set_animation_progress_for_test(0.5);
            }
            runtime.layout(DG_VIEW);
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref.get(root).expect("group root present")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root is the DisclosureGroup");
                let cur = dg_ref.__current_height_for_test();
                assert!(
                    (cur - DG_BODY * 0.5).abs() <= TOLERANCE_PX,
                    "mid-animation premise broken: rendered height must be held \
                     at {} (got {cur}); the corpus leg would be vacuous if it \
                     equalled 0 or {DG_BODY}",
                    DG_BODY * 0.5,
                );
                // The re-homed measured_body_height (commit-walk write) is the
                // intrinsic — premise the mid-anim leg is pinning the ANIMATED
                // height, not the intrinsic.
                let measured = dg_ref.__measured_body_height_for_test();
                assert!(
                    (measured - DG_BODY).abs() <= TOLERANCE_PX,
                    "re-home premise broken: measured body height (commit-walk \
                     write) must be the intrinsic {DG_BODY} (got {measured})",
                );
            }
            assert_parity(
                &mut runtime,
                root,
                DG_VIEW,
                "DisclosureGroup / MID-ANIMATION (50%)",
            );

            // expanded (100%).
            {
                let arena_ref = runtime.arena();
                let dg_ref = (arena_ref.get(root).expect("group root present")
                    as &dyn ::std::any::Any)
                    .downcast_ref::<DisclosureGroup>()
                    .expect("root is the DisclosureGroup");
                dg_ref.__set_animation_progress_for_test(1.0);
            }
            runtime.layout(DG_VIEW);
            assert_parity(&mut runtime, root, DG_VIEW, "DisclosureGroup / expanded");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Negative controls (mutation resistance). Each corrupts ONE structural
// shadow style with a real production mutation (corrupt_shadow_style_for_test)
// applied AFTER a reconcile (which sources the style from taffy_style_contribution),
// then a bare shadow_solve_for_test is run so the corrupt style is not
// re-healed by another reconcile.
// ════════════════════════════════════════════════════════════════════════

fn shadow_after_bare_solve(runtime: &mut Runtime, viewport: Size) -> HashMap<WidgetId, Rect> {
    runtime.root_layout_for_test(viewport, openapp_widget::RootLayoutTestStep::Finish);
    runtime
        .shadow_absolute_rects_for_test()
        .into_iter()
        .collect()
}

#[test]
fn negative_control_swapped_split_region_inset_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let frac = Signal::new(vec![0.3, 1.0 - (0.3)]);
            let mut runtime = make_runtime(0xA415_0950);
            let sv = runtime.scope_run(|| {
                Splitter::new_boxed(vec![
                    (test_box(10.0, 10.0)).into_boxed_widget(),
                    (test_box(10.0, 10.0)).into_boxed_widget(),
                ])
                .orientation(Orientation::Horizontal)
                .sizes(frac)
            });
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(sv));
            runtime.set_root(root);
            runtime.layout(SV_VIEW);
            let kids = children_of(&runtime, root);
            let committed = committed_map(&runtime, root, &kids);
            let shadow = shadow_map(&mut runtime, SV_VIEW);
            assert!(
                parity_report(&committed, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: SplitView parity empty before corruption"
            );

            // Mis-place the LEADING region: shove its absolute inset to
            // x=600 + give it the trailing width — it no longer lands at
            // (0,0,240,600). A comparator that ignores the inset/size stays
            // empty (and fails this assertion).
            let lead = kids[0];
            let corrupt = taffy::Style {
                position: taffy::Position::Absolute,
                inset: taffy::Rect {
                    left: taffy::LengthPercentageAuto::length(600.0),
                    top: taffy::LengthPercentageAuto::length(0.0),
                    right: taffy::LengthPercentageAuto::auto(),
                    bottom: taffy::LengthPercentageAuto::auto(),
                },
                size: taffy::Size {
                    width: taffy::Dimension::length(200.0),
                    height: taffy::Dimension::length(SV_VIEW.height),
                },
                ..Default::default()
            };
            runtime.corrupt_shadow_style_for_test(lead, corrupt);
            let shadow2 = shadow_after_bare_solve(&mut runtime, SV_VIEW);
            let report = parity_report(&committed, &shadow2, TOLERANCE_PX);
            assert!(
                report.iter().any(|d| d.widget == lead.raw().get()),
                "comparator must detect (and localize) a mis-placed leading \
                 region; got:\n{report:#?}"
            );

            // Heal: a full reconcile re-stamps the genuine style from
            // SplitView::taffy_style_contribution → parity restored.
            let healed = shadow_map(&mut runtime, SV_VIEW);
            assert!(
                parity_report(&committed, &healed, TOLERANCE_PX).is_empty(),
                "reconcile (style re-stamp from taffy_style_contribution) must restore parity"
            );
        });
    });
}

#[test]
fn negative_control_sidebar_content_stretched_to_viewport_breaks_parity() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(false);
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let width = Signal::new(SB_WIDTH);
            let mut runtime = make_runtime(0xA415_0951);
            let sb = runtime.scope_run(|| {
                sidebar(test_box(50.0, 40.0))
                    .position(SidebarPosition::Leading)
                    .visible(visible)
                    .resizable_width(width)
                    .resizable_width_range(SB_MIN..=SB_MAX)
            });
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(sb));
            runtime.set_root(root);
            runtime.layout(SB_VIEW);
            let kids = children_of(&runtime, root);
            let committed = committed_map(&runtime, root, &kids);
            let shadow = shadow_map(&mut runtime, SB_VIEW);
            assert!(
                parity_report(&committed, &shadow, TOLERANCE_PX).is_empty(),
                "precondition: Sidebar parity empty before corruption"
            );

            // Stretch the content node to the FULL viewport width (drop the
            // target-width Length): the content overflows its committed
            // (240-wide) rect.
            let content = kids[0];
            let corrupt = taffy::Style {
                position: taffy::Position::Absolute,
                inset: taffy::Rect {
                    left: taffy::LengthPercentageAuto::length(0.0),
                    top: taffy::LengthPercentageAuto::length(0.0),
                    right: taffy::LengthPercentageAuto::auto(),
                    bottom: taffy::LengthPercentageAuto::auto(),
                },
                size: taffy::Size {
                    width: taffy::Dimension::length(SB_VIEW.width),
                    height: taffy::Dimension::length(SB_VIEW.height),
                },
                ..Default::default()
            };
            runtime.corrupt_shadow_style_for_test(content, corrupt);
            let shadow2 = shadow_after_bare_solve(&mut runtime, SB_VIEW);
            let report = parity_report(&committed, &shadow2, TOLERANCE_PX);
            assert!(
                report.iter().any(|d| d.widget == content.raw().get()),
                "comparator must detect (and localize) a content node \
                 stretched to viewport width; got:\n{report:#?}"
            );
        });
    });
}
