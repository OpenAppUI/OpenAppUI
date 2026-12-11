//! api-harden3 (text-offsets) — `TextFieldHandle::select` / `TextAreaHandle::select`
//! adversarial-range totality (hunt coverage-gap #6).
//!
//! A garbage `select(range)` must (a) never panic through the handle, (b) leave
//! the field fully OPERABLE (a follow-up edit still lands and the model text is
//! intact), and (c) be observable on the bound `Caret`.
//!
//! **Contract change — A4-15 (Card X4 + Card Y1, 2026-09-02 audit).** The four
//! field handles' `select` previously wrote their `range` straight through to
//! `Caret::set_selection` UN-clamped ("an out-of-range endpoint is the caller's
//! responsibility"). The audit ruled that documented footgun a hardening gap
//! (public API hardened regardless of docs) and mandated a clamp+snap to the
//! content length. Card X4 flipped `TextFieldHandle::select`; Card Y1 (wave 3)
//! flipped the three siblings (`TextArea`/`RichTextField`/`RichTextArea`). Both
//! arms below therefore pin the CLAMPED span (endpoints reduced to the model's
//! USV length), witnessed end-to-end by `e2e_1::e2e_t4_handle_clamp`.
//!
//! `Caret::selection()` reports the highlighted SPAN as an ascending
//! `min..max` range (a reversed `5..1` request is stored back-to-front for the
//! anchor/position but observed as the span `1..5`).
//!
//! Band-aid-immune: asserts the bound `Caret`'s selection + the post-edit model
//! text (observable state), not source strings. Mirrors the worker-thread harness
//! of `text_field_observation.rs` (a `SignalRuntime` needs a stable main thread).

use openapp_text::{Caret, EditHistory, TextModelId};
use openapp_widget::TextModelToken;
use openapp_widgets::{text_area, text_field};
use openapp_widgets_testkit::EditorProbeExt as _;

// ── Singleton worker harness (mirrors `text_field_observation.rs`) ──────────

use openapp_widgets_testkit::on_main;

/// The adversarial ranges the no-clamp contract must survive, in USV units over a
/// short (< 20 USV) model: reversed, far past content end, `usize::MAX`, a
/// half-open `0..MAX`, and an empty range at a bogus offset.
// The reversed ranges ARE the point (garbage inputs to `select`, never
// iterated), so the lint's "did you mean .rev()?" does not apply.
#[allow(clippy::reversed_empty_ranges)]
fn adversarial_ranges() -> Vec<std::ops::Range<usize>> {
    vec![
        5..1,                   // reversed
        100..200,               // wholly past content
        usize::MAX..usize::MAX, // collapsed at the extreme
        0..usize::MAX,          // half-open to the extreme
        usize::MAX..0,          // reversed extreme
        3..3,                   // collapsed inside content
    ]
}

/// The selection SPAN the caret should report for a CLAMPED `select(range)` —
/// each endpoint first reduced to `content_usv` (the model's USV length), then
/// sorted. Pins the A4-15 clamp contract now in force for `TextFieldHandle::
/// select`.
fn expected_span_clamped(
    range: &std::ops::Range<usize>,
    content_usv: usize,
) -> Option<(usize, usize)> {
    let s = range.start.min(content_usv);
    let e = range.end.min(content_usv);
    let (lo, hi) = (s.min(e), s.max(e));
    // A clamp that collapses both endpoints onto the same offset is a caret,
    // not a highlighted span. The selection lane normalizes an equal
    // anchor/position to `None` (docs/selection-text-inventory.md, "Units and
    // invariants": "Equal endpoints report None. Raw equal anchors remain
    // stored, so later Shift extension retains its origin"). The clamp
    // hardening is still witnessed by every non-collapsed range below.
    if lo == hi {
        None
    } else {
        Some((lo, hi))
    }
}

#[test]
fn text_field_handle_select_adversarial_ranges_never_panic_and_stay_operable() {
    on_main(|| {
        for range in adversarial_ranges() {
            let model = EditHistory::new(openapp_text::GapBuffer::from("hello world".to_string()));
            let builder = text_field(model);
            let handle = builder.handle();
            let widget = builder.build();

            // Install a caret so `select` has a target (pre-arena shim).
            let model_id = TextModelId::from_token(TextModelToken::new(1));
            widget.probe().install_caret(Caret::new(model_id));

            // (a) No panic through the handle for a garbage range.
            handle.select(range.clone());

            // (c) A4-15 clamp contract: the bound caret reports the ascending SPAN
            //     of the requested endpoints, each first CLAMPED to the model's USV
            //     length ("hello world" = 11 USV). An out-of-range endpoint is
            //     hardened to the content end rather than stored verbatim.
            let caret = handle.caret().expect("caret installed");
            let got = caret.selection().map(|s| (s.start, s.end));
            assert_eq!(
                got,
                expected_span_clamped(&range, 11),
                "select({range:?}) reported span {got:?} — expected the sorted \
                 endpoints CLAMPED to the 11-USV content (A4-15 hardening)"
            );

            // (b) The field is still fully operable: a programmatic edit lands and
            //     the model text is intact + mutated as asked (a corrupted caret
            //     selection must not poison the edit path).
            assert_eq!(handle.text(), "hello world");
            let new_end = handle
                .replace(0..0, "X")
                .expect("edit after an adversarial select must still succeed");
            assert_eq!(new_end, 1);
            assert_eq!(handle.text(), "Xhello world");
        }
    });
}

#[test]
fn text_area_handle_select_adversarial_ranges_never_panic_and_stay_operable() {
    on_main(|| {
        for range in adversarial_ranges() {
            let model = EditHistory::new(openapp_text::GapBuffer::from("multi\nline".to_string()));
            let builder = text_area(model);
            let handle = builder.handle();
            let widget = builder.build();

            let model_id = TextModelId::from_token(TextModelToken::new(2));
            widget.probe().install_caret(Caret::new(model_id));

            handle.select(range.clone());

            // A4-15 (Card Y1) — `TextAreaHandle::select` now clamps each endpoint
            // to the model's USV length ("multi\nline" = 10 USV) before storing
            // the span, mirroring `TextFieldHandle::select`.
            let caret = handle.caret().expect("caret installed");
            let got = caret.selection().map(|s| (s.start, s.end));
            assert_eq!(
                got,
                expected_span_clamped(&range, 10),
                "TextArea select({range:?}) reported span {got:?} — expected the \
                 sorted endpoints CLAMPED to the 10-USV content (A4-15 hardening)"
            );

            assert_eq!(handle.text(), "multi\nline");
            let new_end = handle
                .replace(0..0, "Z")
                .expect("edit after adversarial select must succeed");
            assert_eq!(new_end, 1);
            assert_eq!(handle.text(), "Zmulti\nline");
        }
    });
}
