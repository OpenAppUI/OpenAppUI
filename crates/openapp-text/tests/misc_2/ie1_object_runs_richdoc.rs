//! IE1 (Phase 8) — inline objects survive the RichDocModel structural ops:
//! split (Enter), merge (Backspace), whole-object delete, doc-snapshot undo,
//! and the run-format toolbar. Band-aid-immune (AP#15): observes the object
//! table on the destination paragraph, never a proxy.

use std::any::Any;
use std::rc::Rc;

use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, RunFormat, StyledTextModel};

fn plain() -> RichStyle {
    RichStyle::plain()
}

fn bold_at(m: &RichDocModel, block: usize, pos: usize) -> bool {
    m.paragraph(block).text().style_at(BytePos(pos)).bold
}

/// Build a one-paragraph doc "a<obj>b" (object at byte 1) and return the model
/// plus a kept clone of the payload Rc.
fn doc_with_object() -> (RichDocModel, Rc<u32>) {
    let mut m = RichDocModel::new();
    m.push_paragraph("ab", plain());
    let payload = Rc::new(42u32);
    let (_c, _id) = m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        payload.clone() as Rc<dyn Any>,
    );
    (m, payload)
}

/// AP#18: revert the object-adoption loop in `split_paragraph` → the tail text
/// carries the U+FFFC char (copied run-by-run) but NO table entry.
#[test]
fn split_carries_the_object_to_the_tail_with_rebased_pos() {
    let (mut m, payload) = doc_with_object();
    // "a<obj>b"; split before the object (pos 1) → head "a", tail "<obj>b".
    let tail = m.split_paragraph(DocCaret {
        block: 0,
        pos: BytePos(1),
    });
    assert_eq!(
        tail,
        DocCaret {
            block: 1,
            pos: BytePos(0)
        }
    );

    assert_eq!(m.paragraph(0).text().as_str(), "a");
    assert_eq!(m.paragraph(0).text().objects().count(), 0, "head kept none");

    assert_eq!(m.paragraph(1).text().as_str(), "\u{FFFC}b");
    let (_, got) = m
        .paragraph(1)
        .text()
        .object_at(BytePos(0))
        .expect("object rebased into the tail at 0");
    assert!(Rc::ptr_eq(&got.downcast::<u32>().unwrap(), &payload));
}

/// AP#18: revert the object-adoption loop in `merge_with_previous` → the
/// joined text keeps the char but drops the entry.
#[test]
fn merge_carries_the_object_back_to_the_head() {
    let (mut m, payload) = doc_with_object();
    m.split_paragraph(DocCaret {
        block: 0,
        pos: BytePos(1),
    }); // head "a", tail "<obj>b"
        // Backspace at the tail start merges it back into the head.
    let join = m.delete_backward(DocCaret {
        block: 1,
        pos: BytePos(0),
    });
    assert_eq!(
        join,
        DocCaret {
            block: 0,
            pos: BytePos(1)
        }
    );
    assert_eq!(m.block_count(), 1);
    assert_eq!(m.paragraph(0).text().as_str(), "a\u{FFFC}b");
    let (_, got) = m
        .paragraph(0)
        .text()
        .object_at(BytePos(1))
        .expect("object back at byte 1");
    assert!(Rc::ptr_eq(&got.downcast::<u32>().unwrap(), &payload));
    assert_eq!(m.paragraph(0).text().objects().count(), 1);
}

/// Split then merge is an identity for the object table (id + payload).
#[test]
fn split_then_merge_round_trips_the_object() {
    let (mut m, payload) = doc_with_object();
    let id0 = m
        .paragraph(0)
        .text()
        .object_at(BytePos(1))
        .map(|(id, _)| id)
        .unwrap();
    m.split_paragraph(DocCaret {
        block: 0,
        pos: BytePos(1),
    });
    m.merge_with_previous(1);
    let (id1, got) = m
        .paragraph(0)
        .text()
        .object_at(BytePos(1))
        .expect("round-trip");
    assert_eq!(id1, id0, "id preserved across split+merge");
    assert!(Rc::ptr_eq(&got.downcast::<u32>().unwrap(), &payload));
}

/// Backspace over the object (one grapheme step) removes the whole object AND
/// retires its entry — no half-deleted 3-byte char, no dangling id.
#[test]
fn backspace_over_object_removes_whole_object_and_entry() {
    let (mut m, _payload) = doc_with_object();
    // caret just AFTER the object (byte 4); one delete_backward eats [1,4).
    let c = m.delete_backward(DocCaret {
        block: 0,
        pos: BytePos(4),
    });
    assert_eq!(
        c,
        DocCaret {
            block: 0,
            pos: BytePos(1)
        }
    );
    assert_eq!(m.paragraph(0).text().as_str(), "ab");
    assert_eq!(m.paragraph(0).text().objects().count(), 0);
}

/// AP#18: the doc-tier undo is a whole-model snapshot (`DocHistory` clones
/// `RichDocModel`); reverting `StyledString`'s object field would drop the
/// entry from the clone. This proves the payload restores by Rc identity.
#[test]
fn doc_snapshot_undo_restores_the_object() {
    let (mut m, payload) = doc_with_object();
    let snap = m.clone();
    m.delete_backward(DocCaret {
        block: 0,
        pos: BytePos(4),
    }); // delete the object
    assert_eq!(m.paragraph(0).text().objects().count(), 0);
    m.restore(&snap);
    assert_eq!(m.paragraph(0).text().as_str(), "a\u{FFFC}b");
    let (_, got) = m
        .paragraph(0)
        .text()
        .object_at(BytePos(1))
        .expect("restored");
    assert!(Rc::ptr_eq(&got.downcast::<u32>().unwrap(), &payload));
}

/// D1 — `toggle_run_format`/`span_run_format` SKIP inline objects (they carry
/// no run flags). Toggling bold over "a<obj>b" bolds the text but leaves the
/// object byte un-flagged, and the tri-state read excludes it (reads On, not
/// the Mixed it would be if the object counted). AP#18: revert the object-skip
/// in `toggle_run_format` (and `span_run_format`) → the object gets bolded and
/// the span reads Mixed.
#[test]
fn toggle_run_format_skips_inline_objects() {
    let (mut m, _payload) = doc_with_object(); // "a<obj>b", all plain
    let a = DocCaret {
        block: 0,
        pos: BytePos(0),
    };
    let b = DocCaret {
        block: 0,
        pos: BytePos(5),
    };
    m.toggle_run_format(a, b, RunFormat::Bold);

    assert!(bold_at(&m, 0, 0), "text 'a' bolded");
    assert!(bold_at(&m, 0, 4), "text 'b' bolded");
    assert!(
        !bold_at(&m, 0, 1),
        "the object byte is skipped — carries no run flag"
    );

    // The tri-state read now reports On (object excluded), not Mixed.
    let state = m
        .span_run_format(a, b, RunFormat::Bold)
        .expect("styled span");
    assert!(state.is_on(), "object excluded from the tri-state read");
    assert!(!state.is_mixed());
}
