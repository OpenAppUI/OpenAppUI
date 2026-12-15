//! Native measurement uses live cell typography and wrapping.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_grid::engine::AxisMetrics;
use openapp_model::{CellAddr, CellContent, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{Accessible, InkSurfaceStyle, Sizable, WidgetApp};
use openapp_widgets::{SheetCellPresentation, SheetEditSession, SheetView};
use std::{cell::RefCell, rc::Rc};

#[test]
fn measured_cell_text_tracks_live_fonts_wrap_hard_lines_and_invalid_fallback() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let font = Signal::new(None::<f32>);
        let wrap = Signal::new(false);
        let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
        let bind = session.clone();
        let size = font.clone();
        let wrapping = wrap.clone();
        let app = WidgetApp::new(move || {
            let font = size.clone();
            let wrap = wrapping.clone();
            let sheet = SheetView::from_shared_model(model.clone())
                .col_axis(AxisMetrics::new(8, 120.0))
                .cell_style(InkSurfaceStyle::new().font_size(12.0))
                .cell_presentation(move |_| {
                    let mut sync_fixture = SheetCellPresentation::default();
                    sync_fixture.font_size = font.get();
                    sync_fixture.wrap = wrap.get();
                    sync_fixture
                });
            *bind.borrow_mut() = Some(sheet.edit_session());
            WidgetApp::root(sheet.width(450.0).height(250.0))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let session = session.borrow().clone().unwrap();
        let addr = CellAddr::new(0, 0);
        let normal = session.measure_cell_text(addr, "Typography");
        font.set(Some(24.0));
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        let large = session.measure_cell_text(addr, "Typography");
        assert!(large.width > normal.width * 1.7);
        assert!(large.height > normal.height * 1.5);
        for invalid in [f32::NAN, f32::INFINITY, 0.0, -2.0] {
            font.set(Some(invalid));
            {
                for _ in 0..2 {
                    h.tick();
                }
            };
            let measured = session.measure_cell_text(addr, "Typography");
            assert!((measured.width - normal.width).abs() < 0.1);
            assert!((measured.height - normal.height).abs() < 0.1);
        }
        font.set(Some(18.0));
        wrap.set(true);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        let text =
            "Reliable native spreadsheets preserve every word across multiple wrapped lines.";
        let wrapped = session.measure_cell_text(addr, text);
        let natural = session.measure_unwrapped_cell_text(addr, text);
        assert!(
            wrapped.height > natural.height * 3.0,
            "{wrapped:?} / {natural:?}"
        );
        assert!(natural.width > wrapped.width * 3.0);
        wrap.set(false);
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        let single = session.measure_cell_text(addr, "First line");
        let hard_lines = session.measure_cell_text(addr, "First line\nSecond line\nThird line");
        assert!(hard_lines.height > single.height * 2.0);
    });
}

#[test]
fn family_measurement_and_real_single_multiline_editor_carets_use_the_same_faces() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut fonts = openapp_text::FontCollection::new();
        for (family, bytes) in [
            (
                "Noto Sans Mono",
                include_bytes!("../../../openapp-text/test_fonts/NotoSansMono-Regular.ttf")
                    .as_slice(),
            ),
            (
                "Noto Serif",
                include_bytes!("../../../openapp-text/test_fonts/NotoSerif-Regular.ttf").as_slice(),
            ),
            (
                "Noto Serif",
                include_bytes!("../../../openapp-text/test_fonts/NotoSerif-BoldItalic.ttf")
                    .as_slice(),
            ),
        ] {
            let font = openapp_text::Font::from_bytes(bytes).expect("bundled font must decode");
            fonts.register_font(&font, family);
        }
        assert!(openapp_text::install_font_collection(&fonts));
        for multiline in [false, true] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(openapp_model::CellValue::Text("iiiiiiii".into())),
            );
            let family = Signal::new("Noto Sans Mono".to_string());
            let face = family.clone();
            let session: Rc<RefCell<Option<SheetEditSession>>> = Rc::new(RefCell::new(None));
            let bind = session.clone();
            let app = WidgetApp::new(move || {
                let f = face.clone();
                let sheet = SheetView::from_shared_model(model.clone())
                    .editor_multiline(multiline)
                    .row_axis(AxisMetrics::new(10, 40.0))
                    .col_axis(AxisMetrics::new(4, 240.0))
                    .cell_presentation(move |_| {
                        let mut sync_fixture = SheetCellPresentation::default();
                        sync_fixture.font_family = Some(f.get().into());
                        sync_fixture.font_size = Some(20.0);
                        sync_fixture.font_weight = Some(openapp_style::FontWeight::Bold);
                        sync_fixture.font_style = Some(openapp_style::FontStyle::Italic);
                        sync_fixture
                    });
                *bind.borrow_mut() = Some(sheet.edit_session());
                WidgetApp::root(sheet.width(450.0).height(260.0))
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.0,
                height: 300.0,
            })
            .unpainted()
            .install(app);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            let session = session.borrow().clone().unwrap();
            let addr = CellAddr::new(0, 0);
            for name in ["Noto Sans Mono", "Noto Serif"] {
                family.set(name.into());
                {
                    for _ in 0..3 {
                        h.tick();
                    }
                };
                let small = session.measure_unwrapped_cell_text(addr, "iiiiiiii").width;
                let wide = session.measure_unwrapped_cell_text(addr, "WWWWWWWW").width;
                let cell = h
                    .find(openapp_platform::query::Query::role(
                        openapp_a11y::AxRole::Cell,
                        None,
                    ))
                    .into_ax()
                    .into_iter()
                    .find(|c| {
                        c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0)
                    })
                    .unwrap();
                h.click_hit(&cell);
                h.press_key(openapp_platform::Key::F2);
                {
                    for _ in 0..4 {
                        h.tick();
                    }
                };
                let field = session.text_editor().unwrap();
                let mut positions = Vec::new();
                for value in ["iiiiiiii", "WWWWWWWW"] {
                    field.set_text(value);
                    field.caret_to_end();
                    {
                        for _ in 0..3 {
                            h.tick();
                        }
                    };
                    let focused = h.focused_widget().unwrap();
                    let rt = h.app().runtime(h.window_id()).unwrap();
                    let x = rt
                        .arena()
                        .caret_view_for(focused, |v| v.local_rect().unwrap().origin.x)
                        .unwrap();
                    positions.push(x);
                }
                if name == "Noto Sans Mono" {
                    assert!((small - wide).abs() < 0.1);
                    assert!((positions[0] - positions[1]).abs() < 0.1);
                } else {
                    assert!(wide > small * 2.0);
                    assert!(positions[1] - positions[0] > small);
                }
                assert!(
                    ((positions[1] - positions[0]) - (wide - small)).abs() < 1.0,
                    "{name}: {positions:?} / {small} {wide}"
                );
                h.press_key(openapp_platform::Key::Escape);
                {
                    for _ in 0..3 {
                        h.tick();
                    }
                };
            }
        }
    });
}

#[test]
fn lazy_font_picker_inside_a_modal_opens_filters_selects_and_dismisses_without_leaking_mounts() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let chosen = Signal::new(String::new());
        let selected = chosen.clone();
        let shown = Signal::new(true);
        let app = WidgetApp::new(move || {
            openapp_widget::WidgetApp::root(
                openapp_widgets::column().child(
                    openapp_widgets::modal_dialog(
                        shown.clone(),
                        openapp_widgets::font_picker(selected.clone())
                            .families_lazy(|| {
                                vec![
                                    "Noto Sans".into(),
                                    "Noto Serif".into(),
                                    "Noto Sans Mono".into(),
                                ]
                            })
                            .accessibility_label("Family")
                            .width(300.0),
                    )
                    .title("Format"),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 640.0,
            height: 480.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let picker = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ComboBox,
                Some("Family"),
            ))
            .unique_ax()
            .unwrap();
        h.click_hit(&picker);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert!(h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ListBoxOption,
                Some("Noto Serif")
            ))
            .unique_ax()
            .is_some());
        h.type_str("Noto Serif");
        {
            for _ in 0..3 {
                h.tick();
            }
        };
        let serif = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ListBoxOption,
                Some("Noto Serif"),
            ))
            .unique_ax()
            .unwrap();
        h.click_hit(&serif);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert_eq!(chosen.peek(), "Noto Serif");
        assert!(h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::ListBox,
                None
            ))
            .unique_ax()
            .is_none());
        h.press_key(openapp_platform::Key::Escape);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert!(h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Dialog,
                None
            ))
            .unique_ax()
            .is_none());
    });
}

#[test]
fn explicit_model_default_column_width_overrides_view_default_on_mount_and_remount() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        model.set_col_width(2, 80.0);
        model.set_col_width(3, 120.0);
        for _ in 0..2 {
            let shared = model.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(shared.clone())
                        .col_axis(AxisMetrics::new(8, 126.0))
                        .width(700.0)
                        .height(250.0),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 760.0,
                height: 300.0,
            })
            .unpainted()
            .install(app);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            for (col, width) in [(0, 126.0), (2, 80.0), (3, 120.0)] {
                let cell = h
                    .find(openapp_platform::query::Query::role(
                        openapp_a11y::AxRole::Cell,
                        None,
                    ))
                    .into_ax()
                    .into_iter()
                    .find(|c| {
                        c.node.state.row_index == Some(0) && c.node.state.col_index == Some(col)
                    })
                    .unwrap();
                assert!(
                    (cell.bounds.unwrap().size.width - width).abs() < 0.1,
                    "column {col}: {:?}, expected {width}",
                    cell.bounds
                );
            }
        }
    });
}

#[test]
fn inherited_column_divider_drag_starts_from_the_visible_view_width() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let shared = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::from_shared_model(shared.clone())
                    .col_axis(AxisMetrics::new(8, 126.0))
                    .width(700.0)
                    .height(250.0),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let first = || {
            h.find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap()
            .bounds
            .unwrap()
        };
        let before = first();
        assert!((before.size.width - 126.0).abs() < 0.1);
        let start =
            openapp_geo::Point::new(before.origin.x + before.size.width, before.origin.y * 0.5);
        let finish = openapp_geo::Point::new(start.x + 20.0, start.y);
        h.drag(start, finish, 4);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        assert_eq!(model.col_width(0), 146.0);
        let after = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
            .unwrap()
            .bounds
            .unwrap();
        assert!((after.size.width - 146.0).abs() < 0.1, "{after:?}");
    });
}

#[test]
fn cleared_model_resizes_restore_configured_axis_points_and_ranges_in_live_cells() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let shared = model.clone();
        let app = WidgetApp::new(move || {
            let mut cols = AxisMetrics::new(6, 100.);
            cols.set_extent_range(1..5, 90.);
            cols.set_extent(2, 80.);
            let mut rows = AxisMetrics::new(6, 30.);
            rows.set_extent_range(1..5, 20.);
            rows.set_extent(2, 33.);
            WidgetApp::root(
                SheetView::from_shared_model(shared.clone())
                    .col_axis(cols)
                    .row_axis(rows)
                    .width(700.)
                    .height(300.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.,
            height: 350.,
        })
        .unpainted()
        .install(app);
        {
            for _ in 0..4 {
                h.tick();
            }
        };
        let size = |h: &HeadlessHarness<WidgetApp>, index: usize| {
            h.find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                None,
            ))
            .into_ax()
            .into_iter()
            .find(|c| {
                c.node.state.row_index == Some(index) && c.node.state.col_index == Some(index)
            })
            .unwrap()
            .bounds
            .unwrap()
            .size
        };
        for _ in 0..2 {
            model.replace_resize_metadata([(1, 140.), (2, 170.)], [(1, 50.), (2, 75.)]);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            assert_eq!(
                size(&h, 1),
                Size {
                    width: 140.,
                    height: 50.
                }
            );
            assert_eq!(
                size(&h, 2),
                Size {
                    width: 170.,
                    height: 75.
                }
            );
            model.replace_resize_metadata([], []);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            assert_eq!(
                size(&h, 1),
                Size {
                    width: 90.,
                    height: 20.
                }
            );
            assert_eq!(
                size(&h, 2),
                Size {
                    width: 80.,
                    height: 33.
                }
            );
        }
    });
}

#[test]
fn million_row_headers_keep_localized_ink_inside_the_band_and_route_clicks_in_both_directions() {
    on_main(|| {
        for (tag, direction) in [
            ("en-US", openapp_geo::LayoutDirection::Ltr),
            ("ar-EG", openapp_geo::LayoutDirection::Rtl),
        ] {
            let selected = Signal::new(openapp_grid::engine::Selection2D::default());
            let selection = selected.clone();
            let scroll = openapp_widgets::ScrollController::new();
            let scrolled = scroll.clone();
            let locale: openapp_widgets::Locale = tag.parse().unwrap();
            let header_size = Signal::new(18.);
            let size = header_size.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::new(SparseGridModel::<CellContent>::new())
                        .row_axis(AxisMetrics::new(1_048_576, 30.))
                        .col_axis(AxisMetrics::new(8, 100.))
                        .locale(locale.clone())
                        .selection(selection.clone())
                        .scroll(scrolled.clone())
                        .header_style(
                            InkSurfaceStyle::new()
                                .font_size(size.clone())
                                .padding(openapp_geo::Insets::symmetric(0., 6.)),
                        )
                        .width(700.)
                        .height(350.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.,
                height: 350.,
            })
            .unpainted()
            .install(app);
            h.app_mut()
                .set_layout_direction(openapp_platform::WindowId::MAIN, direction);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            scroll.scroll_to(openapp_geo::space::Point::new(
                0.,
                (1_048_576 - 8) as f32 * 30.,
            ));
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            let cells = h
                .find(openapp_platform::query::Query::role(
                    openapp_a11y::AxRole::Cell,
                    None,
                ))
                .into_ax();
            assert!(cells.len() < 200);
            let cell = cells
                .into_iter()
                .filter(|c| c.node.state.col_index == Some(0))
                .max_by_key(|c| c.node.state.row_index)
                .unwrap();
            let row = cell.node.state.row_index.unwrap();
            assert!(row > 1_048_560);
            let r = cell.bounds.unwrap();
            let (left, right) = if direction == openapp_geo::LayoutDirection::Ltr {
                (0., r.origin.x)
            } else {
                (r.origin.x + r.size.width, 700.)
            };
            assert!(
                right - left > 70.,
                "measured seven-digit header: {left}..{right}"
            );
            let mut ink = Vec::new();
            for y in
                r.origin.y.ceil() as usize + 7..(r.origin.y + r.size.height).floor() as usize - 7
            {
                for x in left.ceil() as usize + 1..right.floor() as usize - 1 {
                    let p = h.pixel_at_logical(x as f32, y as f32);
                    if p[0] < 140 && p[1] < 140 && p[2] < 140 {
                        ink.push(x);
                    }
                }
            }
            assert!(!ink.is_empty());
            assert!(*ink.iter().min().unwrap() as f32 >= left + 4.);
            assert!(*ink.iter().max().unwrap() as f32 <= right - 4.);
            h.click_at(openapp_geo::Point::new(
                (left + right) / 2.,
                r.origin.y + r.size.height / 2.,
            ));
            {
                for _ in 0..3 {
                    h.tick();
                }
            };
            assert_eq!(selected.peek().active().row as usize, row);
            assert_eq!(
                selected.peek().mode(),
                openapp_grid::engine::SelectionAxis::Rows
            );
            header_size.set(24.);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            let changed = h
                .find(openapp_platform::query::Query::role(
                    openapp_a11y::AxRole::Cell,
                    None,
                ))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_index == Some(row) && c.node.state.col_index == Some(0))
                .unwrap()
                .bounds
                .unwrap();
            let new_width = if direction == openapp_geo::LayoutDirection::Ltr {
                changed.origin.x
            } else {
                700. - changed.origin.x - changed.size.width
            };
            assert!(
                new_width > right - left + 15.,
                "reactive header type must invalidate the measured cache"
            );
        }
    });
}

#[test]
fn scaled_resize_overlay_and_divider_drags_keep_model_sizes_in_document_units() {
    on_main(|| {
        for scale in [0.85, 1.15] {
            let model = Rc::new(SparseGridModel::<CellContent>::new());
            model.replace_resize_metadata([(0, 120.)], [(0, 40.)]);
            let shared = model.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(shared.clone())
                        .row_axis(AxisMetrics::new(20, 30. * scale))
                        .col_axis(AxisMetrics::new(8, 100. * scale))
                        .resize_scale(scale)
                        .width(700.)
                        .height(350.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 700.,
                height: 350.,
            })
            .unpainted()
            .install(app);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            let cell = |h: &HeadlessHarness<WidgetApp>| {
                h.find(openapp_platform::query::Query::role(
                    openapp_a11y::AxRole::Cell,
                    None,
                ))
                .into_ax()
                .into_iter()
                .find(|c| c.node.state.row_index == Some(0) && c.node.state.col_index == Some(0))
                .unwrap()
                .bounds
                .unwrap()
            };
            let r = cell(&h);
            assert!((r.size.width - 120. * scale).abs() < 0.1);
            assert!((r.size.height - 40. * scale).abs() < 0.1);
            let from = openapp_geo::Point::new(r.origin.x + r.size.width, r.origin.y / 2.);
            let to = openapp_geo::Point::new(from.x + 20. * scale, from.y);
            h.drag(from, to, 4);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            assert!((model.col_width(0) - 140.).abs() < 0.2);
            let r = cell(&h);
            let from = openapp_geo::Point::new(r.origin.x / 2., r.origin.y + r.size.height);
            let to = openapp_geo::Point::new(from.x, from.y + 10. * scale);
            h.drag(from, to, 4);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            assert!((model.row_height(0).unwrap() - 50.).abs() < 0.2);
            model.replace_resize_metadata([], []);
            {
                for _ in 0..4 {
                    h.tick();
                }
            };
            let r = cell(&h);
            assert!((r.size.width - 100. * scale).abs() < 0.1);
            assert!((r.size.height - 30. * scale).abs() < 0.1);
        }
    });
}

#[test]
fn complete_unwrapped_measure_and_editor_occurrences_use_native_owners() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::<CellContent>::new());
        let addr = CellAddr::new(0, 0);
        model.set_cell(
            addr,
            CellContent::Value(openapp_model::CellValue::Text("source".into())),
        );
        let data = model.clone();
        let session = Rc::new(RefCell::new(None));
        let store = session.clone();
        let count = Signal::new(0usize);
        let observed = count.clone();
        let mut h = openapp_widgets_testkit::mount(
            Size {
                width: 480.,
                height: 260.,
            },
            move || {
                let sheet = SheetView::from_shared_model(data)
                    .col_axis(AxisMetrics::new(8, 120.))
                    .editor_keys(openapp_widgets::KeyClaim::Only(vec![
                        openapp_platform::Key::F6,
                    ]))
                    .width(480.)
                    .height(260.);
                sheet.editor_key_claimed().listen(move |event| {
                    assert_eq!(event.key, openapp_platform::Key::F6);
                    observed.update(|n| *n += 1);
                });
                *store.borrow_mut() = Some(sheet.edit_session());
                sheet
            },
        );
        let session = session.borrow().clone().unwrap();
        let one = session
            .measure_complete_unwrapped_cell_text(addr, "source")
            .expect("complete native line");
        let two = session
            .measure_complete_unwrapped_cell_text(addr, "source\nsource")
            .expect("complete native hard lines");
        assert!(
            two.height > one.height * 1.5,
            "hard lines retain native layout"
        );
        assert!(
            (two.width - one.width).abs() < 0.1,
            "hard lines do not concatenate their widths"
        );
        let cell = h
            .find(openapp_platform::query::Query::role(
                openapp_a11y::AxRole::Cell,
                Some("source"),
            ))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.state.row_index == Some(0) && hit.node.state.col_index == Some(0))
            .unwrap();
        h.click_hit(&cell);
        h.press_key(openapp_platform::Key::F2);
        h.tick_until_idle();
        assert!(session.is_editing());
        h.press_key(openapp_platform::Key::F6);
        h.tick_until_idle();
        assert_eq!(
            count.peek(),
            1,
            "the native child forwards one claimed occurrence"
        );
        assert_eq!(session.text(), "source");
        h.press_key(openapp_platform::Key::Escape);
        h.tick_until_idle();
        assert!(!session.is_editing());
        assert_eq!(
            model.cell(addr),
            Some(CellContent::Value(openapp_model::CellValue::Text(
                "source".into()
            )))
        );
    });
}
