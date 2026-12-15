//! RDA-10: the owner-approved body run stream also defines AX value.
use openapp_geo::Size;
use openapp_model::CellAddr;
use openapp_text::{
    BytePos, DocCaret, RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
use openapp_widget::Widget;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};
use std::{any::Any, rc::Rc};

#[derive(Clone)]
struct Alt(&'static str);
impl openapp_text::DocObjectRenderer for Alt {
    fn measure(&self, _: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 32.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
    fn describe(&self, _: &dyn Any) -> String {
        self.0.into()
    }
}

fn body(area: &RichDocArea) -> (String, String) {
    let value = Widget::accessibility(area)
        .expect("body node")
        .value
        .expect("body value");
    let runs = Widget::accessibility_text(area).expect("body text").runs;
    (value, runs.into_iter().map(|run| run.text).collect())
}

pub(super) fn object_area() -> RichDocArea {
    let mut model = RichDocModel::new();
    model.push_paragraph("AB", RichStyle::plain());
    let _ = model.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(()),
    );
    rich_doc_area_shared(SharedRichDocModel::new(model)).object_renderer(Alt("first description"))
}

#[test]
fn rda10_table_text_is_structured_while_value_matches_body_runs() {
    crate::common::on_main(|| {
        let mut model = RichDocModel::new();
        model.push_paragraph("before", RichStyle::plain());
        model.push_table(1, 1);
        model.push_paragraph("after", RichStyle::plain());
        assert!(model.set_table_cell(
            1,
            CellAddr { row: 0, col: 0 },
            StyledParagraphCell::with_text("CELL CONTENT", RichStyle::plain())
        ));
        let area = rich_doc_area_shared(SharedRichDocModel::new(model));
        let grids = Widget::accessibility_grids(&area);
        assert_eq!(grids.len(), 1);
        assert_eq!(
            grids[0].1.rows[0].cells.items[0].node.name.as_deref(),
            Some("CELL CONTENT"),
            "cell text remains exposed in the grid subtree"
        );
        let (value, runs) = body(&area);
        assert_eq!(
            runs, "before\n\nafter",
            "body projection excludes table-cell text"
        );
        assert_eq!(
            value, runs,
            "RDA-10: body AX value must use the owner-approved body run projection"
        );
        let mut harness = super::rda_wave_d_document_preedit::mounted(area);
        super::rda_wave_d_document_preedit::dump_evidence(&mut harness, "10-structured-table");
    });
}

#[test]
fn rda10_inline_object_description_defines_value_and_runs() {
    crate::common::on_main(|| {
        let area = object_area();
        let (value, runs) = body(&area);
        assert_eq!(runs, "Afirst descriptionB");
        let content = Widget::accessibility_text(&area).unwrap();
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.character_lengths.len())
                .sum::<usize>(),
            3,
            "object remains one addressable model character"
        );
        assert_eq!(
            value, runs,
            "RDA-10: value must expose the same object description as body runs"
        );
        let mut harness = super::rda_wave_d_document_preedit::mounted(area);
        super::rda_wave_d_document_preedit::dump_evidence(&mut harness, "10-inline-object");
    });
}

#[test]
fn rda10_warm_projection_tracks_renderer_replacement_without_model_edit() {
    crate::common::on_main(|| {
        let area = object_area();
        let _ = body(&area);
        let area = area.object_renderer(Alt("replacement description"));
        let (value, runs) = body(&area);
        assert_eq!(
            runs, "Areplacement descriptionB",
            "renderer replacement reaches body runs"
        );
        assert_eq!(
            value, runs,
            "RDA-10: warmed value must follow the current object description"
        );
    });
}
