//! Closed native movement and terminal chrome lifecycle, without app policy.
use super::*;
use openapp_text::{
    DocAddress, DocBlockInsert, DocBlockPlacement, DocBoundarySide, RunEdit, SharedRichDocModel,
};
fn address(model: &RichDocModel, index: usize) -> DocAddress {
    DocAddress::Document {
        block: model.block(index).id(),
        pos: BytePos(0),
        affinity: openapp_text::Affinity::Downstream,
    }
}
#[test]
fn g277_g283_closed_commands_keep_pending_typing_one_history_and_foreign_receipt_refusal() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "one");
        model.push_paragraph("two", RichStyle::plain());
        model.push_paragraph("three", RichStyle::plain());
        let first = address(&model, 0);
        let last = address(&model, 2);
        let source = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(source.clone());
        let handle = area.handle();
        handle
            .edit_characters(
                source.revision(),
                RunEdit::absolute_flag(RunFormat::Underline, true),
            )
            .unwrap();
        let before = handle.edit_state();
        let request = handle
            .prepare_block_move(first, first, last, DocBoundarySide::After)
            .unwrap();
        let foreign = rich_doc_area_shared(SharedRichDocModel::new(RichDocModel::new()));
        assert!(foreign.handle().move_blocks(&request).is_err());
        let out = handle.move_blocks(&request).unwrap();
        assert!(out.changed);
        assert!(out.value);
        assert_eq!(handle.edit_state(), before);
        assert_eq!(
            source.borrow_untracked().block(2).id(),
            match first {
                DocAddress::Document { block, .. } => block,
                _ => unreachable!(),
            }
        );
        assert!(
            handle
                .run_format()
                .unwrap()
                .insertion_style()
                .unwrap()
                .underline
        );
        assert!(handle.undo());
        assert_eq!(handle.edit_state(), before);
        assert_eq!(
            source.borrow_untracked().block(0).id(),
            match first {
                DocAddress::Document { block, .. } => block,
                _ => unreachable!(),
            }
        );
        let checkpoint = handle.history_checkpoint();
        let revision = source.revision();
        let noop = handle
            .prepare_block_move(first, first, first, DocBoundarySide::Before)
            .unwrap();
        assert!(!handle.move_blocks(&noop).unwrap().changed);
        assert_eq!(source.revision(), revision);
        assert_eq!(handle.history_checkpoint(), checkpoint);
        assert!(handle.redo());
        assert!(handle.move_blocks(&request).is_err());
        assert!(handle.undo());
        let inserted = handle
            .insert_block(
                source.revision(),
                DocBlockPlacement::AtSelectionPreserveBoundary,
                DocBlockInsert::Rule,
            )
            .unwrap()
            .value;
        assert_eq!(source.borrow_untracked().block(0).id(), inserted);
        assert_eq!(source.borrow_untracked().block_count(), 4);
        assert!(
            handle
                .run_format()
                .unwrap()
                .insertion_style()
                .unwrap()
                .underline
        );
        assert!(handle.undo());
        assert_eq!(source.borrow_untracked().block_count(), 3);
    });
}

#[cfg(feature = "pdf")]
type StyledObjectObservations = Rc<RefCell<Vec<(Color, f32, Option<openapp_paint::Shading>)>>>;
#[cfg(feature = "pdf")]
struct StyledObject(StyledObjectObservations);
#[cfg(feature = "pdf")]
impl openapp_text::DocObjectRenderer for StyledObject {
    fn measure(&self, _: &dyn Any, context: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: context.style.font_size * 2.,
            height: context.style.font_size,
        }
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {
        panic!("prepared native objects must supply their accepted style");
    }
    fn paint_styled(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
        style: &openapp_text::ObjectPaintCtx,
    ) {
        self.0.borrow_mut().push((
            style.measure.style.color,
            style.measure.style.font_size,
            style.run.shading,
        ));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(style.measure.style.color));
    }
}
#[cfg(feature = "pdf")]
#[test]
fn g280_g281_g282_frozen_native_pdf_paints_accepted_object_styles_and_retained_shading() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::pdf::{PdfMetadata, PdfOptions};
        use openapp_paint::{Shading, ShadingColor, ShadingDensity, ShadingPattern};
        use openapp_text::{DocCharacterScope, DocSelection};
        let red = Color::rgb(230, 20, 30);
        let blue = Color::rgb(20, 30, 230);
        let shade = Shading::new(
            ShadingPattern::Percent(ShadingDensity::new(50).unwrap()),
            ShadingColor::Color(Color::rgb(10, 180, 40)),
            ShadingColor::Color(Color::rgb(250, 240, 100)),
        );
        let mut model = RichDocModel::new();
        let payload: Rc<dyn Any> = Rc::new(11_u32);
        let mut text = StyledString::new();
        text.insert_object(BytePos(0), payload.clone());
        text.insert_object(BytePos(3), payload);
        model
            .push_stored_paragraph(text, Default::default(), Default::default())
            .unwrap();
        let first = address(&model, 0);
        let at = |byte| {
            let mut at = first;
            match &mut at {
                DocAddress::Document { pos, .. }
                | DocAddress::Cell { pos, .. }
                | DocAddress::Region { pos, .. } => *pos = BytePos(byte),
            };
            at
        };
        let selection = |start, end| DocSelection::new(at(end)).with_anchor(Some(at(start)));
        for (start, end, color, size) in [(0, 3, red, 18.), (3, 6, blue, 29.)] {
            model
                .edit_runs_in(
                    selection(start, end),
                    RunEdit::Color(Some(color)),
                    DocCharacterScope::TextAndOrdinaryObjects,
                )
                .unwrap();
            model
                .edit_runs_in(
                    selection(start, end),
                    RunEdit::FontSize(Some(size)),
                    DocCharacterScope::TextAndOrdinaryObjects,
                )
                .unwrap();
            model
                .edit_runs_in(
                    selection(start, end),
                    RunEdit::Shading(Some(shade)),
                    DocCharacterScope::TextAndOrdinaryObjects,
                )
                .unwrap();
        }
        let table = model.push_table(1, 2);
        let table_index = model
            .blocks()
            .position(|block| block.id() == table)
            .unwrap();
        for col in 0..2 {
            let mut cell = openapp_text::StyledParagraphCell::with_text(
                "Shaded source text",
                RichStyle::plain().with_shading(Some(shade)),
            );
            cell.props = openapp_text::DocCellProps::default().with_shading(Some(shade));
            assert!(model.set_table_cell(table_index, CellAddr::new(0, col), cell));
        }
        let style = || RichDocPdfStyle {
            page_numbers: None,
            text: TextStyle::plain(16., Color::rgb(0, 0, 0)),
            computed: openapp_style::ComputedStyle::root_default(),
            theme: openapp_style::Theme::light(),
            direction: openapp_geo::LayoutDirection::Ltr,
            field_labels: Default::default(),
            block_gap: 8.,
            table_rule: openapp_widget::HairlineStyle::new(),
        };
        let calls = Rc::new(RefCell::new(Vec::new()));
        let renderer: Rc<dyn openapp_text::DocObjectRenderer> =
            Rc::new(StyledObject(calls.clone()));
        let before = model.version();
        let frozen = RichDocPdfSnapshot::prepare(
            &model,
            style(),
            &EmbedRendererRegistry::new(),
            Some(renderer.clone()),
        )
        .unwrap();
        assert_eq!(model.version(), before);
        model
            .edit_runs_in(
                selection(0, 6),
                RunEdit::Color(Some(Color::rgb(200, 0, 200))),
                DocCharacterScope::TextAndOrdinaryObjects,
            )
            .unwrap();
        let changed = RichDocPdfSnapshot::prepare(
            &model,
            style(),
            &EmbedRendererRegistry::new(),
            Some(renderer),
        )
        .unwrap();
        changed
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        calls.borrow_mut().clear();
        drop(changed);
        drop(model);
        let bytes = frozen
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        let calls = calls.borrow();
        assert_eq!(
            calls.as_slice(),
            &[(red, 18., Some(shade)), (blue, 29., Some(shade))]
        );
        let output = std::env::var_os("OPENAPP_DUMP_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("g280-pdf-{}", std::process::id()))
            });
        std::fs::create_dir_all(&output).unwrap();
        std::fs::write(output.join("g280-g282-frozen.pdf"), bytes).unwrap();
    });
}
type ChromeTestSlot = Rc<RefCell<Option<std::rc::Weak<RefCell<Option<gestures::DocGesture>>>>>>;
struct Chrome {
    begins: Rc<Cell<usize>>,
    ends: Rc<Cell<usize>>,
    cancels: Rc<Cell<usize>>,
    slot: ChromeTestSlot,
}
impl DocChromeLayer for Chrome {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, context: &ChromeAnchor) -> Option<Rect<Local>> {
        let ChromeAnchor::Fragment(context) = context else {
            return None;
        };
        Some(Rect::new(
            context.rect.origin.x,
            context.rect.origin.y,
            16.,
            16.,
        ))
    }
    fn paint(&self, _: &mut openapp_paint::LocalPaintScope<'_>, _: &ChromeAnchor, _: Rect<Local>) {}
    fn begin(&self, _: &DocDragRequest, _: &ChromeAnchor, _: Rect<Local>) -> bool {
        self.begins.set(self.begins.get() + 1);
        true
    }
    fn cancel(&self) {
        self.cancels.set(self.cancels.get() + 1);
        let slot = self.slot.borrow().as_ref().and_then(std::rc::Weak::upgrade);
        if let Some(slot) = slot {
            assert!(slot.borrow().is_none());
            gestures::retire(&slot);
        }
    }
    fn finish(&self, _: Point<Local>) {
        self.ends.set(self.ends.get() + 1);
    }
}
#[test]
fn g284_native_chrome_finish_cancel_readonly_and_teardown_are_one_terminal_each() {
    openapp_widgets_testkit::on_main(|| {
        let begins = Rc::new(Cell::new(0));
        let ends = Rc::new(Cell::new(0));
        let cancels = Rc::new(Cell::new(0));
        let slot = Rc::new(RefCell::new(None));
        let readonly = Signal::new(false);
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "gesture source");
        let block = model.block(0).id();
        let source = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(source.clone())
            .read_only(readonly.clone())
            .chrome_layer(Chrome {
                begins: begins.clone(),
                ends: ends.clone(),
                cancels: cancels.clone(),
                slot: slot.clone(),
            });
        *slot.borrow_mut() = Some(Rc::downgrade(&area.gesture));
        let handle = area.handle();
        let gesture = area.gesture.clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 300.,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        h.tick_until_idle();
        let root = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .root()
            .unwrap();
        let bounds = h.widget_bounds(root).unwrap();
        let fragment = handle.block_rects(block)[0].rect;
        let point = Point::new(
            bounds.origin.x + fragment.origin.x + 5.,
            bounds.origin.y + fragment.origin.y + 5.,
        );
        let revision = source.revision();
        let checkpoint = handle.history_checkpoint();
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(point).build());
        assert_eq!(begins.get(), 1);
        h.dispatch_event(&openapp_widgets_testkit::events::MouseUp::new(point).build());
        assert_eq!(ends.get(), 1);
        assert_eq!(cancels.get(), 0);
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(point).build());
        assert_eq!(begins.get(), 2);
        gestures::retire(&gesture);
        gestures::retire(&gesture);
        assert_eq!(cancels.get(), 1);
        assert_eq!(ends.get(), 1);
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(point).build());
        assert_eq!(begins.get(), 3);
        readonly.set(true);
        h.tick_until_idle();
        assert_eq!(cancels.get(), 2);
        assert_eq!(ends.get(), 1);
        readonly.set(false);
        h.tick_until_idle();
        h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(point).build());
        assert_eq!(begins.get(), 4);
        drop(h);
        assert_eq!(cancels.get(), 3);
        assert_eq!(ends.get(), 1);
        assert!(gesture.borrow().is_none());
        assert_eq!(source.revision(), revision);
        assert_eq!(handle.history_checkpoint(), checkpoint);
        assert_eq!(source.borrow_untracked().full_text(), "gesture source");
    });
}

#[test]
fn g279_pending_format_choice_separates_prior_typing_from_settled_composition_undo() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "source");
        let shared = SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(shared.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 500.,
            height: 250.,
        })
        .install(openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root(area)
        }));
        h.tick_until_idle();
        openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
        h.tick_until_idle();
        h.type_str("warm");
        h.tick_until_idle();
        let before = shared.borrow_untracked().full_text();
        assert!(before.contains("warm"));
        handle.set_format(RunFormat::Underline, true);
        handle.set_run_font_size(Some(31.));
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "待导出".into(),
            cursor: None,
        });
        h.tick();
        let request = handle.read_after_input(shared.revision());
        h.tick_until_idle();
        assert_eq!(request.status_signal().peek(), DocInputReadStatus::Ready);
        assert_eq!(
            shared
                .borrow_untracked()
                .full_text()
                .matches("待导出")
                .count(),
            1
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(shared.borrow_untracked().full_text(), before);
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(
            shared
                .borrow_untracked()
                .full_text()
                .matches("待导出")
                .count(),
            1
        );
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), before);
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), "source");
    });
}

#[test]
fn g284_replacing_chrome_retires_old_before_new_installation() {
    openapp_widgets_testkit::on_main(|| {
        let slot = Rc::new(RefCell::new(None));
        let weak = Rc::new(RefCell::new(Some(Rc::downgrade(&slot))));
        let begins = Rc::new(Cell::new(0));
        let ends = Rc::new(Cell::new(0));
        let cancels = Rc::new(Cell::new(0));
        let layer: Rc<dyn DocChromeLayer> = Rc::new(Chrome {
            begins,
            ends: ends.clone(),
            cancels: cancels.clone(),
            slot: weak,
        });
        gestures::replace(
            &slot,
            gestures::DocGesture::Chrome(
                gestures::ChromeGesture::new(layer.clone()),
                CursorIcon::Default,
            ),
        );
        gestures::replace(
            &slot,
            gestures::DocGesture::Chrome(gestures::ChromeGesture::new(layer), CursorIcon::Default),
        );
        assert_eq!(cancels.get(), 1);
        assert_eq!(ends.get(), 0);
        assert!(slot.borrow().is_some());
        gestures::retire(&slot);
        assert_eq!(cancels.get(), 2);
        assert!(slot.borrow().is_none());
    });
}

#[cfg(feature = "pdf")]
#[test]
fn g281_native_pdf_retains_every_mask_as_a_bounded_two_color_resource() {
    openapp_widgets_testkit::on_main(|| {
        use openapp_paint::pdf::{PdfMetadata, PdfOptions};
        use openapp_paint::{Shading, ShadingColor, ShadingDensity, ShadingPattern};
        let masks = [
            ShadingPattern::Clear,
            ShadingPattern::Solid,
            ShadingPattern::Percent(ShadingDensity::new(0).unwrap()),
            ShadingPattern::Percent(ShadingDensity::new(35).unwrap()),
            ShadingPattern::Percent(ShadingDensity::new(100).unwrap()),
            ShadingPattern::Horizontal,
            ShadingPattern::Vertical,
            ShadingPattern::DiagonalDown,
            ShadingPattern::DiagonalUp,
            ShadingPattern::Cross,
            ShadingPattern::DiagonalCross,
            ShadingPattern::Percent(ShadingDensity::new(50).unwrap()),
        ];
        let mut model = RichDocModel::new();
        model.push_table(4, 3);
        for (index, mask) in masks.into_iter().enumerate() {
            let (foreground, background) = if index == 11 {
                (Color::rgba(0, 0, 0, 128), Color::rgba(0, 0, 0, 0))
            } else {
                (Color::rgb(10, 180, 40), Color::rgb(250, 240, 100))
            };
            let mut cell = openapp_text::StyledParagraphCell::with_text(
                format!("Native mask {index}"),
                RichStyle::plain(),
            );
            cell.props = openapp_text::DocCellProps::default().with_shading(Some(Shading::new(
                mask,
                ShadingColor::Color(foreground),
                ShadingColor::Color(background),
            )));
            assert!(model.set_table_cell(
                0,
                CellAddr::new((index / 3) as u32, (index % 3) as u32),
                cell
            ));
        }
        let style = RichDocPdfStyle {
            page_numbers: None,
            text: TextStyle::plain(16., Color::rgb(0, 0, 0)),
            computed: openapp_style::ComputedStyle::root_default(),
            theme: openapp_style::Theme::light(),
            direction: openapp_geo::LayoutDirection::Ltr,
            field_labels: Default::default(),
            block_gap: 8.,
            table_rule: openapp_widget::HairlineStyle::new(),
        };
        let before = model.version();
        let snapshot =
            RichDocPdfSnapshot::prepare(&model, style, &EmbedRendererRegistry::new(), None)
                .unwrap();
        assert_eq!(model.version(), before);
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::RejectUnresolved,
            )
            .unwrap();
        let output = std::env::var_os("OPENAPP_DUMP_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!("g281-masks-{}", std::process::id()))
            });
        std::fs::create_dir_all(&output).unwrap();
        std::fs::write(output.join("g281-native-masks.pdf"), bytes).unwrap();
    });
}

#[test]
fn g296_escape_retires_accepted_chrome_once_preserving_source_pending_redo_and_next_input() {
    openapp_widgets_testkit::on_main(|| {
        for paged in [false, true] {
            for atomic in [false, true] {
                let begins = Rc::new(Cell::new(0));
                let ends = Rc::new(Cell::new(0));
                let cancels = Rc::new(Cell::new(0));
                let slot = Rc::new(RefCell::new(None));
                let mut model = RichDocModel::new();
                model.insert_text(DocCaret::start(), "gesture source");
                let block = if atomic {
                    let id = model.push_embed(Rc::new(7_u32));
                    assert!(model.set_embed_display(
                        1,
                        Some(Size {
                            width: 110.,
                            height: 95.
                        })
                    ));
                    id
                } else {
                    model.block(0).id()
                };
                let source = SharedRichDocModel::new(model);
                let area = rich_doc_area_shared(source.clone())
                    .paged(paged)
                    .chrome_layer(Chrome {
                        begins: begins.clone(),
                        ends: ends.clone(),
                        cancels: cancels.clone(),
                        slot: slot.clone(),
                    });
                *slot.borrow_mut() = Some(Rc::downgrade(&area.gesture));
                let handle = area.handle();
                let gesture = area.gesture.clone();
                let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                    width: 600.,
                    height: 400.,
                })
                .install(openapp_widget::WidgetApp::new_once(move || {
                    openapp_widget::WidgetApp::root(area)
                }));
                h.tick_until_idle();
                openapp_widgets_testkit::drive::focus(&mut h, handle.widget_id().unwrap());
                h.tick_until_idle();
                assert_eq!(h.focused_widget(), handle.widget_id());
                handle
                    .insert_text(source.revision(), "redo source")
                    .unwrap();
                assert!(handle.undo());
                handle
                    .edit_characters(
                        source.revision(),
                        RunEdit::absolute_flag(RunFormat::Underline, true),
                    )
                    .unwrap();
                if atomic {
                    assert!(handle.select_block(handle.block_id_for_test(1)));
                }
                h.tick_until_idle();
                let root = h
                    .app()
                    .runtime(openapp_platform::WindowId::MAIN)
                    .unwrap()
                    .root()
                    .unwrap();
                let bounds = h.widget_bounds(root).unwrap();
                let fragment = handle.block_rects(block)[0].rect;
                let point = Point::new(
                    bounds.origin.x + fragment.origin.x + 5.,
                    bounds.origin.y + fragment.origin.y + 5.,
                );
                let before = source.borrow_untracked().full_text();
                let revision = source.revision();
                let history = handle.history_checkpoint();
                let state = handle.edit_state();
                let pending = handle.pending_format.borrow().clone();
                h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(point).build());
                assert_eq!(begins.get(), 1);
                assert!(gesture.borrow().is_some());
                h.dispatch_event(
                    &openapp_widgets_testkit::events::MouseMove::new(Point::new(
                        point.x + 25.,
                        point.y + 20.,
                    ))
                    .build(),
                );
                openapp_widgets_testkit::dump(&mut h, &format!("g296-{paged}-{atomic}-preview"))
                    .unwrap();
                h.press_key(Key::Escape);
                assert_eq!(
                    cancels.get(),
                    1,
                    "Escape cancels accepted chrome before any release or effect flush"
                );
                assert_eq!(ends.get(), 0);
                assert!(gesture.borrow().is_none());
                assert_eq!(source.borrow_untracked().full_text(), before);
                assert_eq!(source.revision(), revision);
                assert_eq!(handle.history_checkpoint(), history);
                assert_eq!(handle.edit_state(), state);
                assert!(*handle.pending_format.borrow() == pending);
                h.dispatch_event(&openapp_widgets_testkit::events::MouseUp::new(point).build());
                h.tick_until_idle();
                assert_eq!(cancels.get(), 1);
                assert_eq!(ends.get(), 0);
                openapp_widgets_testkit::dump(&mut h, &format!("g296-{paged}-{atomic}-cancelled"))
                    .unwrap();
                assert!(handle.redo());
                assert!(handle.undo());
                assert_eq!(source.borrow_untracked().full_text(), before);
                h.tick_until_idle();
                h.dispatch_event(&openapp_widgets_testkit::events::MouseDown::new(point).build());
                assert_eq!(begins.get(), 2);
                h.dispatch_event(&openapp_widgets_testkit::events::MouseUp::new(point).build());
                assert_eq!(ends.get(), 1);
                assert_eq!(cancels.get(), 1);
                h.type_str("valid");
                assert!(source.borrow_untracked().full_text().contains("valid"));
                assert!(handle.undo());
                assert_eq!(source.borrow_untracked().full_text(), before);
            }
        }
    });
}
