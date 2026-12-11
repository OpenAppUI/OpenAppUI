//! **The runtime's thumb drag** (card `w5-14c` group B): moved, names kept,
//! from `ScrollArea`'s unit tests — the drag and page-jump are the runtime's
//! now, driven through a mounted area and `Runtime::dispatch_event`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{container, scroll_area, ScrollController, ScrollbarMode};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A 100 × 200 area over 1000 px of content, its bar always shown: the
/// vertical strip is x 88..100, the thumb 40 px (200·200/1000) at the top.
fn mounted(raw: u64) -> (Runtime, ScrollController) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero")));
    let controller = ScrollController::new();
    let c = controller.clone();
    let root = rt.scope_run(move || {
        container().width(100.0).height(200.0).body(
            scroll_area(container().width(100.0).height(1000.0))
                .with_controller(c)
                .show_scrollbar(ScrollbarMode::Always),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    rt.set_root(id);
    let size = Size {
        width: 300.0,
        height: 300.0,
    };
    for _ in 0..2 {
        let mut painter = MockPainter::new();
        rt.tick(&[], size, &mut painter as &mut dyn Painter);
    }
    (rt, controller)
}

#[test]
fn drag_thumb_linearly_maps_to_offset() {
    on_main(|| {
        let (mut rt, controller) = mounted(9301);
        assert_eq!(
            controller.content_size_signal().get().height,
            1000.0,
            "precondition: content 1000"
        );
        // MouseDown on the thumb (top of the strip at y=5).
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = 5.0;
            let y: f32 = __w606_input_0;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(95.0, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(rt.thumb_dragging_for_test());
        // A downward move advances the offset.
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = 100.0;
            let y: f32 = __w606_input_0;
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(95.0, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        assert!(controller.offset_signal().get().y > 0.0);
        // MouseUp ends the drag.
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = 100.0;
            let y: f32 = __w606_input_0;
            openapp_platform::input_recipe::MouseUp {
                pos: Point::new(95.0, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        assert!(!rt.thumb_dragging_for_test());
    });
}

/// **Bug #13 (SCROLLBAR-ANCHOR) witness.** A thumb drag keeps mapping the
/// cursor by the screen→offset ratio in force when the grab BEGAN, even when
/// `content_size` grows mid-drag. Track 200: content 1000 → max 800, thumb 40,
/// travel 160, ratio 5.0; live content 2000 → ratio ≈10.227. Grab at y=5
/// (offset 0), grow to 2000, drag by +20 px: the start-ratio offset is
/// 0 + 20·5.0 = 100.0; the live-ratio bug yields ≈204.5. Both are under the
/// live max, so neither is clamp-saturated.
#[test]
fn drag_offset_pins_start_ratio_when_content_grows_mid_drag() {
    on_main(|| {
        let (mut rt, controller) = mounted(9302);
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = 5.0;
            let y: f32 = __w606_input_0;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(95.0, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert!(rt.thumb_dragging_for_test());
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "grab on the thumb must not move the offset"
        );
        // Content grows mid-drag (async rows / a disclosure expands).
        controller.set_content_size_for_test(Size {
            width: 100.0,
            height: 2000.0,
        });
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = 25.0;
            let y: f32 = __w606_input_0;
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(95.0, y),
                modifiers: Modifiers::default(),
            }
            .build()
        });
        let got = controller.offset_signal().get().y;
        assert!(
            (got - 100.0).abs() < 0.5,
            "drag must follow the start-time screen→offset ratio after a mid-drag content_size change; \
             expected ≈100.0 (ratio 5.0), got {got} (live-ratio bug yields ≈204.5)"
        );
    });
}

#[test]
fn window_focus_loss_ends_thumb_drag_before_pointer_returns() {
    on_main(|| {
        let (mut rt, controller) = mounted(9303);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(95.0, 5.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert!(
            rt.thumb_dragging_for_test(),
            "premise: the thumb owns the press"
        );
        rt.dispatch_event(&openapp_platform::UiEvent::FocusLost);
        assert!(
            !rt.thumb_dragging_for_test(),
            "blur must retire the thumb without a MouseUp"
        );
        rt.dispatch_event(&openapp_platform::UiEvent::FocusGained);
        let before = controller.offset_signal().get();
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(95.0, 100.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            controller.offset_signal().get(),
            before,
            "motion after returning to the window must not continue the cancelled thumb drag"
        );
    });
}
