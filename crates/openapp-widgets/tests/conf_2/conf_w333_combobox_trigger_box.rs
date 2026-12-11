//! **The Combobox trigger IS its editable field, in the box it always had**
//! (card `w3-33`, Combobox half).
//!
//! The trigger's `TextField` is placed inside the trigger's text rect, and the
//! trigger's own box is sized exactly as before: it is a structural container
//! whose own size is `OwnSize::Measured` — laid out as the measured leaf it
//! used to be (its `[120, 180]` width band, `INPUT_HEIGHT` tall), with the
//! field out of flow. The table below is the trigger box measured on the
//! leaf, before the field existed; every case must keep it exactly:
//! the bare root, a column (cross-stretch), a row (max-content, row
//! cross-stretch), tight / loose / declared parents, two side by side, a
//! declared width under row pressure (the leaf's CSZ-1: it does not shrink),
//! `.fill()` in a narrow row (the leaf's automatic minimum: 120), a row that
//! only has its min-content (120), and plain row pressure.
//!
//! The measure rides an internal proxy node that no consumer sees: it has no
//! widget id, so it has no committed rect, no hit and no accessibility node;
//! the only place it shows is the shadow tree's raw node count, where it is
//! exactly one node per `Measured` container.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, container, row, text, Combobox};

use crate::common::on_main;

const WIN: Size = Size {
    width: 500.0,
    height: 200.0,
};

fn cb() -> Combobox<String> {
    Combobox::new(Signal::new("Bravo".to_string()))
        .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
        .option_label(|s: &String| s.clone())
        .placeholder("Pick")
}

fn mount(build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(build())).theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn rects_of(
    h: &mut HeadlessHarness<WidgetApp>,
    type_name: &str,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    rt.find(openapp_platform::query::Query::type_name(type_name))
        .into_iter()
        .filter_map(|id| rt.bounds_for_test_support().get(id))
        .collect()
}

fn same(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.01
        && (a.origin.y - b.origin.y).abs() < 0.01
        && (a.size.width - b.size.width).abs() < 0.01
        && (a.size.height - b.size.height).abs() < 0.01
}

type Case = (
    &'static str,
    fn() -> Box<dyn Widget>,
    &'static [(f32, f32, f32, f32)],
);

#[test]
fn the_combobox_trigger_box_is_its_measured_band_in_every_parent() {
    on_main(|| {
        let cases: Vec<Case> = vec![
            ("root", || Box::new(cb()), &[(0.0, 0.0, 500.0, 200.0)]),
            (
                "column",
                || {
                    Box::new(
                        column()
                            .child(text("above"))
                            .child(cb())
                            .child(text("below")),
                    )
                },
                // y: the leading label's measured height, derived below.
                &[(0.0, f32::NAN, 500.0, 28.0)],
            ),
            (
                "row",
                || Box::new(row().child(text("label")).child(cb()).child(text("after"))),
                // x: the leading label's measured advance, derived below.
                &[(f32::NAN, 0.0, 180.0, 200.0)],
            ),
            (
                "tight 64",
                || Box::new(column().child(container().width(64.0).body(cb()))),
                &[(0.0, 0.0, 120.0, 200.0)],
            ),
            (
                "width 150",
                || Box::new(column().child(container().width(150.0).body(cb()))),
                &[(0.0, 0.0, 150.0, 200.0)],
            ),
            (
                "width 400 > column",
                || Box::new(container().width(400.0).body(column().child(cb()))),
                &[(0.0, 0.0, 400.0, 28.0)],
            ),
            (
                "declared 260x40",
                || Box::new(column().child(cb().width(260.0).height(40.0))),
                &[(0.0, 0.0, 260.0, 40.0)],
            ),
            (
                "two in a row",
                || Box::new(row().child(cb()).child(cb())),
                &[(0.0, 0.0, 180.0, 200.0), (180.0, 0.0, 180.0, 200.0)],
            ),
            (
                "declared width under row pressure",
                || {
                    Box::new(
                        container().width(300.0).body(
                            row()
                                .child(cb().width(260.0))
                                .child(text("a long label that wants room")),
                        ),
                    )
                },
                &[(0.0, 0.0, 260.0, 200.0)],
            ),
            (
                "fill in a narrow row",
                || {
                    Box::new(
                        container()
                            .width(100.0)
                            .body(row().child(cb().fill()).child(text("label"))),
                    )
                },
                &[(0.0, 0.0, 120.0, 200.0)],
            ),
            (
                "min-content",
                || {
                    Box::new(
                        container()
                            .width(50.0)
                            .body(row().child(text("x")).child(cb())),
                    )
                },
                &[(0.0, 0.0, 120.0, 200.0)],
            ),
            (
                "row pressure",
                || {
                    Box::new(
                        container().width(200.0).body(
                            row()
                                .child(cb())
                                .child(text("a long label that wants room")),
                        ),
                    )
                },
                &[(0.0, 0.0, 120.0, 200.0)],
            ),
        ];
        let mut out = Vec::new();
        for (name, build, want) in cases {
            let mut h = mount(build);
            let got = rects_of(&mut h, "Combobox");
            // A NaN coordinate is the leading sibling label's far edge: the
            // trigger box sits right after its measured sibling, so the
            // label's own measure (the type) decides it, never a frozen pixel.
            let lead = rects_of(&mut h, "Text")
                .into_iter()
                .min_by(|a, b| (a.origin.x + a.origin.y).total_cmp(&(b.origin.x + b.origin.y)));
            let want: Vec<Rect> = want
                .iter()
                .map(|&(x, y, w, hh)| {
                    let lead = || lead.expect("a derived coordinate needs a leading label");
                    let x = if x.is_nan() {
                        lead().origin.x + lead().size.width
                    } else {
                        x
                    };
                    let y = if y.is_nan() {
                        lead().origin.y + lead().size.height
                    } else {
                        y
                    };
                    openapp_geo::space::Rect::new(x, y, w, hh)
                })
                .collect();
            let matches =
                got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| same(*g, *w));
            if !matches {
                out.push(format!(
                    "{name}: the trigger box is {got:?}, the measured leaf was {want:?}"
                ));
            }
        }
        assert!(
            out.is_empty(),
            "the trigger box moved:\n  {}",
            out.join("\n  ")
        );
    });
}

#[test]
fn the_trigger_field_is_laid_out_at_the_trigger_text_rect() {
    on_main(|| {
        let mut h = mount(|| Box::new(column().child(text("above")).child(cb())));
        let trigger = rects_of(&mut h, "Combobox");
        let fields = rects_of(&mut h, "TextField");
        assert_eq!(trigger.len(), 1, "one trigger: {trigger:?}");
        let trigger = trigger[0];
        // The text band (`INPUT_HEIGHT` tall) inside the stock 1 px frame the
        // trigger paints: the field is chromeless, so it sits in the band the
        // frame leaves, where a framed TextField's text would sit.
        let band = openapp_geo::space::Rect::new(
            trigger.origin.x + 1.0,
            trigger.origin.y + 1.0,
            trigger.size.width - 2.0,
            28.0 - 2.0,
        );
        assert!(
            fields.len() == 1 && same(fields[0], band),
            "the trigger's field is laid out in the trigger's text band, inside its frame, \
             {band:?}: fields {fields:?}"
        );
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let focused = h.focused_widget().and_then(|id| {
            h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .bounds_for_test_support()
                .get(id)
        });
        assert!(
            focused.is_some_and(|r| same(r, band)),
            "Tab focuses the trigger's field (at {band:?}), not {focused:?}"
        );
        let caret = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .focused_caret_window_rect_for_test();
        assert!(
            caret.is_some_and(|c| c.size.height > 0.0
                && c.origin.x >= band.origin.x
                && c.origin.y >= band.origin.y
                && c.origin.x + c.size.width <= band.origin.x + band.size.width
                && c.origin.y + c.size.height <= band.origin.y + band.size.height),
            "the caret sits inside the trigger's text band {band:?}: {caret:?}"
        );
    });
}

#[test]
fn the_measure_proxy_is_seen_by_no_consumer() {
    on_main(|| {
        let mut h = mount(|| Box::new(column().child(text("above")).child(cb()).child(cb())));
        let rt = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        let triggers = rt
            .find(openapp_platform::query::Query::type_name("Combobox"))
            .len();
        let committed = rt.bounds_for_test_support().len();
        let shadow = rt.shadow_total_node_count_for_test();
        assert_eq!(triggers, 2, "two triggers mounted");
        assert_eq!(
            shadow,
            committed + triggers,
            "every shadow node but one proxy per measured trigger is a committed widget \
             ({committed} committed rects, {shadow} shadow nodes)"
        );
    });
}

/// **The text family's box has no pointer rung — HOVER_WITHIN included.** The
/// pointer over the trigger sits on its field (a child), so the runtime
/// produces HOVER_WITHIN on the Combobox (card `w5-56`), and the box paints
/// exactly as at rest: the text family has no pointer rung (the stock pack
/// has none, `supports` refuses a declared one, the box does not read
/// HOVER_WITHIN). The precondition line proves the bit is really there —
/// without it this arm would pass vacuously. Negative control (measured):
/// the box opted into HOVER_WITHIN over the pointer-rung `trigger_slots`
/// pack → washed (231 vs 255).
#[test]
fn hover_within_over_the_field_paints_no_wash() {
    on_main(|| {
        let mut h = mount(|| Box::new(column().child(text("above")).child(cb())));
        let trigger = rects_of(&mut h, "Combobox")[0];
        let (id, sample) = {
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            let id = rt.find(openapp_platform::query::Query::type_name("Combobox"))[0];
            // A pixel of the box's fill, right of the text.
            let sample = (
                trigger.origin.x + trigger.size.width - 12.0,
                trigger.origin.y + 14.0,
            );
            (id, sample)
        };
        let px = |h: &mut HeadlessHarness<WidgetApp>| {
            let fb = h.framebuffer_rgba();
            let scale = ((fb.len() / 4) as f32 / (WIN.width * WIN.height)).sqrt();
            let w = (WIN.width * scale) as usize;
            let i = ((sample.1 * scale) as usize * w + (sample.0 * scale) as usize) * 4;
            [fb[i], fb[i + 1], fb[i + 2], fb[i + 3]]
        };
        let rest = px(&mut h);
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(
                    trigger.origin.x + trigger.size.width * 0.5,
                    trigger.origin.y + 14.0,
                ),
                modifiers: openapp_platform::Modifiers::NONE,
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
        let bits = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .arena()
            .pseudo_state_bits(id);
        assert!(
            bits & openapp_widget::pseudo::HOVER_WITHIN != 0,
            "precondition: the pointer over the trigger's field puts HOVER_WITHIN on the \
             Combobox (bits {bits:#b})"
        );
        let hovered = px(&mut h);
        assert_eq!(
            hovered, rest,
            "HOVER_WITHIN over the field paints no wash on the text-family box"
        );
    });
}
