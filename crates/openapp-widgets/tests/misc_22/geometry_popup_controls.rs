//! Mounted picker triggers and popup rows must work after layout with zero paints.
use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    CalendarDate, ColorPicker, ColorWell, Combobox, ComboboxBody, DatePicker, Dropdown,
    DropdownBody,
};
use std::num::NonZeroU64;

fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

#[test]
fn picker_triggers_open_after_layout_without_paint() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let fixtures: Vec<Box<dyn Widget>> = vec![
            Box::new(ColorWell::new(Signal::new(Some(Color::rgb(50, 100, 150))))),
            Box::new(DatePicker::new(Signal::new(Some(CalendarDate::from_ymd(
                2026, 9, 9,
            ))))),
            Box::new(
                Dropdown::new(Signal::new(0_usize))
                    .options(vec![(0, "Zero".into()), (1, "One".into())]),
            ),
            Box::new(
                Combobox::new(Signal::new(String::new()))
                    .options(Signal::new(vec!["One".to_string()]))
                    .option_label(|s: &String| s.clone()),
            ),
        ];
        for (index, widget) in fixtures.into_iter().enumerate() {
            let mut runtime = runtime(0x7300 + index as u64);
            let (id, _) = runtime.insert_dyn_scoped(widget);
            runtime.set_root(id);
            runtime.layout(Size {
                width: 220.0,
                height: 260.0,
            });
            runtime.dispatch_event(&{
                let __w606_input_0 = Point::new(10.0, 10.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            // Card `w3-33` — a Combobox opens through its list host: the press
            // writes `is_open` and the list mounts in the next layout pass
            // (the same frame, before paint). Still no paint.
            runtime.layout(Size {
                width: 220.0,
                height: 260.0,
            });
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "trigger {index} requires no paint"
            );
        }
    });
}

#[test]
fn dropdown_rows_are_clickable_without_paint_and_after_resize() {
    openapp_widgets_testkit::on_main(|| {
        let selected = Signal::new(0_usize);
        let body = DropdownBody::new_for_test(
            vec![(0, "Zero".into()), (1, "One".into()), (2, "Two".into())],
            selected.clone(),
        );
        let mut runtime = runtime(0x7310);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(body));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 180.0,
            height: 100.0,
        });
        runtime.layout(Size {
            width: 220.0,
            height: 120.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(15.0, 40.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(selected.peek(), 1);
    });
}

#[test]
fn combobox_rows_highlight_without_paint() {
    openapp_widgets_testkit::on_main(|| {
        let body = ComboboxBody::new_for_test(vec!["Zero".into(), "One".into(), "Two".into()], 3);
        let mut runtime = runtime(0x7311);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(body));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 180.0,
            height: 100.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(15.0, 40.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime
                .widget::<ComboboxBody<String>>(id)
                .unwrap()
                .highlighted_index_for_test(),
            Some(1)
        );
    });
}

#[test]
fn color_picker_drag_regions_are_prepared_before_paint() {
    openapp_widgets_testkit::on_main(|| {
        let color = Signal::new(Color::from_hsv(0.0, 0.2, 0.4, 1.0));
        let mut runtime = runtime(0x7312);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(ColorPicker::new(color.clone())));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 160.0,
            height: 184.0,
        });
        let region = runtime
            .widget::<ColorPicker>(id)
            .unwrap()
            .sv_rect_for_test();
        assert_eq!(region.size.width, 160.0);
        assert!(region.size.height > 0.0);
        runtime.dispatch_event(&{
            let __w606_input_0 = Point::new(
                region.origin.x + region.size.width * 0.75,
                region.origin.y + region.size.height * 0.25,
            );
            let pos: Point = __w606_input_0;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert!((color.peek().saturation() - 0.75).abs() < 0.02);
        assert!((color.peek().value() - 0.75).abs() < 0.02);
    });
}

#[test]
fn custom_combobox_rows_mint_once_and_paint_mounted_text_widgets() {
    use openapp_paint::test_support::mock::{MockPainter, PaintCall};
    use std::{cell::Cell, rc::Rc};
    openapp_widgets_testkit::on_main(|| {
        let renders = Rc::new(Cell::new(0_usize));
        let calls = renders.clone();
        let combo = Combobox::new(Signal::new(String::new()))
            .options(Signal::new(
                (0..100).map(|i| format!("Option {i}")).collect::<Vec<_>>(),
            ))
            .option_label(|s: &String| s.clone())
            .max_results(100)
            .option_renderer(move |label: &String, _| {
                calls.set(calls.get() + 1);
                Box::new(openapp_widgets::Text::new(label.clone()))
            });
        let body = combo.fresh_body_for_test();
        body.set_open_for_test(true);
        let mut runtime = runtime(0x7313);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(body));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 180.0,
            height: 48.0,
        });
        // w6-05b2-ii — the custom rows are MOUNTED nodes minted by the layout
        // .
        let prepared = renders.get();
        assert!(
            prepared > 0 && prepared <= 4,
            "mint only the band's rows, got {prepared}"
        );
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter);
        assert_eq!(
            renders.get(),
            prepared,
            "paint builds no row: it paints the mounted rows"
        );
        assert!(painter.calls.iter().any(|call| matches!(call, PaintCall::DrawParagraph { intrinsic_size, .. } if intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0)), "the mounted custom Text rows must draw real paragraphs");
    });
}
