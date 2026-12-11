//! INTENTIONAL RED — Phase 4.10 AP#15 multi-cursor type-at-every-cursor
//! diagnostic (lands on the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.10 card P4.10.10** (production
//! `TextArea::handle_text_input` inserts the typed text at EVERY cursor
//! when `multi_cursor == true` — see
//! `docs/build/phase4.10/p4-10-10-multi-cursor-type-at-every-cursor.md`,
//! the wiring card for `docs/architectural_debt.md` Entry 10). It pins the
//! §9.3 / INV12 "type once → insert at every cursor" gap: with
//! `.multi_cursor(true)` + N>1 cursors, a single `UiEvent::TextInput`
//! dispatched through the PRODUCTION typing surface must insert the text at
//! every cursor position — but production appends the text ONCE at
//! end-of-buffer and never reads `cursors()`.
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, or relaxing the
//! ship-gate assertion — it is a TRACKED intentional RED witnessing
//! `docs/architectural_debt.md` Entry 10 (Status: Active / confirmed /
//! medium). It flips GREEN ONLY when the production wiring genuinely lands.
//! Registry: `docs/build/phase4.10/INDEX.md` § RED-test registry
//! (P4.10.10).
//!
//! # The gap (Entry 10 — re-derived on THIS tree)
//!
//! ARCHITECTURE.md §9.3 ("type once, insert at every cursor") + INV12
//! specify the canonical multi-cursor typing contract: with N cursors,
//! typing a character ONCE inserts it at EVERY cursor (reverse-sorted
//! inserts, one batched `Caret::for_each_cursor` cursor-advance write).
//!
//! Production ships only the single-append path. At HEAD,
//! `TextArea::handle_text_input` (`crates/openapp-widgets/src/text_area.rs`
//! lines 1220-1254) computes `let len = model.len();` then
//! `history.replace_with_caret(len..len, text, ..)` / `model.replace(len..len,
//! text)` — it appends the typed text ONCE at the END of the buffer and
//! NEVER reads `self.multi_cursor` or `caret.cursors()`. It is wired as the
//! production handler at `text_area.rs:944`:
//!   `UiEvent::TextInput { text } => self.handle_text_input(text)`.
//!
//! The every-cursor logic lives ONLY in the test-only shim
//! `__test_multi_cursor_type` (`text_area.rs:1874-1906`,
//! `#[cfg(any(test, feature = "__test-support"))]`), which iterates
//! `caret.cursors()` and applies a reverse-sorted per-cursor
//! `registry.with_mut(..|m| m.replace(..))` + a batched
//! `caret.for_each_cursor(..)`. That shim is NEVER reached by the
//! production character-typing surface (`Widget::handle` →
//! `handle_text_input`).
//!
//! # Why this COMPILES today and FAILS today, GREENs only on the real fix
//!
//! Both ends of the wire already exist as real public APIs:
//!   * DRIVING end — `UiEvent::TextInput { text }` dispatched through the
//!     production `Widget::handle` path (the exact event
//!     `Runtime::dispatch_event` synthesizes for a keystroke); a `Caret`
//!     with N>1 cursors installed via the __test-support `__test_bind_caret`
//!     + `__test_add_cursor` hooks.
//!   * SINK — `self.model` (the `Rc<RefCell<M>>` the production path
//!     mutates) read back via `plaintext_for_test()` →
//!     `plaintext_for_findable()` (`text_area.rs:496-503`), which reads
//!     `self.model` directly. This is the SAME buffer production writes, so
//!     the assertion reads exactly what the production typing surface
//!     produced.
//!     ONLY the WIRING between `handle_text_input` and the per-cursor sink is
//!     missing. Every symbol used here exists now, so the test COMPILES; the
//!     final assertion FAILS today, turning GREEN once the wiring inserts at
//!     every cursor.
//!
//! Driving path (real public APIs only — production dispatch shape):
//!
//! ```text
//! text_area("AAAAA BBBBB CCCCC").multi_cursor(true).build()
//!   → __test_bind_caret(Caret::new(id), ..)          // 1 cursor @ 0
//!   → __test_add_cursor(5,..) ; __test_add_cursor(10,..)   // → 3 cursors
//!   → Widget::handle(&mut EventCtx, TextInput{ "X" })  // → handle_text_input
//!   → assert plaintext_for_test() == "XAAAAAX BBBBXB CCCCC" // RED today
//! ```
//!
//! **Band-aid-immune:** the genuine observable is the BUFFER CONTENT after
//! the production typing surface runs — `self.model` read via
//! `plaintext_for_test()`. The witness asserts buffer text + the per-cursor
//! advance, NOT the `EventResult` (production already returns
//! `EventResult::Handled` both before and after the fix, so no return-value
//! tweak can green this gate) and NOT a trace/NextWake proxy. Only the real
//! per-cursor insertion into `self.model` flips the assertion. A band-aid
//! that special-cases the single-append to "look right" cannot reproduce
//! the interleaved "XAAAAAX BBBBXB CCCCC" without genuinely inserting at
//! each cursor position.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: with `handle_text_input` wired to the per-cursor path
//! (when `self.multi_cursor` && `caret.cursors_value().len() > 1`: collect
//! positions, reverse-sort by byte offset, `self.model.borrow_mut().replace(
//! BytePos(pos)..BytePos(pos), text)` per cursor, then ONE batched
//! `caret.for_each_cursor(..)` running-offset advance) → the buffer reads
//! "XAAAAAX BBBBXB CCCCC" and the cursors advance to [1, 7, 13] (GREEN);
//! revert it to the current `model.replace(len..len, text)` single-append
//! body → the buffer reads "AAAAA BBBBB CCCCCX" and only the primary caret
//! moves (RED). Mechanism proven: the GREEN is driven by the real
//! per-cursor insertion in the production typing path, not by a proxy.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-widgets \
//!   --test seam_p4_10_red_multi-cursor-type-at-every-cursor
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_widgets_testkit::EditorProbeExt;

use openapp_platform::UiEvent;
use openapp_signals::SignalScope;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, TextModel, TextModelId};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{text_area, TextArea};

// ───────────────────────────────────────────────────────────────────────
// Production event-dispatch driver.
//
// Build a fresh `EventCtx` and route the `UiEvent` through the widget's
// real `Widget::handle` body — the SAME surface
// `Runtime::dispatch_event` exercises for a keystroke. A `UiEvent::TextInput`
// lands in `TextArea::handle_text_input` (the production character-typing
// path), NOT the `#[cfg(test)]` `__test_multi_cursor_type` shim.
// ───────────────────────────────────────────────────────────────────────
fn dispatch<W: Widget + ?Sized>(
    widget: &W,
    event: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

/// Construct a `TextArea` wired to a freshly-registered `String` model + a
/// `Caret` bound to its `TextModelId` (via the `__test-support`
/// `__test_bind_caret` hook). The registry is returned so the binding's
/// `model_id` stays valid; the PRODUCTION typing path mutates `self.model`
/// (the `Rc<RefCell<String>>`), not the registry, so the assertion reads
/// `plaintext_for_test()` → `self.model`.
fn make_test_area(
    initial: &str,
    multi_cursor: bool,
) -> (
    TextArea<openapp_text::GapBuffer>,
    TextModelRegistryImpl,
    TextModelId,
) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(initial.to_string()));
    let model_id = registry.register(model);
    let token = model_id.to_token();
    let area = text_area(openapp_text::GapBuffer::from(initial.to_string()))
        .multi_cursor(multi_cursor)
        .build();
    let caret = Caret::new(model_id);
    area.probe().bind_caret(caret, token, model_id);
    (area, registry, model_id)
}

// ───────────────────────────────────────────────────────────────────────
// SEAM-GATE (Entry 10) — RED until production `handle_text_input` inserts
// the typed text at EVERY cursor (not once at end-of-buffer).
// ───────────────────────────────────────────────────────────────────────

/// Drive the production character-typing surface with THREE cursors and
/// assert the §9.3 / INV12 "type once → insert at every cursor" contract on
/// the BUFFER (`self.model`, read via `plaintext_for_test()`).
///
/// Scenario (canonical path, end-to-end through real public APIs):
///   * seed model "AAAAA BBBBB CCCCC" (17 bytes),
///   * `multi_cursor(true)`,
///   * 3 cursors at byte offsets 0, 5, 10,
///   * type "X" ONCE via a real `UiEvent::TextInput { text: "X" }`
///     dispatched through `Widget::handle` (→ `handle_text_input`).
///
/// Canonical outcome (reverse-sorted inserts at 10, 5, 0):
///   "AAAAA BBBBB CCCCC"
///     .replace 10..10 "X" -> "AAAAA BBBBBX CCCCC"
///     .replace  5..5  "X" -> "AAAAAX BBBBBX CCCCC"
///     .replace  0..0  "X" -> "XAAAAAX BBBBBX CCCCC"
///   = "XAAAAAX BBBBXB CCCCC"
///
/// TODAY production does `model.replace(len..len, "X")` — a single append at
/// the end — so the model reads "AAAAA BBBBB CCCCCX" and the text assertion
/// FAILS (RED-for-the-right-reason: a runtime assertion failure, not a
/// build error). The gate GREENs when the migration wires
/// `handle_text_input` to the per-cursor sink.
#[test]
fn multi_cursor_type_inserts_at_every_cursor() {
    on_main(|| {
        let (area, _registry, _model_id) = make_test_area("AAAAA BBBBB CCCCC", true);

        // Read the bound caret's cursors signal to place + verify cursors.
        let cursors_signal = area
            .probe()
            .cursors()
            .expect("caret bound after __test_bind_caret");

        // Fresh caret: one cursor at 0. Add cursors at 5 and 10 → 3 cursors.
        openapp_signals::SignalRuntime::settle_derived();
        let initial = cursors_signal.peek();
        assert_eq!(
            initial.len(),
            1,
            "precondition: fresh Caret has exactly one cursor"
        );
        assert_eq!(
            initial[0].position, 0,
            "precondition: fresh cursor sits at offset 0"
        );

        area.probe().add_cursor(5, false);
        area.probe().add_cursor(10, false);

        openapp_signals::SignalRuntime::settle_derived();

        let placed: Vec<usize> = cursors_signal.peek().iter().map(|c| c.position).collect();
        assert_eq!(
            placed,
            vec![0, 5, 10],
            "precondition: 3 cursors at offsets 0, 5, 10"
        );

        // Type "X" ONCE through the PRODUCTION typing surface: a real
        // `UiEvent::TextInput` dispatched through `Widget::handle`.
        let result = dispatch(
            &area,
            &openapp_platform::input_recipe::TextInput {
                text: "X".to_string(),
            }
            .build(),
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "the typing surface must consume the TextInput event"
        );

        // CANONICAL ASSERTION (§9.3 / INV12): "X" inserted at ALL 3 cursors,
        // read at the BUFFER surface production writes (`self.model` via
        // `plaintext_for_test()`).
        let final_text = area.plaintext_for_test();
        assert_eq!(
            final_text, "XAAAAAX BBBBXB CCCCC",
            "[Entry 10 / §9.3 / INV12] type-once must insert at EVERY cursor. \
             Production `handle_text_input` (text_area.rs:1220-1254) does \
             `model.replace(len..len, text)` (single end-of-buffer append, never \
             reads cursors()), yielding 'AAAAA BBBBB CCCCCX'. The every-cursor \
             logic lives only in the test-only `__test_multi_cursor_type` shim \
             (text_area.rs:1874) and is UNWIRED from the production typing \
             surface. RED until card P4.10.10 moves it into `handle_text_input`. \
             Got {final_text:?}."
        );

        // CANONICAL ASSERTION (cursor advance): each cursor lands right after
        // the "X" it inserted, accounting for earlier (lower-offset)
        // insertions' cumulative shift → [1, 7, 13], written via the batched
        // `Caret::for_each_cursor` collect-then-replace primitive.
        openapp_signals::SignalRuntime::settle_derived();
        let final_positions: Vec<usize> =
            cursors_signal.peek().iter().map(|c| c.position).collect();
        assert_eq!(
            final_positions,
            vec![1, 7, 13],
            "[Entry 10 / §9.3] each cursor must advance by its own + earlier \
             insertions' cumulative shift via `Caret::for_each_cursor`. \
             Production advances only the single caret past one end-append, so \
             the secondary cursors never move. RED until P4.10.10. Got {:?}.",
            final_positions
        );
    });
}
