//! Phase 6.2 — Combobox results-list **scroll + highlight-into-view (v0.2)**.
//!
//! `Combobox` already caps the list at `max_results` (default 10), so the
//! common case is unchanged. This lifts the residual overflow: a custom-large
//! `max_results` (or a short window) now clamps + scrolls instead of painting
//! unreachable off-screen rows, AND keyboard navigation keeps the highlighted
//! row in view.
//!
//! Band-aid-immune BEHAVIORAL witnesses: the `MockPainter` op-stream (which
//! rows paint, the thumb), the self-managed offset, the `EventResult`, and the
//! bound text after a click. AP#18 revert-replay: on the pre-feature body these
//! FAIL — it painted all rows, had no `Scroll` arm, and never moved the offset
//! to follow the keyboard highlight.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::space::Point;
use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::SignalScope;
use openapp_widget::EventResult;
use openapp_widgets::ComboboxBody;

use crate::common::{on_main, PaintCall};

/// The stock Small row (the Small row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

fn cap_h() -> f32 {
    10.0 * row_height() + 10.0
}

/// The offset that bottom-aligns row `index` in the 10-row viewport: its list
/// bottom `(index + 1) × row + 8` minus the viewport `10 × row + 8`. Was the
/// literal 384 (row 25) / 480 (row 29, the max) at 24 px rows (card `w3-24`).
fn bottom_aligned(index: f32) -> f32 {
    (index + 1.0 - 10.0) * row_height()
}

fn labels(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Item {i}")).collect()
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

/// Mount a `ComboboxBody` of `n` results (showing up to `max`) at its solved
/// size (the window's top-left) through the real runtime (w5-14a: the list's
/// wheel is the runtime's declared-viewport step). Returns the harness, the
/// list's scroll controller, the bound text and the body rect.
fn mounted_body(
    n: usize,
    max: usize,
) -> (
    Harness,
    openapp_widget::ScrollController,
    openapp_signals::ReadSignal<String>,
    Rect,
) {
    let size = solve_layout(
        || ComboboxBody::new_for_test(labels(n), max),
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
            let body = ComboboxBody::new_for_test(labels(n), max);
            *sink.borrow_mut() = Some((
                body.scroll_controller_for_test(),
                body.text_signal_for_test(),
            ));
            body
        },
    );
    let (scroll, text) = slot.borrow_mut().take().expect("the body was built");
    (
        h,
        scroll,
        text,
        Rect {
            origin: Point::new(0.0, 0.0),
            size,
        },
    )
}

/// Run `f` on the MOUNTED body (a test hook on the widget the runtime owns).
fn with_body(h: &Harness, f: impl FnOnce(&ComboboxBody<String>)) {
    let rt = openapp_widgets_testkit::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    f(
        rt.find(openapp_platform::query::Query::of::<ComboboxBody<String>>().in_subtree(root))
            .first()
            .and_then(|id| arena.get(*id))
            .and_then(|widget| {
                (widget as &dyn std::any::Any).downcast_ref::<ComboboxBody<String>>()
            })
            .expect("the body is mounted"),
    );
}

/// One wheel notch over the list, through the real dispatcher.
fn wheel_at(h: &mut Harness, delta_y: f32) -> EventResult {
    openapp_widgets_testkit::wheel(h, Point::new(100.0, 100.0), 0.0, delta_y)
}

fn paragraph_count(mock: &common::MockPainter) -> usize {
    mock.calls
        .iter()
        .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
        .count()
}

fn has_thumb(mock: &common::MockPainter) -> bool {
    mock.calls.iter().any(
        |c| matches!(c, PaintCall::FillRrect { rect, .. } if (rect.size.width - 3.0).abs() < 0.1),
    )
}

/// w5-14c — the thumb is the list's declared Indicator bar, painted by the
/// runtime (the body paints none), so a thumb witness mounts the body and
/// records the runtime's WHOLE frame.
fn mounted_frame(n: usize, max: usize) -> common::MockPainter {
    let (mut h, _, _, _) = mounted_body(n, max);
    let mut mock = common::MockPainter::new();
    openapp_widgets_testkit::paint_frame_into(&mut h, &mut mock);
    mock
}

#[test]
fn long_results_clamp_and_skip_offscreen_rows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // max_results 30 + 30 matches = 728px content in a 600px window →
            // clamp to the 10-row cap and scroll.
            let body_build = || ComboboxBody::new_for_test(labels(30), 30);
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
            assert!(
                (size.height - cap_h()).abs() < 0.5,
                "a long results list clamps to the {}px cap, got {size:?}",
                cap_h()
            );
            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size,
            };
            geometry.prepare(&mut body, bounds);
            let mock = geometry.paint_into_mock(&body);
            let drawn = paragraph_count(&mock);
            assert!(
                (9..=12).contains(&drawn),
                "only the ~10 visible rows paint (off-screen skipped), drew {drawn}/30"
            );
            assert!(
                has_thumb(&mounted_frame(30, 30)),
                "a thumb paints when results overflow"
            );
        });
    });
}

#[test]
fn default_max_results_list_is_unchanged_no_scroll() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The default cap (10) with 5 matches fits → no clamp, no thumb, no
            // scroll: the common Combobox case is untouched.
            let body_build = || ComboboxBody::new_for_test(labels(5), 10);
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
            assert!(
                (size.height - (5.0 * row_height() + 10.0)).abs() < 0.5,
                "5 rows size to content (5 × row + 10 px), got {size:?}"
            );
            let bounds = Rect {
                origin: Point::new(0.0, 0.0),
                size,
            };
            geometry.prepare(&mut body, bounds);
            let mock = geometry.paint_into_mock(&body);
            assert_eq!(paragraph_count(&mock), 5, "all 5 rows paint when they fit");
            assert!(
                !has_thumb(&mounted_frame(5, 10)),
                "no thumb when the list fits"
            );
            // A list that fits leaves the wheel to bubble (through the real
            // dispatcher — w5-14a).
            let (mut fits, _, _, _) = mounted_body(5, 10);
            assert_eq!(wheel_at(&mut fits, 50.0), EventResult::Ignored);
        });
    });
}

#[test]
fn wheel_scroll_advances_offset_clamped() {
    on_main(|| {
        // w5-14a: the wheel is the runtime's declared-viewport step — the body
        // is mounted and the wheel dispatched.
        let (mut h, scroll, _, _) = mounted_body(30, 30);
        assert_eq!(wheel_at(&mut h, 100.0), EventResult::Handled);
        assert!((scroll.offset_signal().peek().y - 100.0).abs() < 0.5);
        // clamp to content(728) - viewport(248) = 480.
        let _ = wheel_at(&mut h, 100000.0);
        assert!((scroll.offset_signal().peek().y - bottom_aligned(29.0)).abs() < 0.5);
    });
}

#[test]
fn keyboard_highlight_scrolls_into_view() {
    on_main(|| {
        // w7-15b — the highlight follow is the engine's declared `follow`, so
        // the body is MOUNTED and the reveal lands at the next frame's commit.
        let (mut h, scroll, _, bounds) = mounted_body(30, 30);
        assert!(scroll.offset_signal().peek().y < 0.5, "starts at the top");
        // Keyboard moves the highlight far down the list (the production
        // ArrowDown arm writes highlighted_index).
        with_body(&h, |body| body.set_highlighted_for_test(Some(25)));
        h.tick_until_idle();
        let mut mock = common::MockPainter::new();
        openapp_widgets_testkit::paint_frame_into(&mut h, &mut mock);
        {
            // Inset-respecting bottom-align: row 25 list-bottom = 25*24 + 24 + 8
            // (both insets) = 632; viewport 248 → offset = 632 - 248 = 384, which
            // sits row 25 flush above the 4px bottom inset.
            assert!(
                (scroll.offset_signal().peek().y - bottom_aligned(25.0)).abs() < 0.5,
                "highlight-into-view must scroll row 25 into the window (offset {}), got {}",
                bottom_aligned(25.0),
                scroll.offset_signal().peek().y
            );
            // The highlighted row (and its accent fill) is now actually painted,
            // at its scrolled screen position: y = top + 4 - 384 + 25*24 = top + 220.
            assert!(
                paragraph_count(&mock) >= 9,
                "the visible window around the highlight paints"
            );
            let expected_accent_y =
                bounds.origin.y + 5.0 - bottom_aligned(25.0) + 25.0 * row_height();
            // Card `w6-05b1`: the row fill is painted by the one item paint
            // door (`paint_item`), a SQUARE rounded fill (radius 0).
            let has_accent = mock.calls.iter().any(|c| matches!(
                c,
                PaintCall::FillRect { rect, .. } | PaintCall::FillRrect { rect, radius: 0.0, .. }
                    if (rect.origin.y - expected_accent_y).abs() < 1.0
            ));
            assert!(
                has_accent,
                "row 25's accent fill must paint at its scrolled position (y≈{expected_accent_y})"
            );
        }
    });
}

#[test]
fn highlight_first_and_last_row_land_flush() {
    on_main(|| {
        // w7-15b — mounted (the follow is the engine's); was a detached body.
        let (mut h, scroll, _, _) = mounted_body(30, 30);
        // Last row bottom-aligns flush to max_scroll (content 728 - vp 248).
        with_body(&h, |body| body.set_highlighted_for_test(Some(29)));
        h.tick_until_idle();
        assert!(
            (scroll.offset_signal().peek().y - bottom_aligned(29.0)).abs() < 0.5,
            "last row must land at max_scroll ({}), got {} — inset not double-counted",
            bottom_aligned(29.0),
            scroll.offset_signal().peek().y
        );
        // First row top-aligns flush to offset 0 (no eaten top inset).
        with_body(&h, |body| body.set_highlighted_for_test(Some(0)));
        h.tick_until_idle();
        assert!(
            scroll.offset_signal().peek().y < 0.5,
            "first row must land flush at offset 0, got {}",
            scroll.offset_signal().peek().y
        );
    });
}

#[test]
fn click_after_scroll_selects_the_scrolled_row() {
    on_main(|| {
        let (mut h, _, text, bounds) = mounted_body(30, 30);
        let _ = wheel_at(&mut h, 4.0 * row_height()); // 96px = exactly 4 rows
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
        // RED on v0.1: no scroll → top row is Item 0, not Item 4.
        assert_eq!(
            text.peek(),
            "Item 4",
            "after scrolling 4 rows the top visible row is Item 4 — the \
             screen-space hit-test maps the click to the scrolled row"
        );
    });
}
