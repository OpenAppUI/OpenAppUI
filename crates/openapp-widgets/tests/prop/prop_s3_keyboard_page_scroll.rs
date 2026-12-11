//! §3.9 ScrollArea — **keyboard page-scroll navigation suite**
//! (robustness / breadth; all-GREEN).
//!
//! Pins the viewport keys a ScrollArea declares (`ScrollViewport::keyboard()`,
//! w7-15b — the engine applies them when the focused descendant leaves the
//! key `Ignored`):
//!
//! - PageDown → offset += viewport_h, clamped to [0, max].
//! - PageUp   → offset -= viewport_h, clamped to [0, max].
//! - Home     → offset = 0.
//! - End      → offset = max_offset_y = (content - viewport).max(0).
//! - Arrow keys (and others) → Ignored, offset unchanged (AC #7: the
//!   focused child consumes arrows).
//!
//! # How the area is primed
//!
//! A `viewport`-sized ScrollArea over a focused leaf is mounted through the
//! real runtime (`common::mount_keyed_scroll_area`: the declaration commits
//! the extents), the start offset is set, and each key goes through the real
//! dispatcher (`common::key_down`).
//!
//! # Mutation value
//!
//! Sign swaps / wrong page deltas / a dropped clamp in the engine's key
//! arm are killed by the random (content, viewport, offset) sweep plus the
//! saturation edge cases (PageUp at top, PageDown at bottom).

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::Key;
use openapp_widget::EventResult;
use openapp_widgets::ScrollController;
use proptest::prelude::*;
use proptest::test_runner::Config;

use crate::common;
use common::on_main;

/// A mounted area `bounds` tall over `content_h` of content, settled, the
/// offset at `start_offset_y`.
struct Primed {
    h: openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    controller: ScrollController,
}
impl Primed {
    fn controller(&self) -> &ScrollController {
        &self.controller
    }
}

fn primed_area(bounds: Rect, content_h: f32, start_offset_y: f32) -> Primed {
    let (mut h, controller) = common::mount_keyed_scroll_area(
        bounds.size,
        Size {
            width: bounds.size.width,
            height: content_h,
        },
    );
    controller.scroll_to(openapp_geo::space::Point::new(0.0, start_offset_y));
    h.tick_until_idle();
    Primed { h, controller }
}

/// One key through the real dispatcher.
fn dispatch_key(area: &mut Primed, key: &Key) -> EventResult {
    common::key_down(&mut area.h, key.clone())
}

// ───────────────────────── Concrete edge cases ────────────────────────

#[test]
fn home_jumps_to_top_from_mid_scroll() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 250.0);
        let mut area = primed_area(bounds, 2000.0, 900.0);
        let r = dispatch_key(&mut area, &Key::Home);
        assert!(matches!(r, EventResult::Handled));
        assert_eq!(area.controller().offset_signal().get().y, 0.0);
    });
}

#[test]
fn end_jumps_to_max_offset() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 250.0);
        let mut area = primed_area(bounds, 2000.0, 0.0);
        let r = dispatch_key(&mut area, &Key::End);
        assert!(matches!(r, EventResult::Handled));
        assert_eq!(area.controller().offset_signal().get().y, 2000.0 - 250.0);
    });
}

#[test]
fn pageup_at_top_saturates_at_zero() {
    on_main(|| {
        {
            let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 250.0);
            let mut area = primed_area(bounds, 2000.0, 0.0);
            let r = dispatch_key(&mut area, &Key::PageUp);
            assert!(matches!(r, EventResult::Handled));
            // Was at 0; PageUp subtracts a viewport → clamps back to 0.
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        }
    });
}

#[test]
fn pagedown_at_bottom_saturates_at_max() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 250.0);
        let max_y = 2000.0 - 250.0;
        let mut area = primed_area(bounds, 2000.0, max_y);
        let r = dispatch_key(&mut area, &Key::PageDown);
        assert!(matches!(r, EventResult::Handled));
        assert_eq!(area.controller().offset_signal().get().y, max_y);
    });
}

#[test]
fn arrowdown_is_ignored_and_leaves_offset_unchanged() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 250.0);
        let mut area = primed_area(bounds, 2000.0, 300.0);
        let r = dispatch_key(&mut area, &Key::ArrowDown);
        assert!(matches!(r, EventResult::Ignored));
        assert_eq!(area.controller().offset_signal().get().y, 300.0);
        let r2 = dispatch_key(&mut area, &Key::ArrowUp);
        assert!(matches!(r2, EventResult::Ignored));
        assert_eq!(area.controller().offset_signal().get().y, 300.0);
    });
}

#[test]
fn home_and_end_are_noops_when_content_fits_viewport() {
    on_main(|| {
        {
            // content == viewport → max = 0 → every nav key clamps to 0.
            let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 250.0);
            let mut area = primed_area(bounds, 250.0, 0.0);
            dispatch_key(&mut area, &Key::End);
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
            dispatch_key(&mut area, &Key::PageDown);
            assert_eq!(area.controller().offset_signal().get().y, 0.0);
        }
    });
}

// ─────────────────────────── Property tests ───────────────────────────

#[test]
fn prop_page_keys_match_clamped_viewport_delta() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 256,
            ..Config::default()
        });
        runner
            .run(
                &(
                    50.0f32..400.0,                       // viewport_h
                    400.0f32..6000.0,                     // content_h
                    0.0f32..1.0,                          // start frac of max
                    prop::sample::select(vec![0u8, 1u8]), // 0=PageDown 1=PageUp
                ),
                |(vh, ch, frac, which)| {
                    let max_y = (ch - vh).max(0.0);
                    let start = frac * max_y;
                    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, vh);
                    let mut area = primed_area(bounds, ch, start);
                    let key = if which == 0 {
                        Key::PageDown
                    } else {
                        Key::PageUp
                    };
                    let r = dispatch_key(&mut area, &key);
                    prop_assert!(matches!(r, EventResult::Handled));
                    let got = area.controller().offset_signal().get().y;
                    let expected = if which == 0 {
                        (start + vh).clamp(0.0, max_y)
                    } else {
                        (start - vh).clamp(0.0, max_y)
                    };
                    prop_assert!(
                        (got - expected).abs() < 1e-2,
                        "key={:?} start={} got={} expected={} (vh={vh} ch={ch} max={max_y})",
                        key,
                        start,
                        got,
                        expected
                    );
                    prop_assert!(got >= -1e-3 && got <= max_y + 1e-3, "offset out of range");
                    Ok(())
                },
            )
            .expect("prop_page_keys_match_clamped_viewport_delta failed");
    });
}

#[test]
fn prop_home_always_zero_end_always_max() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 200,
            ..Config::default()
        });
        runner
            .run(
                &(50.0f32..400.0, 50.0f32..6000.0, 0.0f32..1.0),
                |(vh, ch, frac)| {
                    let max_y = (ch - vh).max(0.0);
                    let start = frac * max_y;
                    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, vh);

                    let mut area = primed_area(bounds, ch, start);
                    dispatch_key(&mut area, &Key::Home);
                    prop_assert_eq!(area.controller().offset_signal().get().y, 0.0);

                    let mut area2 = primed_area(bounds, ch, start);
                    dispatch_key(&mut area2, &Key::End);
                    prop_assert!(
                        (area2.controller().offset_signal().get().y - max_y).abs() < 1e-2,
                        "End must land on max_y={}, got {}",
                        max_y,
                        area2.controller().offset_signal().get().y
                    );
                    Ok(())
                },
            )
            .expect("prop_home_always_zero_end_always_max failed");
    });
}

#[test]
fn prop_non_nav_keys_never_move_offset() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 150,
            ..Config::default()
        });
        // A spread of keys that must NOT be bound by ScrollArea.
        let keys = vec![
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::Enter,
            Key::Escape,
            Key::Space,
        ];
        runner
            .run(
                &(
                    50.0f32..400.0,
                    400.0f32..6000.0,
                    0.0f32..1.0,
                    prop::sample::select(keys),
                ),
                |(vh, ch, frac, key)| {
                    let max_y = (ch - vh).max(0.0);
                    let start = frac * max_y;
                    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, vh);
                    let mut area = primed_area(bounds, ch, start);
                    let before = area.controller().offset_signal().get().y;
                    let r = dispatch_key(&mut area, &key);
                    prop_assert!(
                        matches!(r, EventResult::Ignored),
                        "key {:?} should be Ignored",
                        key
                    );
                    prop_assert_eq!(area.controller().offset_signal().get().y, before);
                    Ok(())
                },
            )
            .expect("prop_non_nav_keys_never_move_offset failed");
    });
}
