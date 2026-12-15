//! **Card R3.** Per-object baseline hook —
//! [`DocObjectRenderer::baseline_offset`] lets an inline object's INTERNAL
//! baseline (a descent above its box bottom) rest on the surrounding text
//! baseline, instead of the hardwired box-bottom-on-baseline placement.
//!
//! The offset is the distance from the box BOTTOM up to the payload's own
//! internal baseline; `None` (the default) keeps the historical behavior (box
//! bottom on the text baseline). A `Some(d)` shifts the reserved box DOWN by
//! exactly `d` — its bottom sits `d` below the baseline so the payload's own
//! baseline (at `d` above the bottom) lands on the text baseline.
//!
//! # Why twins share a line (the moving-baseline trap)
//! Reserving a box that hangs BELOW the baseline grows the line's descent, which
//! pushes the line's baseline itself down. So an offset object in ITS OWN layout
//! does not rigidly shift against a separate None layout — the baseline moved
//! underneath it. The fix (the card's design): put BOTH twins on the SAME line.
//! Co-located placeholders share ONE baseline `B`, so the offset twin's box
//! sits exactly `d` below the None twin's — the shift is measured against a
//! shared anchor, immune to how `B` itself landed.
//!
//! Every witness is band-aid-immune (AP#15): the observable is the REAL Skia
//! placeholder rect geometry (`placeholder_rects`), never a return-value proxy.
//! Each names the production revert that re-REDs it (AP#18).
//!
//! - `baseline_offset_shifts_box_down_by_exactly_the_offset` (a): with two
//!   same-size objects on one line, the offset-`d` twin's box bottom sits
//!   exactly `d` below the `None` twin's.
//! - `none_bottom_meets_full_offset_top_on_the_shared_baseline` (b): `None` rests
//!   the box BOTTOM on the baseline and a full-height offset rests its TOP on the
//!   SAME baseline — the two edges meet; and offset `0.0` ≡ `None`.
//! - `nonfinite_and_out_of_range_offsets_are_sanitised` (c): NaN / +Inf fall back
//!   to `None`; a negative offset clamps to `0`; an oversized offset clamps to
//!   the box height.
//! - `doc_tier_renderer_baseline_offset_shifts_the_object_rect` (d): through
//!   [`DocLayoutIndex`] with a [`DocObjectRenderer`] overriding `baseline_offset`,
//!   two co-located objects shift apart by exactly the reported offset.
//!
//! # Font choice
//! Pinned to a core macOS system font at a concrete size so the shaped
//! placeholder rects are deterministic on the host — the whole-file idiom the
//! sibling `ie2_object_placeholders_engine` uses.

use std::any::Any;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::Color;
use openapp_text::{
    BytePos, DocCaret, DocLayoutIndex, DocObjectRenderer, InlineObject, ObjectId,
    ObjectMeasureCache, ObjectMeasureCtx, ParagraphOptions, PlaceholderVerticalAlign, RichDocModel,
    RichStyle, StyledString, TextLayoutEngine, TextStyle,
};

const EPS: f32 = 0.5;
const BASE_FAMILY: &str = "Helvetica Neue";

fn base_style() -> TextStyle {
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

fn bottom(r: Rect) -> f32 {
    r.origin.y + r.size.height
}
fn top(r: Rect) -> f32 {
    r.origin.y
}

/// A fixed-size payload the measure hook downcasts + reports verbatim.
struct FixedSize(Size);

fn measure_fixed(_id: ObjectId, payload: &Rc<dyn Any>, _ctx: &ObjectMeasureCtx) -> Size {
    payload
        .downcast_ref::<FixedSize>()
        .map(|f| f.0)
        .unwrap_or(Size {
            width: 0.0,
            height: 0.0,
        })
}

/// Lay out `"A\u{FFFC}B\u{FFFC}C"` with TWO same-`block`-size objects on one
/// line — the byte-1 object carries `off0`, the later object carries `off1` —
/// and return their placeholder rects `(rect0, rect1)` in document order. Both
/// objects sit on the SAME line, so they share ONE baseline: the difference
/// between their rects isolates the per-object offset from the (shared) baseline
/// position.
fn twin_object_rects(block: Size, off0: Option<f32>, off1: Option<f32>) -> (Rect, Rect) {
    let eng = engine();
    let mut m = StyledString::with_text("ABC", RichStyle::default());
    // Insert the LATER object first so the earlier byte position does not shift.
    m.insert_object(BytePos(2), Rc::new(FixedSize(block)) as Rc<dyn Any>);
    m.insert_object(BytePos(1), Rc::new(FixedSize(block)) as Rc<dyn Any>);
    // After both inserts the objects live at byte 1 and byte 5; key the offset
    // off the byte position so it is robust to the object enumeration order.
    let objects: Vec<InlineObject> = m
        .objects()
        .map(|(id, pos, payload)| {
            InlineObject::new(
                id,
                pos,
                m.object_version(id).expect("live object has a version"),
                payload,
            )
            .with_align(PlaceholderVerticalAlign::Baseline)
            .with_baseline_offset(if pos.0 == 1 { off0 } else { off1 })
        })
        .collect();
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
    let rects = laid.paragraph().placeholder_rects();
    assert_eq!(rects.len(), 2, "two objects ⇒ two placeholder rects");
    (rects[0], rects[1])
}

/// (a) AP#18: revert the `height - offset` mapping in
/// `placeholder_baseline_offset` back to `height` → the offset twin no longer
/// shifts and `bottom(off) - bottom(none)` collapses to 0, REDding the assertion.
#[test]
fn baseline_offset_shifts_box_down_by_exactly_the_offset() {
    let block = Size {
        width: 30.0,
        height: 20.0,
    };
    let d = 8.0;
    let (r_none, r_off) = twin_object_rects(block, None, Some(d));
    let shift = bottom(r_off) - bottom(r_none);
    assert!(
        (shift - d).abs() < EPS,
        "an object reporting baseline_offset {d} must sit exactly {d}px lower than its None twin \
         on the same line (box bottom {d} below the shared baseline): got shift {shift} \
         (none.bottom {}, off.bottom {})",
        bottom(r_none),
        bottom(r_off),
    );
}

/// (b) The shared-baseline anchor: `None` rests the box BOTTOM on the line
/// baseline B; a full-height offset (== box height) rests the box TOP on the same
/// B (skia baseline_offset `height - height = 0`). Twins on one line share B, so
/// their edges MEET: `none.bottom == full.top`. Also pins offset `0.0` ≡ `None`.
///
/// AP#18: revert `height - offset` → `height` and the full-offset box stops
/// moving (bottom stays on B, top at B - height), so `none.bottom == full.top`
/// becomes `B == B - height` → RED.
#[test]
fn none_bottom_meets_full_offset_top_on_the_shared_baseline() {
    let block = Size {
        width: 30.0,
        height: 20.0,
    };
    let (r_none, r_full) = twin_object_rects(block, None, Some(block.height));
    assert!(
        (bottom(r_none) - top(r_full)).abs() < EPS,
        "None sits the box BOTTOM on the baseline and a full-height offset sits the box TOP on the \
         SAME baseline — the edges must meet: none.bottom {} vs full.top {}",
        bottom(r_none),
        top(r_full),
    );

    // offset 0.0 ≡ None (the no-op edge of the clamp): two same-size objects, one
    // None, one Some(0.0), land at the identical rect.
    let (r_none2, r_zero) = twin_object_rects(block, None, Some(0.0));
    assert!(
        (bottom(r_none2) - bottom(r_zero)).abs() < EPS && (top(r_none2) - top(r_zero)).abs() < EPS,
        "offset 0.0 must be identical to None (no shift): none ({},{}) vs zero ({},{})",
        top(r_none2),
        bottom(r_none2),
        top(r_zero),
        bottom(r_zero),
    );
}

/// (c) Hardening: a `pub` renderer may report garbage. NaN / +Inf fall back to
/// `None`; a negative offset clamps to `0` (never lifts the box above
/// bottom-on-baseline); an offset past the box height clamps to `height` (box
/// top on baseline, never higher). Each case pairs the garbage object with a
/// `None` reference object on the SAME line (shared baseline).
///
/// AP#18: drop the `is_finite()` filter and the `clamp(0, height)` in
/// `placeholder_baseline_offset` → a NaN offset poisons `height - NaN` to a
/// non-finite rect and the negative / oversized offsets over- or under-shoot,
/// REDding these equalities.
#[test]
fn nonfinite_and_out_of_range_offsets_are_sanitised() {
    let block = Size {
        width: 30.0,
        height: 20.0,
    };

    // NaN → None: the garbage twin's box bottom coincides with the None twin's.
    let (r_none, r_nan) = twin_object_rects(block, None, Some(f32::NAN));
    assert!(
        (bottom(r_none) - bottom(r_nan)).abs() < EPS,
        "a NaN offset falls back to None (box bottom on the shared baseline): none.bottom {} vs \
         nan.bottom {}",
        bottom(r_none),
        bottom(r_nan),
    );

    // +Inf → None.
    let (r_none, r_inf) = twin_object_rects(block, None, Some(f32::INFINITY));
    assert!(
        (bottom(r_none) - bottom(r_inf)).abs() < EPS,
        "an infinite offset falls back to None: none.bottom {} vs inf.bottom {}",
        bottom(r_none),
        bottom(r_inf),
    );

    // Negative → clamped to 0 (identical to None — no upward lift).
    let (r_none, r_neg) = twin_object_rects(block, None, Some(-50.0));
    assert!(
        (bottom(r_none) - bottom(r_neg)).abs() < EPS,
        "a negative offset clamps to 0 (never lifts the box above bottom-on-baseline): none.bottom \
         {} vs neg.bottom {}",
        bottom(r_none),
        bottom(r_neg),
    );

    // Oversized (> height) → clamped to height (box top on the shared baseline,
    // i.e. it meets the None twin's bottom, never rises higher).
    let (r_none, r_over) = twin_object_rects(block, None, Some(block.height + 1000.0));
    assert!(
        (bottom(r_none) - top(r_over)).abs() < EPS,
        "an offset past the box height clamps to height (box top on baseline, never higher): \
         none.bottom {} vs over.top {}",
        bottom(r_none),
        top(r_over),
    );
}

// ── Doc tier (d) ────────────────────────────────────────────────────────────

fn doc_base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// A payload carrying the internal-baseline offset the renderer reports for it —
/// so ONE renderer can drive DIFFERENT offsets for co-located objects.
struct BaselinePayload(Option<f32>);

/// A [`DocObjectRenderer`] whose `baseline_offset` reads the offset off the
/// payload (fixed measure, no-op paint).
struct PayloadRenderer;

impl DocObjectRenderer for PayloadRenderer {
    fn measure(&self, _payload: &dyn Any, _ctx: &ObjectMeasureCtx) -> Size {
        Size {
            width: 30.0,
            height: 20.0,
        }
    }
    fn baseline_offset(&self, payload: &dyn Any) -> Option<f32> {
        payload.downcast_ref::<BaselinePayload>().and_then(|p| p.0)
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}

/// (d) End-to-end through [`DocLayoutIndex::relayout_with_renderers`]: two
/// co-located objects, one reporting `None` and one reporting offset `d`, shift
/// apart by exactly `d` in the laid-out paragraph's placeholder rects.
///
/// AP#18: revert the `height - offset` mapping (or drop the `baseline_offset`
/// query when building the `InlineObject` slice in
/// `DocLayoutIndex::relayout_with_renderers`) → both boxes coincide and the shift
/// vanishes.
#[test]
fn doc_tier_renderer_baseline_offset_shifts_the_object_rect() {
    let d = 7.0;
    let mut m = RichDocModel::new();
    m.push_paragraph("ABC", RichStyle::plain());
    // Later object first so the earlier caret does not shift: byte 2 → offset d,
    // byte 1 → None.
    m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        Rc::new(BaselinePayload(Some(d))) as Rc<dyn Any>,
    );
    m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(BaselinePayload(None)) as Rc<dyn Any>,
    );

    let mut idx = DocLayoutIndex::new();
    idx.relayout_with_renderers(&m, &doc_base(), 400.0, None, Some(&PayloadRenderer));
    let rects = idx.entries()[0]
        .shaped()
        .expect("paragraph row")
        .placeholder_rects();
    assert_eq!(rects.len(), 2, "two objects ⇒ two placeholder rects");
    // Document order: rects[0] = byte-1 object (None), rects[1] = offset d.
    let shift = bottom(rects[1]) - bottom(rects[0]);
    assert!(
        (shift - d).abs() < EPS,
        "through DocLayoutIndex a renderer reporting baseline_offset {d} must shift the object rect \
         down by {d} vs its None twin on the same line: got shift {shift} (none.bottom {}, \
         offset.bottom {})",
        bottom(rects[0]),
        bottom(rects[1]),
    );
}
