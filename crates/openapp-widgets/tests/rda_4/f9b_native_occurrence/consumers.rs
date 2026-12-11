//! Native consumer checks after the immutable two header originals.
use super::*;
use openapp_paint::{Color, Paint, RecordedParagraph};
use openapp_text::{
    BytePos, DocEmbedEvent, DocObjectRenderer, ObjectId, ObjectMeasureCtx, TextLayoutEngine,
    TextStyle,
};
use std::{cell::Cell, rc::Rc};
fn observed_cell_range(h: &HeadlessHarness<WidgetApp>) -> Option<(usize, usize)> {
    let rt = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = rt.arena();
    (arena.get(rt.root().unwrap()).unwrap() as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .unwrap()
        .cell_text_selection_for_test()
}
fn native_key(h: &mut HeadlessHarness<WidgetApp>, key: Key) {
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
}
fn first_point(h: &HeadlessHarness<WidgetApp>) -> Point {
    let page = page_window(h, 0);
    let column = setup(2).column_rect(0).unwrap();
    Point::new(
        page.origin.x + column.origin.x + 30.0,
        page.origin.y + column.origin.y + table_rule() + ROW * 0.5,
    )
}
#[test]
fn same_original_header_byte_refreshes_native_caret_on_another_physical_column_without_history() {
    on_main(|| {
        let (mut h, m, handle, _) = fixture(2, 1.0, false);
        let first = first_point(&h);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        let stride =
            setup(2).column_rect(1).unwrap().origin.x - setup(2).column_rect(0).unwrap().origin.x;
        let version = m.borrow_untracked().version();
        let parked = handle.caret();
        h.click_at(first);
        h.tick_until_idle();
        let before = handle.caret_rect_signal().peek().unwrap();
        let range = observed_cell_range(&h);
        h.click_at(second);
        h.tick_until_idle();
        let after = handle.caret_rect_signal().peek().unwrap();
        openapp_widgets_testkit::dump(&mut h, "f9b-same-address-second-column").unwrap();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_eq!(observed_cell_range(&h), range);
        assert!(
            (after.origin.x - before.origin.x - stride).abs() <= 1.0,
            "same byte must move the existing caret signal to the clicked copy"
        );
        assert!((after.origin.y - before.origin.y).abs() <= 1.0);
        assert_eq!(m.borrow_untracked().version(), version);
        assert_eq!(handle.caret(), parked);
        assert!(!handle.undo());
    });
}
#[test]
fn hover_over_another_header_copy_keeps_current_caret_and_accessibility_occurrence() {
    on_main(|| {
        let (mut h, m, handle, _) = fixture(2, 1.0, false);
        let first = first_point(&h);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        h.click_at(second);
        h.tick_until_idle();
        let caret = handle.caret_rect_signal().peek();
        let version = m.borrow_untracked().version();
        h.mouse_move(first);
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f9b-hover-other-copy").unwrap();
        assert_eq!(handle.caret_rect_signal().peek(), caret);
        assert_eq!(m.borrow_untracked().version(), version);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cell = &tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1;
        let rect = cell.bounds().unwrap();
        assert!(rect.x0 <= second.x as f64 && rect.x1 > second.x as f64);
        assert!(!handle.undo());
    });
}
#[test]
fn removing_the_repeat_receipt_falls_back_to_the_unique_original_without_exiting_cell_edit() {
    on_main(|| {
        let (mut h, m, handle, table) = fixture(2, 1.0, false);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        h.click_at(second);
        h.tick_until_idle();
        let repeated = handle.caret_rect_signal().peek().unwrap();
        let parked = handle.caret();
        assert!(handle.set_table_header_rows(table, 0));
        h.tick_until_idle();
        let canonical = handle.caret_rect_signal().peek().unwrap();
        openapp_widgets_testkit::dump(&mut h, "f9b-repeat-removed-canonical").unwrap();
        let stride =
            setup(2).column_rect(1).unwrap().origin.x - setup(2).column_rect(0).unwrap().origin.x;
        assert!((repeated.origin.x - canonical.origin.x - stride).abs() <= 1.0);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_eq!(handle.caret(), parked);
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "row0"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(handle.caret_rect_signal().peek(), Some(repeated));
        assert!(!handle.undo());
    });
}
#[test]
fn composition_and_commit_keep_the_chosen_header_copy_and_one_original_undo() {
    on_main(|| {
        let (mut h, m, handle, _) = fixture(2, 1.0, false);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        h.click_at(second);
        h.tick_until_idle();
        native_key(&mut h, Key::End);
        let version = m.borrow_untracked().version();
        let parked = handle.caret();
        let before = handle.caret_rect_signal().peek().unwrap();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "abc".into(),
            cursor: Some((3, 3)),
        });
        h.tick_until_idle();
        let candidate = handle.caret_rect_signal().peek().unwrap();
        assert!(candidate.origin.x >= before.origin.x);
        assert_eq!(m.borrow_untracked().version(), version);
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "row0"
        );
        openapp_widgets_testkit::dump(&mut h, "f9b-repeat-cell-preedit").unwrap();
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "abc".into() });
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "row0abc"
        );
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(3, 0)
                .flat_text(),
            "row3"
        );
        assert_eq!(handle.caret(), parked);
        assert!(handle.caret_rect_signal().peek().unwrap().origin.x >= before.origin.x);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "row0"
        );
        assert!(!handle.undo());
    });
}
#[test]
fn read_only_header_navigation_is_view_only_and_refused_right_press_does_not_switch_copy() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut original = RichDocModel::new();
        original.push_table(6, 1);
        for row in 0..6 {
            assert!(original.resize_row(0, row, ROW));
            assert!(original.set_table_row_can_split(0, row, false));
            assert!(original.set_table_cell(
                0,
                CellAddr::new(row, 0),
                StyledParagraphCell::with_text(format!("row{row}"), RichStyle::plain())
            ));
        }
        original.push_paragraph("parked body", RichStyle::plain());
        assert!(original.set_table_header_rows(0, 1));
        assert!(original.set_page_setup(setup(2)));
        let m = SharedRichDocModel::new(original);
        let read_only = openapp_signals::Signal::new(true);
        let area = rich_doc_area_shared(m.clone())
            .paged(true)
            .font_size(16.0)
            .read_only(read_only.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 150.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let first = first_point(&h);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        let version = m.borrow_untracked().version();
        let parked = handle.caret();
        h.click_at(second);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        let caret = handle.caret_rect_signal().peek();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: first,
                button: openapp_platform::MouseButton::Right,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(handle.caret_rect_signal().peek(), caret);
        h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "REFUSED".into(),
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(m.borrow_untracked().version(), version);
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            "row0"
        );
        assert_eq!(handle.caret(), parked);
        read_only.set(false);
        h.tick_until_idle();
        assert!(
            !handle.undo(),
            "navigation and refused input created no history even after editing is enabled"
        );
        openapp_widgets_testkit::dump(&mut h, "f9b-readonly-header-copy").unwrap();
    });
}
struct HeaderEquation {
    formula: RecordedParagraph,
    changes: Cell<usize>,
}
#[derive(Clone, Default)]
struct EquationProbe {
    handles: Rc<Cell<usize>>,
    bounds: Rc<Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>>,
    hover: openapp_widgets::DocHoverReporter,
}
impl DocObjectRenderer for EquationProbe {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 100.0,
            height: 22.0,
        }
    }
    fn describe(&self, _: &dyn Any) -> String {
        "header equation x² + y²".into()
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
        ctx.painter.draw_paragraph(
            &payload.downcast_ref::<HeaderEquation>().unwrap().formula,
            openapp_geo::space::Point::new(1.0, 1.0),
        );
    }
    fn handle(
        &self,
        payload: &dyn Any,
        _: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> DocEmbedEvent {
        if !matches!(event, openapp_platform::UiEvent::MouseDown { .. }) {
            return DocEmbedEvent::Ignored;
        }
        self.handles.set(self.handles.get() + 1);
        self.bounds.set(Some(bounds));
        let payload = payload.downcast_ref::<HeaderEquation>().unwrap();
        payload.changes.set(payload.changes.get() + 1);
        DocEmbedEvent::Changed
    }
}
fn equation_fixture(
    columns: u32,
    zoom: f32,
    rtl: bool,
) -> (
    HeadlessHarness<WidgetApp>,
    SharedRichDocModel,
    RichDocAreaHandle,
    EquationProbe,
    ObjectId,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut original = RichDocModel::new();
    original.push_table(6, 2);
    for row in 0..6 {
        assert!(original.resize_row(0, row, ROW));
        assert!(original.set_table_row_can_split(0, row, false));
        assert!(original.set_table_cell(
            0,
            CellAddr::new(row, 0),
            StyledParagraphCell::with_text(format!("row{row}"), RichStyle::plain())
        ));
    }
    let mut header = StyledParagraphCell::with_text("", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(HeaderEquation {
        formula: TextLayoutEngine::new()
            .layout(
                "x²+y²",
                &TextStyle::plain(14.0, Color::rgb(0, 0, 0)),
                48.0,
                openapp_geo::LayoutDirection::Ltr,
            )
            .recorded(),
        changes: Cell::new(0),
    });
    let id = header.paras[0].text.insert_object(BytePos(0), payload);
    // Put the object in the physical-left cell in either writing direction,
    // so its real100px box spills into the neighboring cell, not paper clipping.
    assert!(original.set_table_cell(0, CellAddr::new(0, u32::from(rtl)), header));
    original.push_paragraph("parked body", RichStyle::plain());
    assert!(original.set_table_header_rows(0, 1));
    assert!(original.set_page_setup(setup(columns)));
    let m = SharedRichDocModel::new(original);
    let probe = EquationProbe::default();
    let area = rich_doc_area_shared(m.clone())
        .paged(true)
        .font_size(16.0)
        .page_zoom(zoom)
        .object_renderer(probe.clone())
        .with_hover_reporter(probe.hover.clone());
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 150.0 * zoom,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    h.app_mut().set_layout_direction(
        WindowId::MAIN,
        if rtl {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        },
    );
    h.tick_until_idle();
    (h, m, handle, probe, id)
}
fn equation_ink_point(
    h: &mut HeadlessHarness<WidgetApp>,
    columns: u32,
    zoom: f32,
    _rtl: bool,
) -> Point {
    let page = page_window(h, usize::from(columns == 1));
    let column = setup(columns).column_rect(u32::from(columns == 2)).unwrap();
    let left = page.origin.x + column.origin.x * zoom;
    let top = page.origin.y + column.origin.y * zoom;
    let frame = h.snapshot();
    let mut pixels = Vec::new();
    for (i, pixel) in frame.rgba().chunks_exact(4).enumerate() {
        let x = (i % frame.width() as usize) as f32;
        let y = (i / frame.width() as usize) as f32;
        if pixel == [170, 31, 223, 255]
            && x >= left
            && x < left + column.size.width * zoom
            && y >= top
            && y < top + (ROW + table_rule()) * zoom
        {
            pixels.push(Point::new(x, y));
        }
    }
    assert!(
        pixels.len() > 100,
        "actual repeated header equation ink, independent of hit-test geometry"
    );
    if columns == 2 {
        let boundary = left + column.size.width * zoom * 0.5;
        // The fixture's original object cell is physically left even underRTL.
        pixels.retain(|point| point.x > boundary + 8.0 * zoom);
        assert!(!pixels.is_empty(), "native ink must really spill into the neighboring cell before testing its original owner");
    }
    let (min_x, max_x) = pixels
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p.x), hi.max(p.x))
        });
    let (min_y, max_y) = pixels
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p.y), hi.max(p.y))
        });
    Point::new((min_x + max_x) * 0.5, (min_y + max_y) * 0.5)
}
#[test]
fn repeated_header_equation_native_ink_hover_selection_callback_and_undo_keep_original_ids() {
    on_main(|| {
        for columns in [1, 2] {
            for zoom in [1.0, 2.0] {
                for rtl in [false, true] {
                    let (mut h, m, handle, probe, id) = equation_fixture(columns, zoom, rtl);
                    let original_column = u32::from(rtl);
                    let _ = continuation(&mut h, &handle, columns, zoom, rtl);
                    let point = equation_ink_point(&mut h, columns, zoom, rtl);
                    let parked = handle.caret();
                    let version = m.borrow_untracked().version();
                    h.mouse_move(point);
                    h.tick_until_idle();
                    let hover = probe.hover.target().unwrap();
                    assert_eq!(hover.object, Some(id));
                    assert_eq!(hover.cell, Some(CellAddr::new(0, original_column)));
                    assert_eq!(handle.active_cell(), None);
                    assert_eq!(m.borrow_untracked().version(), version);
                    h.click_at(point);
                    h.tick_until_idle();
                    assert_eq!(
                        handle.active_cell(),
                        Some((
                            handle.block_id_for_test(0),
                            CellAddr::new(0, original_column)
                        ))
                    );
                    assert_eq!(observed_cell_range(&h), Some((0, 1)));
                    assert_eq!(handle.caret(), parked);
                    assert_eq!(probe.handles.get(), 0);
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9b-header-equation-c{columns}-z{zoom}-rtl{rtl}"),
                    )
                    .unwrap();
                    h.dispatch_event(
                        &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
                    );
                    h.tick_until_idle();
                    assert_eq!(
                        m.borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .cell_or_default(0, original_column)
                            .flat_text(),
                        "Z"
                    );
                    assert!(handle.undo());
                    h.tick_until_idle();
                    let restored = m
                        .borrow_untracked()
                        .block(0)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, original_column);
                    assert_eq!(restored.paras[0].text.objects().next().unwrap().0, id);
                    drop(restored);
                    assert!(!handle.undo());
                    let tree = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .publish_full_ax_tree();
                    let cell = &tree
                        .nodes
                        .iter()
                        .find(|(_, n)| {
                            n.role() == accesskit::Role::Cell
                                && n.row_index() == Some(0)
                                && n.column_index() == Some(original_column as usize)
                        })
                        .unwrap()
                        .1;
                    assert_eq!(cell.label(), Some("header equation x² + y²"));
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: point,
                            button: openapp_platform::MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 2,
                        }
                        .build(),
                    );
                    h.tick_until_idle();
                    assert_eq!(probe.handles.get(), 1);
                    let bounds = probe.bounds.get().unwrap();
                    assert_eq!(
                        bounds.size,
                        Size {
                            width: 100.0 * zoom,
                            height: 22.0 * zoom
                        }
                    );
                    assert!(bounds.contains(openapp_geo::space::Point::new(point.x, point.y)));
                    assert_eq!(
                        m.borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .cell_or_default(0, original_column)
                            .paras[0]
                            .text
                            .object_version(id),
                        Some(1)
                    );
                    assert_eq!(
                        m.borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .cell_or_default(3, 0)
                            .flat_text(),
                        "row3"
                    );
                    assert_eq!(handle.caret(), parked);
                }
            }
        }
    });
}

#[test]
fn second_original_header_in_a_multirow_prefix_has_its_own_hit_and_accessibility_bounds() {
    on_main(|| {
        let (mut h, m, handle, table) = fixture(2, 1.0, false);
        let first = first_point(&h);
        h.click_at(first);
        h.tick_until_idle();
        assert!(handle.set_table_header_rows(table, 2));
        h.tick_until_idle();
        let (first, top) = continuation(&mut h, &handle, 2, 1.0, false);
        let point = Point::new(first.x, first.y + ROW + table_rule());
        let original = m.borrow_untracked().block(0).as_table().unwrap().row_id(1);
        let parked = handle.caret();
        h.click_at(point);
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(1, 0)))
        );
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cells: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(1)
                    && n.column_index() == Some(0)
            })
            .collect();
        assert_eq!(cells.len(), 1);
        let bounds = cells[0].1.bounds().unwrap();
        assert!(bounds.x0 <= point.x as f64 && bounds.x1 > point.x as f64);
        assert!((bounds.y0 as f32 - top - ROW - table_rule()).abs() <= 1.0);
        native_key(&mut h, Key::End);
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "!".into() }.build());
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(1, 0)
                .flat_text(),
            "row1!"
        );
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(3, 0)
                .flat_text(),
            "row3"
        );
        assert_eq!(handle.caret(), parked);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked().block(0).as_table().unwrap().row_id(1),
            original
        );
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(1, 0)
                .flat_text(),
            "row1"
        );
        openapp_widgets_testkit::dump(&mut h, "f9b-second-header-row-copy").unwrap();
    });
}
#[test]
fn deleted_original_header_identity_cannot_move_the_replacement_row_to_its_old_copy() {
    on_main(|| {
        let (mut h, m, handle, _) = fixture(2, 1.0, false);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        h.click_at(second);
        h.tick_until_idle();
        let deleted = m
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .row_id(0)
            .unwrap();
        let replacement = m
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .row_id(1)
            .unwrap();
        assert!(handle.delete_table_row(handle.block_id_for_test(0), 0));
        h.tick_until_idle();
        assert_eq!(
            m.borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .row_index(deleted),
            None
        );
        assert_eq!(
            m.borrow_untracked().block(0).as_table().unwrap().row_id(0),
            Some(replacement)
        );
        let tree = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let cell = &tree
            .nodes
            .iter()
            .find(|(_, n)| {
                n.role() == accesskit::Role::Cell
                    && n.row_index() == Some(0)
                    && n.column_index() == Some(0)
            })
            .unwrap()
            .1;
        let bounds = cell.bounds().unwrap();
        assert!(
            bounds.x1 < second.x as f64,
            "deleted stableRowId must not bias replacement row0 into old continuation"
        );
        openapp_widgets_testkit::dump(&mut h, "f9b-deleted-header-canonical").unwrap();
    });
}

#[test]
fn admitted_shift_press_on_same_original_header_refreshes_only_the_physical_copy() {
    on_main(|| {
        let (mut h, m, handle, _) = fixture(2, 1.0, false);
        let first = first_point(&h);
        let (second, _) = continuation(&mut h, &handle, 2, 1.0, false);
        h.click_at(first);
        h.tick_until_idle();
        let before = handle.caret_rect_signal().peek().unwrap();
        let version = m.borrow_untracked().version();
        let parked = handle.caret();
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: second,
                button: openapp_platform::MouseButton::Left,
                modifiers: Modifiers::NONE.with_shift(true),
                click_count: 1,
            }
            .build(),
        );
        h.tick_until_idle();
        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(second).build());
        h.tick_until_idle();
        let after = handle.caret_rect_signal().peek().unwrap();
        let stride =
            setup(2).column_rect(1).unwrap().origin.x - setup(2).column_rect(0).unwrap().origin.x;
        assert!((after.origin.x - before.origin.x - stride).abs() <= 1.0);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_eq!(handle.caret(), parked);
        assert_eq!(m.borrow_untracked().version(), version);
        assert!(!handle.undo());
        openapp_widgets_testkit::dump(&mut h, "f9b-shift-same-header-copy").unwrap();
    });
}

#[test]
fn composing_on_one_header_copy_keeps_other_copy_object_hover_on_its_actual_committed_ink() {
    on_main(|| {
        let (mut h, m, handle, probe, id) = equation_fixture(2, 1.0, false);
        let _ = continuation(&mut h, &handle, 2, 1.0, false);
        let chosen = equation_ink_point(&mut h, 2, 1.0, false);
        h.click_at(chosen);
        h.tick_until_idle();
        native_key(&mut h, Key::Home);
        let page = page_window(&h, 0);
        let column = setup(2).column_rect(0).unwrap();
        let frame = h.snapshot();
        let pixel = frame
            .rgba()
            .chunks_exact(4)
            .enumerate()
            .find_map(|(i, pixel)| {
                let x = (i % frame.width() as usize) as f32;
                let y = (i / frame.width() as usize) as f32;
                (pixel == [170, 31, 223, 255]
                    && x >= page.origin.x + column.origin.x
                    && x < page.origin.x + column.origin.x + column.size.width
                    && y >= page.origin.y + column.origin.y
                    && y < page.origin.y + column.origin.y + ROW)
                    .then_some(Point::new(x, y))
            })
            .expect("actual unchosen first-column committed equation ink");
        h.mouse_move(pixel);
        h.tick_until_idle();
        assert_eq!(
            probe
                .hover
                .target()
                .expect("committed baseline hover")
                .object,
            Some(id)
        );
        let version = m.borrow_untracked().version();
        let parked = handle.caret();
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "long long long long long long long long".into(),
            cursor: Some((0, 0)),
        });
        h.tick_until_idle();
        let after = h.snapshot();
        let offset = ((pixel.y as usize * after.width() as usize) + pixel.x as usize) * 4;
        assert_eq!(
            &after.rgba()[offset..offset + 4],
            &[170, 31, 223, 255],
            "unchosen copy still paints the committed object"
        );
        let caret = handle.caret_rect_signal().peek();
        let range = observed_cell_range(&h);
        h.mouse_move(pixel);
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "f9b-other-copy-committed-equation-during-preedit")
            .unwrap();
        let hover = probe
            .hover
            .target()
            .expect("actual committed native ink remains discoverable");
        assert_eq!(hover.object, Some(id));
        assert_eq!(hover.cell, Some(CellAddr::new(0, 0)));
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        assert_eq!(handle.caret_rect_signal().peek(), caret);
        assert_eq!(observed_cell_range(&h), range);
        assert_eq!(handle.caret(), parked);
        assert_eq!(m.borrow_untracked().version(), version);
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: String::new(),
            cursor: None,
        });
        h.tick_until_idle();
        assert!(!handle.undo());
    });
}

#[test]
fn f9e_actual_repeated_header_edge_uses_displayed_body_not_omitted_original_neighbors() {
    on_main(|| {
        for columns in [1, 2] {
            for zoom in [1.0_f32, 2.0] {
                for rtl in [false, true] {
                    let (mut h, m, handle, _) = fixture(columns, zoom, rtl);
                    let red = Color::rgb(220, 14, 7);
                    let blue = Color::rgb(13, 67, 221);
                    let green = Color::rgb(17, 181, 61);
                    let solid = |color, width| openapp_text::DocCellBorder::Solid { color, width };
                    for (row, borders) in [
                        (
                            0,
                            openapp_text::DocCellBorders::default().with_bottom(solid(red, 4.0)),
                        ),
                        (
                            1,
                            openapp_text::DocCellBorders::default().with_top(solid(green, 16.0)),
                        ),
                        (
                            2,
                            openapp_text::DocCellBorders::default().with_bottom(solid(green, 16.0)),
                        ),
                        (
                            3,
                            openapp_text::DocCellBorders::default().with_top(solid(blue, 8.0)),
                        ),
                    ] {
                        assert!(handle
                            .set_table_cell_properties(
                                handle.version_signal().peek(),
                                handle.block_id_for_test(0),
                                &[(
                                    CellAddr::new(row, 0),
                                    openapp_text::DocCellProps::default().with_borders(borders)
                                )]
                            )
                            .is_ok_and(|outcome| outcome.changed));
                    }
                    h.tick_until_idle();
                    handle.scroll_to_page(0);
                    h.tick_until_idle();
                    assert_eq!(
                        m.borrow_untracked()
                            .block(0)
                            .as_table()
                            .unwrap()
                            .header_rows(),
                        1
                    );
                    let first = page_window(&h, 0);
                    let col = setup(columns).column_rect(0).unwrap();
                    let sample=|page:openapp_geo::space::Rect<openapp_geo::space::Committed>,col:openapp_geo::space::Rect<openapp_geo::space::Local>|Point::new(
                page.origin.x+(col.origin.x+col.size.width*0.5)*zoom,
                page.origin.y+(col.origin.y+table_rule()+ROW+table_rule()*0.5)*zoom);
                    let pixel = |h: &mut HeadlessHarness<WidgetApp>, point: Point| {
                        assert!(point.x >= 0.0 && point.y >= 0.0);
                        let frame = h.snapshot();
                        let x = point.x.floor() as usize;
                        let y = point.y.floor() as usize;
                        assert!(x < frame.width() as usize && y < frame.height() as usize);
                        let at = 4 * (y * frame.width() as usize + x);
                        frame.rgba()[at..at + 4].to_vec()
                    };
                    assert_eq!(
                        pixel(&mut h, sample(first, col)),
                        vec![17, 181, 61, 255],
                        "actual initial row1 has the wider green top edge"
                    );
                    let _ = continuation(&mut h, &handle, columns, zoom, rtl);
                    let page = usize::from(columns == 1);
                    let column = u32::from(columns == 2);
                    let position = sample(
                        page_window(&h, page),
                        setup(columns).column_rect(column).unwrap(),
                    );
                    assert_eq!(pixel(&mut h,position),vec![13,67,221,255],"repeated row0 meets actual row3; omitted row1/row2 green edges cannot participate");
                    openapp_widgets_testkit::dump(
                        &mut h,
                        &format!("f9e-header-edge-cols{columns}-zoom{zoom}-rtl{rtl}"),
                    )
                    .unwrap();
                }
            }
        }
    });
}
