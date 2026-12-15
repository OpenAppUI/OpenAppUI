//! P1.10.13 L7 seam — caret position clamping at text bounds.
//!
//! **Producer:** programmatic `Caret::set_position(...)` with out-of-
//! bounds values + Backspace at pos 0.
//!
//! **Consumer:** `Caret::set_position` internal clamping (or NOT
//! clamping — pick the contract).
//!
//! # The caret-state-transition this test pins
//!
//! `set_position(pos)` accepts a `usize`. There are three contractual
//! options:
//! - (a) Clamp to `[0, model_len()]` silently.
//! - (b) Panic on out-of-bounds (debug-only or always).
//! - (c) Accept any value; widget paint / event handlers must defend.
//!
//! # v0.1 contract pinned
//!
//! v0.1's `Caret::set_position` at `crates/openapp-text/src/caret.rs:509-520`
//! does NOT clamp. It accepts ANY `usize`, mutates the primary cursor's
//! position field to that value, and emits the trace event. The
//! position can exceed `TextModel::len()` arbitrarily.
//!
//! Adding clamping would require `Caret` to know the model length
//! (which it doesn't — `Caret` holds a `TextModelId`, not the registry).
//! Co-fix requires plumbing the registry into `set_position` callsites,
//! which is invasive across all `move_*` helpers + IME hooks. Per
//! P1.10.13 §"L7 Caveat", this is a DEFERRED contract decision.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a future maker who adds opportunistic clamping
//! in one path (e.g., `set_position` in `caret.rs`) but not in another
//! (e.g., `notify_edit_at` shifting cursors past end) silently
//! introduces "looks-clamped-but-isn't" defects. The test pins the
//! current "no clamping" contract; the v0.2 fix flips all assertions
//! atomically with the clamping wire-in.
//!
//! # Mutation-resistance witness
//!
//! No mutation possible against the current v0.1 contract because
//! there's no code path being asserted on. The test pins the SHAPE:
//! `set_position(usize::MAX)` is observable as `position() == usize::MAX`.
//! When v0.2 clamping lands, this assertion flips to
//! `position() == model_len` AND any regression to no-clamping turns
//! that assertion RED.

#![forbid(unsafe_code)]

use openapp_text::caret::{Caret, TextModelRegistryImpl};
use openapp_text::model::TextModel;

use openapp_test_worker::on_main;

fn make_registry_and_caret(text: &str) -> (TextModelRegistryImpl, Caret) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(text.to_string()));
    let id = registry.register(model);
    let caret = Caret::new(id);
    (registry, caret)
}

/// **L7 — caret position bounds (v0.1 contract pin: NO clamping).**
///
/// Per the L7 spec's contract options, v0.1 ships option (c): accept
/// any value, no clamping. This test pins that contract empirically;
/// future v0.2 work that introduces clamping flips these assertions.
#[test]
fn seam_caret_position_clamps_at_text_bounds_no_overflow_no_underflow() {
    on_main(|| {
        // **Phase 3.1 D1 BINDING.** `Caret::set_position` /
        // `Caret::position_signal().peek()` now take/return `CaretPos`
        // (USV-counted per D1). Every raw integer in the L7 v0.1
        // contract pins below wraps as `CaretPos(N)` for the
        // type-checked equality. Semantic invariants are unchanged
        // (set_position(N) honored without clamping); only the
        // wrapping changes.
        let (_registry, caret) = make_registry_and_caret("abc");

        // (a) set_position(0) — valid, in-range.
        caret.set_position(openapp_text::CaretPos(0));
        assert_eq!(
            caret.peek_position(),
            openapp_text::CaretPos(0),
            "L7 (a): set_position(0) honored"
        );

        // (b) set_position(3) — valid end-of-text (3 == len).
        caret.set_position(openapp_text::CaretPos(3));
        assert_eq!(
            caret.peek_position(),
            openapp_text::CaretPos(3),
            "L7 (b): set_position(3) at end-of-text honored"
        );

        // (c) set_position(4) — one past end. v0.1 CONTRACT pin: NOT
        // clamped, position becomes 4 (outside text). v0.2 would clamp
        // to 3.
        caret.set_position(openapp_text::CaretPos(4));
        assert_eq!(
            caret.peek_position(),
            openapp_text::CaretPos(4),
            "L7 (c) v0.1 CONTRACT pin (XXX-V0.2): set_position(4) past \
             end-of-text is NOT clamped. caret.rs set_position accepts \
             any CaretPos without checking against TextModel::len(). \
             v0.2 fix: clamp to model_len = 3. Got {}.",
            caret.peek_position()
        );

        // (d) set_position(usize::MAX) — extreme out-of-bounds. v0.1:
        // no clamp.
        caret.set_position(openapp_text::CaretPos(usize::MAX));
        assert_eq!(
            caret.peek_position(),
            openapp_text::CaretPos(usize::MAX),
            "L7 (d) v0.1 CONTRACT pin (XXX-V0.2): set_position(usize::MAX) \
             is NOT clamped. v0.2 fix: clamp to model_len. Got {}.",
            caret.peek_position()
        );

        // Reset to valid.
        caret.set_position(openapp_text::CaretPos(0));

        // (e) Underflow defense via Caret::move_left at pos 0. This
        // path DOES clamp because move_left walks via prev_boundary
        // which already clamps at 0 in the TextModel grapheme impl.
        // This is the load-bearing observable for the underflow case.
        let (registry2, caret2) = make_registry_and_caret("abc");
        caret2.set_position(openapp_text::CaretPos(0));
        caret2.move_left(&registry2);
        assert_eq!(
            caret2.peek_position(),
            openapp_text::CaretPos(0),
            "L7 (e) BINDING: move_left at pos 0 must stay at 0 — \
             TextModel::prev_boundary clamps at 0 (caret.rs move_left \
             routes through prev_boundary). Reverting the \
             unwrap_or(pos) fallback would also keep this passing, \
             but the deeper invariant — model never returns < 0 \
             boundary — is the load-bearing path."
        );
    });
}
