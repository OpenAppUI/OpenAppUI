//! public-widget-API AIRTIGHT — regression witness for container PADDING
//! finitization (`Container` / `Row` / `Column` / `GroupBox`).
//!
//! Same bug-class as the flex-gap finitize cluster
//! (`harden_p62_flex_gap_finitize`) and the layout-overlay margin/min/max
//! finitize (`insets_to_taffy_margin`): the container padding path stamped
//! `.padding()` / `.padding_start()` / `.padding_end()` insets onto Taffy RAW,
//! via `insets_to_taffy` (`openapp-widget/src/shadow.rs`) which — unlike its
//! sibling `insets_to_taffy_margin` — did NOT finitize. A `NaN` / `±Inf` /
//! large-negative padding therefore reached the connected solve: the solve
//! subtracts the padding to form the content box, so `NaN` padding →
//! `NaN` content box → `NaN` committed child rect (paint-nowhere, dead
//! hit-test), and a large-negative padding inflates the content box ABOVE
//! the border box (overflow / child origin driven backward off the box).
//!
//! Padding was the LONE container length finitized at NEITHER the builder nor
//! the stamp — gap (flex builders + arm), margin/min/max (overlay stamp), and
//! the grid tracks all floor. The fix routes every padding side through the
//! existing `finitize_length` at the `insets_to_taffy` stamp (the single
//! chokepoint both the `FlexContainer` and `FillContainer` arms funnel
//! through), so no non-finite / negative padding can reach the solve
//! regardless of which of the four widgets or which builder produced it.
//!
//! Every assertion reads a GENUINE downstream observable — a child's absolute
//! origin/size from `runtime.bounds_for_test_support()` after a REAL
//! `Runtime::layout(viewport)` — NOT a return value, NOT source text. The
//! harness mirrors `harden_p62_flex_gap_finitize::child_rects`.
//!
//! AP#18 revert-replay: reverting the `insets_to_taffy` finitize re-leaks a
//! non-finite child rect for every NaN/Inf case and a negative content box
//! (child origin above the border box) for the negative case — each assertion
//! fails on the unfixed stamp.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use crate::common::{on_main, test_box};
use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{column, container, group_box, row};

/// Lay `root` out on the production connected solve and return its direct
/// children's committed rects, in `children()` order. Must run under `on_main`.
fn child_rects(root: impl FnOnce() -> Box<dyn Widget>, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(41).unwrap()));
        let root = runtime.scope_run(root);
        let (root_id, _h) = runtime.insert_dyn_scoped(root);
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("padded root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        child_ids.iter().filter_map(|id| bounds.get(*id)).collect()
    })
}

fn assert_all_finite(rects: &[Rect], ctx: &str) {
    assert!(!rects.is_empty(), "{ctx}: expected committed child rects");
    for r in rects {
        assert!(
            r.origin.x.is_finite()
                && r.origin.y.is_finite()
                && r.size.width.is_finite()
                && r.size.height.is_finite(),
            "{ctx}: non-finite child rect leaked through the padded solve: {r:?}"
        );
    }
}

/// A child of a padded container can never be placed at a NEGATIVE offset
/// relative to the container's own origin, nor be sized negatively. A
/// large-negative padding inflates the content box above the border box; the
/// fix floors it to 0, so the child sits AT the (unpadded) origin, never
/// before it. We tolerate a tiny epsilon.
fn assert_non_negative_within(root_origin: (f32, f32), rects: &[Rect], ctx: &str) {
    for r in rects {
        assert!(
            r.origin.x >= root_origin.0 - 0.5 && r.origin.y >= root_origin.1 - 0.5,
            "{ctx}: child origin {:?} sits BEFORE the container origin {:?} \
             (negative padding inflated the content box above the border box)",
            r.origin,
            root_origin,
        );
        assert!(
            r.size.width >= 0.0 && r.size.height >= 0.0,
            "{ctx}: child got a negative size {:?}",
            r.size,
        );
    }
}

const VP: Size = Size {
    width: 300.0,
    height: 200.0,
};

fn nan_insets() -> Insets {
    Insets {
        top: f32::NAN,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    }
}

fn inf_insets() -> Insets {
    Insets {
        top: 0.0,
        right: f32::INFINITY,
        bottom: 0.0,
        left: f32::NEG_INFINITY,
    }
}

fn neg_insets() -> Insets {
    Insets {
        top: -500.0,
        right: -500.0,
        bottom: -500.0,
        left: -500.0,
    }
}

// ── Container.padding(Insets) ──────────────────────────────────────────

#[test]
fn container_padding_nan_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || Box::new(container().padding(nan_insets()).body(test_box(40.0, 20.0))),
            VP,
        );
        assert_all_finite(&rects, "container padding=NaN.top");
    });
}

#[test]
fn container_padding_inf_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || Box::new(container().padding(inf_insets()).body(test_box(40.0, 20.0))),
            VP,
        );
        assert_all_finite(&rects, "container padding=±Inf");
    });
}

#[test]
fn container_padding_negative_does_not_inflate_content_box() {
    on_main(|| {
        let rects = child_rects(
            || Box::new(container().padding(neg_insets()).body(test_box(40.0, 20.0))),
            VP,
        );
        assert_all_finite(&rects, "container padding=-500");
        // Root FillContainer sits at the viewport origin (0,0).
        assert_non_negative_within((0.0, 0.0), &rects, "container padding=-500");
    });
}

// ── Container.padding_start() / .padding_end() (logical stacking) ──────

#[test]
fn container_padding_start_inf_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    container()
                        .padding_start(f32::INFINITY)
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "container padding_start=+Inf");
    });
}

/// End/right-side witness. A NaN/Inf on the logical END inset lands on the
/// physical RIGHT edge, which does NOT move a left-anchored fixed-size child
/// at the viewport-PINNED root — so to expose the corruption we nest the
/// padded container as a NON-root node whose width the connected solve derives
/// from `child + left + right`. A raw NaN right inset therefore makes the
/// container's OWN committed width NaN; `child_rects` reads that container rect
/// (the outer column's direct child) and asserts it is finite.
#[test]
fn container_padding_end_nan_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column().child(container().padding_end(f32::NAN).body(test_box(40.0, 20.0))),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "nested container padding_end=NaN");
    });
}

/// Companion end-side witness with `+Inf` on the physical RIGHT inset of a
/// non-root container (belt-and-suspenders for the `.right` field of the
/// `insets_to_taffy` stamp — the unit test pins every side directly, this
/// proves it end-to-end through the real solve).
#[test]
fn container_padding_right_inf_yields_finite_bounds_when_nonroot() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column().child(
                        container()
                            .padding(Insets {
                                top: 0.0,
                                right: f32::INFINITY,
                                bottom: 0.0,
                                left: 0.0,
                            })
                            .body(test_box(40.0, 20.0)),
                    ),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "nested container padding.right=+Inf");
    });
}

#[test]
fn container_padding_start_negative_does_not_inflate_content_box() {
    on_main(|| {
        let rects = child_rects(
            || Box::new(container().padding_start(-500.0).body(test_box(40.0, 20.0))),
            VP,
        );
        assert_all_finite(&rects, "container padding_start=-500");
        assert_non_negative_within((0.0, 0.0), &rects, "container padding_start=-500");
    });
}

/// Stacking-preservation guard: a FINITE physical padding plus a FINITE
/// logical padding_start must still STACK additively (not be dropped /
/// last-writer-wins) after the finitize is added. left = 10 + 30 = 40.
#[test]
fn container_physical_plus_logical_padding_still_stacks() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    container()
                        .padding(Insets {
                            top: 0.0,
                            right: 0.0,
                            bottom: 0.0,
                            left: 10.0,
                        })
                        .padding_start(30.0)
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "container stacking");
        assert_eq!(rects.len(), 1, "container has one child");
        // LTR: start → left, so content-box left inset = 10 + 30 = 40.
        assert!(
            (rects[0].origin.x - 40.0).abs() < 0.5,
            "physical(10)+logical_start(30) must stack to 40, got x={}",
            rects[0].origin.x,
        );
    });
}

// ── Column.padding(Insets) ─────────────────────────────────────────────

#[test]
fn column_padding_nan_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .padding(nan_insets())
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column padding=NaN.top");
    });
}

#[test]
fn column_padding_inf_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .padding(inf_insets())
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column padding=±Inf");
    });
}

#[test]
fn column_padding_negative_does_not_inflate_content_box() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .padding(neg_insets())
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column padding=-500");
        assert_non_negative_within((0.0, 0.0), &rects, "column padding=-500");
    });
}

// ── Row.padding(Insets) ────────────────────────────────────────────────

#[test]
fn row_padding_nan_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .padding(nan_insets())
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "row padding=NaN.top");
    });
}

#[test]
fn row_padding_inf_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .padding(inf_insets())
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "row padding=±Inf");
    });
}

#[test]
fn row_padding_negative_does_not_inflate_content_box() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .padding(neg_insets())
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "row padding=-500");
        assert_non_negative_within((0.0, 0.0), &rects, "row padding=-500");
    });
}

// ── GroupBox.padding(Insets) ───────────────────────────────────────────

#[test]
fn group_box_padding_nan_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    group_box("G")
                        .padding(nan_insets())
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "group_box padding=NaN.top");
    });
}

#[test]
fn group_box_padding_inf_yields_finite_child_bounds() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    group_box("G")
                        .padding(inf_insets())
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "group_box padding=±Inf");
    });
}

#[test]
fn group_box_padding_negative_does_not_inflate_content_box() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    group_box("G")
                        .padding(neg_insets())
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "group_box padding=-500");
        assert_non_negative_within((0.0, 0.0), &rects, "group_box padding=-500");
    });
}
