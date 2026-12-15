use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Paragraph;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, combobox, dropdown, font_picker};
use openapp_widgets_testkit::on_main;
const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};
/// Card `w3-24` — a row's pitch: its resolved type (the font it paints at,
/// under the reading scale) × the density, rounded in logical px.
fn rule_pitch(size: f32) -> f32 {
    openapp_style::defaults::row_pitch(size, &openapp_style::Density::regular())
}

fn open(rt: &mut Runtime) {
    rt.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    SignalRuntime::flush();
    rt.prepare_geometry();
    rt.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: openapp_geo::space::Point::new(10.0, 10.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    // Card `w3-33` — a Combobox opens through its list host: the press writes
    // `is_open`, and the list mounts in the next layout pass (the same frame,
    // before paint).
    rt.layout(VIEW);
    assert_eq!(rt.popup_stack_depth(), 1);
}
fn body_rect(rt: &Runtime, kind: u8) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find_map(|(id, b)| {
            let name = if kind == 1 {
                "DropdownBody"
            } else {
                "ComboboxBody"
            };
            (rt.arena().get(id).unwrap().type_name() == name).then_some(b)
        })
        .expect("mounted popup body")
}
fn probe(kind: u8, explicit: bool, scale: f32) {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let source = Signal::new(18.0);
        let prefs = AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut pref = saved;
        pref.text_scale = scale;
        AccessibilityPreferences::set_system_for_test(pref);
        let mut rt = Runtime::new(WindowId::MAIN);
        let field = rt.scope_run(|| -> Box<dyn Widget> {
            let field: Box<dyn Widget> = match kind {
                0 => {
                    let w = combobox::<String>(Signal::new(String::new()))
                        .options(Signal::new(vec![
                            "Alpha".into(),
                            "Bravo".into(),
                            "Chili".into(),
                        ]))
                        .option_label(|s| s.clone());
                    Box::new(if explicit {
                        w.row_label_style(
                            openapp_widget::LabelStyle::new().font_size(source.clone()),
                        )
                    } else {
                        w
                    })
                }
                1 => {
                    let w = dropdown(Signal::new(0))
                        .option(0, "Alpha")
                        .option(1, "Bravo")
                        .option(2, "Chili");
                    Box::new(if explicit {
                        w.row_label_style(
                            openapp_widget::LabelStyle::new().font_size(source.clone()),
                        )
                    } else {
                        w
                    })
                }
                _ => Box::new(
                    font_picker(Signal::new(String::new()))
                        .families(vec!["Menlo".into(), "Arial".into()])
                        .row_label_style(
                            openapp_widget::LabelStyle::new().font_size(source.clone()),
                        ),
                ),
            };
            Box::new(column().child(field))
        });
        let (root, _) = rt.insert_dyn_scoped(field);
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        rt.layout(VIEW);
        open(&mut rt);
        for input in [18.0_f32, 28.0, 13.0, f32::NAN, 0.0, f32::INFINITY] {
            if !explicit && (!input.is_finite() || input <= 0.0) {
                continue;
            }
            source.set(input);
            let mut t = Theme::light();
            t.type_scale.small = if explicit { 17.0 } else { input };
            let fg = openapp_style::ComputedStyle::from_theme(&t).ink(&t);
            theme.set(t);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            for _ in 0..2 {
                rt.tick(&[], VIEW, &mut p);
            }
            let b = body_rect(&rt, kind);
            let size = if input.is_finite() && input > 0.0 {
                input
            } else {
                17.0
            };
            let size = size * scale;
            assert!(
                (b.size.height - (rule_pitch(size) * if kind == 2 { 2.0 } else { 3.0 } + 10.0))
                    .abs()
                    < 0.01,
                "popup height must follow pitch: {b:?}"
            );
            let rows: Vec<_> = p
                .paragraph_records
                .iter()
                .filter(|r| r.glyph_count == 5 && r.origin.y >= b.origin.y)
                .collect();
            assert!(rows.len() >= 2, "actual popup rows must render");
            if kind != 2 {
                for r in &rows {
                    assert_eq!(
                        r.intrinsic_size.height,
                        openapp_text::LaidOutParagraph::from_simple_string(
                            "Alpha",
                            size,
                            fg,
                            openapp_geo::LayoutDirection::Ltr
                        )
                        .intrinsic_size()
                        .height
                    );
                }
            }
            if kind == 2 {
                for family in ["Menlo", "Arial"] {
                    let expected_para =
                        openapp_text::LaidOutParagraph::from_simple_string_in_family(
                            family,
                            size,
                            fg,
                            family,
                            openapp_geo::LayoutDirection::Ltr,
                        );
                    let expected = expected_para.cache_key();
                    assert!(
                        expected.is_some(),
                        "family paragraph must carry a render key"
                    );
                    assert!(
                        rows.iter().any(|row| row.cache_key == expected
                            && row.intrinsic_size == expected_para.intrinsic_size()),
                        "preview must retain family {family} at size {size}"
                    );
                }
            }
            // w3-06 RE-POINT (not a weakening): a row centres its CAP BAND in
            // its rect, so the band's centre — not the leading-inflated line
            // box's — is one pitch from its neighbour's. With the font
            // picker's per-family previews the two differ per row, because
            // each family brings its own metrics.
            let mut ys: Vec<_> = rows
                .iter()
                .map(|r| {
                    let (top, bottom) = r.trim_insets;
                    r.origin.y + top + (r.intrinsic_size.height - top - bottom) * 0.5
                })
                .collect();
            ys.sort_by(f32::total_cmp);
            ys.dedup();
            assert!(
                (ys[1] - ys[0] - rule_pitch(size)).abs() < 0.01,
                "row pitch must follow text size: {ys:?}"
            );
        }
        rt.dispatch_event(&{
            let __w606_input_0 = Key::Escape;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(rt.popup_stack_depth(), 0);
        source.set(22.0);
        SignalRuntime::flush();
        rt.layout(VIEW);
        open(&mut rt);
        let mut p = MockPainter::default();
        rt.tick(&[], VIEW, &mut p);
        let b = body_rect(&rt, kind);
        let reopened_size = if explicit { 22.0 * scale } else { 13.0 * scale };
        let t = theme.peek();
        let fg = openapp_style::ComputedStyle::from_theme(&t).ink(&t);
        let expected = if kind == 2 {
            openapp_text::LaidOutParagraph::from_simple_string_in_family(
                "Menlo",
                reopened_size,
                fg,
                "Menlo",
                openapp_geo::LayoutDirection::Ltr,
            )
        } else {
            openapp_text::LaidOutParagraph::from_simple_string(
                "Alpha",
                reopened_size,
                fg,
                openapp_geo::LayoutDirection::Ltr,
            )
        };
        assert!(p.paragraph_records.iter().any(|r| r.glyph_count == 5
            && r.origin.y >= b.origin.y
            && r.intrinsic_size.height == expected.intrinsic_size().height
            && (kind != 2 || r.cache_key == expected.cache_key())));
        AccessibilityPreferences::set_system_for_test(saved);
    });
}
#[test]
fn combobox_rows_follow_small() {
    probe(0, false, 1.0);
}
#[test]
fn combobox_rows_follow_override() {
    probe(0, true, 1.0);
}
#[test]
fn dropdown_rows_follow_small() {
    probe(1, false, 1.0);
}
#[test]
fn dropdown_rows_follow_override() {
    probe(1, true, 1.0);
}
#[test]
fn font_picker_rows_follow_override() {
    probe(2, true, 1.0);
}
#[test]
fn combobox_rows_scale_once() {
    probe(0, true, 1.5);
}
#[test]
fn dropdown_rows_scale_once() {
    probe(1, true, 1.5);
}

fn reveal(kind: u8) {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let font = Signal::new(13.0);
        let text = Signal::new(String::new());
        let selected = Signal::new(23usize);
        let mut rt = Runtime::new(WindowId::MAIN);
        let tree = rt.scope_run(|| {
            let options: Vec<String> = (0..24)
                .map(|i| {
                    if i == 23 {
                        "LastChoice".into()
                    } else {
                        format!("Option{i:02}")
                    }
                })
                .collect();
            let field: Box<dyn Widget> = if kind == 0 {
                Box::new(
                    combobox::<String>(text.clone())
                        .options(Signal::new(options))
                        .option_label(|s| s.clone())
                        .row_label_style(openapp_widget::LabelStyle::new().font_size(font.clone())),
                )
            } else {
                let mut field = dropdown(selected.clone())
                    .row_label_style(openapp_widget::LabelStyle::new().font_size(font.clone()));
                for (i, label) in options.into_iter().enumerate() {
                    field = field.option(i, label);
                }
                Box::new(field)
            };
            column().child(field)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(tree));
        rt.set_root(root);
        rt.layout(VIEW);
        open(&mut rt);
        if kind == 0 {
            for _ in 0..30 {
                rt.dispatch_event(&{
                    let __w606_input_0 = Key::ArrowDown;
                    let key: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build()
                });
            }
            SignalRuntime::flush();
        }
        let mut last = openapp_geo::space::Point::ZERO;
        for size in [13.0, 32.0, 18.0] {
            font.set(size);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            for _ in 0..2 {
                rt.tick(&[], VIEW, &mut p);
            }
            let b = body_rect(&rt, kind);
            assert!(
                b.origin.y >= 0.0 && b.origin.y + b.size.height <= VIEW.height + 0.01,
                "popup must stay within viewport: {b:?}"
            );
            let row = p
                .paragraph_records
                .iter()
                .rev()
                .find(|r| r.glyph_count == 10)
                .expect("last row visible after font change");
            assert_eq!(row.intrinsic_size.height, crate::line(size));
            assert!(
                row.origin.y >= b.origin.y
                    && row.origin.y + row.intrinsic_size.height <= b.origin.y + b.size.height,
                "last row must be revealed: {row:?}, {b:?}"
            );
            last = row.origin;
        }
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(last.x + 2.0, last.y + 2.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        SignalRuntime::flush();
        let mut p = MockPainter::default();
        rt.tick(&[], VIEW, &mut p);
        assert_eq!(
            rt.popup_stack_depth(),
            0,
            "last-row mouse selection closes popup"
        );
        if kind == 0 {
            assert_eq!(text.peek(), "LastChoice");
        } else {
            assert_eq!(selected.peek(), 23);
        }
    });
}
#[test]
fn combobox_reveals_unchanged_last_highlight_after_size_change() {
    reveal(0);
}
#[test]
fn dropdown_reveals_unchanged_last_selection_after_size_change() {
    reveal(1);
}

#[test]
fn enlarged_dropdown_label_does_not_overpaint_checkmark() {
    on_main(|| {
        let render = |label: &'static str| {
            let mut h = openapp_widgets_testkit::mount(VIEW, move || {
                column().child(
                    dropdown(Signal::new(0))
                        .option(0, label)
                        .option(1, "Other")
                        .row_label_style(openapp_widget::LabelStyle::new().font_size(42.0)),
                )
            });
            open(h.app_mut().runtime_mut(WindowId::MAIN).unwrap());
            h.tick_until_idle();
            let bounds = body_rect(h.app_mut().runtime_mut(WindowId::MAIN).unwrap(), 1);
            (h.framebuffer_rgba(), bounds)
        };
        let (short, b) = render("X");
        let(long,other)=render("A deliberately very long option label that would overlap the selected checkmark without its measured reservation");
        assert_eq!(b, other);
        let check = openapp_text::LaidOutParagraph::from_simple_string(
            "✓",
            42.0,
            openapp_paint::Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        );
        let check_advance = check.caret_rect(openapp_text::BytePos("✓".len())).origin.x;
        let check_left = b.origin.x + b.size.width - 4.0 - 6.0 - check_advance;
        // Card `w6-05b1` (ruling F9): the open list lights its committed row
        // (the cursor's seed), so the checkmark is inked `on_selection` over
        // the accent fill — its ink is any pixel far from the band's dominant
        // (fill) colour.
        let mut band = Vec::new();
        for y in (b.origin.y + 4.0) as usize..(b.origin.y + 57.0) as usize {
            for x in check_left.floor() as usize..(b.origin.x + b.size.width - 8.0) as usize {
                let i = (y * VIEW.width as usize + x) * 4;
                assert_eq!(
                    &short[i..i + 4],
                    &long[i..i + 4],
                    "label entered checkmark band at {x},{y}"
                );
                band.push([short[i], short[i + 1], short[i + 2]]);
            }
        }
        let mut counts = std::collections::HashMap::new();
        for px in &band {
            *counts.entry(*px).or_insert(0usize) += 1;
        }
        let fill = counts
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .map(|(px, _)| px)
            .expect("a non-empty band");
        let ink = band
            .iter()
            .filter(|px| px.iter().zip(fill).any(|(a, b)| a.abs_diff(b) > 80))
            .count();
        assert!(ink > 10, "checkmark must be present in the compared band");
    });
}
