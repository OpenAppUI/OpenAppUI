//! Real raster coverage of spreadsheet text overflow and its blockers.
use openapp_a11y::AxRole;
use openapp_geo::{
    space::{Content, Point},
    Size,
};
use openapp_grid::engine::{AxisMetrics, Frozen, Selection2D};
use openapp_model::CellAddr as Cell;
use openapp_model::{CellAddr, CellContent, CellRect, CellValue, SparseGridModel};
use openapp_platform::{headless::HeadlessHarness, query::Query};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{ScrollController, SheetCellAlignment, SheetCellPresentation, SheetView};
use openapp_widgets_testkit::on_main;
use std::rc::Rc;

fn put(m: &SparseGridModel<CellContent>, r: u32, c: u32, text: &str) {
    m.set_cell(
        CellAddr::new(r, c),
        CellContent::Value(CellValue::Text(text.into())),
    );
}
fn bounds(h: &mut HeadlessHarness<WidgetApp>, r: usize, c: usize) -> openapp_geo::Rect {
    h.find(Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|n| n.node.state.row_index == Some(r) && n.node.state.col_index == Some(c))
        .unwrap()
        .bounds
        .unwrap()
}
fn red(h: &mut HeadlessHarness<WidgetApp>, x0: f32, x1: f32, y0: f32, y1: f32) -> usize {
    let mut count = 0;
    for y in y0.ceil() as u32..y1.floor() as u32 {
        for x in x0.ceil() as u32..x1.floor() as u32 {
            let p = h.pixel_at_logical(x as f32, y as f32);
            if p[0] > 140 && p[1] < 100 && p[2] < 100 {
                count += 1;
            }
        }
    }
    count
}
#[test]
fn labels_overflow_empty_cells_and_respect_semantic_blockers() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::new());
        let label = "WWWW WWWW WWWW WWWW WWWW WWWW";
        for r in 0..8 {
            put(&model, r, 0, label);
        }
        put(&model, 1, 2, "BLOCK");
        put(&model, 2, 1, ""); // Blank-looking formula result: still occupied.
        put(&model, 3, 1, ""); // Style-only blank: host explicitly clears occupancy.
        model.merge(CellRect::new(4, 1, 4, 2)).unwrap();
        model.merge(CellRect::new(5, 0, 5, 1)).unwrap();
        let data = model.clone();
        let app = WidgetApp::new(move || {
            let mut selection = Selection2D::default();
            selection.click(Cell { row: 9, col: 5 });
            WidgetApp::root(
                SheetView::from_shared_model(data.clone())
                    .row_axis(AxisMetrics::new(12, 32.))
                    .col_axis(AxisMetrics::new(8, 80.))
                    .selection(Signal::new(selection))
                    .text_overflow(true)
                    .cell_presentation(|c| {
                        let mut sync_fixture = SheetCellPresentation::default();
                        sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                        sync_fixture.background = (c.addr().row == 3 && c.addr().col == 1)
                            .then(|| openapp_paint::Color::rgb(180, 220, 255).into());
                        sync_fixture.overflow_occupied =
                            (c.addr().row == 3 && c.addr().col == 1).then_some(false);
                        sync_fixture.wrap = c.addr().row == 6;
                        sync_fixture.numeric = c.addr().row == 7;
                        sync_fixture.font_size = Some(16.);
                        sync_fixture
                    })
                    .width(600.)
                    .height(420.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.,
            height: 420.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        for r in 0..8 {
            let b = bounds(&mut h, r, 0);
            let x = b.origin.x;
            let y = b.origin.y;
            let overflow = red(
                &mut h,
                x + b.size.width + 2.,
                x + b.size.width + 76.,
                y + 2.,
                y + 30.,
            );
            assert_eq!(
                overflow > 10,
                matches!(r, 0 | 1 | 3),
                "row {r}: {overflow} red pixels"
            );
            if r == 1 {
                assert_eq!(
                    red(&mut h, x + 242., x + 390., y + 2., y + 30.),
                    0,
                    "must stop at BLOCK"
                );
            }
        }
        assert_eq!(model.occupied_cell_count(), 11);
        {
            let out = openapp_env::dump_dir("ledger/sheet-text-overflow");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::create_dir_all(&out).unwrap();
            h.snapshot()
                .write_png(&std::path::Path::new(&out).join("blockers.png"));
        }
    });
}
#[test]
fn offscreen_sources_and_alignment_remain_visible_without_crossing_frozen_panes() {
    on_main(|| {
        for frozen in [0, 1] {
            let model = Rc::new(SparseGridModel::new());
            put(&model, 0, 0, &"W".repeat(60));
            put(&model, 1, 5, &"W".repeat(60));
            put(&model, 2, 3, &"W".repeat(60));
            let data = model.clone();
            let scroll = ScrollController::new();
            let scrolling = scroll.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(data.clone())
                        .row_axis(AxisMetrics::new(20, 32.))
                        .col_axis(AxisMetrics::new(100, 80.))
                        .frozen(Frozen::new(0, frozen))
                        .scroll(scrolling.clone())
                        .text_overflow(true)
                        .cell_presentation(|c| {
                            let mut sync_fixture = SheetCellPresentation::default();
                            sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                            sync_fixture.font_size = Some(16.);
                            sync_fixture.alignment = match c.addr().row {
                                1 => SheetCellAlignment::End,
                                2 => SheetCellAlignment::Center,
                                _ => SheetCellAlignment::Start,
                            };
                            sync_fixture
                        })
                        .width(400.)
                        .height(230.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.,
                height: 230.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            scroll.scroll_to(Point::<Content>::new(160., 0.));
            h.tick_until_idle();
            for r in 0..3 {
                let b = bounds(&mut h, r, if frozen == 0 { 2 } else { 3 });
                let n = red(
                    &mut h,
                    b.origin.x + 4.,
                    b.origin.x + 70.,
                    b.origin.y + 2.,
                    b.origin.y + 30.,
                );
                assert_eq!(
                    n > 10,
                    !(frozen == 1 && r == 0),
                    "row {r}, frozen {frozen}: {n}"
                );
            }
            {
                let out = openapp_env::dump_dir("ledger/sheet-text-overflow");
                std::fs::create_dir_all(&out).unwrap();
                h.snapshot().write_png(
                    &std::path::Path::new(&out).join(format!("scrolled-frozen-{frozen}.png")),
                );
            }
        }
    });
}

#[test]
fn occupied_neighbor_edits_repaint_and_clearing_restores_every_pixel() {
    on_main(|| {
        let model = Rc::new(SparseGridModel::new());
        put(&model, 0, 0, &"W".repeat(30));
        let data = model.clone();
        let app = WidgetApp::new(move || {
            let mut selected = Selection2D::default();
            selected.click(Cell { row: 4, col: 4 });
            WidgetApp::root(
                SheetView::from_shared_model(data.clone())
                    .text_overflow(true)
                    .row_axis(AxisMetrics::new(20, 32.))
                    .col_axis(AxisMetrics::new(20, 80.))
                    .selection(Signal::new(selected))
                    .cell_presentation(|_| {
                        let mut sync_fixture = SheetCellPresentation::default();
                        sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                        sync_fixture.font_size = Some(16.);
                        sync_fixture
                    })
                    .width(400.)
                    .height(230.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.,
            height: 230.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let b = bounds(&mut h, 0, 1);
        let before = h.snapshot();
        assert!(
            red(
                &mut h,
                b.origin.x + 3.,
                b.origin.x + 75.,
                b.origin.y + 2.,
                b.origin.y + 30.
            ) > 10
        );
        put(&model, 0, 1, "");
        h.tick_until_idle();
        assert_eq!(
            red(
                &mut h,
                b.origin.x + 3.,
                b.origin.x + 75.,
                b.origin.y + 2.,
                b.origin.y + 30.
            ),
            0
        );
        model.set_cell(CellAddr::new(0, 1), CellContent::Empty);
        h.tick_until_idle();
        assert_eq!(
            h.snapshot().rgba(),
            before.rgba(),
            "clearing blocker must restore complete frame"
        );
        assert_eq!(
            bounds(&mut h, 0, 1),
            b,
            "paint overflow cannot change cell/AX geometry"
        );
    });
}

#[test]
fn opt_in_preserves_every_pixel_when_text_fits() {
    on_main(|| {
        let mut frames = Vec::new();
        for enabled in [false, true] {
            let model = SparseGridModel::new();
            for r in 0..5 {
                for c in 0..5 {
                    put(&model, r, c, "Fits");
                }
            }
            let model = Rc::new(model);
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(model.clone())
                        .text_overflow(enabled)
                        .row_axis(AxisMetrics::new(20, 32.))
                        .col_axis(AxisMetrics::new(20, 80.))
                        .width(400.)
                        .height(230.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.,
                height: 230.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            frames.push(h.snapshot().rgba().to_vec());
        }
        assert_eq!(
            frames[0], frames[1],
            "staged paint must preserve the default sheet"
        );
    });
}

#[test]
fn rtl_hidden_cells_actions_and_explicit_borders_keep_their_own_geometry() {
    on_main(|| {
        for direction in [
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            let model = Rc::new(SparseGridModel::new());
            for r in 0..3 {
                put(&model, r, 0, &"W".repeat(40));
            }
            put(&model, 2, 1, "hidden blocker");
            put(&model, 3, 1, &"W".repeat(40));
            let mut actions = openapp_widgets::SheetCellActions::new();
            actions.insert(
                CellAddr::new(1, 2),
                openapp_widgets::SheetCellAction::new(
                    "Blank control",
                    openapp_icons::OpenIcon::ChevronDown,
                ),
            );
            let actions = Rc::new(actions);
            let data = model.clone();
            let app = WidgetApp::new(move || {
                let mut cols = AxisMetrics::new(100, 80.);
                cols.set_hidden_ranges(std::iter::once(1..2));
                let mut selected = Selection2D::default();
                selected.click(Cell { row: 5, col: 5 });
                WidgetApp::root(
                    SheetView::from_shared_model(data.clone())
                        .text_overflow(true)
                        .row_axis(AxisMetrics::new(20, 32.))
                        .col_axis(cols)
                        .selection(Signal::new(selected))
                        .cell_actions(actions.clone())
                        .cell_presentation(|c| {
                            let mut sync_fixture = SheetCellPresentation::default();
                            sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                            sync_fixture.font_size = Some(16.);
                            sync_fixture.borders = (c.addr() == CellAddr::new(0, 2)).then(|| {
                                std::sync::Arc::new({
                                    let mut sync_fixture =
                                        openapp_widgets::SheetCellBorders::default();
                                    sync_fixture.left =
                                        Some(openapp_widgets::SheetCellBorder::new(
                                            3.,
                                            Some(openapp_paint::Color::rgb(0, 180, 0).into()),
                                            Default::default(),
                                            None,
                                        ));
                                    sync_fixture
                                })
                            });
                            sync_fixture
                        })
                        .width(400.)
                        .height(260.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.,
                height: 260.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            h.app_mut()
                .set_layout_direction(openapp_platform::WindowId::MAIN, direction);
            h.tick_until_idle();
            for r in 0..4 {
                let b = bounds(&mut h, r, 2);
                let n = red(
                    &mut h,
                    b.origin.x + if direction.is_rtl() { 35. } else { 5. },
                    b.origin.x + if direction.is_rtl() { 75. } else { 45. },
                    b.origin.y + 3.,
                    b.origin.y + 29.,
                );
                assert_eq!(n > 10, r == 0, "row {r}, {direction:?}: {n}");
            }
            let b = bounds(&mut h, 0, 2);
            let mut green = 0;
            for y in b.origin.y.ceil() as u32..(b.origin.y + b.size.height).floor() as u32 {
                for x in
                    (b.origin.x - 4.).ceil() as u32..(b.origin.x + b.size.width + 4.).floor() as u32
                {
                    let p = h.pixel_at_logical(x as f32, y as f32);
                    if p[1] > 120 && p[0] < 70 && p[2] < 70 {
                        green += 1;
                    }
                }
            }
            assert!(
                green > 60,
                "explicit border must stay above overflowing text: {green}"
            );
            assert_eq!(
                h.find(Query::role(AxRole::Button, Some("Blank control")))
                    .into_ax()
                    .len(),
                1
            );
            {
                let out = openapp_env::dump_dir("ledger/sheet-text-overflow");
                std::fs::create_dir_all(&out).unwrap();
                h.snapshot().write_png(
                    &std::path::Path::new(&out).join(format!("hidden-actions-{direction:?}.png")),
                );
            }
        }
    });
}

#[test]
fn empty_live_editor_blocks_neighbor_ink_and_escape_restores_it() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(SparseGridModel::new());
        put(&model, 0, 0, &"W".repeat(40));
        let data = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                SheetView::from_shared_model(data.clone())
                    .text_overflow(true)
                    .row_axis(AxisMetrics::new(20, 32.))
                    .col_axis(AxisMetrics::new(100, 80.))
                    .cell_presentation(|_| {
                        let mut sync_fixture = SheetCellPresentation::default();
                        sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                        sync_fixture.font_size = Some(16.);
                        sync_fixture
                    })
                    .width(400.)
                    .height(260.),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.,
            height: 260.,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        let target = h
            .find(Query::role(AxRole::Cell, None))
            .into_ax()
            .into_iter()
            .find(|n| n.node.state.row_index == Some(0) && n.node.state.col_index == Some(1))
            .unwrap();
        h.click_hit(&target);
        h.tick_until_idle();
        let b = target.bounds.unwrap();
        assert!(
            red(
                &mut h,
                b.origin.x + 5.,
                b.origin.x + 75.,
                b.origin.y + 4.,
                b.origin.y + 28.
            ) > 10
        );
        h.press_key(openapp_platform::Key::F2);
        h.tick_until_idle();
        assert_eq!(
            h.find(Query::role(AxRole::TextField, None)).into_ax().len(),
            1
        );
        assert_eq!(
            red(
                &mut h,
                b.origin.x + 5.,
                b.origin.x + 75.,
                b.origin.y + 4.,
                b.origin.y + 28.
            ),
            0
        );
        h.press_key(openapp_platform::Key::Escape);
        h.tick_until_idle();
        assert!(
            red(
                &mut h,
                b.origin.x + 5.,
                b.origin.x + 75.,
                b.origin.y + 4.,
                b.origin.y + 28.
            ) > 10
        );
        assert_eq!(
            model.occupied_cell_count(),
            1,
            "cancel must not materialize an empty blocker"
        );
    });
}

#[test]
fn app_width_fitter_paints_scientific_values_without_rewriting_ax_or_model() {
    on_main(|| {
        for (number, expected) in [(1e100, "1E+100"), (1e-100, "1E-100")] {
            let model = Rc::new(SparseGridModel::new());
            let original = number.to_string();
            put(&model, 0, 0, &original);
            put(&model, 1, 0, expected);
            let data = model.clone();
            let mut selection = Selection2D::default();
            selection.click(Cell { row: 8, col: 7 });
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(data.clone())
                        .row_axis(AxisMetrics::new(10, 32.))
                        .col_axis(AxisMetrics::new(8, 80.))
                        .selection(Signal::new(selection.clone()))
                        .text_overflow(true)
                        .cell_presentation(move |c| {
                            let mut sync_fixture = SheetCellPresentation::default();
                            sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                            sync_fixture.font_size = Some(16.);
                            sync_fixture.alignment = SheetCellAlignment::End;
                            sync_fixture.numeric = true;
                            sync_fixture.fit_text = (c.addr().row == 0).then(|| {
                                Rc::new(move |fits: &mut dyn FnMut(&str) -> bool| {
                                    fits(expected).then(|| expected.to_owned())
                                })
                                    as Rc<dyn Fn(&mut dyn FnMut(&str) -> bool) -> Option<String>>
                            });
                            sync_fixture
                        })
                        .width(400.)
                        .height(180.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.,
                height: 180.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            let a = bounds(&mut h, 0, 0);
            let b = bounds(&mut h, 1, 0);
            let mut ink = 0;
            for y in 1..31 {
                for x in 1..79 {
                    let mask = |p: [u8; 4]| p[0] > 140 && p[1] < 100 && p[2] < 100;
                    let actual =
                        mask(h.pixel_at_logical(a.origin.x + x as f32, a.origin.y + y as f32));
                    let reference =
                        mask(h.pixel_at_logical(b.origin.x + x as f32, b.origin.y + y as f32));
                    assert_eq!(
                        actual, reference,
                        "{number}, pixel{x},{y}: General must paint complete scientific notation"
                    );
                    ink += usize::from(actual);
                }
            }
            assert!(ink > 10);
            assert_eq!(model.occupied_cell_count(), 2);
            assert_eq!(
                model.cell(CellAddr::new(0, 0)),
                Some(CellContent::Value(CellValue::Text(original.clone())))
            );
            assert!(h
                .find(Query::role(AxRole::Cell, Some(&original)))
                .unique_ax()
                .is_some());
            {
                let out = openapp_env::dump_dir("ledger/sheet-text-overflow");
                std::fs::create_dir_all(&out).unwrap();
                std::fs::create_dir_all(&out).unwrap();
                h.snapshot()
                    .write_png(&std::path::Path::new(&out).join(if number > 1. {
                        "general-large.png"
                    } else {
                        "general-small.png"
                    }));
            }
        }
    });
}

#[test]
fn app_width_fitter_paints_complete_affixes_without_rewriting_ax_or_model() {
    on_main(|| {
        for (number, expected) in [(1e100, "($1E+100) kg"), (1e-100, "($1E-100) kg")] {
            let model = Rc::new(SparseGridModel::new());
            let original = number.to_string();
            put(&model, 0, 0, &original);
            put(&model, 1, 0, expected);
            let data = model.clone();
            let mut selection = Selection2D::default();
            selection.click(Cell { row: 8, col: 7 });
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(data.clone())
                        .row_axis(AxisMetrics::new(10, 32.))
                        .col_axis(AxisMetrics::new(8, 160.))
                        .selection(Signal::new(selection.clone()))
                        .text_overflow(true)
                        .cell_presentation(move |c| {
                            let mut sync_fixture = SheetCellPresentation::default();
                            sync_fixture.color = Some(openapp_paint::Color::rgb(220, 0, 0).into());
                            sync_fixture.font_size = Some(16.);
                            sync_fixture.alignment = SheetCellAlignment::End;
                            sync_fixture.numeric = c.addr().row == 0;
                            sync_fixture.fit_text = (c.addr().row == 0).then(|| {
                                Rc::new(move |fits: &mut dyn FnMut(&str) -> bool| {
                                    fits(expected).then(|| expected.to_owned())
                                })
                                    as Rc<dyn Fn(&mut dyn FnMut(&str) -> bool) -> Option<String>>
                            });
                            sync_fixture
                        })
                        .width(400.)
                        .height(180.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 400.,
                height: 180.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            let a = bounds(&mut h, 0, 0);
            let b = bounds(&mut h, 1, 0);
            assert!(
                (a.size.width - 160.).abs() < 1.,
                "Decorated reference must fit in its complete cell: {a:?}"
            );
            let mut ink = 0;
            for y in 1..31 {
                for x in 1..159 {
                    let mask = |p: [u8; 4]| p[0] > 140 && p[1] < 100 && p[2] < 100;
                    let actual =
                        mask(h.pixel_at_logical(a.origin.x + x as f32, a.origin.y + y as f32));
                    let reference =
                        mask(h.pixel_at_logical(b.origin.x + x as f32, b.origin.y + y as f32));
                    assert_eq!(
                        actual, reference,
                        "{number}, pixel{x},{y}: General must paint complete scientific notation"
                    );
                    ink += usize::from(actual);
                }
            }
            assert!(ink > 10);
            assert_eq!(model.occupied_cell_count(), 2);
            assert_eq!(
                model.cell(CellAddr::new(0, 0)),
                Some(CellContent::Value(CellValue::Text(original.clone())))
            );
            assert!(h
                .find(Query::role(AxRole::Cell, Some(&original)))
                .unique_ax()
                .is_some());
            {
                let out = openapp_env::dump_dir("ledger/sheet-text-overflow");
                std::fs::create_dir_all(&out).unwrap();
                std::fs::create_dir_all(&out).unwrap();
                h.snapshot()
                    .write_png(&std::path::Path::new(&out).join(if number > 1. {
                        "decorated-general-large.png"
                    } else {
                        "decorated-general-small.png"
                    }));
            }
        }
    });
}
