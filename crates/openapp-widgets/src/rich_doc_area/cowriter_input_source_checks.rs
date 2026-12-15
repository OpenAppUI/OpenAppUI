//! Native input, read, source and semantic field controls.
use super::*;
use openapp_text::{
    Affinity, DocAddress, DocFieldKind, DocFieldNumberFormat, NumberStyle, SharedRichDocModel,
};
use openapp_widget::{Accessible as _, Sizable as _, Styled as _, WidgetApp};
fn point(model: &RichDocModel, block: usize, byte: usize) -> DocAddress {
    DocAddress::Document {
        block: model.block(block).id(),
        pos: BytePos(byte),
        affinity: Affinity::Downstream,
    }
}

#[test]
fn g239_exact_field_property_keeps_identity_styles_pending_and_noop_redo() {
    openapp_widgets_testkit::on_main(|| {
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let h = rich_doc_area_shared(shared.clone()).handle();
        h.edit_characters(
            shared.revision(),
            openapp_text::RunEdit::absolute_flag(RunFormat::Bold, true),
        )
        .unwrap();
        let at = point(&shared.borrow_untracked(), 0, 0);
        let id = h
            .insert_page_number_field(shared.revision(), Some(NumberStyle::LowerRoman))
            .unwrap()
            .value;
        let read = || {
            let model = shared.borrow_untracked();
            let (id, payload) = model.object_at_address(at).unwrap();
            (
                id,
                payload,
                model.paragraph(0).text().style_at(BytePos(0)).clone(),
            )
        };
        let before = read();
        assert!(before.2.bold);
        let selection = h.edit_state();
        h.edit_characters(
            shared.revision(),
            openapp_text::RunEdit::absolute_flag(RunFormat::Italic, true),
        )
        .unwrap();
        let pending = h.pending_format.borrow().clone();
        assert!(
            h.set_page_field_format(
                shared.revision(),
                at,
                id,
                DocFieldNumberFormat::Fixed(NumberStyle::UpperRoman)
            )
            .unwrap()
            .changed
        );
        assert_eq!(read().0, id);
        assert_eq!(read().2, before.2);
        assert_eq!(h.edit_state(), selection);
        assert!(*h.pending_format.borrow() == pending);
        assert!(h.undo());
        assert_eq!(
            shared.borrow_untracked().field_number_format(at),
            Some(NumberStyle::LowerRoman)
        );
        let revision = shared.revision();
        assert!(
            !h.set_page_field_format(
                revision,
                at,
                id,
                DocFieldNumberFormat::Fixed(NumberStyle::LowerRoman)
            )
            .unwrap()
            .changed
        );
        assert!(h.redo());
        let revision = shared.revision();
        assert!(h
            .set_page_field_format(
                revision,
                at,
                ObjectId::new(id.raw() + 1),
                DocFieldNumberFormat::Default
            )
            .is_err());
        assert!(h
            .set_page_field_format(
                revision,
                at,
                id,
                DocFieldNumberFormat::OccurrencePrintedStyle
            )
            .is_err());
        assert_eq!(shared.revision(), revision);
        assert!(h
            .replace_object_payload(
                revision,
                at,
                id,
                RichDocModel::stored_field_payload(DocFieldKind::PageNumber, None).unwrap()
            )
            .is_err());
        let total_at = h.edit_state().selection.caret;
        let total = h
            .insert_total_pages_field(revision, DocFieldNumberFormat::Default)
            .unwrap()
            .value;
        assert!(
            h.set_page_field_format(
                shared.revision(),
                total_at,
                total,
                DocFieldNumberFormat::OccurrencePrintedStyle
            )
            .unwrap()
            .changed
        );
        assert_eq!(
            shared.borrow_untracked().total_pages_format(total_at),
            Some(DocFieldNumberFormat::OccurrencePrintedStyle)
        );
    });
}

#[cfg(feature = "skia")]
#[test]
fn g233_mounted_read_commits_once_and_rejects_trailing_platform_commit() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_widget::Sizable as _;
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "source");
        let shared = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone())
            .accessibility_label("Input read")
            .width(500.0)
            .height(250.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 350.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap()
            .set_focus(Some(handle.widget_id().unwrap()));
        handle
            .edit_characters(
                shared.revision(),
                openapp_text::RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ni".into(),
            cursor: Some((0, 2)),
        });
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "source");
        let request = handle.read_after_input(shared.revision());
        assert_eq!(request.status_signal().peek(), DocInputReadStatus::Pending);
        h.tick_until_idle();
        assert_eq!(request.status_signal().peek(), DocInputReadStatus::Ready);
        let snapshot = request.snapshot().unwrap();
        assert_eq!(snapshot.model().full_text(), "nisource");
        assert_eq!(snapshot.revision(), shared.revision());
        assert_eq!(snapshot.checkpoint(), handle.history_checkpoint());
        assert!(
            shared
                .borrow_untracked()
                .paragraph(0)
                .text()
                .style_at(BytePos(0))
                .underline
        );
        h.dispatch_event(&UiEvent::ImeCommit { text: "ni".into() });
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), "nisource");
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), "source");
        assert_eq!(snapshot.model().full_text(), "nisource");
        assert!(handle.redo());
        let idle = handle.read_after_input(shared.revision());
        let checkpoint = handle.history_checkpoint();
        h.tick_until_idle();
        assert_eq!(idle.status_signal().peek(), DocInputReadStatus::Ready);
        assert_eq!(checkpoint, handle.history_checkpoint());
        let stale = handle.read_after_input(shared.revision());
        handle.insert_text(shared.revision(), "Q").unwrap();
        h.tick_until_idle();
        assert_eq!(stale.status_signal().peek(), DocInputReadStatus::Refused);
        let cancelled = handle.read_after_input(shared.revision());
        cancelled.cancel();
        h.tick_until_idle();
        assert_eq!(
            cancelled.status_signal().peek(),
            DocInputReadStatus::Refused
        );
        openapp_widgets_testkit::dump(&mut h, "g233-settled-read-native").unwrap();
    });
}

#[test]
fn g233_unmounted_request_refuses_without_mutation() {
    openapp_widgets_testkit::on_main(|| {
        let shared = SharedRichDocModel::new(RichDocModel::new());
        let handle = rich_doc_area_shared(shared.clone()).handle();
        let revision = shared.revision();
        let checkpoint = handle.history_checkpoint();
        let request = handle.read_after_input(revision);
        assert_eq!(request.status_signal().peek(), DocInputReadStatus::Refused);
        assert!(request.snapshot().is_none());
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.history_checkpoint(), checkpoint);
    });
}

#[cfg(feature = "skia")]
#[test]
fn g234_first_dynamic_modal_presents_full_scrim_and_real_card() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::Paint;
        use openapp_widget::Sizable as _;
        let visible = Signal::new(false);
        let control = visible.clone();
        let app = WidgetApp::new_once(move || {
            let nested = control.clone();
            let dialog = openapp_widget::dynamic(
                control,
                (),
                move |open: &bool, _| -> Box<dyn openapp_widget::Widget> {
                    if *open {
                        Box::new(
                            crate::modal_dialog(
                                nested.clone(),
                                crate::text("Native modal content").width(440.0),
                            )
                            .width(480.0)
                            .title("Native modal")
                            .default_action(crate::button("Done")),
                        )
                    } else {
                        Box::new(crate::container().height(0.0).hug())
                    }
                },
            )
            .hug();
            WidgetApp::root(
                crate::stack()
                    .child(
                        crate::container()
                            .background(Paint::Solid(openapp_paint::Color::rgb(255, 255, 255)))
                            .width(openapp_widget::Dimension::Percent(1.0))
                            .height(openapp_widget::Dimension::Percent(1.0)),
                    )
                    .child(crate::column().child(dialog).width(500.0)),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 1400.0,
            height: 1000.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_idle();
        visible.set(true);
        h.tick();
        let first = h.snapshot();
        let corner = first.pixel_logical(1390.0, 10.0);
        assert!(
            corner[0] < 200,
            "first modal scrim covers window corner: {corner:?}"
        );
        for (x, y) in [(10.0, 10.0), (1390.0, 10.0), (10.0, 990.0), (1390.0, 990.0)] {
            assert_eq!(first.pixel_logical(x, y), corner);
        }
        if let Some(path) = std::env::var_os("OPENAPP_DUMP_DIR") {
            first.write_png(&std::path::PathBuf::from(path).join("g234-first-present.png"));
        }
        assert!(
            first.pixel_logical(700.0, 500.0)[0] > 240,
            "real white card is visible"
        );
        h.tick_until_idle();
        assert_eq!(h.snapshot().pixel_logical(1390.0, 10.0), corner);
        assert!(
            h.app()
                .runtime(openapp_platform::WindowId::MAIN)
                .unwrap()
                .check_modal_layouts_for_test()
                .unwrap()
                > 0
        );
        openapp_widgets_testkit::dump(&mut h, "g234-first-dynamic-modal").unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g235_native_embed_names_order_identity_and_atomic_action() {
    openapp_widgets_testkit::on_main(|| {
        struct Embed {
            description: Signal<String>,
        }
        impl openapp_text::TypedDocEmbedRenderer<String> for Embed {
            fn measure(&self, _: &String, _: f32) -> f32 {
                40.0
            }
            fn paint(
                &self,
                _: &String,
                ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
                rect: Rect<Local>,
            ) {
                ctx.painter.fill_rect(
                    rect,
                    &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(180, 40, 130)),
                );
            }
            fn accessibility(&self, payload: &String) -> Option<openapp_widget::AccessibilityNode> {
                Some(
                    openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Image)
                        .with_name(Some(payload.clone()))
                        .with_value(Some(self.description.get()))
                        .with_state(Default::default()),
                )
            }
        }
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "Before");
        let image = model.push_embed(Rc::new(String::from("Alternative image text")));
        model.push_paragraph("After", RichStyle::plain());
        let shared = SharedRichDocModel::new(model);
        let description = Signal::new(String::from("Original image description"));
        let provider = Embed {
            description: description.clone(),
        };
        let area = rich_doc_area_shared(shared.clone())
            .embed_renderer_for::<String>(provider)
            .width(500.0)
            .height(300.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)))
        .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
        h.tick_until_idle();
        let tree = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        let (id, node) = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Image)
            .unwrap();
        let id = *id;
        assert_eq!(node.label(), Some("Alternative image text"));
        assert!(node.bounds().is_some());
        assert!(node.supports_action(accesskit::Action::Click));
        let parent = tree
            .nodes
            .iter()
            .find(|(_, node)| node.children().contains(&id))
            .unwrap();
        let labels = parent
            .1
            .children()
            .iter()
            .filter_map(|child| tree.nodes.iter().find(|(id, _)| id == child))
            .map(|(_, node)| node.value().or(node.label()).unwrap_or(""))
            .collect::<Vec<_>>();
        let before = labels.iter().position(|s| s.contains("Before")).unwrap();
        let image_position = parent
            .1
            .children()
            .iter()
            .position(|child| *child == id)
            .unwrap();
        let after = labels.iter().position(|s| s.contains("After")).unwrap();
        assert!(
            before < image_position && image_position < after,
            "mixed source order: {labels:?}"
        );
        let mut consumer = accesskit_consumer::Tree::new((*tree).clone(), true);
        struct Changes;
        impl accesskit_consumer::TreeChangeHandler for Changes {
            fn node_added(&mut self, _: &accesskit_consumer::Node<'_>) {}
            fn node_updated(
                &mut self,
                _: &accesskit_consumer::Node<'_>,
                _: &accesskit_consumer::Node<'_>,
            ) {
            }
            fn node_removed(&mut self, _: &accesskit_consumer::Node<'_>) {}
            fn focus_moved(
                &mut self,
                _: Option<&accesskit_consumer::Node<'_>>,
                _: Option<&accesskit_consumer::Node<'_>>,
            ) {
            }
        }
        description.set("Unavailable original image description".into());
        let rt = h
            .app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .unwrap();
        rt.drain_pending_signal_dirty();
        let update = rt.publish_ax().into_accesskit();
        assert!(update.nodes.iter().any(|(key, node)| *key == id
            && node.value() == Some("Unavailable original image description")));
        consumer.update_and_process_changes(update, &mut Changes);
        openapp_widgets_testkit::queue_ax_request(
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap(),
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: id,
                data: None,
            },
        );
        h.tick_until_idle();
        assert_eq!(handle.selected_block(), Some(1));
        assert_eq!(shared.borrow_untracked().block(1).id(), image);
        let next = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .publish_full_ax_tree();
        assert_eq!(
            next.nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::Image)
                .unwrap()
                .0,
            id
        );
        openapp_widgets_testkit::dump(&mut h, "g235-native-block-semantics").unwrap();
    });
}

#[cfg(feature = "skia")]
#[test]
fn g233_settled_input_uses_original_cell_and_region_owners() {
    openapp_widgets_testkit::on_main(|| {
        for regional in [false, true] {
            let mut model = RichDocModel::new();
            model.insert_text(DocCaret::start(), "Body");
            model.push_table(1, 1);
            let region = model
                .create_region(vec![{
                    let mut sync_fixture = openapp_text::RegionParagraphContent::default();
                    sync_fixture.text = StyledString::with_text("Header", RichStyle::plain());
                    sync_fixture
                }])
                .unwrap();
            model
                .set_page_region(
                    openapp_text::PageRegionRole::Header,
                    Some({
                        let mut sync_fixture = openapp_text::PageRegionBinding::new(region);
                        sync_fixture.settings = Default::default();
                        sync_fixture
                    }),
                )
                .unwrap();
            let address = model
                .address_of(if regional {
                    openapp_text::ResolvedDocAddress::Region {
                        region,
                        paragraph: 0,
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    }
                } else {
                    openapp_text::ResolvedDocAddress::Cell {
                        caret: openapp_text::CellCaret::new(1, 0, 0, BytePos(0)),
                        affinity: Affinity::Downstream,
                    }
                })
                .unwrap();
            let shared = SharedRichDocModel::new(model);
            let area = rich_doc_area_shared(shared.clone())
                .paged(true)
                .width(900.0)
                .height(650.0);
            let handle = area.handle();
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 1000.0,
                height: 700.0,
            })
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
            h.tick_until_idle();
            h.app_mut()
                .runtime_mut(openapp_platform::WindowId::MAIN)
                .unwrap()
                .set_focus(Some(handle.widget_id().unwrap()));
            let mut state = handle.edit_state();
            state.selection = openapp_text::DocSelection::new(address).with_anchor(None);
            if regional {
                state.region_occurrence = Some(openapp_text::RegionOccurrenceHint::new(
                    0,
                    openapp_text::PageRegionRole::Header,
                ));
            }
            handle.session.restore(state);
            handle.commit();
            h.tick_until_idle();
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: "ni".into(),
                cursor: None,
            });
            h.tick_until_idle();
            assert!(handle.preedit.is_active());
            let cancelled = handle.read_after_input(shared.revision());
            cancelled.cancel();
            h.tick_until_idle();
            assert!(handle.preedit.is_active());
            assert!(shared.borrow_untracked().full_text().starts_with("Body"));
            let request = handle.read_after_input(shared.revision());
            h.tick_until_idle();
            assert_eq!(request.status_signal().peek(), DocInputReadStatus::Ready);
            let snapshot = request.snapshot().unwrap();
            assert_eq!(snapshot.model().paragraph(0).text().as_str(), "Body");
            if regional {
                assert_eq!(
                    snapshot.model().region(region).unwrap().paragraphs()[0]
                        .text()
                        .as_str(),
                    "niHeader"
                );
            } else {
                assert_eq!(
                    snapshot
                        .model()
                        .block(1)
                        .as_table()
                        .unwrap()
                        .cell_or_default(0, 0)
                        .flat_text(),
                    "ni"
                );
            }
            h.dispatch_event(&UiEvent::ImeCommit { text: "ni".into() });
            h.tick_until_idle();
            assert_eq!(shared.revision(), snapshot.revision());
            assert!(handle.undo());
            assert!(handle.redo());
            openapp_widgets_testkit::dump(
                &mut h,
                if regional {
                    "g233-original-region-input-read"
                } else {
                    "g233-original-cell-input-read"
                },
            )
            .unwrap();
        }
    });
}
