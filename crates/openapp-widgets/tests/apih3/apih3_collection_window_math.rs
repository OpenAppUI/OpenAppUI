//! **public-widget-API airtight — Wave 3 COVERAGE (`VirtualList::row_at` ⟷
//! paint-window round-trip).** (proptest target #14.)
//!
//! `behav_fix58_virtual_list_row_at_floor` pins the `oy.max(0.0)` floor for a
//! negative offset; this file pins the FULL hit ⟷ paint round-trip as a
//! property over arbitrary geometry. (The sibling
//! `apih3_table_view_window_boundaries` owns the `TableView` window-bounds
//! property #12 — this file deliberately does NOT re-pin that.)
//!
//! `row_at(y)` returns exactly the row whose PAINTED rect contains `y` — paint
//! maps content row `i` to window-local `[i·h − oy, (i+1)·h − oy)` (default
//! cached bounds origin `(0,0)`, `oy = offset.y.max(0)`), so the inverse floors
//! `(y + oy)/h`. The two must agree:
//!
//! - **Containment (Some).** When `row_at(y) = Some(r)`, `r < len` AND row
//!   `r`'s painted rect actually CONTAINS `y`. The containment test recomputes
//!   the paint rect from the paint formula (`i·h − oy`), independent of the
//!   `row_at` inverse, so it is a genuine round-trip, not a tautological restate.
//! - **Exhaustion (None).** `row_at(y) = None` iff `y` maps above the first row
//!   or past the last (`floor((y+oy)/h) >= len`).
//! - **Totality.** Pathological geometry (`±Inf` / huge offset, `NaN` query)
//!   never panics.
//!
//! Observables are the PUBLIC `row_at` return value, never a source string.
//! The math is pure `f32`→`usize` arithmetic (miri-viable in isolation); the
//! `Signal`/`ScrollController` scaffolding is not, so it runs under the normal
//! harness (routed through `on_main`, which serializes the `openapp-signals`
//! runtime onto the single worker thread).
//!
//! **Card `w6-05a` re-point.** `VirtualList::row_at` is retired (the runtime
//! resolves the row under the pointer through the list's item host). The
//! witnesses below read `VirtualList::item_at_for_test` — the SAME keys and
//! geometry the list declares at mount — wherever their prose says `row_at`.

#![forbid(unsafe_code)]

use openapp_model::VecModel;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::{virtual_list, ScrollController};
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A zero-ink leaf row (these witnesses assert window math, not ink).
struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// `row_height` strategy: `[2, 500]` plus the `1.0` floor. Bounded ≥ 2 so a
/// single row spans ≥ 2 logical px — comfortably above the `f32` granularity
/// at the magnitudes below (`|y|,|oy| ≤ 1e4` ⇒ granularity ≈ 1e-3), keeping the
/// containment assertion meaningful rather than fp-ambiguous.
fn row_h_strat() -> impl Strategy<Value = f32> {
    prop_oneof![Just(1.0f32), Just(2.0f32), 2.0f32..500.0]
}

#[test]
fn prop_virtual_list_row_at_hits_the_row_whose_painted_rect_contains_y() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 384,
            ..Config::default()
        });
        runner
            .run(
                &(
                    0usize..2_000,
                    row_h_strat(),
                    // Scroll offset — finite, includes negatives (floored to 0
                    // by paint + row_at) and 0.
                    prop_oneof![Just(0.0f32), -1e4f32..1e4],
                    // Query y — finite, spans above/inside/below the content.
                    -1e4f32..1e4,
                ),
                |(len, h, off, y)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let model: VecModel<usize> = (0..len).collect::<Vec<_>>().into();
                        let ctrl = ScrollController::new();
                        let mut vl = virtual_list(model, |_v: &usize, _| Leaf)
                            .row_height(h)
                            .scroll(ctrl.clone());
                        let _geo = common::prepare_widget_geometry(
                            &mut vl,
                            openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0),
                        );
                        ctrl.offset_for_test_set(openapp_geo::space::Point::<
                            openapp_geo::space::Content,
                        >::new(0.0, off)); // w7-15c R2 test door: window math over pathological offsets — deliberately past the extents

                        // `row_height` is clamped to `>= 1.0` by the setter — the
                        // effective height paint + row_at use.
                        let rh = h.max(1.0);
                        let oy = off.max(0.0); // paint + row_at both floor oy at 0
                        let got = vl.item_at_for_test(y);

                        match got {
                            Some(r) => {
                                prop_assert!(
                                    r < len,
                                    "row_at resolved {r} but the model has only {len} rows"
                                );
                                // The PAINTED rect of row `r` (window-local, the
                                // default cached bounds origin is (0,0)):
                                //   top = r·rh − oy ; bot = (r+1)·rh − oy
                                let top = (r as f32) * rh - oy;
                                let bot = top + rh;
                                // Tolerance << rh (rh >= 1) at these magnitudes.
                                let tol = 0.05_f32;
                                prop_assert!(
                                    y + tol >= top && y - tol < bot,
                                    "row_at({y}) = {r}, but that row's painted rect \
                                     [{top}, {bot}) does not contain {y} \
                                     (len={len} rh={rh} oy={oy})"
                                );
                            }
                            None => {
                                // `None` ⟺ y maps above the first row (widget-local
                                // y < 0, i.e. y < bounds.origin.y = 0) OR past the
                                // last row.
                                let content_y = y + oy;
                                let above = y < 0.0 || content_y < 0.0;
                                let row_ix = (content_y / rh) as usize;
                                let past = row_ix >= len;
                                prop_assert!(
                                    above || past,
                                    "row_at({y}) = None but y is neither above the \
                                     first row nor past the last (len={len} rh={rh} \
                                     oy={oy} content_y={content_y} row_ix={row_ix})"
                                );
                            }
                        }
                        Ok(())
                    })
                },
            )
            .expect("VirtualList row_at ⟷ paint-window round-trip holds");
    });
}

/// Totality guard: pathological offsets / heights (`±Inf`, huge, `NaN` query)
/// must not PANIC `row_at`. Containment is undefined at these magnitudes, so
/// this arm only pins no-panic + a coarse `Option` sanity (a huge past-content
/// offset windows nothing).
#[test]
fn virtual_list_row_at_is_total_over_pathological_geometry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model: VecModel<usize> = (0..50usize).collect::<Vec<_>>().into();
            let ctrl = ScrollController::new();
            let mut vl = virtual_list(model, |_v: &usize, _| Leaf)
                .row_height(24.0)
                .scroll(ctrl.clone());
            let _geo = common::prepare_widget_geometry(
                &mut vl,
                openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0),
            );

            // A query far past the content resolves to None (no phantom row).
            assert_eq!(
                vl.item_at_for_test(1.0e30),
                None,
                "a y past the content has no row"
            );
            // Extreme + non-finite offsets: no panic, and a huge offset windows
            // nothing under a normal query.
            ctrl.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 1.0e30),
            ); // w7-15c R2 test door: window math over pathological offsets — deliberately past the extents
            assert_eq!(
                vl.item_at_for_test(10.0),
                None,
                "an offset far past content leaves no row under a normal query"
            );
            ctrl.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                    // w7-15c R2 test door: window math over pathological offsets — deliberately past the extents
                    0.0,
                    f32::INFINITY,
                ),
            );
            let _ = vl.item_at_for_test(10.0); // must not panic
            ctrl.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                    // w7-15c R2 test door: window math over pathological offsets — deliberately past the extents
                    0.0,
                    f32::NEG_INFINITY,
                ),
            );
            let _ = vl.item_at_for_test(10.0); // floored at 0 → treated as offset 0, no panic
                                               // A NaN query must not panic (NaN comparisons are false; `NaN as
                                               // usize` saturates to 0 — total, if degenerate).
            ctrl.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 0.0),
            ); // w7-15c R2 test door: window math over pathological offsets — deliberately past the extents
            let _ = vl.item_at_for_test(f32::NAN);
        });
    });
}
