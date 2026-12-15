//! **w3-40 — a toolbar's Tab order follows its mirrored geometry.**
//!
//! Tab enters the toolbar once; horizontal arrows walk the logical item order
//! while their visual direction mirrors.
//!
//! The second leg pins the overflow pill's ONE visual rect: the pointer arm
//! (hover) and paint must share it. Resting on the mirrored "…" chip lights
//! the chip's hover wash in both directions — a hit-test left at the logical
//! (unmirrored) place would leave the RTL chip dark.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{LayoutDirection, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{button, column, row, toolbar, CollapsePriority, Toolbar};

const WINDOW: Size = Size {
    width: 480.0,
    height: 200.0,
};

/// The visual left edge of each item Tab lands on, in Tab order.
fn arrow_walk(direction: LayoutDirection) -> Vec<f32> {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            column().child(
                row().child(
                    toolbar()
                        .child(button("A"))
                        .child(button("Bold"))
                        .child(button("Superscript")),
                ),
            ),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let mut xs = Vec::new();
    let _ = h.press_key(Key::Tab);
    for step in 0..3 {
        if step != 0 {
            let _ = h.press_key(if direction.is_rtl() {
                Key::ArrowLeft
            } else {
                Key::ArrowRight
            });
        }
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let focused = h.focused_widget().expect("Tab focuses a toolbar item");
        xs.push(h.widget_bounds(focused).expect("committed bounds").origin.x);
    }
    let _ = h.app().runtime(WindowId::MAIN);
    xs
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=arrows walk the same logical order as Tab, which is visually left-to-right in LTR and right-to-left in RTL because the item flow mirrors under RTL (w5-76)
#[test]
fn toolbar_arrow_order_follows_the_mirrored_geometry() {
    common::on_main(|| {
        let ltr = arrow_walk(LayoutDirection::Ltr);
        let rtl = arrow_walk(LayoutDirection::Rtl);
        let rightward = ltr.windows(2).all(|w| w[1] > w[0]);
        let leftward = rtl.windows(2).all(|w| w[1] < w[0]);
        assert!(
            rightward && leftward,
            "[w3-40 / w5-76] Arrows must move visually RIGHT in LTR and LEFT in RTL (the items keep their \
             logical order; the flow mirrors). Item left edges in arrow order — LTR {ltr:?}, \
             RTL {rtl:?}"
        );
    });
}

/// How many chip pixels change when the pointer comes to rest on the chip.
fn chip_hover_delta(direction: LayoutDirection) -> (usize, Rect) {
    let app = WidgetApp::new(|| {
        let mut bar = toolbar()
            .collapse_priority(CollapsePriority::RightToLeft)
            .width(150.0);
        for label in ["A", "Bold", "Superscript", "Italic"] {
            bar = bar.child_with_popup_builder(button(label), move || Box::new(button(label)));
        }
        WidgetApp::root(column().child(row().child(bar)))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (bar_id, chip) = {
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = *rt
            .find(openapp_platform::query::Query::type_name("Toolbar"))
            .first()
            .expect("the toolbar is mounted");
        (
            id,
            (rt.arena().get(id).expect("the toolbar") as &dyn std::any::Any)
                .downcast_ref::<Toolbar>()
                .expect("a Toolbar")
                .overflow_chip_rect_for_test()
                .expect("the bar overflows: the chip shows"),
        )
    };
    let bar = h.widget_bounds(bar_id).expect("native toolbar bounds");
    let committed_bar = h
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .bounds_for_test_support()
        .get(bar_id)
        .unwrap();
    assert_eq!(
        bar.size, committed_bar.size,
        "this fixture uses translation-only placement"
    );
    let chip = Rect::new(
        bar.origin.x + (chip.origin.x - committed_bar.origin.x),
        bar.origin.y + (chip.origin.y - committed_bar.origin.y),
        chip.size.width,
        chip.size.height,
    );
    let pixels = |h: &mut HeadlessHarness<WidgetApp>| {
        let (w, _) = h.physical_size();
        let fb = h.framebuffer_rgba();
        let mut out = Vec::new();
        for y in chip.origin.y.ceil() as u32..(chip.origin.y + chip.size.height).floor() as u32 {
            for x in chip.origin.x.ceil() as u32..(chip.origin.x + chip.size.width).floor() as u32 {
                let o = ((y * w + x) * 4) as usize;
                out.push([fb[o], fb[o + 1], fb[o + 2]]);
            }
        }
        out
    };
    let rest = pixels(&mut h);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(
                chip.origin.x + chip.size.width * 0.5,
                chip.origin.y + chip.size.height * 0.5,
            ),
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let hovered = pixels(&mut h);
    (
        rest.iter().zip(&hovered).filter(|(a, b)| a != b).count(),
        chip,
    )
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the overflow pill has ONE visual rect (mirrored within the bar under RTL) shared by paint and the pointer arm: resting the pointer on the painted chip lights its hover wash in LTR and RTL alike
#[test]
fn the_pointer_on_the_mirrored_chip_lights_its_hover_wash() {
    common::on_main(|| {
        let (ltr, ltr_chip) = chip_hover_delta(LayoutDirection::Ltr);
        let (rtl, rtl_chip) = chip_hover_delta(LayoutDirection::Rtl);
        assert!(
            ltr > 0 && rtl > 0,
            "[w3-40] resting on the chip must light its hover wash in both directions: \
             {ltr} px changed in LTR (chip {ltr_chip:?}), {rtl} px in RTL (chip {rtl_chip:?})"
        );
    });
}
