//! Existing native resource original on checked C1, before C2 acquisition.
use super::*;
use openapp_text::{
    CellParagraph, DocObjectRenderer, ObjectMeasureCtx, RichStyle, StyledParagraphCell,
    StyledString, TextStyle,
};
use std::{any::Any, collections::HashSet};

struct NativeObject;
impl DocObjectRenderer for NativeObject {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: 25.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
}

#[test]
fn partial_row_snapshot_retains_only_its_original_native_paragraph_object_payloads() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let (snapshot, weak, included) = {
            let mut model = RichDocModel::new();
            let table = model.push_table(1, 1);
            let setup = (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(300.0)
                .with_page_height(140.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_column_count(1)
                .with_column_gap(0.0);
            assert!(model.set_page_setup(setup.clone()));
            let mut weak = Vec::new();
            let mut paragraphs = Vec::new();
            for original in 0..24_u64 {
                let mut text = StyledString::with_text("X", RichStyle::plain());
                let payload: Rc<dyn Any> = Rc::new(original);
                weak.push(Rc::downgrade(&payload));
                text.insert_object(BytePos(0), payload);
                paragraphs.push(
                    CellParagraph::default()
                        .with_text(text)
                        .expect("piece originals hold no separator"),
                );
            }
            assert!(model.set_table_cell(
                0,
                openapp_model::CellAddr::new(0, 0),
                StyledParagraphCell::default()
                    .with_props(Default::default())
                    .with_paras(paragraphs)
            ));
            let version = model.version();
            let renderer: Rc<dyn DocObjectRenderer> = Rc::new(NativeObject);
            let registry = EmbedRendererRegistry::new();
            let mut index = DocLayoutIndex::new();
            index.set_block_gap(0.0);
            index.relayout_with_renderers(
                &model,
                &TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
                setup.column_width(),
                None,
                Some(renderer.as_ref()),
            );
            let mut pages = DocPageLayout::new();
            pages.try_paginate(&index, setup).unwrap();
            assert!(
                pages.pages().len() > 3,
                "actual C1 native object paragraphs must span several row pieces"
            );
            let slice = pages.pages()[1]
                .slices
                .iter()
                .find(|slice| slice.block == table)
                .unwrap();
            let included: HashSet<_> = slice
                .table_pieces
                .as_ref()
                .unwrap()
                .iter()
                .flat_map(|piece| &piece.cells)
                .flat_map(|cell| &cell.paragraphs)
                .map(|paragraph| {
                    assert_eq!(paragraph.first_line, 0);
                    paragraph.paragraph
                })
                .collect();
            assert!(!included.is_empty() && included.len() < weak.len());
            let theme = openapp_style::defaults::rich_doc_area(&openapp_style::Theme::light());
            let snapshot = DocContentSnapshot::from_prepared(
                &model,
                &index,
                &pages,
                1..2,
                None,
                &theme,
                &registry,
                Some(renderer),
            )
            .expect("valid actual native C1 receipt");
            assert_eq!(model.version(), version);
            (snapshot, weak, included)
        };
        openapp_signals::SignalRuntime::drain_graveyard();
        for (original, payload) in weak.iter().enumerate() {
            if included.contains(&original) {
                assert!(
                    payload.upgrade().is_some(),
                    "selected original native payload remains alive"
                );
            } else {
                assert!(payload.upgrade().is_none(),
                    "partial-row snapshot must release an omitted original-paragraph payload; original={original}");
            }
        }
        drop(snapshot);
        openapp_signals::SignalRuntime::drain_graveyard();
        assert!(
            weak.iter().all(|payload| payload.upgrade().is_none()),
            "retiring the sole frozen owner releases every selected original payload"
        );
    });
}
