//! IE2 (Phase 8) — engine-tier measured placeholders for inline objects.
//!
//! S1 gave [`StyledString`] a MODEL-carried inline object (a `U+FFFC` char + a
//! stable [`ObjectId`] → `Rc<dyn Any>` payload table). This slice converts a
//! model that carries objects into a placeholder-bearing styled-layout flow:
//! [`TextLayoutEngine::layout_styled_with_objects`] walks the model's runs,
//! splits the text spans at each object's `U+FFFC` byte, and emits a
//! [`StyledLayoutItem::Placeholder`] sized by an app measure hook. After
//! layout, [`ObjectParagraph`] maps each reserved placeholder rect back to its
//! [`ObjectId`] in document order (a TYPED accessor — no bare index coupling).
//!
//! Every test is band-aid-immune (AP#15): it observes the REAL Skia placeholder
//! geometry (`placeholder_rects` / `ObjectParagraph::object_rects`) and the
//! REAL shaped paragraph (`intrinsic_size` / `selection_rects`), never a
//! return-value proxy. Each test's rustdoc names the production revert that
//! re-REDs it (AP#18).
//!
//! # Font choice
//!
//! Pinned to a core macOS system font at a concrete size so the shaped
//! advances + placeholder rects are deterministic on the host.

use std::any::Any;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{
    BytePos, InlineObject, ObjectId, ObjectMeasureCache, ObjectMeasureCtx, ParagraphOptions,
    PlaceholderVerticalAlign, RichStyle, StyledString, StyledTextModel, TextLayoutEngine,
    TextStyle,
};

const EPS: f32 = 0.5;
/// The bundled test face — ONE face on every host (ldev-04).
const BASE_FAMILY: &str = openapp_text::test_font::TEST_FONT_FAMILY;

fn base_style() -> TextStyle {
    assert!(
        openapp_text::test_font::install_test_font(),
        "bundled test font must install"
    );
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

/// A fixed-size payload the measure hook downcasts + reports verbatim.
struct FixedSize(Size);

/// Build the engine-facing [`InlineObject`] slice from a model's live object
/// table, choosing a uniform vertical alignment (the widget's per-frame job in
/// S3/S4). Reads the version through the model so a `touch_object` bump flows
/// into the measure cache key.
fn inline_objects(model: &StyledString, align: PlaceholderVerticalAlign) -> Vec<InlineObject> {
    model
        .objects()
        .map(|(id, pos, payload)| {
            InlineObject::new(
                id,
                pos,
                model.object_version(id).expect("live object has a version"),
                payload,
            )
            .with_align(align)
        })
        .collect()
}

/// The measure hook: downcast the payload to its intrinsic [`Size`]. A real app
/// would lay the block out under `avail_width`; the fixture ignores it.
fn measure_fixed(_id: ObjectId, payload: &Rc<dyn Any>, _ctx: &ObjectMeasureCtx) -> Size {
    payload
        .downcast_ref::<FixedSize>()
        .map(|f| f.0)
        .unwrap_or(Size {
            width: 0.0,
            height: 0.0,
        })
}

/// AP#18: revert the `add_placeholder` emission in `splice_object_placeholders`
/// (make the object byte pass through as ordinary text) → the placeholder rect
/// vanishes and `object_rects` is empty.
#[test]
fn single_object_reserves_a_measured_placeholder_rect() {
    let eng = engine();
    let mut m = StyledString::with_text("AB", RichStyle::default());
    let block = Size {
        width: 40.0,
        height: 20.0,
    };
    let id = m.insert_object(BytePos(1), Rc::new(FixedSize(block)) as Rc<dyn Any>);

    let objects = inline_objects(&m, PlaceholderVerticalAlign::Baseline);
    let mut cache = ObjectMeasureCache::new();
    let laid = eng.layout_styled_with_objects(
        &m,
        &objects,
        &base_style(),
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        measure_fixed,
        openapp_geo::LayoutDirection::Ltr,
    );

    // Exactly one reserved rect, sized by the measure hook.
    let rects = laid.paragraph().placeholder_rects();
    assert_eq!(
        rects.len(),
        1,
        "one object ⇒ one placeholder rect; got {}",
        rects.len()
    );
    assert!(
        (rects[0].size.width - block.width).abs() < EPS
            && (rects[0].size.height - block.height).abs() < EPS,
        "placeholder must reserve the measured {block:?}; got {:?}",
        rects[0].size
    );

    // The TYPED accessor maps the rect back to the object id (no index coupling).
    let mapped = laid.object_rects();
    assert_eq!(mapped.len(), 1);
    assert_eq!(
        mapped[0].0, id,
        "object_rects must key the rect by its ObjectId"
    );
    assert!((mapped[0].1.size.width - block.width).abs() < EPS);
    assert_eq!(
        laid.rect_for(id).map(|r| r.size.width),
        Some(mapped[0].1.size.width)
    );
    // An id that is not in the document has no rect.
    assert_eq!(laid.rect_for(ObjectId::new(9_999)), None);
}

/// AP#18: revert the document-order zip in `ObjectParagraph::object_rects`
/// (e.g. reverse the id vec) → the second object's rect binds the first id.
#[test]
fn two_objects_map_to_ids_in_document_order() {
    let eng = engine();
    // "A <obj0> B <obj1> C"
    let mut m = StyledString::with_text("ABC", RichStyle::default());
    let small = Size {
        width: 20.0,
        height: 16.0,
    };
    let big = Size {
        width: 60.0,
        height: 30.0,
    };
    // Insert the LATER object first so byte positions don't shift the earlier one.
    let id1 = m.insert_object(BytePos(2), Rc::new(FixedSize(big)) as Rc<dyn Any>);
    let id0 = m.insert_object(BytePos(1), Rc::new(FixedSize(small)) as Rc<dyn Any>);

    let objects = inline_objects(&m, PlaceholderVerticalAlign::Baseline);
    let mut cache = ObjectMeasureCache::new();
    let laid = eng.layout_styled_with_objects(
        &m,
        &objects,
        &base_style(),
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        measure_fixed,
        openapp_geo::LayoutDirection::Ltr,
    );

    let mapped = laid.object_rects();
    assert_eq!(mapped.len(), 2, "two objects ⇒ two mapped rects");
    // Document order: id0 (byte 1, small) then id1 (byte 3 after the first
    // insert shifted it, big).
    assert_eq!(mapped[0].0, id0);
    assert_eq!(mapped[1].0, id1);
    assert!(
        (mapped[0].1.size.width - small.width).abs() < EPS,
        "first object's rect must carry the small measure; got {:?}",
        mapped[0].1.size
    );
    assert!(
        (mapped[1].1.size.width - big.width).abs() < EPS,
        "second object's rect must carry the big measure; got {:?}",
        mapped[1].1.size
    );
}

/// The retained text keeps a `U+FFFC` exactly where the object sits, so the
/// surrounding text still shapes and byte-range queries stay aligned with the
/// model. AP#18: revert the `Text[cut..rel]` emission (drop the pre-object text)
/// → "A" no longer shapes and its selection rect vanishes.
#[test]
fn text_spans_shape_around_the_object() {
    let eng = engine();
    let mut m = StyledString::with_text("AB", RichStyle::default());
    let id = m.insert_object(
        BytePos(1),
        Rc::new(FixedSize(Size {
            width: 30.0,
            height: 18.0,
        })) as Rc<dyn Any>,
    );
    let _ = id;

    let objects = inline_objects(&m, PlaceholderVerticalAlign::Baseline);
    let mut cache = ObjectMeasureCache::new();
    let laid = eng.layout_styled_with_objects(
        &m,
        &objects,
        &base_style(),
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        measure_fixed,
        openapp_geo::LayoutDirection::Ltr,
    );
    let para = laid.paragraph();

    // "A" is byte 0..1, the object is byte 1..4 (U+FFFC), "B" is byte 4..5.
    // Both text glyphs must shape (non-empty tight rects); the object byte does
    // not (it is a reserved box, queried via placeholder_rects instead).
    let a = para.selection_rects(0..1);
    let b = para.selection_rects(4..5);
    assert!(!a.is_empty(), "'A' before the object must shape");
    assert!(!b.is_empty(), "'B' after the object must shape");
    assert!(
        a[0].size.width > EPS && b[0].size.width > EPS,
        "both glyphs have real advance"
    );
}

/// Each vertical-alignment mode is plumbed to Skia's `PlaceholderStyle` and
/// places the reserved box at a DISTINCT vertical offset. A block shorter than
/// the (text-dominated) line box makes the spread robust: `Top` sits it near
/// the line top, `Bottom` near the line bottom, with `Baseline` / `Middle`
/// between. AP#18: revert the alignment read in `build_styled_skia_paragraph`
/// (hardcode `PlaceholderAlignment::Baseline`) → all four offsets coincide and
/// the inequalities RED.
#[test]
fn placeholder_alignment_mode_moves_the_rect() {
    let eng = engine();
    let base = base_style();

    // A block SHORTER than the 24px text line, so the text drives the line
    // height and the alignment mode visibly slides the small box within it.
    let short = Size {
        width: 20.0,
        height: 10.0,
    };

    let top_y = |align: PlaceholderVerticalAlign| -> f32 {
        let mut m = StyledString::with_text("Ag", RichStyle::default());
        m.insert_object(BytePos(1), Rc::new(FixedSize(short)) as Rc<dyn Any>);
        let mut cache = ObjectMeasureCache::new();
        let laid = eng.layout_styled_with_objects(
            &m,
            &inline_objects(&m, align),
            &base,
            f32::INFINITY,
            ParagraphOptions::default(),
            &mut cache,
            measure_fixed,
            openapp_geo::LayoutDirection::Ltr,
        );
        laid.paragraph().placeholder_rects()[0].origin.y
    };

    let top = top_y(PlaceholderVerticalAlign::Top);
    let bottom = top_y(PlaceholderVerticalAlign::Bottom);
    let middle = top_y(PlaceholderVerticalAlign::Middle);
    let baseline = top_y(PlaceholderVerticalAlign::Baseline);

    // All four modes place the box at a DISTINCT vertical offset: Top the
    // highest, Bottom the lowest, Baseline and Middle between. If the alignment
    // read were reverted to a hardcoded Baseline, all four collapse to one value
    // and every distinctness check below REDs.
    //
    // The modes are not strictly ordered top→baseline→middle→bottom: that is a
    // FACE's geometry against a 10 px box, not an ordering of the modes
    // (measured with the box at 24 px text):
    //   bundled Noto          top 8.95  baseline 13.91  middle 13.48  bottom 18.01
    //   Helvetica Neue (host) top 12.69 baseline 13.47  middle 14.69  bottom 16.69
    let modes = [
        ("Top", top),
        ("Baseline", baseline),
        ("Middle", middle),
        ("Bottom", bottom),
    ];
    for (i, (a, ya)) in modes.iter().enumerate() {
        for (b, yb) in &modes[i + 1..] {
            assert!(
                (ya - yb).abs() > 0.3,
                "{a} (y {ya}) and {b} (y {yb}) must place the box at distinct offsets"
            );
        }
    }
    assert!(
        top < baseline.min(middle) && bottom > baseline.max(middle),
        "Top (y {top}) must be the highest and Bottom (y {bottom}) the lowest of the four \
         (Baseline y {baseline}, Middle y {middle})"
    );
    // End-to-end: Top→Bottom is a real, sizeable spread (not sub-pixel noise).
    assert!(
        bottom - top > 3.0,
        "Bottom (y {bottom}) must sit clearly below Top (y {top})"
    );
}

/// PURE-TEXT byte-identity pin: a model with NO objects laid out through
/// `layout_styled_with_objects` (empty object slice) MUST shape identically to
/// the existing `layout_styled` path — same intrinsic size, same per-glyph
/// selection geometry. AP#18: revert the empty-splice identity (e.g. have the
/// object path always append a trailing placeholder) → the widths diverge.
#[test]
fn pure_text_path_stays_byte_identical() {
    let eng = engine();
    let mut m = StyledString::with_text("Hello world", RichStyle::default());
    // Give it two runs so the reconciliation path is exercised, still no objects.
    m.set_style(BytePos(0)..BytePos(5), RichStyle::default().with_bold(true));

    let base = base_style();
    let reference = eng.layout_styled(&m, &base, 200.0, openapp_geo::LayoutDirection::Ltr);

    let mut cache = ObjectMeasureCache::new();
    let via_objects = eng.layout_styled_with_objects(
        &m,
        &[],
        &base,
        200.0,
        ParagraphOptions::default(),
        &mut cache,
        measure_fixed,
        openapp_geo::LayoutDirection::Ltr,
    );
    let got = via_objects.paragraph();

    assert!(
        (reference.intrinsic_size().width - got.intrinsic_size().width).abs() < 1e-3
            && (reference.intrinsic_size().height - got.intrinsic_size().height).abs() < 1e-3,
        "object path with no objects must match layout_styled intrinsic size: \
         ref {:?} vs got {:?}",
        reference.intrinsic_size(),
        got.intrinsic_size()
    );
    // No placeholders were reserved.
    assert!(
        got.placeholder_rects().is_empty(),
        "no objects ⇒ no placeholder rects"
    );
    assert!(via_objects.object_rects().is_empty());

    // Per-glyph geometry matches across the whole string.
    for b in 0..m.as_str().len() {
        let end = b + 1;
        if !m.as_str().is_char_boundary(end) {
            continue;
        }
        let r0 = reference.selection_rects(b..end);
        let r1 = got.selection_rects(b..end);
        assert_eq!(
            r0.len(),
            r1.len(),
            "selection_rects({b}..{end}) rect count must match (ref {} vs got {})",
            r0.len(),
            r1.len()
        );
        for (a, c) in r0.iter().zip(r1.iter()) {
            assert!(
                (a.size.width - c.size.width).abs() < 1e-3
                    && (a.origin.x - c.origin.x).abs() < 1e-3,
                "glyph geometry at {b}..{end} must match byte-identically"
            );
        }
    }
}
