//! **Phase 8 / IE4 (clipboard — model tier).** The `DocClipSlice` carrier
//! that lets a cut/copy of a range containing inline objects round-trip back
//! into the SAME document with the object payloads' `Rc` identity preserved,
//! plus the alt-text plain-text substitution the system clipboard receives.
//!
//! Band-aid-immune observables (AP#15): REAL model state — the object-table
//! entries a re-inserted slice carries, `Rc::ptr_eq` identity of the payload
//! before and after a round-trip, and the exact bytes/`U+FFFC` a slice's
//! plain-text form contains. Never a return-value or trace proxy.
//!
//! AP#18 — the load-bearing production reverts that re-RED each leg:
//! - `insert_slice_reinserts_the_object_preserving_payload_identity` /
//!   `cut_then_insert_slice_roundtrips_object_within_the_document`: reverting
//!   `RichDocModel::insert_slice`'s object-insert arm (splice the `U+FFFC` as
//!   plain text via `insert_text`, or drop it) → the re-inserted range carries
//!   NO object-table entry, so `object_count` stays 0. RED at the
//!   `object survived the round-trip` assertion.
//! - `to_plain_text_substitutes_the_alt_text_for_each_object`: reverting the
//!   `OBJECT_REPLACEMENT` substitution branch in `DocClipSlice::to_plain_text`
//!   → the raw `U+FFFC` stays in the string. RED at the `no U+FFFC / contains
//!   the description` assertion.
//! - `slice_in_range_captures_object_payloads_in_document_order`: pins the
//!   capture side — `slice_in_range` must record one payload per object in the
//!   range at its rebased offset.

#![forbid(unsafe_code)]

use std::any::Any;
use std::rc::Rc;

use openapp_text::{BytePos, DocCaret, DocClipSlice, RichDocModel, RichStyle};

/// A distinguishable payload — its address is what `Rc::ptr_eq` compares.
#[derive(Debug, PartialEq)]
struct Eq {
    latex: &'static str,
}

fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// Enumerate the payloads of paragraph `block` in document order.
fn payloads(m: &RichDocModel, block: usize) -> Vec<Rc<dyn Any>> {
    m.paragraph(block)
        .text()
        .objects()
        .map(|(_, _, p)| p)
        .collect()
}

fn object_count(m: &RichDocModel, block: usize) -> usize {
    m.paragraph(block).text().objects().count()
}

// ── Capture ─────────────────────────────────────────────────────────────

#[test]
fn slice_in_range_captures_object_payloads_in_document_order() {
    // "he" | <obj> | "llo" — slice the whole paragraph.
    let mut m = RichDocModel::new();
    m.push_paragraph("hello", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Eq { latex: "x^2" });
    m.insert_object(at(0, 2), payload.clone());

    let para_len = m.paragraph(0).len().0;
    let slice = m.slice_in_range(at(0, 0), at(0, para_len));

    assert_eq!(slice.object_count(), 1, "the object is captured");
    assert!(slice.has_objects());
    let captured: Vec<_> = slice.payloads().collect();
    assert!(
        Rc::ptr_eq(&captured[0].clone(), &payload),
        "the captured payload is the SAME Rc allocation (not a copy)"
    );
    // The raw slice text keeps the object char (a U+FFFC), so the offsets it
    // records name real object chars.
    assert!(
        slice.text().contains('\u{FFFC}'),
        "the raw slice text retains the object's U+FFFC char"
    );
}

// ── Round-trip (Rc identity) ────────────────────────────────────────────

#[test]
fn insert_slice_reinserts_the_object_preserving_payload_identity() {
    let mut m = RichDocModel::new();
    m.push_paragraph("AB", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Eq { latex: "e=mc^2" });
    m.insert_object(at(0, 1), payload.clone()); // "A" | <obj> | "B"

    let para_len = m.paragraph(0).len().0;
    let slice = m.slice_in_range(at(0, 0), at(0, para_len));

    // Fresh empty paragraph as the paste target.
    let mut dst = RichDocModel::new();
    dst.insert_slice(at(0, 0), &slice);

    assert_eq!(
        object_count(&dst, 0),
        1,
        "the object survived the round-trip"
    );
    assert_eq!(
        dst.paragraph(0).text().as_str(),
        "A\u{FFFC}B",
        "text + object char re-materialize at the right bytes"
    );
    let after = payloads(&dst, 0);
    assert!(
        Rc::ptr_eq(&after[0], &payload),
        "the round-tripped payload is the SAME Rc — identity preserved"
    );
}

#[test]
fn cut_then_insert_slice_roundtrips_object_within_the_document() {
    // The in-document cut/paste at the model tier: capture a range, delete it,
    // re-insert the captured slice elsewhere.
    let mut m = RichDocModel::new();
    m.push_paragraph("start end", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Eq { latex: "\\int" });
    m.insert_object(at(0, 5), payload.clone()); // "start" | <obj> | " end"

    // Cut "t<obj> " (bytes 4..9 of "start\u{FFFC} end").
    let slice = m.slice_in_range(at(0, 4), at(0, 9));
    assert_eq!(slice.object_count(), 1, "cut range carries the object");
    m.delete_range(at(0, 4), at(0, 9));
    assert_eq!(
        object_count(&m, 0),
        0,
        "cut removed the object from the doc"
    );

    // Paste at the document end.
    let end = m.paragraph(0).len().0;
    m.insert_slice(at(0, end), &slice);

    assert_eq!(object_count(&m, 0), 1, "paste restored exactly one object");
    let after = payloads(&m, 0);
    assert!(
        Rc::ptr_eq(&after[0], &payload),
        "cut/paste preserves the payload Rc identity"
    );
}

#[test]
fn insert_slice_roundtrips_multiparagraph_objects() {
    let mut m = RichDocModel::new();
    m.push_paragraph("one", RichStyle::plain());
    m.push_paragraph("two", RichStyle::plain());
    let p_a: Rc<dyn Any> = Rc::new(Eq { latex: "a" });
    let p_b: Rc<dyn Any> = Rc::new(Eq { latex: "b" });
    m.insert_object(at(0, 3), p_a.clone()); // "one" | <obj>
    m.insert_object(at(1, 0), p_b.clone()); // <obj> | "two"

    let len1 = m.paragraph(1).len().0;
    let slice = m.slice_in_range(at(0, 0), at(1, len1));
    assert_eq!(
        slice.object_count(),
        2,
        "both objects captured across the \\n"
    );

    let mut dst = RichDocModel::new();
    dst.insert_slice(at(0, 0), &slice);
    assert_eq!(dst.block_count(), 2, "the paragraph split re-materialized");
    assert_eq!(object_count(&dst, 0), 1);
    assert_eq!(object_count(&dst, 1), 1);
    assert!(Rc::ptr_eq(&payloads(&dst, 0)[0], &p_a));
    assert!(Rc::ptr_eq(&payloads(&dst, 1)[0], &p_b));
}

// ── Alt-text plain-text substitution ────────────────────────────────────

#[test]
fn to_plain_text_substitutes_the_alt_text_for_each_object() {
    let mut m = RichDocModel::new();
    m.push_paragraph("pre post", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Eq { latex: "x^2" });
    m.insert_object(at(0, 3), payload); // "pre" | <obj> | " post"

    let len = m.paragraph(0).len().0;
    let slice = m.slice_in_range(at(0, 0), at(0, len));

    let plain = slice.to_plain_text(|p| {
        let eq = p.downcast_ref::<Eq>().expect("payload is an Eq");
        format!("equation {}", eq.latex)
    });

    assert_eq!(
        plain, "preequation x^2 post",
        "the object's U+FFFC is replaced by its description in place"
    );
    assert!(
        !plain.contains('\u{FFFC}'),
        "no raw U+FFFC leaks to the plain-text form"
    );
}

#[test]
fn to_plain_text_of_a_pure_text_slice_is_unchanged() {
    let mut m = RichDocModel::new();
    m.push_paragraph("just words", RichStyle::plain());
    let slice = m.slice_in_range(at(0, 0), at(0, 10));
    assert!(!slice.has_objects());
    let plain = slice.to_plain_text(|_| unreachable!("no objects → describe is never called"));
    assert_eq!(plain, "just words");
}

/// Documentation-guard: the cross-document serialization seam is DECLARED,
/// not implemented — a `DocClipSlice` is a purely in-process value. This pins
/// the observable contract (it is `Clone`-able within the process and its
/// payloads are the same `Rc`s) so the follow-on is discoverable.
#[test]
fn doc_clip_slice_clone_shares_payload_rc_within_the_process() {
    let mut m = RichDocModel::new();
    m.push_paragraph("z", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Eq { latex: "q" });
    m.insert_object(at(0, 0), payload.clone());
    let slice: DocClipSlice = m.slice_in_range(at(0, 0), at(0, m.paragraph(0).len().0));
    let cloned = slice.clone();
    let a = slice.payloads().next().unwrap();
    let b = cloned.payloads().next().unwrap();
    assert!(
        Rc::ptr_eq(a, b),
        "a cloned slice shares the payload Rc (in-process)"
    );
}
