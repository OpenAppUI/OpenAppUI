//! IE1 (Phase 8) — inline object runs in [`StyledString`], engine-tier
//! witnesses.
//!
//! An inline object is a literal `U+FFFC` (OBJECT REPLACEMENT CHARACTER, a
//! 3-byte scalar) in the paragraph text PLUS a per-string object-table entry
//! (stable [`ObjectId`] → `Rc<dyn Any>` payload). Because the object IS a
//! character, caret / selection / split / undo offsets inherit correctness;
//! the table only has to ride the same text mutations.
//!
//! Every test below is band-aid-immune (AP#15): it observes real model state
//! (`object_at` / `objects()` payloads, `as_str()` bytes, run styles), never a
//! return-value proxy. Each test's rustdoc names the production revert that
//! re-REDs it (AP#18).

use std::any::Any;
use std::rc::Rc;

use openapp_text::{
    normalize_html, BoundaryInsertionStyle, BytePos, ObjectId, RichStyle, StyledString,
    StyledTextModel, TextModel, UndoableTextModel, OBJECT_REPLACEMENT,
};

fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}

/// The object-replacement scalar is exactly 3 UTF-8 bytes — the whole slice
/// rests on that width, so pin it.
#[test]
fn object_replacement_char_is_three_bytes() {
    assert_eq!(OBJECT_REPLACEMENT, '\u{FFFC}');
    assert_eq!(OBJECT_REPLACEMENT.len_utf8(), 3);
}

/// AP#18: revert the `self.objects.push(entry)` in `insert_object` → the char
/// is minted but `object_at` returns `None`.
#[test]
fn insert_object_mints_char_and_entry() {
    let mut m = StyledString::with_text("ab", RichStyle::default());
    let payload: Rc<dyn Any> = Rc::new(7u32);
    let id = m.insert_object(BytePos(1), payload);

    // The char landed between 'a' and 'b'; total len grew by 3.
    assert_eq!(m.as_str(), "a\u{FFFC}b");
    assert_eq!(m.len(), BytePos(5));

    // The table entry is reachable by its byte position.
    let (got_id, got) = m.object_at(BytePos(1)).expect("entry at the U+FFFC");
    assert_eq!(got_id, id);
    assert_eq!(got.downcast_ref::<u32>().copied(), Some(7));

    // Enumeration is byte-pos ordered and holds exactly one.
    let enumerated: Vec<(ObjectId, BytePos)> =
        m.objects().map(|(oid, pos, _)| (oid, pos)).collect();
    assert_eq!(enumerated, vec![(id, BytePos(1))]);
}

/// AP#18: revert the delete arm of `splice_objects` (the `retain` that drops
/// an entry whose char falls inside the deleted range) → the char is gone
/// from the text but a DANGLING entry survives.
#[test]
fn deleting_the_object_char_retires_its_entry() {
    // Deletion via the styled path.
    let mut m = StyledString::with_text("ab", RichStyle::default());
    m.insert_object(BytePos(1), Rc::new(1u8) as Rc<dyn Any>);
    assert_eq!(m.objects().count(), 1);
    m.replace_styled(BytePos(1)..BytePos(4), "", RichStyle::default());
    assert_eq!(m.as_str(), "ab");
    assert_eq!(m.objects().count(), 0, "no orphaned entry");
    assert!(m.object_at(BytePos(1)).is_none());

    // Deletion via the plain TextModel path (backspace-shaped one-grapheme
    // step): prev_boundary over the object jumps the whole 3-byte char.
    let mut m = StyledString::with_text("ab", RichStyle::default());
    m.insert_object(BytePos(1), Rc::new(2u8) as Rc<dyn Any>);
    let after = BytePos(4);
    let prev = m.prev_boundary(after);
    assert_eq!(prev, BytePos(1), "the object is ONE grapheme unit");
    TextModel::replace(&mut m, prev..after, "").unwrap();
    assert_eq!(m.as_str(), "ab");
    assert_eq!(m.objects().count(), 0);
}

/// AP#18: revert the position-shift loop in `splice_objects` (`e.pos += delta`
/// for entries after the edit) → the entry stays pinned at its stale offset
/// while the char it names has moved.
#[test]
fn edits_before_an_object_rebase_its_position() {
    let mut m = StyledString::with_text("ab", RichStyle::default());
    let id = m.insert_object(BytePos(1), Rc::new(9u32) as Rc<dyn Any>);
    // Text: "a<obj>b". Insert "XY" at the front → object slides right by 2.
    m.replace_styled(BytePos(0)..BytePos(0), "XY", RichStyle::default());
    assert_eq!(m.as_str(), "XYa\u{FFFC}b");
    assert!(
        m.object_at(BytePos(1)).is_none(),
        "stale offset must be empty"
    );
    let (got_id, _) = m.object_at(BytePos(3)).expect("rebased to 3");
    assert_eq!(got_id, id);
}

/// The `U+FFFC` scalar is a single UAX-#29 grapheme cluster; caret walks must
/// step across it as ONE unit (no code change — pins the borrowed grapheme
/// layer that the whole model-carried design relies on).
#[test]
fn object_char_is_a_single_grapheme_unit() {
    let mut m = StyledString::with_text("ab", RichStyle::default());
    m.insert_object(BytePos(1), Rc::new(0u8) as Rc<dyn Any>);
    // positions: a=[0,1) obj=[1,4) b=[4,5)
    assert_eq!(m.next_boundary(BytePos(1)), BytePos(4));
    assert_eq!(m.prev_boundary(BytePos(4)), BytePos(1));
    assert_eq!(m.next_boundary(BytePos(0)), BytePos(1));
}

/// AP#18: drop the `objects` field from the undo [`Snapshot`] restore (or the
/// `snapshot()` clone of it) → undo brings the text back WITHOUT the table
/// entry, so the restored `U+FFFC` is a payload-less orphan char.
#[test]
fn snapshot_undo_restores_the_object_table_by_rc_identity() {
    let mut m = StyledString::with_text("ab", RichStyle::default());
    let payload = Rc::new(String::from("eq"));
    let keep = payload.clone();
    let _id = m.insert_object(BytePos(1), payload as Rc<dyn Any>);

    // Delete the object (its own undo step), then undo the delete.
    m.replace_styled(BytePos(1)..BytePos(4), "", RichStyle::default());
    assert_eq!(m.objects().count(), 0);
    m.undo();

    assert_eq!(m.as_str(), "a\u{FFFC}b", "undo restores the char");
    let (_, got) = m.object_at(BytePos(1)).expect("entry restored");
    let got = got.downcast_ref::<String>().expect("payload type");
    assert_eq!(got, "eq");
    // Same Rc allocation — payloads restore by identity, not by re-cloning.
    let got_rc = m
        .object_at(BytePos(1))
        .and_then(|(_, p)| p.downcast::<String>().ok())
        .expect("downcast to Rc<String>");
    assert!(
        Rc::ptr_eq(&got_rc, &keep),
        "restored payload is the same Rc allocation"
    );

    // And undoing the INSERT itself removes the object entirely.
    m.undo();
    assert_eq!(m.as_str(), "ab");
    assert_eq!(m.objects().count(), 0);
}

/// D1 — the object char adopts the NEIGHBOR TEXT style at insert (never a
/// synthetic object style), so typing beside the object inherits the real
/// text style. AP#18: make `insert_object` stamp `RichStyle::default()` on the
/// char instead of the boundary style → `style_at`/boundary read plain.
#[test]
fn typing_beside_an_object_inherits_neighbor_text_style() {
    let mut m = StyledString::with_text("ab", bold());
    m.insert_object(BytePos(1), Rc::new(0u8) as Rc<dyn Any>);
    // The object char carries the bold neighbor style — not a synthetic one.
    assert_eq!(*m.style_at(BytePos(1)), bold());
    // Typing immediately AFTER the object (left-bias) inherits bold.
    let after = BytePos(1 + OBJECT_REPLACEMENT.len_utf8());
    assert_eq!(
        m.boundary_insertion_style(after, BoundaryInsertionStyle::Active),
        bold(),
        "insertion beside the object is the neighbor's style"
    );
}

/// Documented choice: `normalize_html` and plain-text reads never synthesize
/// or corrupt object entries. A stray `U+FFFC` pasted through the HTML
/// normalizer is a payload-LESS char (no backing entry, `object_at` → None) —
/// never a dangling id; and `as_str()` on a model WITH objects leaves the
/// `U+FFFC` chars verbatim (the alt-text substitution is a clipboard concern,
/// IE4, not a model read).
#[test]
fn normalize_html_and_plain_reads_leave_the_table_sane() {
    let m = normalize_html("a\u{FFFC}b");
    assert!(m.as_str().contains('\u{FFFC}'), "char survives the paste");
    assert_eq!(
        m.objects().count(),
        0,
        "the normalizer synthesizes no entries for a bare U+FFFC"
    );
    assert!(m.object_at(BytePos(1)).is_none());

    // A model WITH a real object: plain reads expose the char, entries intact.
    let mut m = StyledString::with_text("ab", RichStyle::default());
    m.insert_object(BytePos(1), Rc::new(3u32) as Rc<dyn Any>);
    assert!(m.as_str().contains('\u{FFFC}'));
    assert_eq!(
        m.objects().count(),
        1,
        "plain read does not disturb entries"
    );
}
