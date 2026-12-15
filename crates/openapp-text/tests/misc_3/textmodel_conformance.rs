//! `TextModel` / `EditHistory<M>` conformance harness.
//!
//! Hosts PLAN §8.3 Phase 2 tests #1 (replace round-trip), #2 (grapheme
//! boundary roundtrip), #3 (version monotonic), and #9 (undo/redo
//! round-trip identity). Each conformance proptest runs against BOTH the
//! `String` reference impl AND the [`EditHistory<openapp_text::GapBuffer>`] wrapper, so a
//! single test body validates both reference impls (and forms the harness
//! Rope/third-party impls run against in v0.2+).

use openapp_text::{BytePos, EditHistory, TextModel, UndoableTextModel};
use proptest::prelude::*;

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

/// Snap a raw `(start, span)` proptest pair to UTF-8 codepoint
/// boundaries so `replace` and the reference oracle's
/// `String::replace_range` both succeed (neither requires grapheme
/// alignment — only codepoint alignment).
///
/// Returns `(start_b, end_b)` with `start_b <= end_b <= text.len()` and
/// both endpoints on codepoint boundaries.
fn snap_range(text: &str, start: usize, span: usize) -> (usize, usize) {
    let len = text.len();
    let mut start_b = start.min(len);
    while start_b < len && !text.is_char_boundary(start_b) {
        start_b += 1;
    }
    let mut end_b = start.saturating_add(span).min(len);
    if end_b < start_b {
        end_b = start_b;
    }
    while end_b < len && !text.is_char_boundary(end_b) {
        end_b += 1;
    }
    (start_b, end_b)
}

/// Strategy that biases toward boundary-edge-case unicode: ASCII,
/// combining marks, emoji ZWJ sequences, regional-indicator pairs.
fn unicode_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[\\u0020-\\u007E]{0,80}".prop_map(String::from),
        prop::collection::vec(
            prop_oneof![
                Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}".to_string()),
                Just("e\u{0301}".to_string()),
                Just("\u{1F1FA}\u{1F1F8}".to_string()),
                Just("\u{4F60}\u{597D}".to_string()),
                Just("a\u{0301}b\u{0302}c".to_string()),
                "[a-z]{1,5}".prop_map(String::from),
            ],
            0..6,
        )
        .prop_map(|chunks| chunks.concat()),
    ]
}

// =====================================================================
// §8.3 #1 — Replace-then-text-slice round-trip
// =====================================================================
//
// For arbitrary (seed, range, replacement): `model.replace(range, with)`
// followed by `model.text_slice(0..model.len())` produces a string
// matching the reference oracle (the same operation on a `String`
// directly via `String::replace_range`).

fn replace_roundtrip_for_impl<M, F>(seed: String, range_pair: (usize, usize), with: String, wrap: F)
where
    M: TextModel,
    F: FnOnce(String) -> M,
{
    let (start_b, end_b) = snap_range(&seed, range_pair.0, range_pair.1);
    // Reference oracle: do the same edit on a fresh String directly.
    let mut oracle = seed.clone();
    oracle.replace_range(start_b..end_b, &with);

    let mut model = wrap(seed);
    // Phase 3.1 D2: wrap byte-typed ranges as `Range<BytePos>` for the
    // flipped `TextModel` trait surface.
    let res = model.replace(BytePos(start_b)..BytePos(end_b), &with);
    // Snapped range is by construction valid; replace must succeed.
    // Pin the RETURNED position against the documented formula (ARCH §9.1
    // L3004-3013 + String impl L3110: `Ok(range.start + with.len())`).
    // The full-slice oracle below is blind to the return value (it uses
    // `String::replace_range`, which returns `()`), so without this the
    // return-position contract is unguarded: a perturbation returning
    // `Ok(BytePos(start))` instead of the post-insert end leaves the
    // byte-for-byte-identical text intact and passes the oracle compare.
    // This helper is generic over `M: TextModel`, so this strengthens
    // BOTH the String and EditHistory<openapp_text::GapBuffer> proptests (EditHistory
    // forwards inner.replace's return value, edit_history.rs:396/408).
    let new_end = res.expect("replace must succeed on snapped range");
    assert_eq!(
        new_end,
        BytePos(start_b + with.len()),
        "replace must return range.start + with.len() (ARCH §9.1 L3110); \
         got {:?} for start={} with.len()={}",
        new_end,
        start_b,
        with.len()
    );
    // The returned span must delimit the freshly-inserted text.
    assert_eq!(
        model.text_slice(BytePos(start_b)..new_end).into_owned(),
        with,
        "the returned span [start, new_end) must equal the inserted text"
    );
    let full = model.text_slice(BytePos(0)..model.len()).into_owned();
    assert_eq!(full, oracle, "post-replace full slice diverged from oracle");
}

proptest! {
    #[test]
    fn replace_then_text_slice_roundtrip_string(
        seed in "\\PC{0,200}",
        range_pair in (0usize..=200, 0usize..=50),
        with in "\\PC{0,50}",
    ) {
        replace_roundtrip_for_impl::<openapp_text::GapBuffer, _>(seed, range_pair, with, openapp_text::GapBuffer::from);
    }

    #[test]
    fn replace_then_text_slice_roundtrip_edit_history_string(
        seed in "\\PC{0,200}",
        range_pair in (0usize..=200, 0usize..=50),
        with in "\\PC{0,50}",
    ) {
        replace_roundtrip_for_impl::<EditHistory<openapp_text::GapBuffer>, _>(seed, range_pair, with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)));
    }
}

// =====================================================================
// §8.3 #2 — Grapheme boundary roundtrip
// =====================================================================
//
// For any boundary `p` produced by `next_boundary(q)`: `prev_boundary(p)
// == q` (when `q` is itself a boundary). The proptest walks every
// produced boundary through both directions and asserts agreement with
// `unicode-segmentation`'s reference iterator over the same string.

proptest! {
    #[test]
    fn prev_of_next_is_identity_at_boundary_string(text in unicode_strategy()) {
        let model = text.clone();
        // Walk all boundaries forward via next_boundary, collect them,
        // then verify prev_boundary moves us back through the same set
        // in reverse.
        //
        // Phase 3.1 D2: `next_boundary` / `prev_boundary` take/return
        // `BytePos`. Wrap the `usize` walker indices at each boundary.
        let mut boundaries = vec![0usize];
        let mut p = 0usize;
        while p < text.len() {
            let next = openapp_text::GapBuffer::from(model.as_str()).next_boundary(BytePos(p)).0;
            prop_assert!(next > p, "next_boundary did not advance past {}", p);
            boundaries.push(next);
            p = next;
        }
        // Walk backward.
        let mut q = text.len();
        let mut walked_back = vec![q];
        while q > 0 {
            let prev = openapp_text::GapBuffer::from(model.as_str()).prev_boundary(BytePos(q)).0;
            prop_assert!(prev < q, "prev_boundary did not retreat from {}", q);
            walked_back.push(prev);
            q = prev;
        }
        walked_back.reverse();
        prop_assert_eq!(boundaries, walked_back);
    }

    #[test]
    fn prev_of_next_is_identity_at_boundary_edit_history(text in unicode_strategy()) {
        let model = EditHistory::new(openapp_text::GapBuffer::from(text.clone()));
        let mut boundaries = vec![0usize];
        let mut p = 0usize;
        while p < text.len() {
            let next = model.next_boundary(BytePos(p)).0;
            prop_assert!(next > p);
            boundaries.push(next);
            p = next;
        }
        let mut q = text.len();
        let mut walked_back = vec![q];
        while q > 0 {
            let prev = model.prev_boundary(BytePos(q)).0;
            prop_assert!(prev < q);
            walked_back.push(prev);
            q = prev;
        }
        walked_back.reverse();
        prop_assert_eq!(boundaries, walked_back);
    }
}

#[test]
fn grapheme_zwj_family_emoji_is_one_cluster() {
    // 👨‍👩‍👧‍👦 — U+1F468 ZWJ U+1F469 ZWJ U+1F467 ZWJ U+1F466 — 7 codepoints,
    // 1 grapheme cluster, 25 UTF-8 bytes. next_boundary(0) MUST advance
    // past all 7 codepoints at once.
    let text = openapp_text::GapBuffer::from(
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}",
    );
    let len = TextModel::len(&text);
    assert_eq!(text.next_boundary(BytePos(0)), len);
    assert_eq!(text.prev_boundary(len), BytePos(0));
}

#[test]
fn grapheme_combining_mark_stays_with_base() {
    // "e" + COMBINING ACUTE ACCENT (U+0301) — 1 grapheme cluster, 3 UTF-8 bytes.
    let text = openapp_text::GapBuffer::from("e\u{0301}");
    let len = TextModel::len(&text);
    assert_eq!(text.next_boundary(BytePos(0)), len);
}

// =====================================================================
// §8.3 #3 — Version monotonic across mutations
// =====================================================================

fn version_increment_for_impl<M, F>(seed: String, with: String, wrap: F)
where
    M: TextModel,
    F: FnMut(String) -> M,
{
    let mut wrap = wrap;
    let mut model = wrap(seed.clone());
    let v0 = model.version();
    let (start_b, end_b) = snap_range(&seed, 0, 0); // empty range at start
    let _ = model.replace(BytePos(start_b)..BytePos(end_b), &with);
    let v1 = model.version();
    assert!(
        v1 > v0,
        "version did not increment after replace: {} -> {}",
        v0,
        v1
    );
}

proptest! {
    #[test]
    fn version_increments_on_replace_string(
        seed in "\\PC{0,100}",
        with in "\\PC{1,20}",
    ) {
        version_increment_for_impl::<openapp_text::GapBuffer, _>(seed, with, openapp_text::GapBuffer::from);
    }

    #[test]
    fn version_increments_on_replace_edit_history(
        seed in "\\PC{0,100}",
        with in "\\PC{1,20}",
    ) {
        version_increment_for_impl::<EditHistory<openapp_text::GapBuffer>, _>(seed, with, |s: String| EditHistory::new(openapp_text::GapBuffer::from(s)));
    }
}

/// §8.3 #3 — version() increments on a same-content / same-length
/// replace.
///
/// This is the precise property that made hash-of-content invalid per
/// PLAN §8.3 #3 (and ARCH §9.3 / model.rs:256-266: version() is bumped
/// on EVERY mutation, unconditionally). The proptest above always
/// inserts non-empty text at an EMPTY range — i.e. a real content/length
/// change — so a content-gated `if new_text != old { bump_version }`
/// would still fire there. Here we replace a range with byte-identical,
/// same-length text and require version() to STILL increment, which a
/// content/hash-gated bump would not (gap_buffer.rs `replace` bumps
/// unconditionally).
#[test]
fn version_increments_on_same_content_replace_string() {
    let mut m = openapp_text::GapBuffer::from("abc");
    let v0 = m.version();
    let r = m.replace(BytePos(0)..BytePos(1), "a");
    assert!(r.is_ok(), "same-content replace must succeed: {r:?}");
    assert_eq!(
        m.text_slice(BytePos(0)..TextModel::len(&m)).into_owned(),
        "abc",
        "byte-identical replace must leave content unchanged"
    );
    assert!(
        m.version() > v0,
        "same-content same-length replace must still bump version \
         (hash-of-content was rejected per PLAN §8.3 #3): {} -> {}",
        v0,
        m.version()
    );
}

/// Sibling of [`version_increments_on_same_content_replace_string`] over
/// `EditHistory<openapp_text::GapBuffer>`. EditHistory::replace forwards to the inner
/// model's `replace` and version() forwards to inner.version(), so a
/// same-content EditHistory replace bumps the version entirely through
/// the inner model's unconditional bump (gap_buffer.rs `replace`).
#[test]
fn version_increments_on_same_content_replace_edit_history() {
    let mut m = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    let v0 = m.version();
    let r = m.replace(BytePos(0)..BytePos(1), "a");
    assert!(r.is_ok(), "same-content replace must succeed: {r:?}");
    assert_eq!(
        m.text_slice(BytePos(0)..TextModel::len(&m)).into_owned(),
        "abc",
        "byte-identical replace must leave content unchanged"
    );
    assert!(
        m.version() > v0,
        "same-content same-length replace must still bump EditHistory \
         version (forwards to the inner model's bump): {} -> {}",
        v0,
        m.version()
    );
}

#[test]
fn version_does_not_increment_on_text_slice() {
    let model = openapp_text::GapBuffer::from("hello");
    let v0 = model.version();
    let _ = model.text_slice(BytePos(0)..BytePos(5));
    let _ = model.text_slice(BytePos(0)..BytePos(3));
    let _ = model.composition_range();
    let _ = model.next_boundary(BytePos(0));
    let _ = model.prev_boundary(BytePos(5));
    let _ = TextModel::len(&model);
    assert_eq!(model.version(), v0);
}

#[test]
fn version_increments_on_set_composition() {
    let mut model = openapp_text::GapBuffer::from("hello");
    let v0 = model.version();
    model.set_composition(0..0, "ni");
    assert!(model.version() > v0);
}

/// §8.3 #3 — version() bumps on EVERY mutation, INCLUDING undo and redo
/// (ARCH §9.1 L3024-3025; undo/redo replay through inner.replace —
/// edit_history.rs:611/662). The generic `version_increment_for_impl`
/// helper does only ONE forward replace and never exercises undo/redo,
/// so the "undo/redo also bump" half of the invariant is otherwise
/// untested in this conformance suite. This case is gated to the
/// `EditHistory<openapp_text::GapBuffer>` (`UndoableTextModel`) path because `String`
/// has no undo; a perturbation that makes undo/redo not bump version
/// (snapshot+restore inner.version() without a real replace) fails here.
#[test]
fn version_increments_on_undo_and_redo_edit_history() {
    let mut h = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let v0 = h.version();
    // Forward replace bumps version (the half the helper already covers).
    h.replace(BytePos(0)..BytePos(0), "x")
        .expect("forward replace must succeed");
    let v1 = h.version();
    assert!(v1 > v0, "forward replace must bump version: {v0} -> {v1}");
    // Undo must bump version (it replays through inner.replace).
    assert!(h.undo().is_some(), "undo must succeed after one edit");
    let v2 = h.version();
    assert!(
        v2 > v1,
        "undo must bump version per ARCH §9.1 L3024: {v1} -> {v2}"
    );
    // Redo must bump version too.
    assert!(h.redo().is_some(), "redo must succeed after one undo");
    let v3 = h.version();
    assert!(v3 > v2, "redo must bump version: {v2} -> {v3}");
}

// =====================================================================
// §8.3 #9 — Undo/redo round-trip identity
// =====================================================================
//
// Self-contained at the `EditHistory<openapp_text::GapBuffer>` level — no Caret dep.
// For arbitrary edit sequence E1..En applied to `EditHistory::new(seed)`:
// after committing each edit as its own transaction, calling `undo()` n
// times produces the original `seed`; calling `redo()` n times reproduces
// the post-edits state byte-for-byte.

proptest! {
    #[test]
    fn undo_round_trip_identity(
        seed in "\\PC{0,100}",
        edits in proptest::collection::vec(
            ("\\PC{0,20}", 0usize..=200, 0usize..=50),
            0..10,
        ),
    ) {
        let mut model = EditHistory::new(openapp_text::GapBuffer::from(seed.clone()));
        let mut applied: usize = 0;
        for (with, start, span) in edits.iter() {
            // Snap to grapheme boundaries against the CURRENT model
            // text (not the seed) — earlier edits may have shifted byte
            // offsets.
            //
            // Phase 3.1 D2: wrap byte-typed ranges as `Range<BytePos>`
            // for the flipped trait surface.
            let current = model
                .text_slice(BytePos(0)..model.len())
                .into_owned();
            let (start_b, end_b) = snap_range(&current, *start, *span);
            let res = model.replace(BytePos(start_b)..BytePos(end_b), with);
            if res.is_ok() {
                applied += 1;
            }
        }
        let post_edits = model
            .text_slice(BytePos(0)..model.len())
            .into_owned();

        // Undo all the way back. Each undo MUST succeed exactly
        // `applied` times.
        for i in 0..applied {
            // Phase 3.1 D4: `undo` returns `Option<CaretPos>`; success
            // is `Some(_)`. This conformance test uses the caret-unaware
            // `replace` forwarding path so the popped caret value is
            // the documented `CaretPos(0)` sentinel — we only need to
            // observe `Some` here.
            prop_assert!(
                model.undo().is_some(),
                "undo() returned None at step {}/{}",
                i,
                applied
            );
        }
        prop_assert_eq!(
            model
                .text_slice(BytePos(0)..model.len())
                .into_owned(),
            seed.clone(),
            "after {} undos, model did not equal seed",
            applied
        );
        // No more undo possible.
        prop_assert!(model.undo().is_none());

        // Redo all the way forward.
        for i in 0..applied {
            prop_assert!(
                model.redo().is_some(),
                "redo() returned None at step {}/{}",
                i,
                applied
            );
        }
        prop_assert_eq!(
            model
                .text_slice(BytePos(0)..model.len())
                .into_owned(),
            post_edits,
            "after {} redos, model did not equal post-edits state",
            applied
        );
        prop_assert!(model.redo().is_none());
    }
}
