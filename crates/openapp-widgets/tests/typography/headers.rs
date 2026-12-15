use openapp_geo::{Point, Size};
use openapp_model::{
    CellAddr, CellContent, CellValue, ColumnSpec, ColumnWidth, Notifier, SparseGridModel,
    TableChange, TableModel,
};
use openapp_paint::{test_support::mock::MockPainter, Paragraph};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, tab_panel, table_view, SheetView};
use openapp_widgets_testkit::{on_main, test_box};
struct Model {
    cols: Vec<ColumnSpec<u32>>,
    notifier: Notifier<TableChange>,
}
impl TableModel for Model {
    type Item = u32;
    type ColumnId = u32;
    fn row_count_untracked(&self) -> usize {
        3
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u32>] {
        &self.cols
    }
    fn cell_untracked(&self, r: usize, _: u32) -> Option<u32> {
        (r < 3).then_some(r as u32)
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}
fn probe(kind: u8, explicit: bool, scale: f32, vertical: bool) {
    on_main(move || {
        let prefs = AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut a = saved;
        a.text_scale = scale;
        AccessibilityPreferences::set_system_for_test(a);
        let source = Signal::new(18.);
        let selected = Signal::new(0);
        let row = Signal::new(openapp_model::Selection::<usize>::default());
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            let w: Box<dyn Widget> = match kind {
                0 => {
                    let w = table_view(Model {
                        cols: vec![ColumnSpec::new(0, "Alpha", ColumnWidth::Fixed(200.))
                            .with_resizable(true)],
                        notifier: Notifier::<TableChange>::new(),
                    })
                    .selection(row.clone(), |table_row| table_row.index());
                    Box::new(if explicit {
                        openapp_widget::Styled::font_size(w, source.clone())
                    } else {
                        w
                    })
                }
                1 => {
                    let w = tab_panel(selected.clone())
                        .tab(0, "Alpha", test_box(200., 100.))
                        .tab(1, "Bravo", test_box(200., 100.));
                    let w = if explicit {
                        openapp_widget::Styled::font_size(w, source.clone())
                    } else {
                        w
                    };
                    Box::new(if vertical {
                        w.position(openapp_widgets::TabPosition::Leading)
                    } else {
                        w
                    })
                }
                _ => {
                    let m = SparseGridModel::new();
                    m.set_cell(CellAddr::new(0, 0), CellContent::Value(CellValue::Int(77)));
                    {
                        let w = SheetView::new(m)
                            .row_axis(openapp_grid::engine::AxisMetrics::new(3, 22.))
                            .col_axis(openapp_grid::engine::AxisMetrics::new(3, 80.));
                        Box::new(if explicit {
                            w.header_style(
                                openapp_widget::InkSurfaceStyle::new().font_size(source.clone()),
                            )
                        } else {
                            w
                        })
                    }
                }
            };
            Box::new(column().child(w)) as Box<dyn Widget>
        });
        let (root, _) = rt.insert_dyn_scoped(w);
        rt.set_root(root);
        let mut initial = Theme::light();
        initial.type_scale.small = 17.;
        initial.type_scale.caption = 17.;
        initial.type_scale.body = 17.;
        let theme = Signal::new(initial);
        rt.subscribe_theme(theme.clone());
        let view = Size {
            width: 600.,
            height: 400.,
        };
        rt.layout(view);
        for input in [18.0_f32, 24., 32., f32::NAN, 0., f32::INFINITY] {
            if !explicit && (!input.is_finite() || input <= 0.) {
                continue;
            }
            source.set(input);
            let size = (if input.is_finite() && input > 0. {
                input
            } else {
                17.
            }) * scale;
            let mut t = Theme::light();
            match kind {
                0 => t.type_scale.small = input,
                1 => t.type_scale.body = input,
                _ => t.type_scale.caption = input,
            };
            if !explicit {
                theme.set(t);
            }
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], view, &mut p);
            rt.tick(&[], view, &mut p);
            let key = openapp_text::LaidOutParagraph::from_simple_string(
                if kind == 2 { "A" } else { "Alpha" },
                size,
                openapp_style::ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light()),
                openapp_geo::LayoutDirection::Ltr,
            )
            .cache_key();
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                if kind == 2 { "A" } else { "Alpha" },
                size,
                openapp_style::ComputedStyle::from_theme(&Theme::light()).ink(&Theme::light()),
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size();
            // Color may differ for inactive or grid header ink; size and real glyph count are observable.
            let labels: Vec<_> = p
                .paragraph_records
                .iter()
                .filter(|r| r.glyph_count == if kind == 2 { 1 } else { 5 })
                .collect();
            assert!(!labels.is_empty(), "header must paint, key {key:?}");
            assert!(
                labels.iter().any(|r| r.intrinsic_size == expected),
                "header must consume live role: {:?}",
                labels.iter().map(|r| r.intrinsic_size).collect::<Vec<_>>()
            );
            if kind == 0 {
                let pos = Point::new(50., (size + 15.).max(28.) + 11.);
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(
                    row.peek().first().copied(),
                    Some(0),
                    "body hit-test starts below the live header"
                );
            } else if kind == 1 {
                let second = labels[1];
                let pos = Point::new(second.origin.x + 2., second.origin.y + 2.);
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(selected.peek(), 1, "painted second tab is actionable");
                selected.set(0);
            }
            SignalRuntime::flush();
            let mut discard = MockPainter::default();
            rt.tick(&[], view, &mut discard);
            rt.tick(&[], view, &mut discard);
        }
        AccessibilityPreferences::set_system_for_test(saved);
    });
}
#[test]
fn table_header_follows_small() {
    probe(0, false, 1., false)
}
#[test]
fn tabs_follow_body() {
    probe(1, false, 1., false)
}
#[test]
fn sheet_headers_follow_caption() {
    probe(2, false, 1., false)
}

#[test]
fn table_header_follows_override() {
    probe(0, true, 1., false)
}
#[test]
fn tabs_follow_override() {
    probe(1, true, 1., false)
}
#[test]
fn vertical_tabs_follow_override() {
    probe(1, true, 1., true)
}
#[test]
fn sheet_headers_follow_override() {
    probe(2, true, 1., false)
}
#[test]
fn table_header_scales_once() {
    probe(0, true, 1.5, false)
}
#[test]
fn tabs_scale_once() {
    probe(1, true, 1.5, false)
}
#[test]
fn sheet_headers_scale_once() {
    probe(2, true, 1.5, false)
}
