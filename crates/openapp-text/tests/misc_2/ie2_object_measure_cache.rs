//! IE2 (Phase 8) — version-keyed measure caching for inline objects.
//!
//! Object placeholder sizes come from an app measure hook. Re-measuring every
//! object on every relayout is wasteful, so measures are cached under the
//! [`DocLayoutIndex`] discipline: keyed on `(ObjectId, version)`. An object's
//! payload is a SHARED, interior-mutable `Rc` — the model cannot observe a
//! payload mutation, so (exactly like `RichDocModel::touch_embed` for block
//! embeds) the app signals "this object changed, re-measure it" by calling
//! [`StyledString::touch_object`] / [`RichDocModel::touch_object`], which bumps
//! the object's version. A version bump misses the cache and re-measures; an
//! unchanged version hits and reuses the stored size.
//!
//! Every test is band-aid-immune (AP#15): the OBSERVABLE is the real Skia
//! placeholder RECT SIZE in the shaped paragraph (not a call counter alone —
//! the counter corroborates, the geometry decides). A stale cache leaves the
//! rect small; a version-keyed re-measure grows it. Each test names the
//! production revert that re-REDs it (AP#18).

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BytePos, DocCaret, DocLayoutIndex, InlineObject, ObjectId, ObjectMeasureCache,
    ObjectMeasureCtx, ParagraphOptions, PlaceholderVerticalAlign, RichDocModel, RichStyle,
    StyledString, TextLayoutEngine, TextStyle,
};

const EPS: f32 = 0.5;
const BASE_FAMILY: &str = "Helvetica Neue";

fn base_style() -> TextStyle {
    let mut s = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    s.font_family = BASE_FAMILY.to_string();
    s
}

/// An interior-mutable payload: the app mutates `size` in place and bumps the
/// object's version to signal the change.
struct MutableSize {
    size: Cell<Size>,
}

fn inline_objects(model: &StyledString) -> Vec<InlineObject> {
    model
        .objects()
        .map(|(id, pos, payload)| {
            InlineObject::new(
                id,
                pos,
                model.object_version(id).expect("live object has a version"),
                payload,
            )
            .with_align(PlaceholderVerticalAlign::Baseline)
        })
        .collect()
}

/// The measure hook reads the payload's CURRENT interior size, counting each
/// real invocation (a cache HIT never calls it).
fn counting_measure<'a>(
    calls: &'a Cell<u32>,
) -> impl Fn(ObjectId, &Rc<dyn Any>, &ObjectMeasureCtx) -> Size + 'a {
    move |_id, payload, _ctx| {
        calls.set(calls.get() + 1);
        payload
            .downcast_ref::<MutableSize>()
            .map(|m| m.size.get())
            .unwrap_or(Size {
                width: 0.0,
                height: 0.0,
            })
    }
}

/// AP#18: revert the version-keyed re-measure — either the `version` bump in
/// `StyledString::touch_object`, or the version comparison in
/// `ObjectMeasureCache::measure` (make it always hit on a present id). Then the
/// post-touch rect stays STALE-small and the grow assertion REDs.
#[test]
fn payload_change_re_measures_only_after_a_version_bump() {
    let eng = engine();
    let mut m = StyledString::with_text("AB", RichStyle::default());
    let payload = Rc::new(MutableSize {
        size: Cell::new(Size {
            width: 20.0,
            height: 16.0,
        }),
    });
    let id = m.insert_object(BytePos(1), payload.clone() as Rc<dyn Any>);

    let calls = Cell::new(0u32);
    let mut cache = ObjectMeasureCache::new();
    let base = base_style();

    // (1) First layout: cache miss ⇒ one measure ⇒ rect reserves the small size.
    let l1 = eng.layout_styled_with_objects(
        &m,
        &inline_objects(&m),
        &base,
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        counting_measure(&calls),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(calls.get(), 1, "first layout measures the object once");
    assert!((l1.rect_for(id).unwrap().size.width - 20.0).abs() < EPS);

    // (2) Re-layout, SAME version: cache hit ⇒ no new measure ⇒ same rect.
    let l2 = eng.layout_styled_with_objects(
        &m,
        &inline_objects(&m),
        &base,
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        counting_measure(&calls),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        calls.get(),
        1,
        "unchanged version must HIT the cache (no re-measure)"
    );
    assert!((l2.rect_for(id).unwrap().size.width - 20.0).abs() < EPS);

    // (3) Mutate the payload's size but do NOT bump the version: still a hit,
    //     so the reserved rect stays STALE-small (proves the key is the
    //     version, not payload identity).
    payload.size.set(Size {
        width: 80.0,
        height: 40.0,
    });
    let l3 = eng.layout_styled_with_objects(
        &m,
        &inline_objects(&m),
        &base,
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        counting_measure(&calls),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(calls.get(), 1, "no version bump ⇒ still a cache hit");
    assert!(
        (l3.rect_for(id).unwrap().size.width - 20.0).abs() < EPS,
        "without a touch the rect must stay stale-small (20), got {}",
        l3.rect_for(id).unwrap().size.width
    );

    // (4) touch_object bumps the version ⇒ the next layout MISSES, re-measures,
    //     and the reserved rect grows to the new size.
    assert!(m.touch_object(id), "touch_object on a live id returns true");
    let l4 = eng.layout_styled_with_objects(
        &m,
        &inline_objects(&m),
        &base,
        f32::INFINITY,
        ParagraphOptions::default(),
        &mut cache,
        counting_measure(&calls),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(
        calls.get(),
        2,
        "a version bump forces exactly one re-measure"
    );
    assert!(
        (l4.rect_for(id).unwrap().size.width - 80.0).abs() < EPS,
        "after touch_object the rect must reflect the new size (80), got {}",
        l4.rect_for(id).unwrap().size.width
    );
}

/// `touch_object` is total: a version bump on a live id, `false`/no-op for an
/// unknown id. AP#18: revert the `false` guard (bump unconditionally) → the
/// unknown-id assertion REDs.
#[test]
fn touch_object_is_total_and_bumps_the_version() {
    let mut m = StyledString::with_text("x", RichStyle::default());
    let id = m.insert_object(BytePos(1), Rc::new(1u8) as Rc<dyn Any>);

    let v0 = m.object_version(id).expect("live object");
    assert!(m.touch_object(id), "live id ⇒ true");
    let v1 = m.object_version(id).expect("live object");
    assert!(
        v1 > v0,
        "version must strictly increase after touch ({v0} -> {v1})"
    );

    assert!(!m.touch_object(ObjectId::new(9_999)), "unknown id ⇒ false");
    assert_eq!(
        m.object_version(ObjectId::new(9_999)),
        None,
        "unknown id has no version"
    );
    // A touch on an unknown id must not perturb the live object's version.
    assert_eq!(m.object_version(id), Some(v1));
}

/// The doc-tier mirror: [`RichDocModel::touch_object`] bumps BOTH the inline
/// object's version AND the containing block's version, so the version-keyed
/// paragraph reshape re-runs (and re-measures the object). AP#18: revert the
/// `self.touch(block)` call in `RichDocModel::touch_object` → the block version
/// stops advancing and the block-version assertion REDs.
#[test]
fn richdoc_touch_object_bumps_object_and_block_versions() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("AB", RichStyle::default());
    let (_caret, id) = doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(3u16) as Rc<dyn Any>,
    );

    let block_v0 = doc.paragraph(0).version();
    let obj_v0 = doc
        .paragraph(0)
        .text()
        .object_version(id)
        .expect("live object");

    assert!(doc.touch_object(0, id), "live block + live id ⇒ true");

    assert!(
        doc.paragraph(0).version() > block_v0,
        "block version must advance (version-keyed paragraph reshape)"
    );
    assert!(
        doc.paragraph(0).text().object_version(id).unwrap() > obj_v0,
        "the inline object's version must advance (cache miss ⇒ re-measure)"
    );

    // Total: an out-of-range block or unknown id is a no-op false.
    assert!(!doc.touch_object(99, id), "out-of-range block ⇒ false");
    assert!(
        !doc.touch_object(0, ObjectId::new(9_999)),
        "unknown id ⇒ false"
    );
}

fn engine() -> TextLayoutEngine {
    TextLayoutEngine::new()
}

// ── ObjectId identity: document-unique, never reused ───────────────────────

/// The document-tier measure cache keys on bare [`ObjectId`], so ids must be
/// unique across the WHOLE document, not just within one paragraph. AP#18:
/// revert the process-global id mint (restore the per-`StyledString`
/// `next_object_id` counter) — both paragraphs mint `ObjectId(0)`, the ids
/// compare equal, and this REDs (and the two objects share ONE cache slot:
/// one object is served the other's measured size).
#[test]
fn sibling_paragraphs_mint_distinct_object_ids() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("AB", RichStyle::default());
    doc.push_paragraph("CD", RichStyle::default());
    let (_c, a) = doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(1u8) as Rc<dyn Any>,
    );
    let (_c, b) = doc.insert_object(
        DocCaret {
            block: 1,
            pos: BytePos(1),
        },
        Rc::new(2u8) as Rc<dyn Any>,
    );
    assert_ne!(
        a, b,
        "objects in different paragraphs must mint distinct ObjectIds \
         (the doc-tier measure cache keys on the bare id)"
    );
}

/// Merging two object-bearing paragraphs must not produce duplicate ids in
/// the merged table — id-keyed queries (`object_payload`, `object_version`,
/// `touch_object`) resolve by FIRST match and would silently address the
/// wrong object. AP#18: same revert as
/// [`sibling_paragraphs_mint_distinct_object_ids`] — the merged paragraph
/// holds two `ObjectId(0)` entries and the distinct-count assertion REDs.
#[test]
fn merging_object_bearing_paragraphs_keeps_ids_unique() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("AB", RichStyle::default());
    doc.push_paragraph("CD", RichStyle::default());
    doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(1u8) as Rc<dyn Any>,
    );
    doc.insert_object(
        DocCaret {
            block: 1,
            pos: BytePos(1),
        },
        Rc::new(2u8) as Rc<dyn Any>,
    );

    // Backspace at the start of block 1 merges it into block 0.
    doc.delete_backward(DocCaret {
        block: 1,
        pos: BytePos(0),
    });
    assert_eq!(doc.block_count(), 1, "precondition: the paragraphs merged");
    let ids: Vec<ObjectId> = doc
        .paragraph(0)
        .text()
        .objects()
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(ids.len(), 2, "both objects survived the merge");
    assert_ne!(
        ids[0], ids[1],
        "the merged object table must not hold duplicate ids"
    );
}

// ── Bounded-growth GC: the index evicts retired objects' slots ─────────────

/// AP#18: revert the version-gated `retain_live` sweep at the end of
/// `DocLayoutIndex::relayout_with_renderers` (delete the GC block) — the
/// deleted object's slot then lives for the surface's lifetime and the
/// post-delete count assertion REDs at 2.
///
/// A structural Rule block rides along deliberately: the live-id sweep must
/// walk the document through the [`RichDocModel::block`]/`as_paragraph` lens —
/// a `paragraph()`-style walk panics on the Rule ("caret-addressed block must
/// be a paragraph") and REDs this witness by crash.
#[test]
fn relayout_evicts_a_deleted_objects_measure_slot() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("AB", RichStyle::default());
    let (_c, keep) = doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(1u8) as Rc<dyn Any>,
    );
    // Second insert at the same byte lands BEFORE the first: its U+FFFC
    // occupies bytes 1..4.
    let (_c, dead) = doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(2u8) as Rc<dyn Any>,
    );
    doc.insert_rule_after(DocCaret {
        block: 0,
        pos: BytePos(0),
    });

    let mut index = DocLayoutIndex::new();
    index.relayout(&doc, &base_style(), 300.0);
    assert_eq!(
        index.object_measure_count(),
        2,
        "both live objects measured"
    );

    doc.delete_range(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
    );
    assert_eq!(
        doc.paragraph(0).text().objects().count(),
        1,
        "precondition: exactly one object survived the delete"
    );
    index.relayout(&doc, &base_style(), 300.0);
    assert_eq!(
        index.object_measure_count(),
        1,
        "the deleted object's slot is evicted on the next relayout (an \
         ObjectId never recurs — a retained slot is unbounded growth)"
    );
    let _ = (keep, dead);
}

/// Deleting a whole object-bearing paragraph (merge into its predecessor)
/// retires every slot the paragraph carried. AP#18: same revert as
/// [`relayout_evicts_a_deleted_objects_measure_slot`] — the count assertion
/// REDs at 1.
#[test]
fn deleting_a_whole_object_bearing_paragraph_evicts_its_slots() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("AB", RichStyle::default());
    doc.push_paragraph("CD", RichStyle::default());
    doc.insert_object(
        DocCaret {
            block: 1,
            pos: BytePos(1),
        },
        Rc::new(7u8) as Rc<dyn Any>,
    );

    let mut index = DocLayoutIndex::new();
    index.relayout(&doc, &base_style(), 300.0);
    assert_eq!(index.object_measure_count(), 1, "the object measured once");

    // Span from end of block 0 through end of block 1: block 1 (and its
    // object) is deleted whole, its remnant merged into block 0.
    doc.delete_range(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        DocCaret {
            block: 1,
            pos: BytePos(5),
        },
    );
    index.relayout(&doc, &base_style(), 300.0);
    assert_eq!(
        index.object_measure_count(),
        0,
        "a wholesale paragraph delete retires its objects' measure slots"
    );
}

/// The sweep collects live ids from EVERY paragraph, not just the reshaped
/// ones: deleting block 0's object must not evict the slot of block 1's
/// untouched (version-unchanged, layout-reused, never re-measured) object.
/// AP#18: narrow the live-id collection in `relayout_with_renderers` to
/// blocks that reshaped this pass — block 1's slot is wrongly swept, the
/// count REDs at 0.
#[test]
fn gc_spares_an_unchanged_sibling_paragraphs_slot() {
    let mut doc = RichDocModel::new();
    doc.push_paragraph("AB", RichStyle::default());
    doc.push_paragraph("CD", RichStyle::default());
    doc.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(1u8) as Rc<dyn Any>,
    );
    doc.insert_object(
        DocCaret {
            block: 1,
            pos: BytePos(1),
        },
        Rc::new(2u8) as Rc<dyn Any>,
    );

    let mut index = DocLayoutIndex::new();
    index.relayout(&doc, &base_style(), 300.0);
    assert_eq!(index.object_measure_count(), 2, "both objects measured");

    // Delete block 0's object only; block 1 is untouched and reuses its
    // shaped layout (no re-measure to repopulate a wrongly-evicted slot).
    doc.delete_range(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
    );
    index.relayout(&doc, &base_style(), 300.0);
    assert_eq!(
        index.object_measure_count(),
        1,
        "block 1's live slot survives the sweep (only the deleted object \
         is evicted)"
    );
}
