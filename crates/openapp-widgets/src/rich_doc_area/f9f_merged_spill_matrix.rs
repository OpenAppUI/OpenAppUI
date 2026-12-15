//! Actual opaque/transparent later-row covers over a merged native object.
use super::super::cell_row_projection::CellRowProjections;
use super::*;
#[derive(Clone, Default)]
struct Spill {
    handles: Rc<Cell<usize>>,
    event: Rc<Cell<Option<Rect<Committed>>>>,
    paint: Rc<RefCell<Vec<Rect<Local>>>>,
}
impl DocObjectRenderer for Spill {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 200.0,
            height: 40.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        self.paint.borrow_mut().push(bounds);
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
    fn handle(
        &self,
        payload: &dyn Any,
        _: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        bounds: Rect<Committed>,
    ) -> DocEmbedEvent {
        if !matches!(event, UiEvent::MouseDown { .. }) {
            return DocEmbedEvent::Ignored;
        }
        assert_eq!(*payload.downcast_ref::<u64>().unwrap(), 42);
        self.handles.set(self.handles.get() + 1);
        self.event.set(Some(bounds));
        DocEmbedEvent::Handled
    }
}
// Cross the actual committed-view pixel position once into native Window input.
fn spill_point(
    h: &Harness,
    composing: bool,
    anchor: CellAddr,
    neighbor_addr: CellAddr,
) -> Point<openapp_geo::space::Window> {
    read(h, |area| {
        let bounds = area.layout_bounds.get().unwrap();
        let prepared = if composing {
            Some(
                area.handle()
                    .cached_preedit_prepared(area.preedit_wrap_width(bounds.size.width))
                    .unwrap()
                    .0,
            )
        } else {
            None
        };
        let current = prepared.as_ref().map(|prepared| {
            let PreparedPreeditScope::Cell(current) = &prepared.scope else {
                panic!("actual accepted current cell")
            };
            current
        });
        let tx = area.current_query_view(bounds).unwrap();
        let DocViewTransform::Paged(geometry) = &tx else {
            panic!("native paged merged source")
        };
        let index = area.index.borrow();
        let entry = &index.entries()[0];
        for slice in geometry
            .pages
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| slice.block_index == 0)
        {
            let cells: Vec<_> = CellRowProjections::fragment(entry, slice)
                .unwrap()
                .flat_map(|row| row.cells())
                .collect();
            let Some(mut cell) = cells.iter().copied().find(|cell| cell.addr == anchor) else {
                continue;
            };
            let Some(neighbor) = cells
                .iter()
                .copied()
                .find(|cell| cell.addr == neighbor_addr)
            else {
                continue;
            };
            if let Some(current) = current {
                let Some(place) = current.at(slice.page, slice.column) else {
                    continue;
                };
                cell = cell.with_source(&current.cell, Some(&place.paragraphs));
            }
            let column = geometry
                .column_window_origin(slice.page, slice.column)
                .unwrap();
            let paper = geometry.column_rect(slice.page, slice.column).unwrap();
            let paper = Rect::new(column.x, column.y, paper.size.width, paper.size.height);
            let table = Point::new(
                column.x + entry.indent * geometry.zoom,
                column.y + slice.col_top,
            );
            let slot = neighbor.slot();
            let neighbor = Rect::new(
                table.x + slot.origin.x * geometry.zoom,
                table.y + slot.origin.y * geometry.zoom,
                slot.size.width * geometry.zoom,
                slot.size.height * geometry.zoom,
            );
            for paragraph in cell
                .paragraphs()
                .filter(|paragraph| paragraph.paragraph == 4)
            {
                let byte = cell.source.paras[4].object_bytes[0];
                if !paragraph.owns_object_byte(byte) {
                    continue;
                }
                let native = paragraph.shaped.placeholder_rects()[0];
                let full =
                    paragraph.to_view(column, slice.col_top, entry.indent, native, geometry.zoom);
                let candidate = paragraph
                    .physical_clip(paper, table, geometry.zoom)
                    .and_then(|clip| full.intersection(clip))
                    .and_then(|rect| rect.intersection(neighbor))
                    .and_then(|rect| rect.intersection(bounds));
                if let Some(rect) =
                    candidate.filter(|rect| rect.size.width > 4.0 && rect.size.height > 4.0)
                {
                    return Point::new(
                        rect.origin.x + rect.size.width * 0.5,
                        rect.origin.y + rect.size.height * 0.5,
                    );
                }
            }
        }
        panic!("the real original merged object must spill into a later covered-row neighbor on its actual paper band")
    })
}
fn check_spill(composing: bool, opaque: bool) {
    openapp_widgets_testkit::on_main(move || {
        for rtl in [false, true] {
            for zoom in [1.0, 2.0] {
                // Native objects extend physically right in both layout directions.
                // Keep the later original-row neighbor on that actual spill side.
                let first_col = if rtl { 1 } else { 0 };
                let neighbor_col = if rtl { 0 } else { 2 };
                let anchor = CellAddr::new(1, first_col);
                let neighbor = CellAddr::new(2, neighbor_col);
                openapp_text::install_default_text_model_registry_factory();
                let mut source = RichDocModel::new();
                source.push_table(3, 3);
                assert!(source.set_page_setup(
                    (PageSetup::default())
                        .with_column_rule(None)
                        .with_columns(Default::default())
                        .with_page_width(300.0)
                        .with_page_height(160.0)
                        .with_margin_top(20.0)
                        .with_margin_bottom(20.0)
                        .with_margin_left(20.0)
                        .with_margin_right(20.0)
                        .with_column_count(2)
                        .with_column_gap(20.0)
                ));
                assert!(source.set_table_cell(
                    0,
                    CellAddr::new(0, 0),
                    StyledParagraphCell::with_text("H", RichStyle::plain())
                ));
                assert!(source.merge_table_cells(0, openapp_model::CellRect::new(0, 0, 0, 2)));
                assert!(source.set_table_header_rows(0, 1));
                let mut cell = StyledParagraphCell::default()
                    .with_props(Default::default())
                    .with_paras(
                        (0..4)
                            .map(|_| {
                                openapp_text::CellParagraph::default()
                                    .with_text(StyledString::with_text("N", RichStyle::plain()))
                                    .unwrap()
                            })
                            .collect(),
                    );
                let mut object = openapp_text::CellParagraph::default();
                let id = object.text.insert_object(BytePos(0), Rc::new(42_u64));
                cell.paras.push(object);
                assert!(source.set_table_cell(0, anchor, cell));
                for row in 1..3 {
                    assert!(source.resize_row(0, row, 60.0));
                    assert!(source.set_table_cell_props(
                        0,
                        CellAddr::new(row, neighbor_col),
                        DocCellProps::default().with_fill(Some(Color::rgba(
                            21,
                            171,
                            47,
                            if opaque { 255 } else { 0 }
                        )))
                    ));
                }
                assert!(source.merge_table_cells(
                    0,
                    openapp_model::CellRect::new(1, first_col, 2, first_col + 1)
                ));
                source.push_paragraph("parked body", RichStyle::plain());
                let model = SharedRichDocModel::new(source);
                let recorder = Spill::default();
                let hover = DocHoverReporter::default();
                let area = rich_doc_area_shared(model.clone())
                    .font_size(16.0)
                    .paged(true)
                    .object_renderer(recorder.clone())
                    .with_hover_reporter(hover.clone());
                let handle = area.handle();
                handle.set_spellcheck(false);
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 760.0,
                    height: 2000.0,
                })
                .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                h.app_mut().set_layout_direction(
                    WindowId::MAIN,
                    if rtl {
                        openapp_geo::LayoutDirection::Rtl
                    } else {
                        openapp_geo::LayoutDirection::Ltr
                    },
                );
                handle.set_page_zoom(zoom);
                h.tick_until_idle();
                let tree = h
                    .app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .publish_full_ax_tree();
                let slot = tree
                    .nodes
                    .iter()
                    .find(|(_, node)| {
                        node.role() == accesskit::Role::Cell
                            && node.row_index() == Some(1)
                            && node.column_index() == Some(first_col as usize)
                    })
                    .unwrap()
                    .1
                    .bounds()
                    .unwrap();
                h.click_at(Point::new(
                    slot.x0 as f32 + TABLE_CELL_PADDING * zoom + 0.1,
                    slot.y0 as f32 + TABLE_CELL_PADDING * zoom + 8.0 * zoom,
                ));
                h.tick_until_idle();
                assert_eq!(
                    handle.active_cell(),
                    Some((handle.block_id_for_test(0), anchor))
                );
                h.dispatch_event(
                    &input_recipe::KeyDown {
                        key: openapp_platform::Key::Home,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                h.tick_until_idle();
                let version = model.revision();
                let parked = handle.caret();
                if composing {
                    h.dispatch_event(&UiEvent::ImeComposition {
                        preedit: "Q\n".into(),
                        cursor: Some((0, 0)),
                    });
                    h.tick_until_idle();
                }
                let point = spill_point(&h, composing, anchor, neighbor);
                let frame = h.snapshot();
                let pixel = (point.y as usize * frame.width() as usize + point.x as usize) * 4;
                let expected = if opaque {
                    [21, 171, 47, 255]
                } else {
                    [170, 31, 223, 255]
                };
                h.dispatch_event(&input_recipe::MouseMove::new(point).build());
                h.tick_until_idle();
                openapp_widgets_testkit::dump(
                    &mut h,
                    &format!(
                        "f9f-merged-spill-current{composing}-opaque{opaque}-rtl{rtl}-zoom{zoom}"
                    ),
                )
                .unwrap();
                assert_eq!(&frame.rgba()[pixel..pixel+4],expected,"actual native later-row fill and visible original object spill follow the same paint order");
                let hit = hover.target().unwrap();
                assert_eq!(hit.object, if opaque { None } else { Some(id) });
                assert_eq!(hit.cell, Some(if opaque { neighbor } else { anchor }));
                assert_eq!(model.revision(), version);
                assert_eq!(handle.caret(), parked);
                assert!(!recorder.paint.borrow().is_empty());
                assert!(recorder.paint.borrow().iter().all(|bounds|*bounds==Rect::new(0.0,0.0,200.0,40.0)),
                "actual native renderer receives the full original slot through its separate paper and occlusion clips");
                if composing {
                    h.dispatch_event(&UiEvent::ImeComposition {
                        preedit: String::new(),
                        cursor: None,
                    });
                    h.tick_until_idle();
                    assert_eq!(model.revision(), version);
                }
                if !opaque {
                    let point = spill_point(&h, false, anchor, neighbor);
                    h.dispatch_event(
                        &input_recipe::MouseDown {
                            pos: point,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 2,
                        }
                        .build(),
                    );
                    h.tick_until_idle();
                    h.dispatch_event(&input_recipe::MouseUp::new(point).build());
                    h.tick_until_idle();
                    assert_eq!(recorder.handles.get(), 1);
                    let bounds = recorder.event.get().unwrap();
                    assert_eq!(bounds.size.width, 200.0 * zoom);
                    assert_eq!(bounds.size.height, 40.0 * zoom);
                    assert_eq!(
                        handle.active_cell(),
                        Some((handle.block_id_for_test(0), anchor))
                    );
                    assert_eq!(handle.caret(), parked);
                    assert_eq!(model.revision(), version);
                } else {
                    assert_eq!(recorder.handles.get(), 0);
                }
            }
        }
    });
}
#[test]
fn committed_opaque_later_merged_row_owns_native_spill_pixels_and_hover_under_rtl_zoom() {
    check_spill(false, true);
}
#[test]
fn committed_transparent_later_merged_row_keeps_original_spill_hover_and_full_callback_under_rtl_zoom(
) {
    check_spill(false, false);
}
#[test]
fn current_opaque_later_merged_row_owns_native_spill_pixels_and_hover_under_rtl_zoom() {
    check_spill(true, true);
}
#[test]
fn current_transparent_later_merged_row_keeps_original_spill_hover_and_full_callback_under_rtl_zoom(
) {
    check_spill(true, false);
}
