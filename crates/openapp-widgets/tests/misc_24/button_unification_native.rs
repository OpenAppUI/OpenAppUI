//! Native raster parity of the shared push/toggle frame and label geometry.
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_platform::{input_recipe, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::ButtonVariant;
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

fn raster(build: impl FnOnce() -> Box<dyn Widget>, state: u8) -> Vec<u8> {
    let mut runtime = Runtime::new(WindowId::MAIN);
    let view = runtime.scope_run(build);
    let id = runtime.insert_dyn_scoped(view).0;
    runtime.set_root(id);
    let size = Size {
        width: 240.0,
        height: 80.0,
    };
    let info = ImageInfo::new((240, 80), ColorType::RGBA8888, AlphaType::Premul, None);
    let surface = surfaces::raster(&info, None, None).unwrap();
    let mut painter = build_test_painter(surface);
    runtime.tick(&[], size, &mut painter);
    let pos = openapp_geo::space::Point::new(12.0, 12.0);
    let events = match state {
        1 => vec![input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build()],
        2 => vec![input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()],
        3 => vec![input_recipe::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()],
        _ => vec![],
    };
    runtime.tick(&events, size, &mut painter);
    let mut surface = drain_test_painter(painter).unwrap();
    let mut pixels = vec![0; 240 * 80 * 4];
    assert!(surface.read_pixels(&info, &mut pixels, 240 * 4, (0, 0)));
    pixels
}

#[test]
fn push_and_unselected_toggle_share_native_frame_and_label_pixels() {
    openapp_test_worker::on_main(|| {
        for theme in [openapp_style::Theme::light(), openapp_style::Theme::dark()] {
            let _theme = openapp_style::platform_bridge::force_system_theme_for_test(theme);
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Destructive,
                ButtonVariant::Toolbar,
                ButtonVariant::Link,
            ] {
                for state in 0..5 {
                    let push = raster(
                        || {
                            Box::new(
                                openapp_widgets::button("Aé🙂Z")
                                    .variant(variant)
                                    .disabled(state == 4),
                            )
                        },
                        state,
                    );
                    let toggle = raster(
                        || {
                            Box::new(
                                openapp_widgets::toggle_button(
                                    "Aé🙂Z",
                                    openapp_signals::Signal::new(false),
                                )
                                .variant(variant)
                                .disabled(state == 4),
                            )
                        },
                        state,
                    );
                    assert!(
                        push.iter().any(|byte| *byte != 0),
                        "native raster must contain ink"
                    );
                    assert_eq!(push, toggle, "{variant:?}, input state {state}");
                }
            }
        }
    });
}
