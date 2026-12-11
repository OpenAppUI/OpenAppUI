//! §3.9 ScrollArea — **scrollbar thumb-geometry invariant suite**
//! (robustness / breadth; all-GREEN).
//!
//! Drives the PRODUCTION overlay-paint path (the first-class arena method
//! `Widget::paint_over_children` → `paint_scrollbar` →
//! `scrollbar_geometry`) and observes the *actual* track + thumb
//! rectangles via a recording `Painter` that captures `fill_rrect` ops.
//! This is airtight to the public surface: we never re-implement or
//! reach the private `scrollbar_geometry` fn — we read back what
//! production drew.
//!
//! # hscroll-D1 (§3.9) arena-path migration
//!
//! Under the unified arena model the scrollbar overlay moved OUT of
//! `ScrollArea::paint`'s body (which now only caches bounds + commits the
//! viewport size) and INTO the first-class `Widget::paint_over_children`
//! method that the runtime's `paint_subtree` recursion invokes (inside its
//! `widget::scroll_overlay` span) after the
//! viewport body + the (clipped/translated) child recursion. The capture
//! helper therefore reproduces the production two-call sequence
//! (`paint()` then `paint_over_children()`); see `paint_capture_rrects`.
//!
//! # Invariants pinned (src/scroll.rs:641-689)
//!
//! - Thumb height = `clamp((viewport/content)*track, 24, track)`.
//! - Thumb width == track width == SCROLLBAR_WIDTH (12px); thumb x ==
//!   track x (right-edge strip).
//! - Thumb stays inside the track: `track.y <= thumb.y` and
//!   `thumb.y + thumb.h <= track.y + track.h` (+ε).
//! - Thumb position is MONOTONE non-decreasing in offset.
//! - Offset 0 → thumb pinned to track top; offset max → thumb pinned to
//!   track bottom (within rounding).
//! - No scrollbar painted when content <= viewport (no-overflow gate).
//!
//! # Mutation value
//!
//! A dropped clamp / swapped min-max / wrong ratio denominator in
//! `scrollbar_geometry` changes the captured thumb rect and is killed by
//! the exact-formula proptest + the top/bottom pin assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Rect, Size};
use openapp_paint::{Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollArea, ScrollController};
use proptest::prelude::*;
use proptest::test_runner::Config;

const SCROLLBAR_WIDTH: f32 = 12.0;
const THUMB_MIN_HEIGHT: f32 = 24.0;

// ─── Singleton worker thread ───────────────────────────────────────────

fn on_main<F: FnOnce() + Send + 'static>(body: F) {
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(body))
}

// ─── Recording painter — captures fill_rrect (track + thumb) ───────────

struct RRectRecorder {
    rrects: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
}
impl RRectRecorder {
    fn new() -> Self {
        Self { rrects: Vec::new() }
    }
}
impl openapp_paint::PainterSealForTest for RRectRecorder {}
impl Painter for RRectRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.rrects.push(rect);
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &openapp_paint::Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

/// Fixed-size leaf so the ScrollArea's content_size is deterministic.
struct FixedSize {
    size: Size,
}
impl Renderable for FixedSize {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedSize {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedSize"
    }
}

/// A ScrollArea `build` makes, MOUNTED — scoped — as the root of its own
/// runtime.
///
/// w5-14c — the thumb is the declared viewport's bar, painted by the runtime in
/// the area's after-children slot (no widget `paint_over_children` paints it),
/// and a declaration exists only for a mounted node, so the fixture mounts the
/// area.
struct Mounted {
    rt: std::cell::RefCell<Runtime>,
    controller: ScrollController,
}

fn mounted(build: impl FnOnce() -> ScrollArea<FixedSize>) -> Mounted {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(9400);
    let raw = NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).expect("non-zero");
    let mut rt = Runtime::new(openapp_platform::WindowId::from_raw(raw));
    let area = rt.scope_run(build);
    let controller = area.controller().clone();
    let (id, _) = rt.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    rt.set_root(id);
    Mounted {
        rt: std::cell::RefCell::new(rt),
        controller,
    }
}

/// Lay the area out at `bounds` after setting its offset, paint the runtime's
/// WHOLE frame, and return every captured rounded-rect (track then thumb, when
/// the bar is drawn) in `bounds`' frame (the runtime lays its root out at the
/// window origin; the rects shift by `bounds.origin`). The bar's mount flash is
/// open, so it is visible immediately. `content_h` is the `FixedSize` child's
/// height, which the runtime commits as the content extent.
fn paint_capture_rrects(
    area: &Mounted,
    bounds: Rect,
    content_h: f32,
    offset_y: f32,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let mut rt = area.rt.borrow_mut();
    rt.layout(bounds.size);
    let mut painter = RRectRecorder::new();
    rt.paint(&mut painter);
    assert!(
        (area.controller.content_size_signal().get().height - content_h).abs() < 1e-3,
        "fixture: the committed content extent is the child's height"
    );
    area.controller
        .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, offset_y));
    let mut painter = RRectRecorder::new();
    rt.mark_window_paint_dirty_for_test();
    rt.paint(&mut painter);
    painter
        .rrects
        .into_iter()
        .map(|r| {
            openapp_geo::space::Rect::new(
                r.origin.x + bounds.origin.x,
                r.origin.y + bounds.origin.y,
                r.size.width,
                r.size.height,
            )
        })
        .collect()
}

/// Expected thumb height per the documented formula.
fn expected_thumb_height(viewport_h: f32, content_h: f32, track_h: f32) -> f32 {
    let raw = if content_h > 0.0 {
        (viewport_h / content_h) * track_h
    } else {
        track_h
    };
    raw.max(THUMB_MIN_HEIGHT).min(track_h)
}

// ───────────────────────── Concrete edge cases ────────────────────────

#[test]
fn no_scrollbar_drawn_when_content_fits_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let area = mounted(|| {
                scroll_area(FixedSize {
                    size: Size {
                        width: 200.0,
                        height: 100.0,
                    },
                })
            });
            let bounds = Rect::new(0.0, 0.0, 200.0, 100.0);
            // content == viewport → no overflow → no track/thumb drawn.
            let rrects = paint_capture_rrects(&area, bounds, 100.0, 0.0);
            assert!(
                rrects.is_empty(),
                "no scrollbar should be painted when content <= viewport, got {} rrects",
                rrects.len()
            );
        });
    });
}

#[test]
fn track_is_right_edge_full_height_strip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let area = mounted(|| {
                scroll_area(FixedSize {
                    size: Size {
                        width: 200.0,
                        height: 2000.0,
                    },
                })
            });
            let bounds = Rect::new(10.0, 20.0, 200.0, 100.0);
            let rrects = paint_capture_rrects(&area, bounds, 2000.0, 0.0);
            assert!(
                rrects.len() >= 2,
                "expected track + thumb, got {}",
                rrects.len()
            );
            let track = rrects[0];
            assert!(
                (track.size.width - SCROLLBAR_WIDTH).abs() < 1e-3,
                "track width"
            );
            assert!(
                (track.size.height - bounds.size.height).abs() < 1e-3,
                "track height"
            );
            assert!(
                (track.origin.x - (bounds.origin.x + bounds.size.width - SCROLLBAR_WIDTH)).abs()
                    < 1e-3,
                "track right-aligned"
            );
            assert!(
                (track.origin.y - bounds.origin.y).abs() < 1e-3,
                "track top == bounds top"
            );
        });
    });
}

#[test]
fn thumb_min_height_floor_for_very_long_content() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let area = mounted(|| {
                scroll_area(FixedSize {
                    size: Size {
                        width: 200.0,
                        height: 100_000.0,
                    },
                })
            });
            let bounds = Rect::new(0.0, 0.0, 200.0, 100.0);
            // (100/100000)*100 = 0.1 → clamps up to the 24px floor.
            let rrects = paint_capture_rrects(&area, bounds, 100_000.0, 0.0);
            let thumb = rrects[1];
            assert!(
                (thumb.size.height - THUMB_MIN_HEIGHT).abs() < 1e-2,
                "thumb must floor at {THUMB_MIN_HEIGHT}px, got {}",
                thumb.size.height
            );
        });
    });
}

#[test]
fn thumb_pins_to_track_top_at_offset_zero_and_bottom_at_max() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let area = mounted(|| scroll_area(FixedSize {
                size: Size {
                    width: 200.0,
                    height: 1000.0,
                },
            }));
            let bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
            let max_y = 1000.0 - 200.0;

            let top = paint_capture_rrects(&area, bounds, 1000.0, 0.0);
            let (track_top, thumb_top) = (top[0], top[1]);
            assert!(
                (thumb_top.origin.y - track_top.origin.y).abs() < 1e-2,
                "at offset 0 thumb top must equal track top"
            );

            let bot = paint_capture_rrects(&area, bounds, 1000.0, max_y);
            let (track_bot, thumb_bot) = (bot[0], bot[1]);
            let thumb_bottom = thumb_bot.origin.y + thumb_bot.size.height;
            let track_bottom = track_bot.origin.y + track_bot.size.height;
            assert!(
                (thumb_bottom - track_bottom).abs() < 1e-2,
                "at offset max thumb bottom ({thumb_bottom}) must equal track bottom ({track_bottom})"
            );
        });
    });
}

// ─────────────────────────── Property tests ───────────────────────────

#[test]
fn prop_thumb_height_matches_documented_formula() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 200,
            ..Config::default()
        });
        runner
            .run(
                &(
                    50.0f32..600.0,    // viewport_h (== bounds.h)
                    601.0f32..20000.0, // content_h (always > viewport → scrollable)
                ),
                |(vh, ch)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let area = mounted(|| {
                            scroll_area(FixedSize {
                                size: Size {
                                    width: 200.0,
                                    height: ch,
                                },
                            })
                        });
                        let bounds = Rect::new(0.0, 0.0, 200.0, vh);
                        let rrects = paint_capture_rrects(&area, bounds, ch, 0.0);
                        prop_assert!(rrects.len() >= 2, "expected track+thumb");
                        let track = rrects[0];
                        let thumb = rrects[1];
                        let expected = expected_thumb_height(vh, ch, track.size.height);
                        prop_assert!(
                            (thumb.size.height - expected).abs() < 1e-2,
                            "thumb_h={} expected={} (vh={vh} ch={ch} track_h={})",
                            thumb.size.height,
                            expected,
                            track.size.height
                        );
                        // Structural: width + x match the track strip.
                        prop_assert!((thumb.size.width - track.size.width).abs() < 1e-3);
                        prop_assert!((thumb.origin.x - track.origin.x).abs() < 1e-3);
                        // Thumb height never exceeds track, never below floor.
                        prop_assert!(thumb.size.height <= track.size.height + 1e-2);
                        prop_assert!(thumb.size.height >= THUMB_MIN_HEIGHT - 1e-2);
                        Ok(())
                    })
                },
            )
            .expect("prop_thumb_height_matches_documented_formula failed");
    });
}

#[test]
fn prop_thumb_stays_inside_track_for_all_offsets() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    50.0f32..400.0,   // viewport_h
                    401.0f32..8000.0, // content_h
                    0.0f32..1.0,      // offset fraction of max
                ),
                |(vh, ch, frac)| {
                    let scope = SignalScope::new();
                    scope.run(|| {
                        let max_y = (ch - vh).max(0.0);
                        let offset = frac * max_y;
                        let area = mounted(|| {
                            scroll_area(FixedSize {
                                size: Size {
                                    width: 200.0,
                                    height: ch,
                                },
                            })
                        });
                        let bounds = Rect::new(0.0, 0.0, 200.0, vh);
                        let rrects = paint_capture_rrects(&area, bounds, ch, offset);
                        let track = rrects[0];
                        let thumb = rrects[1];
                        let track_top = track.origin.y;
                        let track_bottom = track.origin.y + track.size.height;
                        let thumb_top = thumb.origin.y;
                        let thumb_bottom = thumb.origin.y + thumb.size.height;
                        prop_assert!(
                            thumb_top >= track_top - 1e-2,
                            "thumb top {} < track top {}",
                            thumb_top,
                            track_top
                        );
                        prop_assert!(
                            thumb_bottom <= track_bottom + 1e-2,
                            "thumb bottom {} > track bottom {}",
                            thumb_bottom,
                            track_bottom
                        );
                        Ok(())
                    })
                },
            )
            .expect("prop_thumb_stays_inside_track_for_all_offsets failed");
    });
}

#[test]
fn prop_thumb_position_monotone_in_offset() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 150,
            ..Config::default()
        });
        runner
            .run(&(50.0f32..400.0, 1000.0f32..8000.0), |(vh, ch)| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let max_y = ch - vh;
                    let area = mounted(|| {
                        scroll_area(FixedSize {
                            size: Size {
                                width: 200.0,
                                height: ch,
                            },
                        })
                    });
                    let bounds = Rect::new(0.0, 0.0, 200.0, vh);
                    // Sample a monotone increasing sequence of offsets;
                    // thumb_y must be non-decreasing throughout.
                    let mut prev_thumb_y = f32::NEG_INFINITY;
                    for i in 0..=10 {
                        let off = (i as f32 / 10.0) * max_y;
                        let rrects = paint_capture_rrects(&area, bounds, ch, off);
                        let thumb_y = rrects[1].origin.y;
                        prop_assert!(
                            thumb_y >= prev_thumb_y - 1e-2,
                            "thumb_y regressed: {} < {} at offset {}",
                            thumb_y,
                            prev_thumb_y,
                            off
                        );
                        prev_thumb_y = thumb_y;
                    }
                    Ok(())
                })
            })
            .expect("prop_thumb_position_monotone_in_offset failed");
    });
}
