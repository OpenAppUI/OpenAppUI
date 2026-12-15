//! **T4 word-processor parity — RichTextArea PAINT/measure gates.**
//!
//! Drives the PRODUCTION `RichTextArea` shaping + paint path (register → layout
//! → paint into a `MockPainter`, then peek the shaped `LaidOutParagraph` the
//! paint body built) and asserts the new per-run overrides move real geometry:
//!
//! * a superscript run paints SHIFTED UP and SMALLER, a subscript run SHIFTED
//!   DOWN and SMALLER — proven on the widget's own shaped glyph boxes (top-y +
//!   height) versus a plain twin. This is the widget-tier extension of T1's
//!   text-tier `spec_richstyle_run_overrides` oracle onto the production
//!   `RichTextArea` shaping path.
//! * a per-run font SIZE override widens the painted paragraph ink
//!   (`DrawParagraph` intrinsic width, the same SSOT the text_transform gate
//!   uses); a per-run font FAMILY override changes it.
//!
//! `MockPainter` cannot observe the Skia-internal highlight background (that is
//! drawn inside `draw_paragraph`); the highlight PAINTED-RECT gate therefore
//! lives in the raster-pixel sibling `behav_t4_paint_gates_rda.rs`.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_text::{
    caret::TextModelRegistryImpl, BytePos, RichStyle, StyledString, StyledTextModel,
};
use openapp_widget::WidgetArena;
use openapp_widgets::Styled;
use openapp_widgets::{rich_text_area, RichTextArea}; // CARD A7 — text-family style-PROPERTY builders come from this trait

type Area = RichTextArea<StyledString>;

use openapp_widgets_testkit::on_main;

const BOUNDS: Size = Size {
    width: 400.0,
    height: 120.0,
};

/// Register the caret, run one layout + paint pass into a `MockPainter`, and
/// return the live area (its paragraph cache now warm) plus the recorded calls.
/// `base` sets the widget base font size (a large base gives the script shift a
/// decisive vertical signal, mirroring T1's `base(40.0)`).
fn build_and_paint_sized(
    model: StyledString,
    base: f32,
) -> (
    crate::editor_geometry_fixture::EditorFixture<Area>,
    Vec<PaintCall>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let area = rich_text_area(model).font_size(base).build();
    let mut registry = TextModelRegistryImpl::new();
    area.probe().register_model(&mut registry);

    let style_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _style = style_fixture.computed_style().clone();

    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut paint_ctx = style_fixture.clone().scale_factor(1.0).context(
        &mut painter as &mut dyn openapp_paint::Painter,
        widget_id,
        &arena,
    );
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    crate::editor_geometry_fixture::prepare_and_paint(
        &area,
        &mut owner,
        &mut paint_ctx,
        openapp_geo::space::Rect::new(0.0, 0.0, BOUNDS.width, BOUNDS.height),
        BOUNDS,
    );
    (
        crate::editor_geometry_fixture::EditorFixture::new(area, owner),
        painter.calls,
    )
}

/// Default base-size wrapper (14pt-ish root default is irrelevant to the size /
/// family gates, which set per-run overrides).
fn build_and_paint(
    model: StyledString,
) -> (
    crate::editor_geometry_fixture::EditorFixture<Area>,
    Vec<PaintCall>,
) {
    build_and_paint_sized(model, 16.0)
}

/// The shaped-paragraph intrinsic ink width the paint body drew.
fn ink_width(calls: &[PaintCall]) -> f32 {
    calls
        .iter()
        .find_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
            _ => None,
        })
        .expect("area shaped a paragraph")
}

/// Tight glyph box `(left, top, right, bottom)` for byte range `a..b` on the
/// area's OWN shaped paragraph (the paint body built it), unioned across boxes.
fn glyph_box(area: &Area, a: usize, b: usize) -> (f32, f32, f32, f32) {
    let para = area.probe().paragraph().expect("paragraph shaped by paint");
    let boxes = para.glyph_boxes_for_test(a, b);
    assert!(
        !boxes.is_empty(),
        "byte range {a}..{b} produced no glyph box"
    );
    let (mut l, mut t, mut r, mut bot) = boxes[0];
    for &(bl, bt, br, bb) in &boxes[1..] {
        l = l.min(bl);
        t = t.min(bt);
        r = r.max(br);
        bot = bot.max(bb);
    }
    (l, t, r, bot)
}

fn width(b: (f32, f32, f32, f32)) -> f32 {
    b.2 - b.0
}
fn center_y(b: (f32, f32, f32, f32)) -> f32 {
    (b.1 + b.3) / 2.0
}

/// One-paragraph `"aa"` model, byte-1 `a` carrying `script_style` (or plain),
/// so a script glyph is measured against a plain SIBLING on the same baseline —
/// T1's confound-free idiom, here on the WIDGET's production paint path.
fn model_aa_scripted(script_style: RichStyle) -> StyledString {
    let mut m = StyledString::with_text("aa", RichStyle::plain());
    m.set_style(BytePos(1)..BytePos(2), script_style);
    m
}

fn superscript() -> RichStyle {
    RichStyle::plain().with_superscript(true)
}
fn subscript() -> RichStyle {
    RichStyle::plain().with_subscript(true)
}

// ── superscript / subscript paint shifted + smaller ──────────────────────

#[test]
fn superscript_run_paints_higher_and_smaller() {
    on_main(|| {
        // Large base → decisive -0.35× shift (mirrors T1's base(40.0)).
        let (area, _) = build_and_paint_sized(model_aa_scripted(superscript()), 40.0);
        let plain = glyph_box(&area, 0, 1); // plain sibling 'a'
        let sup = glyph_box(&area, 1, 2); // superscript 'a'
                                          // Narrower (0.65× glyph scale).
        assert!(
            width(sup) < width(plain) - 1.0,
            "superscript run must shape NARROWER: plain {:.2}, super {:.2}",
            width(plain),
            width(sup)
        );
        // Higher (shared baseline; smaller y = up).
        assert!(
            center_y(sup) < center_y(plain) - 4.0,
            "superscript run must sit HIGHER (center {:.2} < plain {:.2})",
            center_y(sup),
            center_y(plain)
        );
    });
}

#[test]
fn subscript_run_paints_lower_and_smaller() {
    on_main(|| {
        let (area, _) = build_and_paint_sized(model_aa_scripted(subscript()), 40.0);
        let plain = glyph_box(&area, 0, 1);
        let sub = glyph_box(&area, 1, 2);
        assert!(
            width(sub) < width(plain) - 1.0,
            "subscript run must shape NARROWER: plain {:.2}, sub {:.2}",
            width(plain),
            width(sub)
        );
        // Lower: the subscript box bottom sits below the plain glyph's baseline.
        assert!(
            sub.3 > plain.3 + 1.0,
            "subscript run must sit LOWER (bottom {:.2} > plain bottom {:.2})",
            sub.3,
            plain.3
        );
    });
}

// ── per-run font SIZE / FAMILY change painted geometry ───────────────────

#[test]
fn per_run_font_size_widens_painted_ink() {
    on_main(|| {
        let small = RichStyle::plain().with_font_size(Some(10.0));
        let big = RichStyle::plain().with_font_size(Some(30.0));
        let (_a, small_calls) = build_and_paint(StyledString::with_text("MMMM", small));
        let (_b, big_calls) = build_and_paint(StyledString::with_text("MMMM", big));
        let sw = ink_width(&small_calls);
        let bw = ink_width(&big_calls);
        assert!(
            bw > sw * 1.5,
            "a size-30 run must ink far wider than size-10 (big={bw}, small={sw})"
        );
    });
}

#[test]
fn per_run_font_family_changes_painted_ink() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
        let mono = RichStyle::plain().with_font_family(Some("Menlo".to_string()));
        let prop = RichStyle::plain().with_font_family(Some("Helvetica Neue".to_string()));
        let (_a, mono_calls) = build_and_paint(StyledString::with_text("iiiiiiiiii", mono));
        let (_b, prop_calls) = build_and_paint(StyledString::with_text("iiiiiiiiii", prop));
        let mw = ink_width(&mono_calls);
        let pw = ink_width(&prop_calls);
        assert!(
            (mw - pw).abs() > 5.0,
            "two font families must ink the same text to different widths \
             (Menlo={mw}, Helvetica={pw})"
        );
    });
}
