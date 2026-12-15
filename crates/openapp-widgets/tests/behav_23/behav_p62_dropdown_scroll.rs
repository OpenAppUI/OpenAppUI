//! Phase 6.2 — Dropdown popup **scroll (v0.2)**: an over-tall option list is
//! clamped to a sane height and becomes vertically scrollable (wheel + thumb),
//! so the popup never paints the unreachable off-screen rows the v0.1 body did
//! (the deferred `dropdown-4` limitation, now lifted).
//!
//! Band-aid-immune BEHAVIORAL witnesses: every assertion reads a GENUINE
//! observable — the `MockPainter` op-stream (which rows actually paint, the
//! scrollbar thumb), the self-managed scroll offset, the `EventResult`, and the
//! bound `Signal` after a click — NEVER source text.
//!
//! AP#18 revert-replay: on the pre-feature body these FAIL — paint drew all 30
//! rows (no clamp/skip), `handle` had no `Scroll` arm (offset stays 0,
//! `Ignored`), and a post-"scroll" click hit option 0, not the scrolled row.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::space::Point;
use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::EventResult;
use openapp_widgets::DropdownBody;

use crate::common::{on_main, PaintCall};

/// The stock Small row (the Small row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

/// MAX_VISIBLE_ROWS (10) * `row_height()` + 8px inset — mirrors the production cap.
fn cap_h() -> f32 {
    10.0 * row_height() + 10.0
}

/// The offset that bottom-aligns row `index` in the 10-row viewport: its list
/// bottom `(index + 1) × row + 8` minus the viewport `10 × row + 8`. Was the
/// literal 384 (row 25) / 480 (row 29, the max) at 24 px rows (card `w3-24`).
fn bottom_aligned(index: f32) -> f32 {
    (index + 1.0 - 10.0) * row_height()
}

fn opts(n: usize) -> Vec<(usize, String)> {
    (0..n).map(|i| (i, format!("Option {i}"))).collect()
}

fn solve_layout<W: openapp_widget::Widget + 'static>(w: impl FnOnce() -> W, max: Size) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max,
    })
    .size(w)
}

type Harness = openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>;

/// Mount a `DropdownBody` of `n` options at its solved size (the window's
/// top-left) through the real runtime (w5-14a: the list's wheel is the
/// runtime's declared-viewport step). Returns the harness, the list's scroll
/// controller and the body rect.
fn mounted_body(
    n: usize,
    selected: Signal<usize>,
) -> (Harness, openapp_widget::ScrollController, Rect) {
    let size = solve_layout(
        || DropdownBody::new_for_test(opts(n), Signal::new(0usize)),
        Size {
            width: 200.0,
            height: 600.0,
        },
    );
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let h = openapp_widgets_testkit::mount_at(
        Size {
            width: 600.0,
            height: 800.0,
        },
        size,
        move || {
            let body = DropdownBody::new_for_test(opts(n), selected);
            *sink.borrow_mut() = Some(body.scroll_controller_for_test());
            body
        },
    );
    let scroll = slot.borrow_mut().take().expect("the body was built");
    (
        h,
        scroll,
        Rect {
            origin: Point::new(0.0, 0.0),
            size,
        },
    )
}

/// w5-14c — the thumb is the list's declared Indicator bar, painted by the
/// runtime (the body paints none), so a thumb witness mounts the body and
/// records the runtime's WHOLE frame.
fn mounted_frame(n: usize) -> common::MockPainter {
    let (mut h, _, _) = mounted_body(n, Signal::new(0usize));
    let mut mock = common::MockPainter::new();
    openapp_widgets_testkit::paint_frame_into(&mut h, &mut mock);
    mock
}

/// One wheel notch over the list, through the real dispatcher.
fn wheel_at(h: &mut Harness, delta_y: f32) -> EventResult {
    openapp_widgets_testkit::wheel(h, Point::new(100.0, 100.0), 0.0, delta_y)
}

/// Count of ROW-LABEL paragraphs a paint pass emitted — the leading-column
/// `DrawParagraph`s (`origin.x` at the row's leading inset). Excludes the
/// selected row's trailing checkmark glyph (a TRAILING-column paragraph), so
/// these row-visibility counts stay about labels regardless of which row is
/// selected.
fn paragraph_count(mock: &common::MockPainter, bounds: Rect) -> usize {
    let mid_x = bounds.origin.x + bounds.size.width * 0.5;
    mock.calls
        .iter()
        .filter(|c| matches!(c, PaintCall::DrawParagraph { origin, .. } if origin.x < mid_x))
        .count()
}

#[test]
fn tall_list_clamps_height_and_skips_offscreen_rows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 30 rows = 728px of content, in a 600px-tall window → clamp to the
            // 10-row cap (248), NOT the full window and NOT the full content.
            let body_build = || DropdownBody::new_for_test(opts(30), Signal::new(0usize));
            let mut body = body_build();
            // Keep this explicit geometry owner across preparation, state changes and
            // paints.
            let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
            let size = solve_layout(body_build,
                Size {
                    width: 200.0,
                    height: 600.0,
                },
            );
            assert!(
                (size.height - cap_h()).abs() < 0.5,
                "an over-tall list must clamp to the {}px cap, got {size:?}",
                cap_h()
            );
            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size,
            };
            geometry.prepare(&mut body, bounds);
            let mock = geometry.paint_into_mock(&body);
            let drawn = paragraph_count(&mock, bounds);
            // RED on v0.1: it drew all 30 labels (off-screen overdraw).
            assert!(
                drawn <= 12,
                "off-screen rows must be skipped — only the ~10 visible should paint, drew {drawn}/30"
            );
            assert!(
                drawn >= 9,
                "the visible window (~10 rows) must still paint, drew {drawn}"
            );
            // A thin scrollbar thumb (FillRrect, width 3) appears only on overflow.
            // w5-14c — the thumb is the list's declared Indicator bar, painted by
            // the runtime: read it off the mounted body's whole frame.
            let mock = mounted_frame(30);
            let has_thumb = mock.calls.iter().any(|c| {
                matches!(c, PaintCall::FillRrect { rect, .. } if (rect.size.width - 3.0).abs() < 0.1)
            });
            assert!(has_thumb, "a scrollbar thumb must paint when the list overflows");
        });
    });
}

#[test]
fn short_list_fits_with_no_thumb_and_paints_every_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let body_build = || DropdownBody::new_for_test(opts(3), Signal::new(0usize));
            let mut body = body_build();
            // Keep this explicit geometry owner across preparation, state changes and
            // paints.
            let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
            let size = solve_layout(body_build,
                Size {
                    width: 200.0,
                    height: 600.0,
                },
            );
            // 3 rows (3 × row + 10 px; was 80 px at 24 px rows) < cap → the body is exactly its content height.
            assert!(
                (size.height - (3.0 * row_height() + 10.0)).abs() < 0.5,
                "a short list sizes to its content (3 × row + 10 px), got {size:?}"
            );
            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size,
            };
            geometry.prepare(&mut body, bounds);
            let mock = geometry.paint_into_mock(&body);
            assert_eq!(
                paragraph_count(&mock, bounds),
                3,
                "all 3 rows' labels paint when they fit"
            );
            let mock = mounted_frame(3);
            let has_thumb = mock.calls.iter().any(|c| {
                matches!(c, PaintCall::FillRrect { rect, .. } if (rect.size.width - 3.0).abs() < 0.1)
            });
            assert!(!has_thumb, "no scrollbar thumb when the list fits");
        });
    });
}

#[test]
fn wheel_scroll_advances_the_offset_clamped() {
    on_main(|| {
        // w5-14a: the wheel is the runtime's declared-viewport step — the body
        // is mounted and the wheel dispatched.
        let (mut h, scroll, _) = mounted_body(30, Signal::new(0usize));
        // RED on v0.1: no Scroll arm → Ignored, offset stays 0.
        assert_eq!(wheel_at(&mut h, 100.0), EventResult::Handled);
        assert!(
            (scroll.offset_signal().peek().y - 100.0).abs() < 0.5,
            "scrolling down 100 advances the offset to 100, got {}",
            scroll.offset_signal().peek().y
        );
        // Over-scroll clamps to max = content(728) - viewport(248) = 480.
        assert_eq!(wheel_at(&mut h, 100000.0), EventResult::Handled);
        assert!(
            (scroll.offset_signal().peek().y - bottom_aligned(29.0)).abs() < 0.5,
            "offset clamps to content-viewport ({}), got {}",
            bottom_aligned(29.0),
            scroll.offset_signal().peek().y
        );
        // Scrolling a list that fits is left Ignored (does not eat the wheel).
        let (mut small, _, _) = mounted_body(3, Signal::new(0usize));
        assert_eq!(wheel_at(&mut small, 50.0), EventResult::Ignored);
    });
}

#[test]
fn click_after_scroll_selects_the_scrolled_row() {
    on_main(|| {
        let selected = Signal::new(0usize);
        let (mut h, _, bounds) = mounted_body(30, selected.clone());
        // Scroll down EXACTLY 4 rows (96px): option 4 moves to the top slot.
        let _ = wheel_at(&mut h, 4.0 * row_height());
        // Click the TOP visible row (y ≈ inset + half a row) → option 4.
        let r = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(50.0, bounds.origin.y + 4.0 + row_height() * 0.5);
            let h: &mut Harness = __w606_input_0;
            let at: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let r = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            r
        };
        assert_eq!(
            r,
            EventResult::Handled,
            "a click on a visible row selects it"
        );
        // RED on v0.1: with no scroll, the top row is still option 0.
        assert_eq!(
            selected.peek(),
            4,
            "after scrolling 4 rows, the top visible row is option 4 — the \
             screen-space hit-test must map the click to the scrolled option"
        );
    });
}

#[test]
fn opens_scrolled_to_the_selected_option() {
    on_main(|| {
        // A fresh popup body with option 25 already selected: its FIRST frame
        // must show row 25 (the popup opens showing the current selection, not
        // the top). w7-15b — the highlight is the declaration's `follow`,
        // revealed by the engine at the body's first commit, so the body is
        // MOUNTED.
        let (h, scroll, _) = mounted_body(30, Signal::new(25usize));
        let _ = h;
        // Inset-respecting bottom-align: 25*24 + 24 + 8 - 248 = 384.
        assert!(
            (scroll.offset_signal().peek().y - bottom_aligned(25.0)).abs() < 0.5,
            "opening with option 25 selected scrolls it into view (offset {}), got {}",
            bottom_aligned(25.0),
            scroll.offset_signal().peek().y
        );
    });
}

#[test]
fn selecting_option_zero_opens_flush_at_top() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Option 0 selected (the default) must NOT trigger a spurious scroll —
            // it is already at the top. Guards the existing top-open behavior.
            let body_build = || DropdownBody::new_for_test(opts(30), Signal::new(0usize));
            let mut body = body_build();
            // Keep this explicit geometry owner across preparation, state changes and
            // paints.
            let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
            let size = solve_layout(
                body_build,
                Size {
                    width: 200.0,
                    height: 600.0,
                },
            );
            geometry.prepare(
                &mut body,
                Rect {
                    origin: Point::new(0.0, 0.0),
                    size,
                },
            );
            geometry.paint_into_mock(&body);
            assert!(
                body.scroll_offset_for_test() < 0.5,
                "option 0 selected → opens flush at the top (offset 0), got {}",
                body.scroll_offset_for_test()
            );
        });
    });
}

#[test]
fn wheel_stays_free_after_scroll_to_selected() {
    on_main(|| {
        // After opening scrolled-to-selected (offset 384), the wheel must
        // scroll freely — the follow reveals a CHANGED rect only (w7-15b; was
        // the last_scrolled_sel guard), it does not re-snap on every commit.
        let (mut h, scroll, _) = mounted_body(30, Signal::new(25usize));
        assert!((scroll.offset_signal().peek().y - bottom_aligned(25.0)).abs() < 0.5);
        // Wheel up by 200; the next frames must
        // NOT snap back to the selected row's offset.
        let _ = wheel_at(&mut h, -200.0);
        assert!((scroll.offset_signal().peek().y - (bottom_aligned(25.0) - 200.0)).abs() < 0.5);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            (scroll.offset_signal().peek().y - (bottom_aligned(25.0) - 200.0)).abs() < 0.5,
            "scroll-to-selected must not re-snap after a wheel scroll, got {}",
            scroll.offset_signal().peek().y
        );
    });
}
