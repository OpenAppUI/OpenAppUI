//! Two doors the pickers and scroll viewports share with their siblings.
//!
//! - `font_picker` takes a `SignalBinding<String>` like every other picker: a
//!   picker bound to a field PROJECTED out of a larger app state writes a pick
//!   into that field (siblings untouched) and shows a write to it.
//! - `ScrollArea` is `Styleable`: a declared background paints the viewport
//!   under its content; an unstyled viewport paints none (the stock look).

use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{column, font_picker, scroll_area, text, Combobox, FontPicker};

use crate::common::on_main;

#[derive(Clone, PartialEq, Debug)]
struct Prefs {
    family: String,
    size: u32,
}

fn tick(h: &mut openapp_platform::headless::HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = h.tick();
    }
}

fn with_inner_combobox<R>(
    h: &openapp_platform::headless::HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&Combobox<String>) -> R,
) -> R {
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    let id = rt
        .find(openapp_platform::query::Query::type_name("Combobox").in_subtree(root))
        .first()
        .copied()
        .expect("the font picker hosts a combobox");
    let arena = rt.arena();
    let cb = (arena.get(id).expect("combobox") as &dyn std::any::Any)
        .downcast_ref::<Combobox<String>>()
        .expect("Combobox<String>");
    f(cb)
}

#[test]
fn a_font_picker_bound_to_a_projected_field_writes_and_shows_it() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let prefs = Signal::new(Prefs {
                family: "Fam".into(),
                size: 12,
            });
            let family = prefs.project(|p| p.family.clone(), |p, v| p.family = v);
            let app = WidgetApp::new_once(move || WidgetApp::root(font_picker(family)));
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 320.0,
                height: 260.0,
            })
            .unpainted()
            .install(app);
            tick(&mut h, 3);
            let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
            {
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                (rt.arena().get(root).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<FontPicker>()
                    .expect("root is the FontPicker")
                    .set_options_for_test(vec!["Fam0".into(), "Fam1".into()]);
            }
            with_inner_combobox(&h, root, |cb| {
                assert_eq!(
                    cb.text_signal().peek(),
                    "Fam",
                    "the picker shows the bound field"
                );
                assert_eq!(cb.filtered_for_test().len(), 2, "both families match");
                cb.set_highlighted_index_for_test(Some(1));
                cb.__dispatch_enter_for_test();
                assert_eq!(
                    cb.text_signal().peek(),
                    "Fam1",
                    "the pick lands in the field"
                );
            });
            tick(&mut h, 1);
            assert_eq!(
                prefs.peek(),
                Prefs {
                    family: "Fam1".into(),
                    size: 12
                },
                "a pick writes the projected field and leaves its sibling alone"
            );

            prefs.update(|p| p.family = "Georgia".into());
            tick(&mut h, 1);
            with_inner_combobox(&h, root, |cb| {
                assert_eq!(
                    cb.text_signal().peek(),
                    "Georgia",
                    "a write to the bound field shows in the picker"
                );
            });
        });
    });
}

/// An unpaintable probe colour: no stock role or ink is this value.
const PROBE: Color = Color::rgba(0x13, 0x57, 0x9b, 0xff);

fn viewport_pixel(styled: bool) -> [u8; 4] {
    // Built in a pending build session: the area adopts its content.
    let area = openapp_widget::build_arena::paint_build(|| {
        let area = scroll_area(column().child(text("a")).child(text("b")));
        if styled {
            area.background(PROBE)
        } else {
            area
        }
    });
    let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
        area,
        Size {
            width: 200.0,
            height: 200.0,
        },
        Theme::light(),
    );
    probe.frames(3);
    let (w, h) = probe.physical_size();
    // Below the two short text rows, clear of the content and the scrollbar.
    probe.pixel_at(w / 2, h * 3 / 4)
}

#[test]
fn a_styled_scroll_area_paints_its_background_under_the_content() {
    on_main(|| {
        let probe = [PROBE.r(), PROBE.g(), PROBE.b(), PROBE.a()];
        let stock = viewport_pixel(false);
        assert_ne!(
            stock, probe,
            "control: the unstyled viewport does not paint the probe colour"
        );
        assert_eq!(
            viewport_pixel(true),
            probe,
            "`scroll_area(..).background(c)` paints `c` over the viewport"
        );
    });
}
