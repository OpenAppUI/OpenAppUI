//! Original source identity and the public low-level preparation boundary.
use super::*;

fn source_byte(mut address: DocAddress, byte: usize) -> DocAddress {
    match &mut address {
        DocAddress::Document { pos, .. }
        | DocAddress::Cell { pos, .. }
        | DocAddress::Region { pos, .. } => *pos = BytePos(byte),
    }
    address
}
#[test]
fn selected_field_composition_keeps_following_original_object_in_body_cell_and_region() {
    openapp_widgets_testkit::on_main(|| {
        for story in 0..3 {
            let mut model = RichDocModel::new();
            let prefix = "before ";
            assert!(model.set_page_setup(
                (openapp_text::PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(600.0)
                    .with_page_height(500.0)
                    .with_margin_top(72.0)
                    .with_margin_bottom(72.0)
                    .with_margin_left(72.0)
                    .with_margin_right(72.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            let at = match story {
                0 => {
                    model.insert_text(DocCaret::start(), prefix);
                    model
                        .address_of(ResolvedDocAddress::Document {
                            caret: DocCaret {
                                block: 0,
                                pos: BytePos(prefix.len()),
                            },
                            affinity: Affinity::Downstream,
                        })
                        .unwrap()
                }
                1 => {
                    model.insert_text(DocCaret::start(), "body");
                    model.insert_table_block(
                        DocCaret {
                            block: 0,
                            pos: BytePos(4),
                        },
                        1,
                        1,
                    );
                    assert!(model.set_table_cell(
                        1,
                        openapp_model::CellAddr::new(0, 0),
                        openapp_text::StyledParagraphCell::with_text(prefix, RichStyle::plain())
                    ));
                    model
                        .address_of(ResolvedDocAddress::Cell {
                            caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(prefix.len())),
                            affinity: Affinity::Downstream,
                        })
                        .unwrap()
                }
                _ => {
                    model.insert_text(DocCaret::start(), "body");
                    let region = model
                        .create_region(vec![RegionParagraphContent::default()
                            .with_text(StyledString::with_text(prefix, RichStyle::plain()))])
                        .unwrap();
                    model
                        .set_page_region(
                            PageRegionRole::Header,
                            Some(PageRegionBinding::new(region).with_settings(Default::default())),
                        )
                        .unwrap();
                    model
                        .address_of(ResolvedDocAddress::Region {
                            region,
                            paragraph: 0,
                            pos: BytePos(prefix.len()),
                            affinity: Affinity::Downstream,
                        })
                        .unwrap()
                }
            };
            let (after, field_id) = model
                .insert_field_selection(DocSelection::new(at), DocFieldKind::PageNumber)
                .unwrap();
            assert_eq!(
                model.edit_runs(
                    DocSelection::new(after.caret).with_anchor(Some(at)),
                    openapp_text::RunEdit::Color(Some(green()))
                ),
                Some(true)
            );
            let marker_at = after.caret;
            let marker_payload: Rc<dyn Any> = Rc::new(BodyMarker);
            let (after, marker_id) = model
                .insert_object_selection(after, Rc::clone(&marker_payload))
                .unwrap();
            model
                .edit_text(after, DocTextEdit::Insert(" tail"))
                .unwrap();
            let field_payload = model.object_at_address(at).unwrap().1;
            let jump = model
                .create_anchor(at, openapp_text::AnchorGravity::Before)
                .unwrap();
            let shared = openapp_text::SharedRichDocModel::new(model);
            let revision = shared.revision();
            let renderer = FieldPreeditRenderer {
                inner: Renderer {
                    field_calls: Rc::new(Cell::new(0)),
                    body_calls: Rc::new(Cell::new(0)),
                },
                measures: Rc::new(Cell::new(0)),
            };
            let area = openapp_widgets::rich_doc_area_shared(shared.clone())
                .font_size(36.0)
                .paged(true)
                .object_renderer(renderer.clone());
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 1000.0,
                height: 1000.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let probe = NativeFillProbe::default();
            h.observe_native_fills(probe.clone());
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(handle.page_count(), Some(1));
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap()
                .set_focus(Some(handle.widget_id().unwrap()));
            h.tick_until_idle();
            assert!(handle.go_to_reference(jump).is_ok());
            h.tick_until_idle();
            let baseline = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree();
            let run = baseline
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == accesskit::Role::TextRun && node.value() == Some("1")
                })
                .expect("accepted original field before selected replacement")
                .0;
            assert!(
                probe.records().iter().any(|fill| fill.color == blue()),
                "actual following original ordinary object paints before replacement"
            );
            assert_eq!(renderer.inner.field_calls.get(), 0);
            let target = if story == 2 {
                baseline
                    .nodes
                    .iter()
                    .find(|(_, node)| node.label() == Some("Header"))
                    .unwrap()
                    .0
            } else {
                accesskit::NodeId(handle.widget_id().unwrap().raw().get())
            };
            openapp_widgets_testkit::queue_ax_request(
                h.app_mut()
                    .runtime_mut(openapp_platform::WindowId::MAIN)
                    .unwrap(),
                accesskit::ActionRequest {
                    action: accesskit::Action::SetTextSelection,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: target,
                    data: Some(accesskit::ActionData::SetTextSelection(
                        accesskit::TextSelection {
                            anchor: accesskit::TextPosition {
                                node: run,
                                character_index: 0,
                            },
                            focus: accesskit::TextPosition {
                                node: run,
                                character_index: 1,
                            },
                        },
                    )),
                },
            );
            h.tick_until_idle();
            let selected = handle.edit_state();
            let source_position = |mut address| {
                match &mut address {
                    DocAddress::Document { affinity, .. }
                    | DocAddress::Cell { affinity, .. }
                    | DocAddress::Region { affinity, .. } => *affinity = Affinity::Downstream,
                }
                address
            };
            assert_eq!(
                selected.selection.anchor.map(source_position),
                Some(source_position(at))
            );
            assert_eq!(source_position(selected.selection.caret),source_position(marker_at),"actual AT source endpoints cover exactly the original field, excluding its neighboring object");
            let text = "é中".to_owned();
            let records_before = probe.records().len();
            h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
                preedit: text.clone(),
                cursor: Some((text.len(), text.len())),
            });
            h.tick_until_idle();
            let accepted = retained_field_composition(&h, &handle);
            assert_eq!(
                accepted.text_byte_len(),
                prefix.len() + text.len() + "\u{fffc} tail".len()
            );
            let slots = accepted.placeholder_rects();
            assert_eq!(
                slots.len(),
                1,
                "actual current paragraph retains only the original following object"
            );
            assert!(
                (slots[0].size.width - 20.0).abs() < 0.01
                    && (slots[0].size.height - 20.0).abs() < 0.01
            );
            h.faults().force_full_clear_next();
            h.tick();
            assert!(probe.records()[records_before..].iter().any(|fill|fill.color==blue()&&fill.clipped_rect().is_some_and(|rect|rect.size.width>15.0&&rect.size.height>15.0)),
            "real current native paint must bind the surviving ordinary object's ID/payload to its new native ordinal, never the removed field");
            let current = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree();
            assert!(
                current.nodes.iter().any(|(_, node)| node
                    .value()
                    .is_some_and(|value| value.contains("before é中body marker tail"))),
                "actual AX packs the same replacement and surviving original object caption"
            );
            assert!(!current
                .nodes
                .iter()
                .any(|(_, node)| node.role() == accesskit::Role::TextRun
                    && node.value() == Some("1")));
            assert_eq!(shared.revision(), revision);
            let (id, payload) = shared
                .borrow_untracked()
                .object_at_address(marker_at)
                .unwrap();
            assert_eq!(id, marker_id);
            assert!(Rc::ptr_eq(&payload, &marker_payload));
            assert_eq!(renderer.inner.field_calls.get(), 0);
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f6b-selected-field-keeps-original-object-{story}"),
            )
            .unwrap();
            h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: text.clone() });
            h.tick_until_idle();
            let (id, payload) = shared
                .borrow_untracked()
                .object_at_address(source_byte(at, prefix.len() + text.len()))
                .unwrap();
            assert_eq!(id, marker_id);
            assert!(Rc::ptr_eq(&payload, &marker_payload));
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), selected);
            assert!(
                !handle.undo(),
                "one native commit is one undo across every addressed story"
            );
            let (id, payload) = shared.borrow_untracked().object_at_address(at).unwrap();
            assert_eq!(id, field_id);
            assert!(Rc::ptr_eq(&payload, &field_payload));
            let (id, payload) = shared
                .borrow_untracked()
                .object_at_address(marker_at)
                .unwrap();
            assert_eq!(id, marker_id);
            assert!(Rc::ptr_eq(&payload, &marker_payload));
            assert_eq!(renderer.inner.field_calls.get(), 0);
        }
    });
}

#[test]
fn low_level_existing_paginator_refuses_field_source_without_replacing_the_print_owner() {
    openapp_widgets_testkit::on_main(|| {
        let (model, _, _, _) = seed(2);
        let version = model.version();
        let setup = model.page_setup();
        let style = openapp_text::TextStyle::plain(16.0, Color::rgb(0, 0, 0));
        let mut index = openapp_text::DocLayoutIndex::new();
        let mut pages = openapp_text::DocPageLayout::new();
        index.relayout_with_renderers(&model, &style, setup.column_width(), None, None);
        // Region fields have no continuous occurrence. The low-level guard must
        // consult the accepted source request, not merely existing visible glyphs.
        assert_eq!(index.prepared_fields().unwrap().total_pages(), None);
        let required = openapp_text::PageRegionLayoutError::FieldPreparationRequired;
        assert_eq!(pages.try_paginate(&index, setup.clone()), Err(required));
        assert!(pages.pages().is_empty());
        assert!(pages.prepared_fields(0..2).is_none());
        assert_eq!(
            pages.preparation_error(),
            Some(&openapp_text::DocPreparationError::Layout(required))
        );
        assert!(index
            .prepare_pages(&model, &style, &mut pages, setup.clone(), None, None)
            .unwrap());
        assert_eq!(pages.pages().len(), 2);
        let frozen = pages.prepared_fields(0..2).unwrap();
        assert_eq!(frozen.total_pages().unwrap().get(), 2);
        assert!(frozen.is_for_source(&model));
        // A raw recarve cannot silently drop the accepted numeric frame or retain
        // the old plan as current; an already frozen immutable capture stays valid.
        assert_eq!(pages.try_paginate(&index, setup.clone()), Err(required));
        assert!(pages.pages().is_empty());
        assert!(pages.prepared_fields(0..2).is_none());
        assert_eq!(frozen.total_pages().unwrap().get(), 2);
        assert_eq!(model.version(), version);
        // A failed field-bearing request still requires the native field owner;
        // valid raw geometry cannot convert retained source slots into app objects.
        let mut invalid = setup.clone();
        invalid.page_height = f32::NAN;
        assert!(matches!(
            index.prepare_pages(&model, &style, &mut pages, invalid.clone(), None, None),
            Err(openapp_text::DocPreparationError::Layout(_))
        ));
        assert!(pages.pages().is_empty());
        assert!(index.prepared_fields().is_none());
        assert_eq!(
            pages.try_paginate(&index, setup.clone()),
            Err(required),
            "refused field preparation must retain original field-aware request intent"
        );
        assert_eq!(frozen.total_pages().unwrap().get(), 2);
        let plain = RichDocModel::new();
        index.relayout(&plain, &style, 237.0);
        pages.try_paginate(&index, setup.clone()).unwrap();
        assert_eq!(pages.pages().len(), 1);
    });
}

struct FieldObjectEventRenderer {
    inner: Renderer,
    ordinary: Rc<Cell<usize>>,
    foreign: Rc<Cell<usize>>,
}
impl openapp_text::DocObjectRenderer for FieldObjectEventRenderer {
    fn measure(&self, payload: &dyn Any, ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        openapp_text::DocObjectRenderer::measure(&self.inner, payload, ctx)
    }
    fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
        openapp_text::DocObjectRenderer::baseline_offset(&self.inner, payload)
    }
    fn describe(&self, payload: &dyn Any) -> String {
        openapp_text::DocObjectRenderer::describe(&self.inner, payload)
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        openapp_text::DocObjectRenderer::paint(&self.inner, payload, ctx, bounds)
    }
    fn handle(
        &self,
        payload: &dyn Any,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
        _bounds: Rect<openapp_geo::space::Committed>,
    ) -> openapp_text::DocEmbedEvent {
        let calls = if payload.is::<BodyMarker>() {
            &self.ordinary
        } else {
            &self.foreign
        };
        calls.set(calls.get() + 1);
        openapp_text::DocEmbedEvent::Handled
    }
}
#[test]
fn native_field_double_press_never_forwards_private_payload_to_the_application() {
    openapp_widgets_testkit::on_main(|| {
        let (model, region, number, _) = seed(1);
        let shared = openapp_text::SharedRichDocModel::new(model);
        let ordinary = Rc::new(Cell::new(0));
        let foreign = Rc::new(Cell::new(0));
        let inner = Renderer {
            field_calls: Rc::new(Cell::new(0)),
            body_calls: Rc::new(Cell::new(0)),
        };
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(16.0)
            .page_zoom(1.0)
            .paged(true)
            .object_renderer(FieldObjectEventRenderer {
                inner: inner.clone(),
                ordinary: ordinary.clone(),
                foreign: foreign.clone(),
            });
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 620.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        assert_eq!(handle.page_layout_status(), Some(Ok(())));
        let revision = shared.revision();
        let body = shared.borrow_untracked().full_text();
        let card = handle.page_rect(0).unwrap();
        let slot = handle
            .with_page_layout(|pages| {
                let (id, band, entries) = pages.pages()[0]
                    .region_layout(PageRegionRole::Header)
                    .unwrap();
                assert_eq!(id, region);
                let entry = &entries[0];
                let rect = entry.shaped().unwrap().placeholder_rects()[0];
                Rect::<Local>::new(
                    card.origin.x + band.origin.x + entry.indent + rect.origin.x,
                    card.origin.y + band.origin.y + entry.y + rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                )
            })
            .unwrap();
        assert!(slot.size.width > 0.0 && slot.size.height > 0.0);
        let point = Point::new(
            slot.origin.x + slot.size.width * 0.5,
            slot.origin.y + slot.size.height * 0.5,
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 2,
            }
            .build(),
        );
        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        h.tick_until_idle();
        assert_eq!(foreign.get(),0,"private native field payload must never reach an application's opaque-object event handler");
        assert_eq!(ordinary.get(), 0);
        let selected = handle.edit_state();
        assert_eq!(selected.selection.anchor, Some(number));
        assert_eq!(selected.selection.caret, source_byte(number, 8));
        assert_eq!(selected.region_occurrence.unwrap().page, 0);
        assert_eq!(shared.revision(), revision);
        assert_eq!(
            shared.borrow_untracked().field_at_address(number),
            Some(DocFieldKind::PageNumber)
        );
        let marker = probe
            .records()
            .iter()
            .filter(|record| record.color == blue())
            .filter_map(|record| record.clipped_rect())
            .next()
            .unwrap();
        let point = Point::new(
            marker.origin.x + marker.size.width * 0.5,
            marker.origin.y + marker.size.height * 0.5,
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 2,
            }
            .build(),
        );
        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        h.tick_until_idle();
        assert_eq!(ordinary.get(),1,"the same native route still forwards the application's own original object exactly once");
        assert_eq!(foreign.get(), 0);
        assert_eq!(inner.field_calls.get(), 0);
        assert_eq!(shared.borrow_untracked().full_text(), body);
        assert_eq!(shared.revision(), revision);
        openapp_widgets_testkit::dump(
            &mut h,
            "f6b-native-field-double-press-retains-native-owner-and-ordinary-object-handler",
        )
        .unwrap();
    });
}

#[test]
fn live_field_command_paints_native_digits_and_keeps_one_history_in_body_cell_and_region() {
    openapp_widgets_testkit::on_main(|| {
        for story in 0..3 {
            let mut model = RichDocModel::new();
            model.insert_object(DocCaret::start(), Rc::new(BodyMarker));
            assert!(model.set_page_setup(
                (openapp_text::PageSetup::default())
                    .with_column_rule(None)
                    .with_columns(Default::default())
                    .with_page_width(600.0)
                    .with_page_height(500.0)
                    .with_margin_top(72.0)
                    .with_margin_bottom(72.0)
                    .with_margin_left(72.0)
                    .with_margin_right(72.0)
                    .with_column_count(1)
                    .with_column_gap(0.0)
            ));
            let style = {
                let mut sync_fixture = RichStyle::plain();
                sync_fixture.color = Some(green());
                sync_fixture.font_size = Some(24.0);
                sync_fixture
            };
            let at = match story {
                0 => {
                    model.push_paragraph("x", style.clone());
                    model
                        .address_of(ResolvedDocAddress::Document {
                            caret: DocCaret {
                                block: 1,
                                pos: BytePos(1),
                            },
                            affinity: Affinity::Downstream,
                        })
                        .unwrap()
                }
                1 => {
                    model.push_table(1, 1);
                    assert!(model.set_table_cell(
                        1,
                        openapp_model::CellAddr::new(0, 0),
                        openapp_text::StyledParagraphCell::with_text("x", style.clone())
                    ));
                    model
                        .address_of(ResolvedDocAddress::Cell {
                            caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(1)),
                            affinity: Affinity::Downstream,
                        })
                        .unwrap()
                }
                _ => {
                    let region = model
                        .create_region(vec![RegionParagraphContent::default()
                            .with_text(StyledString::with_text("x", style))])
                        .unwrap();
                    model
                        .set_page_region(
                            PageRegionRole::Header,
                            Some(PageRegionBinding::new(region).with_settings(Default::default())),
                        )
                        .unwrap();
                    model
                        .address_of(ResolvedDocAddress::Region {
                            region,
                            paragraph: 0,
                            pos: BytePos(1),
                            affinity: Affinity::Downstream,
                        })
                        .unwrap()
                }
            };
            for _ in 1..10 {
                append_page(&mut model);
            }
            let marker = model
                .address_of(ResolvedDocAddress::Document {
                    caret: DocCaret::start(),
                    affinity: Affinity::Downstream,
                })
                .unwrap();
            let original_marker = model.object_at_address(marker).unwrap();
            let jump = model
                .create_anchor(at, openapp_text::AnchorGravity::Before)
                .unwrap();
            let shared = openapp_text::SharedRichDocModel::new(model);
            let renderer = Renderer {
                field_calls: Rc::new(Cell::new(0)),
                body_calls: Rc::new(Cell::new(0)),
            };
            let area = openapp_widgets::rich_doc_area_shared(shared.clone())
                .font_size(24.0)
                .paged(true)
                .object_renderer(renderer.clone());
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 760.0,
                height: 620.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            let probe = NativeFillProbe::default();
            h.observe_native_fills(probe.clone());
            for _ in 0..3 {
                h.tick();
            }
            assert_eq!(handle.page_count(), Some(10));
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap()
                .set_focus(Some(handle.widget_id().unwrap()));
            h.tick_until_idle();
            assert!(handle.go_to_reference(jump).is_ok());
            h.tick_until_idle();
            let before = handle.edit_state();
            assert!(shared.borrow_untracked().field_at_address(at).is_none());
            let id = handle
                .insert_field(DocFieldKind::TotalPages)
                .expect("mounted native field command succeeds after the model loan ends");
            h.tick_until_idle();
            let after = handle.edit_state();
            assert_eq!(after.selection.caret, source_byte(at, 4));
            assert!(after.selection.anchor.is_none());
            assert_eq!(after.region_occurrence, before.region_occurrence);
            assert_eq!(handle.page_layout_status(), Some(Ok(())));
            assert_eq!(handle.page_count(), Some(10));
            let (actual, payload) = shared.borrow_untracked().object_at_address(at).unwrap();
            assert_eq!(actual, id);
            assert_eq!(
                shared.borrow_untracked().field_at_address(at),
                Some(DocFieldKind::TotalPages)
            );
            let full = h
                .app()
                .runtime(h.window_id())
                .unwrap()
                .publish_full_ax_tree();
            let (_, run) = full
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == accesskit::Role::TextRun && node.value() == Some("10")
                })
                .expect("live command produces the original atomic two-digit native field");
            assert_eq!(run.character_lengths(), &[2]);
            assert_eq!(run.character_positions().unwrap().len(), 1);
            let bounds = run.bounds().expect("actual live field geometry");
            let frame = h.snapshot();
            let rgba = frame.rgba();
            let width = frame.width() as usize;
            let mut ink = 0;
            for y in (bounds.y0.floor().max(0.0) as usize)
                ..(bounds.y1.ceil().min(frame.height() as f64) as usize)
            {
                for x in (bounds.x0.floor().max(0.0) as usize)
                    ..(bounds.x1.ceil().min(frame.width() as f64) as usize)
                {
                    if rgba[4 * (y * width + x)..4 * (y * width + x) + 4]
                        == [green().r(), green().g(), green().b(), 255]
                    {
                        ink += 1;
                    }
                }
            }
            assert!(ink>5,"the actual atomic field AX box contains its own native green digit ink, not the separate prefix");
            assert!(probe.records().iter().any(|fill| fill.color == blue()));
            assert_eq!(renderer.field_calls.get(), 0);
            assert!(handle.undo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), before);
            assert!(!handle.undo());
            assert!(shared.borrow_untracked().field_at_address(at).is_none());
            assert!(handle.redo());
            h.tick_until_idle();
            assert_eq!(handle.edit_state(), after);
            let (restored, original) = shared.borrow_untracked().object_at_address(at).unwrap();
            assert_eq!(restored, id);
            assert!(Rc::ptr_eq(&original, &payload));
            let (marker_id, marker_payload) =
                shared.borrow_untracked().object_at_address(marker).unwrap();
            assert_eq!(marker_id, original_marker.0);
            assert!(Rc::ptr_eq(&marker_payload, &original_marker.1));
            assert_eq!(renderer.field_calls.get(), 0);
            openapp_widgets_testkit::dump(
                &mut h,
                &format!("f6b-native-live-field-insert-history-{story}"),
            )
            .unwrap();
        }
    });
}
