//! **public-widget-API airtight — Wave 3 COVERAGE (ScrollController offset
//! clamp invariants).**
//!
//! `scroll_methods` pins fixed-input samples of `scroll_by` / `scroll_to` /
//! `scroll_to_bottom`. This file locks the CLAMP CONTRACT the field rustdoc
//! promises ("always non-negative and within `[0, content_size −
//! viewport_size]` after any controller method runs") as INVARIANTS over
//! arbitrary inputs, and drives the two dynamics the fixed samples never
//! exercise:
//!
//! - **Bounds-containment (property).** For any finite content / viewport /
//!   target, after `scroll_to` the offset lands in `[0, max(0, content −
//!   viewport)]` on BOTH axes and is finite.
//! - **Content SHRINK re-clamp.** After the content shrinks below the parked
//!   offset, the next controller method (`scroll_by(ZERO)` — the standard
//!   "re-settle" call) must pull the offset back inside the new (smaller)
//!   range, never leave it stranded past content-end.
//! - **Content GROWTH follow-tail (`scroll_to_bottom`).** `scroll_to_bottom`
//!   always pins `offset.y == max(0, content − viewport)` — after the content
//!   grows, a re-issued `scroll_to_bottom` re-pins to the NEW bottom (the
//!   stick-to-bottom primitive the `ScrollArea::stick_to_bottom` follow-tail
//!   is built on).
//! - **Degenerate viewport ≥ content.** When the viewport is at least the
//!   content, the only in-range offset is `0` — every method clamps to origin.
//!
//! Observables are the PUBLIC `controller.offset.peek()` value after a real
//! controller call — never a source string. `ScrollController::new` mints
//! `SharedDisposableSignal` cells whose ctor asserts the main thread, so every
//! body runs under `on_main` + a `SignalScope` (the `scroll_methods` pattern).
//!
//! The clamp math (`clamp_offset`) is pure `f32` compute; the property bodies
//! are miri-viable in isolation, the `Signal` scaffolding is not.
#![forbid(unsafe_code)]

use openapp_geo::space::{Content, Point as SpacePoint};
use openapp_geo::Size;
type Point = SpacePoint<Content>;
use openapp_signals::SignalScope;
use openapp_widgets::ScrollController;
use proptest::prelude::*;
use proptest::test_runner::Config;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn max_offset(content: f32, viewport: f32) -> f32 {
    (content - viewport).max(0.0)
}

fn assert_in_range(off: Point, content: Size, viewport: Size, note: &str) {
    let mx = max_offset(content.width, viewport.width);
    let my = max_offset(content.height, viewport.height);
    assert!(
        off.x.is_finite() && off.y.is_finite(),
        "{note}: non-finite offset {off:?}"
    );
    assert!(
        off.x >= -0.001 && off.x <= mx + 0.001,
        "{note}: offset.x {} outside [0, {}] (content.w {}, vp.w {})",
        off.x,
        mx,
        content.width,
        viewport.width
    );
    assert!(
        off.y >= -0.001 && off.y <= my + 0.001,
        "{note}: offset.y {} outside [0, {}] (content.h {}, vp.h {})",
        off.y,
        my,
        content.height,
        viewport.height
    );
}

// ── Property: scroll_to always clamps into range for finite inputs ──────

#[test]
fn prop_scroll_to_always_in_range() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 512,
            ..Config::default()
        });
        runner
            .run(
                &(
                    0.0f32..5000.0, // content w
                    0.0f32..5000.0, // content h
                    1.0f32..2000.0, // viewport w
                    1.0f32..2000.0, // viewport h
                    -1e4f32..1e4,   // target x (incl negative + past-end)
                    -1e4f32..1e4,   // target y
                ),
                |(cw, ch, vw, vh, tx, ty)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let c = ScrollController::new();
                        let content = Size {
                            width: cw,
                            height: ch,
                        };
                        let viewport = Size {
                            width: vw,
                            height: vh,
                        };
                        c.set_content_size_for_test(content);
                        c.set_viewport_size_for_test(viewport);
                        c.scroll_to(
                            openapp_geo::space::Point::<openapp_geo::space::Content>::new(tx, ty),
                        );
                        let off = c.offset_signal().peek();
                        assert_in_range(off, content, viewport, "scroll_to");
                        Ok(())
                    })
                },
            )
            .expect("scroll_to bounds-containment property holds");
    });
}

// ── Property: repeated scroll_by accumulation never escapes range ───────

#[test]
fn prop_scroll_by_accumulation_stays_in_range() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    100.0f32..3000.0,
                    100.0f32..3000.0,
                    1.0f32..1000.0,
                    1.0f32..1000.0,
                    prop::collection::vec((-500.0f32..500.0, -500.0f32..500.0), 1..12),
                ),
                |(cw, ch, vw, vh, deltas)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let c = ScrollController::new();
                        let content = Size {
                            width: cw,
                            height: ch,
                        };
                        let viewport = Size {
                            width: vw,
                            height: vh,
                        };
                        c.set_content_size_for_test(content);
                        c.set_viewport_size_for_test(viewport);
                        for (dx, dy) in deltas {
                            c.scroll_by(
                                openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                                    dx, dy,
                                ),
                            );
                            // The invariant must hold after EVERY step, not just
                            // the last — a mid-sequence escape would corrupt the
                            // next accumulation base.
                            assert_in_range(
                                c.offset_signal().peek(),
                                content,
                                viewport,
                                "scroll_by step",
                            );
                        }
                        Ok(())
                    })
                },
            )
            .expect("scroll_by accumulation bounds-containment property holds");
    });
}

// ── Content SHRINK re-clamp ─────────────────────────────────────────────

#[test]
fn content_shrink_reclamps_parked_offset() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let c = ScrollController::new();
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };
            c.set_viewport_size_for_test(viewport);
            // Tall content, park at the bottom (offset.y = 5000 − 600 = 4400).
            let tall = Size {
                width: 800.0,
                height: 5000.0,
            };
            c.set_content_size_for_test(tall);
            c.scroll_to_bottom();
            assert!(
                (c.offset_signal().peek().y - 4400.0).abs() < 0.5,
                "expected parked at y=4400, got {}",
                c.offset_signal().peek().y
            );

            // Content shrinks well below the parked offset.
            let short = Size {
                width: 800.0,
                height: 1000.0,
            };
            c.set_content_size_for_test(short);
            // The next controller call re-settles: a ZERO scroll_by re-clamps
            // the stranded offset into the new [0, 400] range.
            c.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::ZERO);
            assert_in_range(
                c.offset_signal().peek(),
                short,
                viewport,
                "post-shrink re-settle",
            );
            assert!(
                (c.offset_signal().peek().y - 400.0).abs() < 0.5,
                "after shrink the parked-at-bottom offset must re-clamp to the \
                 new max 400, got {}",
                c.offset_signal().peek().y
            );
        });
    });
}

// ── Content GROWTH follow-tail (scroll_to_bottom re-pins) ───────────────

#[test]
fn scroll_to_bottom_repins_after_content_growth() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let c = ScrollController::new();
            let viewport = Size {
                width: 400.0,
                height: 300.0,
            };
            c.set_viewport_size_for_test(viewport);

            let content1 = Size {
                width: 400.0,
                height: 900.0,
            };
            c.set_content_size_for_test(content1);
            c.scroll_to_bottom();
            assert!(
                (c.offset_signal().peek().y - 600.0).abs() < 0.5,
                "bottom of 900px content in 300px vp is y=600, got {}",
                c.offset_signal().peek().y
            );

            // Content grows (a new item appended). Re-issuing scroll_to_bottom
            // pins to the NEW bottom — the follow-tail primitive.
            let content2 = Size {
                width: 400.0,
                height: 1500.0,
            };
            c.set_content_size_for_test(content2);
            c.scroll_to_bottom();
            assert_eq!(
                c.offset_signal().peek().y,
                max_offset(1500.0, 300.0),
                "scroll_to_bottom must re-pin to the new content bottom (1200)"
            );
            // scroll_to_bottom also resets x to 0 (documented).
            assert_eq!(
                c.offset_signal().peek().x,
                0.0,
                "scroll_to_bottom resets x to 0"
            );
        });
    });
}

// ── Property: scroll_to_bottom always pins to exactly max_offset.y ──────

#[test]
fn prop_scroll_to_bottom_pins_to_max_y() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(&(0.0f32..8000.0, 1.0f32..2000.0), |(ch, vh)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let c = ScrollController::new();
                    let content = Size {
                        width: 500.0,
                        height: ch,
                    };
                    let viewport = Size {
                        width: 500.0,
                        height: vh,
                    };
                    c.set_content_size_for_test(content);
                    c.set_viewport_size_for_test(viewport);
                    c.scroll_to_bottom();
                    let off = c.offset_signal().peek();
                    prop_assert_eq!(off.x, 0.0);
                    prop_assert_eq!(off.y, max_offset(ch, vh));
                    prop_assert!(off.y.is_finite());
                    Ok(())
                })
            })
            .expect("scroll_to_bottom pin-to-max property holds");
    });
}

// ── Degenerate: viewport ≥ content ⇒ every method clamps to origin ──────

#[test]
fn viewport_larger_than_content_clamps_to_origin() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let c = ScrollController::new();
            // Viewport strictly larger than content on both axes.
            c.set_content_size_for_test(Size {
                width: 200.0,
                height: 150.0,
            });
            c.set_viewport_size_for_test(Size {
                width: 800.0,
                height: 600.0,
            });
            // Any attempt to scroll away from origin is pinned to (0,0).
            c.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(999.0, 999.0),
            );
            assert_eq!(
                c.offset_signal().peek(),
                Point::ZERO,
                "scroll_to over-content pinned to origin"
            );
            c.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::new(50.0, 50.0));
            assert_eq!(
                c.offset_signal().peek(),
                Point::ZERO,
                "scroll_by over-content pinned to origin"
            );
            c.scroll_to_bottom();
            assert_eq!(
                c.offset_signal().peek(),
                Point::ZERO,
                "scroll_to_bottom over-content pinned to origin"
            );
        });
    });
}
