//! P1.10.13 L9 seam — caret visible signal bumps after every cursor
//! mutation (Pitfall 1).
//!
//! **Producer:** programmatic `Caret::set_position` / `set_selection` /
//! `move_left` / `move_right` / `extend_selection` / `collapse_selection`.
//!
//! **Consumer:** `Caret::bump_visible()` internal call after every
//! mutation; the `visible_signal()` observable.
//!
//! # The caret-state-transition this test pins
//!
//! Pitfall 1 documented at `crates/openapp-text/src/caret.rs:493-501`:
//! every cursor mutation MUST call `bump_visible()` so the caret
//! renders immediately on the next paint (resets blink state). This
//! invariant is currently enforced by call-site discipline — every
//! mutation method body calls `self.bump_visible()`.
//!
//! L9 makes the discipline structurally enforced: drive a mutation,
//! observe `visible_signal().peek() == true` post-mutation regardless
//! of prior state.
//!
//! # Why this test is load-bearing
//!
//! Without this test, a future refactor that consolidates mutation
//! paths (e.g., a new `mutate_cursors` helper) but forgets to call
//! `bump_visible` causes the caret to "vanish for one blink cycle"
//! after the mutation — a subtle visual defect that would only
//! surface in slow-blink-rate visual smoke. The test pins the
//! invariant empirically.
//!
//! # Mutation-resistance witness
//!
//! Reverting the `self.bump_visible()` call in `Caret::set_position`
//! (caret.rs:514) turns sub-test (a) RED. Same for `set_selection`
//! (caret.rs:537), `extend_selection` (caret.rs:653), and the move_*
//! helpers (they funnel through set_position which bumps).

#![forbid(unsafe_code)]

use openapp_text::caret::{Caret, CaretPos, TextModelRegistryImpl};
use openapp_text::model::TextModel;

use openapp_test_worker::on_main;

fn make_registry_and_caret(text: &str) -> (TextModelRegistryImpl, Caret) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(text.to_string()));
    let id = registry.register(model);
    let caret = Caret::new(id);
    (registry, caret)
}

/// **L9 — every cursor mutation bumps visible to true.**
#[test]
fn seam_caret_visible_signal_bumps_after_every_cursor_mutation() {
    on_main(|| {
        let (registry, caret) = make_registry_and_caret("abcdef");

        // (a) set_position: drive false-then-mutate; assert true post.
        caret.set_visible_for_test(false);
        assert!(
            !caret.visible_signal().peek(),
            "L9 (a) seed: visible_signal forced to false"
        );
        caret.set_position(openapp_text::CaretPos(2));
        assert!(
            caret.visible_signal().peek(),
            "L9 (a) BINDING: set_position(2) MUST bump visible to true. \
             Reverting the bump_visible() call at caret.rs:514 turns \
             this RED."
        );

        // (b) set_selection: same pattern.
        caret.set_visible_for_test(false);
        caret.set_selection(openapp_text::CaretPos(0)..openapp_text::CaretPos(3));
        assert!(
            caret.visible_signal().peek(),
            "L9 (b) BINDING: set_selection(0..3) MUST bump visible. \
             Reverting bump_visible at caret.rs:537 turns this RED."
        );

        // (c) move_left (funnels through set_position).
        caret.set_visible_for_test(false);
        caret.move_left(&registry);
        assert!(
            caret.visible_signal().peek(),
            "L9 (c) BINDING: move_left MUST bump visible (via \
             set_position)."
        );

        // (d) move_right.
        caret.set_visible_for_test(false);
        caret.move_right(&registry);
        assert!(
            caret.visible_signal().peek(),
            "L9 (d) BINDING: move_right MUST bump visible."
        );

        // (e) extend_selection.
        caret.set_visible_for_test(false);
        caret.extend_selection(CaretPos(5));
        assert!(
            caret.visible_signal().peek(),
            "L9 (e) BINDING: extend_selection(CaretPos(5)) MUST bump visible. \
             Reverting bump_visible at caret.rs:653 turns this RED."
        );

        // (f) collapse_selection.
        caret.set_visible_for_test(false);
        caret.collapse_selection();
        assert!(
            caret.visible_signal().peek(),
            "L9 (f) BINDING: collapse_selection MUST bump visible."
        );

        // (g) move_doc_start / move_doc_end (funnel through set_position).
        caret.set_visible_for_test(false);
        caret.move_doc_end(&registry);
        assert!(
            caret.visible_signal().peek(),
            "L9 (g) BINDING: move_doc_end MUST bump visible."
        );

        caret.set_visible_for_test(false);
        caret.move_doc_start();
        assert!(
            caret.visible_signal().peek(),
            "L9 (g) BINDING: move_doc_start MUST bump visible."
        );

        // (h) Blink-tolerant: visible=true → manually flip to false →
        // mutate → expected: visible=true regardless of intermediate
        // state.
        caret.set_visible_for_test(true);
        caret.set_visible_for_test(false);
        caret.set_position(openapp_text::CaretPos(0));
        assert!(
            caret.visible_signal().peek(),
            "L9 (h) BINDING: mutation always ENDS with visible=true \
             regardless of intermediate state — Pitfall 1 invariant."
        );
    });
}
