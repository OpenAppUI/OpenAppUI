//! Shared mounted contract: every property must change real shaping and restore it.
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::text;
use openapp_widgets_testkit::on_main;
const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};

fn probe(kind: usize) {
    use openapp_style::{FontStyle, FontWeight};
    use openapp_widget::Styled;
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        {
            let spacing = Signal::new(0.0);
            let word_spacing = Signal::new(0.0);
            let size = Signal::new(14.0);
            let style = Signal::new(FontStyle::Normal);
            let weight = Signal::new(FontWeight::Regular);
            let family = Signal::new("system-ui".to_string());
            let height = Signal::new(1.2);
            let mut rt = Runtime::new(WindowId::MAIN);
            let w = rt.scope_run(|| {
                let child: Box<dyn Widget> = match kind {
                    0 => Box::new(openapp_widgets::button("Wide word")),
                    1 => Box::new(openapp_widgets::checkbox("Wide word", Signal::new(false))),
                    2 => Box::new(openapp_widgets::switch(Signal::new(false)).label("Wide word")),
                    3 => Box::new(openapp_widgets::group_box("Wide word").body(text("Body"))),
                    4 => Box::new(openapp_widgets::tab_panel(Signal::new(0)).tab(
                        0,
                        "Wide word",
                        text("Body"),
                    )),
                    5 => Box::new(openapp_widgets::Badge::label("Wide word")),
                    6 => Box::new(openapp_widgets::chip("Wide word")),
                    7 => Box::new(
                        openapp_widgets::segmented_control(Signal::new(0)).segment(0, "Wide word"),
                    ),
                    8 => Box::new(text("Wide word")),
                    9 => Box::new(
                        openapp_widgets::text_field(openapp_text::GapBuffer::from(
                            "Wide word".to_string(),
                        ))
                        .build(),
                    ),
                    10 => Box::new(
                        openapp_widgets::text_area(openapp_text::GapBuffer::from(
                            "Wide word".to_string(),
                        ))
                        .build(),
                    ),
                    11 => Box::new(
                        openapp_widgets::rich_text_field_bound(Signal::new(
                            "Wide word".to_string(),
                        ))
                        .build(),
                    ),
                    _ => Box::new(
                        openapp_widgets::rich_text_area_bound(Signal::new("Wide word".to_string()))
                            .build(),
                    ),
                };
                openapp_widgets::column()
                    .font_family(family.clone())
                    .font_weight(weight.clone())
                    .letter_spacing(spacing.clone())
                    .word_spacing(word_spacing.clone())
                    .font_size(size.clone())
                    .font_style(style.clone())
                    .line_height(height.clone())
                    .child(child)
            });
            let (root, _) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(root);
            // Each property is perturbed alone and restored immediately. A broken
            // path cannot hide behind a different property's invalidation.
            let mut baseline = None;
            for property in [0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0] {
                spacing.set(if property == 1 { 4.0 } else { 0.0 });
                weight.set(if property == 2 {
                    FontWeight::Bold
                } else {
                    FontWeight::Regular
                });
                family.set(if property == 3 { "Menlo" } else { "system-ui" }.to_string());
                height.set(if property == 4 { 2.0 } else { 1.2 });
                size.set(if property == 5 { 22.0 } else { 14.0 });
                word_spacing.set(if property == 6 { 8.0 } else { 0.0 });
                style.set(if property == 7 {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                });
                SignalRuntime::flush();
                let mut p = MockPainter::default();
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut p);
                }
                let record = p
                    .paragraph_records
                    .iter()
                    .find(|p| p.glyph_count == 9)
                    .expect("label must repaint after an effective typography update");
                let current = (record.intrinsic_size, record.cache_key.clone());
                let base = baseline.get_or_insert_with(|| current.clone());
                if property == 0 {
                    assert_eq!(
                        &current, base,
                        "restoring a property must restore metrics and shaping key"
                    );
                } else {
                    if current.1.is_some() || base.1.is_some() {
                        assert_ne!(current.1, base.1, "property {property} must reach shaping");
                    } // Rich editor paragraphs have no cache key; italics get a pixel witness below.
                    match property {
                        1 | 5 | 6 => assert!(current.0.width > base.0.width, "property {property}"),
                        2 | 3 => assert_ne!(current.0.width, base.0.width, "property {property}"),
                        4 => assert!(current.0.height > base.0.height),
                        _ => {} // Italics need not change glyph advances.
                    }
                }
            }
        }
    });
}

macro_rules! cases {
    ($($name:ident: $kind:expr),* $(,)?) => {$ (
        #[test]
        fn $name() { probe($kind); }
    )*};
}
cases! {
    button: 0, checkbox: 1, switch: 2, group_box: 3, tab_panel: 4,
    badge: 5, chip: 6, segmented_control: 7, text_label: 8,
    text_field: 9, text_area: 10, rich_text_field: 11, rich_text_area: 12,
}

// This geometry/activation contract is independent of font resolver internals.
// The pointer lands in the newly grown label, beyond the old hit rectangle.
#[test]
fn grown_button_ink_geometry_and_hit_target_agree() {
    use openapp_platform::{Modifiers, MouseButton};
    use openapp_widget::Styled;
    on_main(|| {
        let size = Signal::new(12.0);
        let fired = std::rc::Rc::new(std::cell::Cell::new(0));
        let sink = fired.clone();
        let button = openapp_widgets::button("Wide word");
        let _subscription = button
            .clicked()
            .subscribe(move |_| sink.set(sink.get() + 1));
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            openapp_widgets::column()
                .align(openapp_layout::AlignItems::Start)
                .font_size(size.clone())
                .child(button)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        let id = children[0];
        let mut baseline = None;
        for value in [12.0, 32.0, 12.0] {
            size.set(value);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], VIEW, &mut p);
            }
            let label = p
                .paragraph_records
                .iter()
                .find(|p| p.glyph_count == 9)
                .unwrap();
            let bounds = rt.bounds_for_test_support().get(id).unwrap();
            assert!(
                contains_ink(bounds, label),
                "ink {label:?} outside {bounds:?}"
            );
            let base = *baseline.get_or_insert(bounds);
            if value == 32.0 {
                assert!(bounds.size.width > base.size.width);
                assert!(bounds.size.height > base.size.height);
                let pos = openapp_geo::space::Point::new(
                    label.origin.x + label.intrinsic_size.width - 1.0,
                    label.origin.y + label.intrinsic_size.height * 0.5,
                );
                assert!(pos.x > base.origin.x + base.size.width);
                rt.tick(
                    &[openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()],
                    VIEW,
                    &mut p,
                );
                rt.tick(
                    &[openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build()],
                    VIEW,
                    &mut p,
                );
                SignalRuntime::flush();
                assert_eq!(fired.get(), 1, "grown label must remain clickable");
            } else {
                assert_eq!(bounds, base, "restored geometry");
            }
        }
    });
}

fn contains_ink(
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ink: &openapp_paint::test_support::mock::ParagraphRecord,
) -> bool {
    let tolerance = 0.01;
    ink.origin.x >= bounds.origin.x - tolerance
        && ink.origin.y >= bounds.origin.y - tolerance
        && ink.origin.x + ink.intrinsic_size.width
            <= bounds.origin.x + bounds.size.width + tolerance
        && ink.origin.y + ink.intrinsic_size.height
            <= bounds.origin.y + bounds.size.height + tolerance
}

#[test]
fn containment_oracle_rejects_stale_layout() {
    use openapp_paint::test_support::mock::ParagraphRecord;
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 40.0,
            height: 20.0,
        },
    };
    let mut ink = ParagraphRecord {
        origin: bounds.origin,
        intrinsic_size: bounds.size,
        cache_key: None,
        glyph_count: 9,
        ink_bounds: openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: bounds.size,
        },
        trim_insets: (0.0, 0.0),
    };
    assert!(contains_ink(bounds, &ink));
    ink.intrinsic_size.width += 10.0;
    assert!(
        !contains_ink(bounds, &ink),
        "dynamic ink with frozen geometry must fail"
    );
}

#[test]
fn rich_editor_italics_change_pixels_and_restore() {
    use openapp_style::FontStyle;
    use openapp_widget::Styled;
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for multiline in [false, true] {
            let style = Signal::new(FontStyle::Normal);
            let mut h = openapp_widgets_testkit::mount(VIEW, || {
                let child: Box<dyn Widget> = if multiline {
                    Box::new(
                        openapp_widgets::rich_text_area_bound(Signal::new("Wide word".to_string()))
                            .build(),
                    )
                } else {
                    Box::new(
                        openapp_widgets::rich_text_field_bound(Signal::new(
                            "Wide word".to_string(),
                        ))
                        .build(),
                    )
                };
                openapp_widgets::column()
                    .font_style(style.clone())
                    .child(child)
            });
            let normal = h.framebuffer_rgba();
            style.set(FontStyle::Italic);
            h.tick_until_idle();
            assert_ne!(
                normal,
                h.framebuffer_rgba(),
                "italic pixels, multiline={multiline}"
            );
            style.set(FontStyle::Normal);
            h.tick_until_idle();
            assert_eq!(
                normal,
                h.framebuffer_rgba(),
                "restored pixels, multiline={multiline}"
            );
        }
    });
}

#[test]
fn explicit_child_or_subtree_font_survives_ancestor_changes() {
    use openapp_widget::Styled;
    on_main(|| {
        for button in [false, true] {
            let size = Signal::new(14.0);
            let mut rt = Runtime::new(WindowId::MAIN);
            let w = rt.scope_run(|| {
                let fixed: Box<dyn Widget> = if button {
                    Box::new(
                        openapp_widgets::column()
                            .font_size(18.0)
                            .child(openapp_widgets::button("Wide word")),
                    )
                } else {
                    Box::new(text("Wide word").font_size(18.0))
                };
                openapp_widgets::column()
                    .font_size(size.clone())
                    .child(fixed)
                    .child(text("Sample"))
            });
            let (root, _) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(root);
            let mut fixed = None;
            let mut inherited = None;
            for value in [14.0, 30.0, 14.0] {
                size.set(value);
                SignalRuntime::flush();
                let mut p = MockPainter::default();
                for _ in 0..3 {
                    rt.tick(&[], VIEW, &mut p);
                }
                // An unchanged child may legitimately skip repaint. When painted,
                // its output must remain identical; its sibling proves liveness.
                if let Some(r) = p.paragraph_records.iter().find(|r| r.glyph_count == 9) {
                    assert_eq!(r.intrinsic_size, *fixed.get_or_insert(r.intrinsic_size));
                }
                assert!(fixed.is_some(), "explicit child painted initially");
                let r = p
                    .paragraph_records
                    .iter()
                    .find(|r| r.glyph_count == 6)
                    .unwrap();
                let baseline = *inherited.get_or_insert(r.intrinsic_size);
                if value == 30.0 {
                    assert!(r.intrinsic_size.width > baseline.width);
                } else {
                    assert_eq!(r.intrinsic_size, baseline);
                }
            }
        }
    });
}
