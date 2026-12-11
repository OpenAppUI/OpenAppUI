//! §3.9 ScrollArea / ScrollController — **offset-clamp invariant suite**
//! (robustness / breadth; all-GREEN).
//!
//! Stage-2 of the ARCHITECTURE §3 test-hardening pass. These tests are
//! NOT RED gap-pins (those live on `arch-s3-test-hardening`, PR #14);
//! this file is comprehensive coverage of the `ScrollController` offset
//! math — the deterministic, arithmetically-isolated core that backs
//! every scroll route (`scroll_by`, `scroll_to`, `scroll_to_top`,
//! `scroll_to_bottom`, `ensure_visible`).
//!
//! # What it pins
//!
//! The clamp invariant `offset ∈ [0, max(0, content - viewport)]` per
//! axis (the `clamp_offset` helper at `src/scroll.rs:191` and the
//! field-level rustdoc on `ScrollController::offset_signal`), under:
//!
//! - Concrete edge cases (boundary, overflow, negative, degenerate
//!   content == viewport, content < viewport).
//! - Random `(content, viewport, offset, delta/target)` tuples
//!   (proptest) — last-write-wins, idempotence, monotonicity-in-sign.
//!
//! # Mutation value
//!
//! Drops/swaps in `clamp_offset` (remove `.max(0.0)`, swap the clamp
//! bounds, drop a `.clamp`) would survive the pre-existing
//! single-example tests but are killed here by the per-axis random
//! sweep + the degenerate-content cases.
//!
//! # Why these are direct-method tests (no `ScrollArea` widget)
//!
//! `ScrollController` is the canonical entry point for all imperative
//! scroll math and is fully public. PR #14 covers *entry-point parity*
//! (controller-vs-widget); this file covers *math correctness within*
//! the controller — orthogonal layers.

#![forbid(unsafe_code)]

use openapp_geo::space::{Content, Point as SpacePoint};
use openapp_geo::Size;
type Point = SpacePoint<Content>;
use openapp_signals::SignalScope;
use openapp_widgets::ScrollController;
use proptest::prelude::*;
use proptest::test_runner::Config;

// ─── Singleton worker thread (mirrors tests/scroll_methods.rs) ─────────
//
// `openapp-signals` enforces single-threaded access via a process-global
// `OnceLock<ThreadId>`. Every test body — including the proptest runner
// loop — runs on ONE shared worker thread so the OnceLock capture is
// stable regardless of test ordering.

/// Run `body` on the singleton worker thread; propagate panics.
use openapp_widgets_testkit::on_main;

/// Run `body` inside a fresh signal scope with a freshly-constructed
/// controller, on the shared worker thread.
fn with_controller<F: FnOnce(&ScrollController) + Send + 'static>(body: F) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let c = ScrollController::new();
            body(&c);
        });
    });
}

/// Reference clamp — duplicated here intentionally as an *independent*
/// oracle (NOT a call into the production `clamp_offset`, which is
/// private). Property tests compare production behaviour against this.
fn ref_max_offset(content: f32, viewport: f32) -> f32 {
    (content - viewport).max(0.0)
}

// ───────────────────────── Concrete edge cases ────────────────────────

#[test]
fn scroll_to_exactly_at_max_stays_at_max() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 1000.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 200.0,
            height: 300.0,
        });
        // max = (800, 700).
        c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(800.0, 700.0));
        assert_eq!(c.offset_signal().get(), Point::new(800.0, 700.0));
    });
}

#[test]
fn scroll_to_one_past_max_clamps_to_max() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 1000.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 200.0,
            height: 300.0,
        });
        c.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(800.001, 700.001),
        );
        let o = c.offset_signal().get();
        assert!(
            (o.x - 800.0).abs() < 1e-3,
            "x must clamp to max=800, got {}",
            o.x
        );
        assert!(
            (o.y - 700.0).abs() < 1e-3,
            "y must clamp to max=700, got {}",
            o.y
        );
    });
}

#[test]
fn content_equals_viewport_pins_offset_to_zero() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 500.0,
            height: 500.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 500.0,
            height: 500.0,
        });
        // max = 0 on both axes → any target clamps to 0.
        c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(100.0, 100.0));
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
        c.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(50.0, 50.0));
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
        c.scroll_to_bottom();
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
    });
}

#[test]
fn content_smaller_than_viewport_pins_offset_to_zero() {
    with_controller(|c| {
        // Content strictly SMALLER than the viewport → max = 0 (the
        // `.max(0.0)` floor, NOT a negative max). No scroll possible.
        c.set_content_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 800.0,
            height: 600.0,
        });
        c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(999.0, 999.0));
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
        c.scroll_to_bottom();
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
        c.ensure_visible(openapp_geo::space::Rect::new(0.0, 50.0, 10.0, 10.0));
        let o = c.offset_signal().get();
        assert!(
            o.x >= 0.0 && o.y >= 0.0,
            "offset must stay non-negative, got {o:?}"
        );
        assert_eq!(o, Point::new(0.0, 0.0));
    });
}

#[test]
fn scroll_by_negative_from_origin_clamps_to_zero_not_negative() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 1000.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 100.0,
        });
        // Already at origin; subtract → must floor at 0, never negative.
        c.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(-500.0, -500.0));
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
    });
}

#[test]
fn scroll_by_is_cumulative_and_clamped_each_step() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 100.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 200.0,
        });
        // max_y = 800. Three +300 steps should saturate, not wrap.
        for _ in 0..3 {
            c.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 300.0));
        }
        assert_eq!(c.offset_signal().get().y, 800.0);
        // Now back off by one viewport.
        c.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, -200.0));
        assert_eq!(c.offset_signal().get().y, 600.0);
    });
}

#[test]
fn scroll_to_bottom_then_top_are_exact_endpoints() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 640.0,
            height: 2000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 640.0,
            height: 480.0,
        });
        c.scroll_to_bottom();
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 1520.0));
        c.scroll_to_top();
        assert_eq!(c.offset_signal().get(), Point::new(0.0, 0.0));
    });
}

#[test]
fn ensure_visible_below_viewport_aligns_bottom_edge() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 100.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 200.0,
        });
        // A rect at y=500 height=50 is below the current [0,200) window.
        // ensure_visible aligns its bottom (550) to the viewport bottom:
        // offset.y = 550 - 200 = 350.
        c.ensure_visible(openapp_geo::space::Rect::new(0.0, 500.0, 10.0, 50.0));
        assert_eq!(c.offset_signal().get().y, 350.0);
    });
}

#[test]
fn ensure_visible_already_visible_is_noop() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 100.0,
            height: 1000.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 200.0,
        });
        c.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 100.0));
        // Rect [120,140) lies fully inside the [100,300) window → no move.
        c.ensure_visible(openapp_geo::space::Rect::new(0.0, 120.0, 10.0, 20.0));
        assert_eq!(c.offset_signal().get().y, 100.0);
    });
}

#[test]
fn ensure_visible_clamps_when_target_exceeds_content() {
    with_controller(|c| {
        c.set_content_size_for_test(Size {
            width: 100.0,
            height: 300.0,
        });
        c.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 200.0,
        });
        // Rect bottom 1000 would demand offset.y = 800, but max is 100.
        c.ensure_visible(openapp_geo::space::Rect::new(0.0, 950.0, 10.0, 50.0));
        assert_eq!(c.offset_signal().get().y, 100.0);
    });
}

// ─────────────────────────── Property tests ───────────────────────────

/// Generate a plausible (content, viewport) pair plus a target point.
/// Sizes are non-negative finite; targets may be negative / huge so the
/// clamp is actually exercised at both ends.
fn finite_dim() -> impl Strategy<Value = f32> {
    0.0f32..5000.0
}
fn signed_target() -> impl Strategy<Value = f32> {
    -10_000.0f32..10_000.0
}

#[test]
fn prop_scroll_to_lands_inside_clamp_window() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    finite_dim(),
                    finite_dim(),
                    finite_dim(),
                    finite_dim(),
                    signed_target(),
                    signed_target(),
                ),
                |(cw, ch, vw, vh, tx, ty)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let c = ScrollController::new();
                        c.set_content_size_for_test(Size {
                            width: cw,
                            height: ch,
                        });
                        c.set_viewport_size_for_test(Size {
                            width: vw,
                            height: vh,
                        });
                        c.scroll_to(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(tx, ty),
                        );
                        let o = c.offset_signal().get();
                        let max_x = ref_max_offset(cw, vw);
                        let max_y = ref_max_offset(ch, vh);
                        prop_assert!(
                            o.x >= 0.0 && o.x <= max_x + 1e-3,
                            "x={} out of [0,{}] for content_w={cw} viewport_w={vw}",
                            o.x,
                            max_x
                        );
                        prop_assert!(
                            o.y >= 0.0 && o.y <= max_y + 1e-3,
                            "y={} out of [0,{}] for content_h={ch} viewport_h={vh}",
                            o.y,
                            max_y
                        );
                        // Exact clamp value (independent oracle).
                        prop_assert!((o.x - tx.clamp(0.0, max_x)).abs() < 1e-3);
                        prop_assert!((o.y - ty.clamp(0.0, max_y)).abs() < 1e-3);
                        Ok(())
                    })
                },
            )
            .expect("prop_scroll_to_lands_inside_clamp_window failed");
    });
}

#[test]
fn prop_scroll_by_accumulates_then_clamps() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    1.0f32..5000.0,
                    1.0f32..5000.0,
                    signed_target(),
                    signed_target(),
                ),
                |(ch, vh, d1, d2)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let c = ScrollController::new();
                        c.set_content_size_for_test(Size {
                            width: 100.0,
                            height: ch,
                        });
                        c.set_viewport_size_for_test(Size {
                            width: 100.0,
                            height: vh,
                        });
                        let max_y = ref_max_offset(ch, vh);
                        c.scroll_by(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, d1),
                        );
                        c.scroll_by(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, d2),
                        );
                        let o = c.offset_signal().get();
                        prop_assert!(
                            o.y >= -1e-3 && o.y <= max_y + 1e-3,
                            "y={} out of [0,{}] after two scroll_by",
                            o.y,
                            max_y
                        );
                        // The accumulated, clamped result equals applying
                        // both deltas to the running clamped value.
                        let step1 = d1.clamp(0.0, max_y);
                        let expected = (step1 + d2).clamp(0.0, max_y);
                        prop_assert!(
                            (o.y - expected).abs() < 1e-3,
                            "cumulative clamp mismatch: got {} expected {}",
                            o.y,
                            expected
                        );
                        Ok(())
                    })
                },
            )
            .expect("prop_scroll_by_accumulates_then_clamps failed");
    });
}

#[test]
fn prop_scroll_to_is_idempotent_and_last_write_wins() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 200,
            ..Config::default()
        });
        runner
            .run(
                &(finite_dim(), finite_dim(), signed_target(), signed_target()),
                |(ch, vh, first, second)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let c = ScrollController::new();
                        c.set_content_size_for_test(Size {
                            width: 100.0,
                            height: ch,
                        });
                        c.set_viewport_size_for_test(Size {
                            width: 100.0,
                            height: vh,
                        });
                        // Last-write-wins: the final position equals the
                        // clamp of `second`, irrespective of `first`.
                        c.scroll_to(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                                0.0, first,
                            ),
                        );
                        c.scroll_to(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                                0.0, second,
                            ),
                        );
                        let once = c.offset_signal().get().y;
                        // Idempotence: scrolling to the same target again
                        // does not move it.
                        c.scroll_to(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                                0.0, second,
                            ),
                        );
                        let twice = c.offset_signal().get().y;
                        prop_assert!((once - twice).abs() < 1e-4, "scroll_to not idempotent");
                        let max_y = ref_max_offset(ch, vh);
                        prop_assert!((once - second.clamp(0.0, max_y)).abs() < 1e-3);
                        Ok(())
                    })
                },
            )
            .expect("prop_scroll_to_is_idempotent_and_last_write_wins failed");
    });
}

#[test]
fn prop_scroll_to_bottom_equals_max_offset() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 200,
            ..Config::default()
        });
        runner
            .run(&(finite_dim(), finite_dim()), |(ch, vh)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let c = ScrollController::new();
                    c.set_content_size_for_test(Size {
                        width: 100.0,
                        height: ch,
                    });
                    c.set_viewport_size_for_test(Size {
                        width: 100.0,
                        height: vh,
                    });
                    c.scroll_to_bottom();
                    let o = c.offset_signal().get();
                    // scroll_to_bottom forces x=0 and y=max(0, content-vp).
                    prop_assert_eq!(o.x, 0.0);
                    prop_assert!((o.y - ref_max_offset(ch, vh)).abs() < 1e-3);
                    Ok(())
                })
            })
            .expect("prop_scroll_to_bottom_equals_max_offset failed");
    });
}

#[test]
fn prop_ensure_visible_keeps_rect_inside_viewport_when_feasible() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    200.0f32..4000.0, // content_h
                    50.0f32..400.0,   // viewport_h
                    0.0f32..4000.0,   // rect.y
                    1.0f32..200.0,    // rect.h
                ),
                |(ch, vh, ry, rh)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let c = ScrollController::new();
                        c.set_content_size_for_test(Size {
                            width: 100.0,
                            height: ch,
                        });
                        c.set_viewport_size_for_test(Size {
                            width: 100.0,
                            height: vh,
                        });
                        c.ensure_visible(openapp_geo::space::Rect::new(0.0, ry, 10.0, rh));
                        let o = c.offset_signal().get();
                        let max_y = ref_max_offset(ch, vh);
                        // Offset stays in the clamp window regardless.
                        prop_assert!(o.y >= -1e-3 && o.y <= max_y + 1e-3);
                        // When the rect FITS in the viewport AND lies
                        // within scrollable content, it must end up fully
                        // visible (top >= offset, bottom <= offset+vh).
                        if rh <= vh && ry + rh <= ch {
                            let top_ok = ry >= o.y - 1e-2;
                            let bot_ok = ry + rh <= o.y + vh + 1e-2;
                            prop_assert!(
                                top_ok && bot_ok,
                                "rect [{},{}) not inside viewport [{},{}) (max_y={})",
                                ry,
                                ry + rh,
                                o.y,
                                o.y + vh,
                                max_y
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("prop_ensure_visible_keeps_rect_inside_viewport_when_feasible failed");
    });
}
