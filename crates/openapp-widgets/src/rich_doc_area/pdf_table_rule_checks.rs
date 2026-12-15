//! The PDF export honours the table grid-line PART. These tests are written
//! first and stay compile-gated until the export takes the part.
//!
//! `RichDocPdfStyle::table_rule` is the same `HairlineStyle` the editor's
//! `RichDocArea::table_rule_style` takes. A 2×2 table exported under a 3 px
//! rule in an unpaintable probe ink, against the stock part:
//! 1. the exported table fragment is taller by 2 px per grid line (three
//!    horizontal lines for two rows) — the export's pagination reads the one
//!    resolved width;
//! 2. the export's frozen page content (the `DocContentSnapshot` the PDF
//!    encoder paints, recorded here under the same print-target leaf paint
//!    `RichDocPdfSnapshot::write` drives) draws the interior row line as a
//!    3 px-high probe fill and
//!    the interior column line as a 3 px-wide probe fill, and strokes the outer
//!    frame in the probe ink; the stock export paints no probe ink at all and
//!    its interior lines are 1 px.
//!
//! RED at base: `RichDocPdfStyle` has no `table_rule` (the export builds a
//! stock index and palette) — this module does not compile until the fix
//! registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
use super::*;
use openapp_geo::LayoutDirection as Direction;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::Color;
use openapp_text::{DocCaret, PageSetup};
use openapp_widget::HairlineStyle;

/// An ink no stock surface paints.
const PROBE: Color = Color::rgb(0x13, 0xE7, 0x5B);

fn export(rule: HairlineStyle) -> RichDocPdfSnapshot {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_page_width(400.0)
            .with_page_height(400.0)
            .with_margin_top(20.0)
            .with_margin_right(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
            .with_columns(Default::default())
    ));
    model.insert_table_block(DocCaret::start(), 2, 2);
    let style = RichDocPdfStyle {
        page_numbers: None,
        text: TextStyle::plain(12.0, Color::rgb(20, 30, 45)),
        computed: ComputedStyle::root_default(),
        theme: Theme::light(),
        direction: LayoutDirection::Ltr,
        block_gap: 8.0,
        field_labels: Default::default(),
        table_rule: rule,
    };
    RichDocPdfSnapshot::prepare(&model, style, &EmbedRendererRegistry::new(), None)
        .expect("export prepares")
}

/// The table fragment's height on page 0.
fn table_height(snapshot: &RichDocPdfSnapshot) -> f32 {
    snapshot.pages()[0]
        .slices
        .iter()
        .find(|slice| slice.table_rows.is_some())
        .expect("the table is on page 0")
        .height
}

/// Page 0 of the export's frozen content, recorded under the same detached
/// print-target leaf paint `RichDocPdfSnapshot::write` hands the encoder.
fn record(snapshot: &RichDocPdfSnapshot) -> MockPainter {
    let mut painter = MockPainter::new();
    let painted = Rc::new(Cell::new(false));
    let root = PdfPage {
        sizing: openapp_widget::LayoutStyle::default(),
        content: snapshot.content.clone(),
        page: Rc::new(Cell::new(0)),
        painted: painted.clone(),
    };
    let size = snapshot.page_size();
    let style = &snapshot.style;
    openapp_widget::WidgetArena::with_isolated_widget(Box::new(root), |arena, id, widget| {
        let bounds = Rect::<Committed>::new(0.0, 0.0, size.width, size.height);
        let fixture =
            openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
                openapp_signals::Signal::new(Some(bounds)).read_only(),
                openapp_signals::Signal::new(direction(style.direction)).read_only(),
            ));
        let mut ctx = PaintCtx::new(&mut painter, style.computed.clone(), 1.0, id, arena);
        ctx.target = openapp_widget::PaintTarget::Print;
        ctx.direction = direction(style.direction);
        ctx = ctx.with_app_theme(Rc::new(style.theme.clone()));
        fixture.paint_leaf(&mut ctx, widget);
    });
    assert!(painted.get(), "page 0 paints");
    painter
}

fn probe_fills(painter: &MockPainter) -> Vec<Rect<Committed>> {
    painter
        .rect_fill_calls()
        .filter(|(_, paint)| paint_solid_color(paint) == Some(PROBE))
        .map(|(rect, _)| rect)
        .collect()
}

#[test]
fn h3_pdf_export_paints_the_table_rule_part() {
    openapp_widgets_testkit::on_main(|| {
        let stock = export(HairlineStyle::new());
        let three = export(HairlineStyle::new().thickness(3.0).color(PROBE));
        assert_eq!(
            table_height(&three) - table_height(&stock),
            6.0,
            "three horizontal grid lines, each 2 px wider: the export carves on the part's width"
        );

        let stock_paint = record(&stock);
        assert!(
            probe_fills(&stock_paint).is_empty(),
            "the stock export paints no probe ink"
        );

        let painted = record(&three);
        let fills = probe_fills(&painted);
        assert!(
            fills
                .iter()
                .any(|r| r.size.height == 3.0 && r.size.width > 3.0),
            "the interior ROW line is a 3 px-high probe fill: {fills:?}"
        );
        assert!(
            fills
                .iter()
                .any(|r| r.size.width == 3.0 && r.size.height > 3.0),
            "the interior COLUMN line is a 3 px-wide probe fill: {fills:?}"
        );
        assert!(
            painted
                .stroke_rects
                .iter()
                .any(|s| paint_solid_color(&s.paint) == Some(PROBE)),
            "the outer frame strokes in the part's ink"
        );
    });
}

#[test]
fn g213_column_rule_uses_the_same_immutable_native_print_ink_and_pdf_encoder() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "native column rule");
        assert!(model.set_page_setup(
            (openapp_text::PageSetup::default())
                .with_page_width(320.0)
                .with_page_height(220.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_columns(openapp_text::PageColumns::Explicit(
                    vec![
                        openapp_text::PageColumn::new(80.0, 20.0),
                        openapp_text::PageColumn::new(180.0, 0.0)
                    ]
                    .into()
                ))
                .with_column_rule(Some(openapp_text::PageColumnRule::new(2.0, PROBE)))
        ));
        let style = RichDocPdfStyle {
            page_numbers: None,
            text: TextStyle::plain(16.0, Color::rgb(0, 0, 0)),
            computed: ComputedStyle::root_default(),
            theme: Theme::light(),
            direction: Direction::Ltr,
            block_gap: 8.0,
            field_labels: Default::default(),
            table_rule: HairlineStyle::new(),
        };
        let snapshot =
            RichDocPdfSnapshot::prepare(&model, style, &EmbedRendererRegistry::new(), None)
                .unwrap();
        drop(model);
        let fills = probe_fills(&record(&snapshot));
        assert!(
            fills
                .iter()
                .any(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]
                    == [109.0, 20.0, 2.0, 180.0]),
            "shared immutable print output must contain the exact native gutter band: {fills:?}"
        );
        let bytes = snapshot
            .to_bytes(
                &PdfMetadata::default(),
                PdfOptions::default(),
                PdfFontPolicy::PreserveScreenLayout,
            )
            .unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        if let Some(path) = std::env::var_os("OPENAPP_DUMP_DIR") {
            let path = std::path::PathBuf::from(path);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("g213-native-column-rule.pdf"), bytes).unwrap();
        }
    });
}
