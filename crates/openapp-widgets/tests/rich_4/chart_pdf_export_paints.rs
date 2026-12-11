//! Chart heat lane D — PDF export paints a chart.
//!
//! The PDF export (`RichDocPdfSnapshot`) paints every embed through the
//! registry it is given, under `PaintTarget::Print` with the Skia PDF painter.
//! A document holding a bar chart is exported with `ChartRenderer` registered
//! behind a delegating probe; the probe reads the export painter's own fill
//! and glyph counters before and after the chart's paint. The chart must
//! paint under Print, with no window, at scale 1, and put real ink on the
//! page: filled area (the bars) and glyphs (the axis tick labels). The bytes
//! are a PDF. Handed an EMPTY registry, the export still measures and paints
//! the chart: it seeds the built-in `ChartRenderer` under the app's own
//! registrations (`embed::seed_builtin`, the one seeding door).
//!
//! COMPILE-GATED (heat rule): `ChartRenderer` is lane D's door, `bar_chart`
//! lane A's. Registered in `main.rs` (under the `pdf` feature, like the other
//! export arms) by lane D's integration commit.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Local, Rect};
use openapp_geo::LayoutDirection as Direction;
use openapp_paint::pdf::{PdfMetadata, PdfOptions};
use openapp_paint::Color;
use openapp_style::{ComputedStyle, Theme};
use openapp_text::{
    BlockId, EmbedRendererRegistry, PageSetup, RichDocModel, RichStyle, TextStyle,
    TypedDocEmbedRenderer, EMBED_FALLBACK_HEIGHT,
};
use openapp_widget::{LocalPaintCtx, PaintTarget};
use openapp_widgets::{
    bar_chart, Chart, ChartRenderer, PdfFontPolicy, RichDocPdfSnapshot, RichDocPdfStyle,
};

/// What one chart paint did to the export painter.
#[derive(Debug, Clone, Copy)]
struct Painted {
    target: PaintTarget,
    windowless: bool,
    scale: f32,
    filled: u64,
    glyphs: u32,
}

/// `ChartRenderer`, observed: forwards every hook and records each paint.
struct Probe {
    inner: ChartRenderer,
    log: Rc<RefCell<Vec<Painted>>>,
}

impl TypedDocEmbedRenderer<Chart> for Probe {
    fn measure(&self, chart: &Chart, wrap_width: f32) -> f32 {
        self.inner.measure(chart, wrap_width)
    }
    fn paint(&self, chart: &Chart, ctx: &mut LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
        let (fill0, glyph0) = (
            ctx.painter.fill_pixel_count_since_frame_start(),
            ctx.painter.glyph_count_since_frame_start(),
        );
        self.inner.paint(chart, ctx, bounds);
        self.log.borrow_mut().push(Painted {
            target: ctx.target,
            windowless: ctx.window_id().is_none(),
            scale: ctx.scale_factor,
            filled: ctx.painter.fill_pixel_count_since_frame_start() - fill0,
            glyphs: ctx.painter.glyph_count_since_frame_start() - glyph0,
        });
    }
}

fn chart() -> Chart {
    Chart::from(bar_chart([("Q1", 30.0), ("Q2", 50.0), ("Q3", 40.0)]))
}

/// A letter page: a paragraph, then the chart embed (its block id returned).
fn document() -> (RichDocModel, BlockId) {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup({
        let mut sync_fixture = PageSetup::default();
        sync_fixture.columns = Default::default();
        sync_fixture.page_width = 612.0;
        sync_fixture.page_height = 792.0;
        sync_fixture.margin_top = 72.0;
        sync_fixture.margin_right = 72.0;
        sync_fixture.margin_bottom = 72.0;
        sync_fixture.margin_left = 72.0;
        sync_fixture.column_count = 1;
        sync_fixture.column_gap = 0.0;
        sync_fixture
    }));
    model.push_paragraph("Quarterly results", RichStyle::plain());
    model.push_embed(Rc::new(chart()));
    let id = model.block(model.block_count() - 1).id();
    (model, id)
}

fn style() -> RichDocPdfStyle {
    RichDocPdfStyle::from_theme(Theme::light())
        .text(TextStyle::plain(12.0, Color::rgb(0, 0, 0)))
        .computed(ComputedStyle::root_default())
        .direction(Direction::Ltr)
        .block_gap(8.0)
        .table_rule(openapp_widget::HairlineStyle::new())
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=RichDocPdfSnapshot exports a document holding a bar chart with ChartRenderer registered (behind a delegating probe): the chart paints under PaintTarget::Print with no window at scale 1 and puts filled area and glyphs on the PDF painter, and the bytes are a PDF
#[test]
fn pdf_export_paints_a_chart_embed() {
    openapp_widgets_testkit::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let (model, _) = document();
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut registry = EmbedRendererRegistry::new();
        registry.insert::<Chart>(Probe {
            inner: ChartRenderer,
            log: log.clone(),
        });
        let snapshot = RichDocPdfSnapshot::prepare(&model, style(), &registry, None)
            .expect("the export prepares");
        drop(registry);
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::PreserveScreenLayout,
            )
            .expect("the export writes");
        assert!(bytes.starts_with(b"%PDF"), "the export is a PDF");

        let log = log.borrow();
        assert!(
            !log.is_empty(),
            "the export painted the chart embed (an app registration replaces the built-in)"
        );
        for painted in log.iter() {
            assert_eq!(
                painted.target,
                PaintTarget::Print,
                "the chart paints for print: {painted:?}"
            );
            assert!(
                painted.windowless && painted.scale == 1.0,
                "print has no window and scale 1: {painted:?}"
            );
            assert!(
                painted.filled > 1_000,
                "the bars fill area on the PDF page: {painted:?}"
            );
            assert!(
                painted.glyphs > 0,
                "the axis tick labels are text on the PDF page: {painted:?}"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D10 × L5; kind=behavioural; mechanism=handed an EMPTY renderer registry, RichDocPdfSnapshot still measures the chart embed through the seeded built-in ChartRenderer: the chart's page slice is chart-tall, far above the 24 px unknown-embed fallback
#[test]
fn pdf_export_seeds_the_chart_renderer_under_an_empty_registry() {
    openapp_widgets_testkit::on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let (model, id) = document();
        let snapshot =
            RichDocPdfSnapshot::prepare(&model, style(), &EmbedRendererRegistry::new(), None)
                .expect("the export prepares");
        let height = snapshot
            .pages()
            .iter()
            .flat_map(|p| &p.slices)
            .find(|s| s.block == id)
            .expect("the chart embed is on a page")
            .height;
        assert!(
            height > 4.0 * EMBED_FALLBACK_HEIGHT,
            "the chart is measured by the built-in ChartRenderer, not the {EMBED_FALLBACK_HEIGHT} px fallback: {height}"
        );
    });
}
