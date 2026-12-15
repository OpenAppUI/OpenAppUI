//! §3.9 ScrollArea — CONFORMANCE: input handling.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 lines 1151-1154:
//!   "Input handling. Mouse wheel → adjust offset by `delta_y` clamped to
//!    `[0, max]`. Drag scrollbar thumb → linear mapping from thumb-y →
//!    offset. Keyboard: PgUp / PgDn = ±viewport_height; Home / End = 0 /
//!    max; arrow keys NOT bound (focused child consumes them)."
//!
//! Plus the bounds-check that follows from the v0.1 deferral block
//! ("the outermost ScrollArea whose bounds contain the cursor consumes
//! the wheel event", lines 32-34 of `scroll.rs` / ARCH §3.9 v0.1 block):
//! a wheel event OUTSIDE the area's bounds is Ignored.
//!
//! Every test mounts the area through the real runtime and dispatches the
//! event through the real dispatcher: the wheel, the thumb drag and the
//! viewport keys (PgUp/PgDn/Home/End; the arrows unbound) are the scroll
//! engine's (`ScrollViewport` in openapp-widget — w5-14a/c, w7-15b).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_widget::{EventResult, PaintCtx, Renderable, Widget};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

struct TallChild {
    height: f32,
}
impl Renderable for TallChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}
impl Widget for TallChild {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let height = self.height;
        Some(Box::new(move |input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TallChild"
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

// w6-05b1 (the w6-06b4 detector): was `drive(h, event)` — a local
// dispatch-and-tick wrapper; the harness's own `dispatch_and_tick` (or
// `dispatch_event` + `tick` where the result is read) carries the event.

/// Mount a `content`-tall area at `VIEWPORT` through the real runtime (w5-14a:
/// the wheel is the runtime's declared-viewport step, and the commit walk
/// commits `content_size` / `viewport_size`) and hand back its controller.
fn mounted_area(
    content: f32,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_widgets::ScrollController,
) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let h = openapp_widgets_testkit::mount_at(
        Size {
            width: 600.0,
            height: 600.0,
        },
        VIEWPORT,
        move || {
            let area = scroll_area(TallChild { height: content });
            *sink.borrow_mut() = Some(area.controller().clone());
            area
        },
    );
    let controller = slot.borrow_mut().take().expect("the area was built");
    (h, controller)
}

/// §3.9 line 1151: "Mouse wheel → adjust offset by `delta_y`." A wheel
/// event inside bounds advances offset.y by exactly delta_y (within range).
#[test]
fn wheel_advances_offset_by_delta_y() {
    on_main(|| {
        let (mut h, controller) = mounted_area(1000.0); // max_y = 1000 - 200 = 800
        let r = openapp_widgets_testkit::wheel(&mut h, Point::new(50.0, 50.0), 0.0, 120.0);
        assert!(matches!(r, EventResult::Handled));
        assert_eq!(
            controller.offset_signal().get().y,
            120.0,
            "§3.9: wheel must advance offset.y by delta_y (120). Got {}.",
            controller.offset_signal().get().y
        );
    });
}

/// §3.9 line 1151: "... clamped to `[0, max]`." A huge positive delta
/// clamps to `content - viewport`; a negative-driven offset never goes
/// below 0.
#[test]
fn wheel_offset_clamps_to_zero_max_range() {
    on_main(|| {
        let (mut h, controller) = mounted_area(1000.0); // max_y = 800
                                                        // Over-scroll down → clamps to max = 800.
        let _ = openapp_widgets_testkit::wheel(&mut h, Point::new(50.0, 50.0), 0.0, 100_000.0);
        assert_eq!(
            controller.offset_signal().get().y,
            800.0,
            "§3.9: wheel offset must clamp to max = content - viewport = \
             1000 - 200 = 800. Got {}.",
            controller.offset_signal().get().y
        );
        // Over-scroll up → clamps to 0.
        let _ = openapp_widgets_testkit::wheel(&mut h, Point::new(50.0, 50.0), 0.0, -100_000.0);
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "§3.9: wheel offset must clamp to the floor 0. Got {}.",
            controller.offset_signal().get().y
        );
    });
}

/// §3.9: a wheel event OUTSIDE the ScrollArea's bounds is not delivered to it
/// (the hit path does not reach it) — Ignored, the offset unchanged.
#[test]
fn wheel_outside_bounds_is_ignored() {
    on_main(|| {
        let (mut h, controller) = mounted_area(1000.0);
        let r = openapp_widgets_testkit::wheel(&mut h, Point::new(500.0, 500.0), 0.0, 120.0);
        assert!(
            matches!(r, EventResult::Ignored),
            "§3.9: a wheel event outside the ScrollArea bounds must be \
             Ignored (bubbles), not Handled."
        );
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "§3.9: an out-of-bounds wheel must NOT move the offset. Got {}.",
            controller.offset_signal().get().y
        );
    });
}

/// §3.9 line 1153: "Keyboard: PgUp / PgDn = ±viewport_height." PageDown
/// advances by one viewport (200); PageUp reverses it.
#[test]
fn keyboard_pageup_pagedown_move_by_one_viewport() {
    on_main(|| {
        // viewport 200, max_y = 1800
        let (mut h, controller) = common::mount_keyed_scroll_area(
            VIEWPORT,
            Size {
                width: VIEWPORT.width,
                height: 2000.0,
            },
        );
        let _ = common::key_down(&mut h, Key::PageDown);
        assert_eq!(
            controller.offset_signal().get().y,
            200.0,
            "§3.9: PageDown must advance by +viewport_height (200). Got {}.",
            controller.offset_signal().get().y
        );
        let _ = common::key_down(&mut h, Key::PageUp);
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "§3.9: PageUp must reverse by -viewport_height (200 → 0). Got {}.",
            controller.offset_signal().get().y
        );
    });
}

/// §3.9 line 1153: "Home / End = 0 / max." End jumps to
/// `content - viewport`; Home returns to 0.
#[test]
fn keyboard_home_end_jump_to_zero_and_max() {
    on_main(|| {
        // max_y = 1800
        let (mut h, controller) = common::mount_keyed_scroll_area(
            VIEWPORT,
            Size {
                width: VIEWPORT.width,
                height: 2000.0,
            },
        );
        let _ = common::key_down(&mut h, Key::End);
        assert_eq!(
            controller.offset_signal().get().y,
            1800.0,
            "§3.9: End must jump to max = content - viewport = 2000 - 200 = \
             1800. Got {}.",
            controller.offset_signal().get().y
        );
        let _ = common::key_down(&mut h, Key::Home);
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "§3.9: Home must jump to 0. Got {}.",
            controller.offset_signal().get().y
        );
    });
}

/// §3.9 line 1154: "arrow keys NOT bound (focused child consumes them)."
/// ArrowDown / ArrowUp must be Ignored and must not move the offset.
#[test]
fn keyboard_arrow_keys_are_not_bound() {
    on_main(|| {
        let (mut h, controller) = common::mount_keyed_scroll_area(
            VIEWPORT,
            Size {
                width: VIEWPORT.width,
                height: 2000.0,
            },
        );
        for key in [Key::ArrowDown, Key::ArrowUp] {
            let key_label = format!("{key:?}");
            let r = common::key_down(&mut h, key);
            assert!(
                matches!(r, EventResult::Ignored),
                "§3.9: arrow key {key_label} must NOT be bound by ScrollArea \
                 (the focused child consumes it) — must be Ignored."
            );
        }
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "§3.9: arrow keys must not move the ScrollArea offset. Got {}.",
            controller.offset_signal().get().y
        );
    });
}

/// §3.9 line 1152: "Drag scrollbar thumb → linear mapping from thumb-y →
/// offset." A MouseDown in the right-edge track starts a drag; a
/// subsequent MouseMove with a positive y-delta advances the offset
/// linearly (positive); MouseUp ends the drag. We pin the linear sign +
/// proportionality: a larger drag distance maps to a larger offset.
#[test]
fn drag_thumb_maps_linearly_to_offset() {
    on_main(|| {
        // Small drag.
        // w5-14c — the thumb is the declared bar (the runtime's geometry and
        // visibility): mount the area and drive the press through the runtime.
        let (mut h_a, area_a) = mounted_area(1000.0); // max_y = 800
        let _ = {
            let _ = h_a.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(195.0, 5.0), // inside the 12px right track, near thumb top
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h_a.tick()
        };
        let _ = {
            let _ = h_a.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(195.0, 25.0), // +20px drag
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h_a.tick()
        };
        let off_small = area_a.offset_signal().get().y;

        // Larger drag, same setup.
        let (mut h_b, area_b) = mounted_area(1000.0);
        let _ = {
            let _ = h_b.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(195.0, 5.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h_b.tick()
        };
        let _ = {
            let _ = h_b.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(195.0, 65.0), // +60px drag
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h_b.tick()
        };
        let off_large = area_b.offset_signal().get().y;

        assert!(
            off_small > 0.0,
            "§3.9: a downward thumb drag must produce a positive offset. \
             Got {off_small}."
        );
        assert!(
            off_large > off_small,
            "§3.9: thumb→offset is a LINEAR (monotone, proportional) map — \
             a 3× larger drag must produce a larger offset. small={off_small} \
             large={off_large}."
        );

        // MouseUp ends the drag.
        let r = h_b.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(195.0, 65.0),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        let _ = h_b.tick();
        assert!(
            matches!(r, EventResult::Handled),
            "§3.9: MouseUp during a thumb drag must be Handled (ends the \
             drag interaction)."
        );
    });
}
