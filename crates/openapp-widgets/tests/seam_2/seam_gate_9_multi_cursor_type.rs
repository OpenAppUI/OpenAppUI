//! SEAM-GATE #9: Multi-cursor type-at-every-cursor (§9.3 / INV12) — ARCH §9.3
//! — RED until migration (architectural_debt.md).
//!
//! # The seam
//!
//! The architecture (§9.3 / INV12) specifies the CANONICAL multi-cursor
//! typing contract: with N cursors, typing a character ONCE inserts it at
//! EVERY cursor (reverse-sorted inserts, one batched `for_each_cursor`
//! cursor-advance write).
//!
//! Production ships only the LEGACY single-append path. At HEAD,
//! `TextArea::handle_text_input` (`crates/openapp-widgets/src/text_area.rs`
//! lines 1176-1208) does `model.replace(len..len, text)` — it appends the
//! typed text once at the END of the document and never reads `cursors()`.
//! The every-cursor logic lives ONLY in the test-only shim
//! `__test_multi_cursor_type` (`text_area.rs` line 1831), which is
//! `#[cfg(any(test, feature = "__test-support"))]` and is NEVER reached by the
//! production character-typing surface (`Widget::handle` →
//! `handle_text_input`).
//!
//! # Why this COMPILES today
//!
//! Both ends of the wire already exist as real public APIs:
//!   * the driving end — `UiEvent::TextInput { text }` dispatched through the
//!     production `Widget::handle` path (the exact event
//!     `Runtime::dispatch_event` synthesizes for a keystroke);
//!   * the sink — `Caret::for_each_cursor` + `model.replace` at every cursor
//!     position (proven reachable by the test-only shim and by
//!     `Caret::add_cursor`).
//!     Only the WIRING between `handle_text_input` and the per-cursor sink is
//!     missing. This gate drives the canonical scenario through real public APIs
//!     and asserts the wired outcome, so it compiles now and FAILS now.
//!
//! # Why this FAILS today, GREENs on migration
//!
//! Production appends once at the end ⇒ this gate's
//! "insert at EVERY cursor" assertion fails today. When the migration moves
//! the per-cursor type logic into `handle_text_input` (reverse-sorted
//! inserts + a single batched `for_each_cursor` cursor-advance write), the
//! production typing surface produces the canonical text and the gate goes
//! GREEN. This is the migration's ship-gate.

use openapp_platform::UiEvent;
use openapp_signals::SignalScope;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, TextModel, TextModelId};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{text_area, TextArea};
use openapp_widgets_testkit::EditorProbeExt;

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

// ───────────────────────────────────────────────────────────────────────
// Singleton main-thread worker — widgets must be constructed/driven on a
// single "main" thread (same pattern as the existing P2.x multi-cursor
// tests).
// ───────────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

/// Construct a `TextArea` wired to a freshly-registered `String` model + a
/// `Caret` bound to its `TextModelId` (via the `__test-support`
/// `__test_bind_caret` hook). Returns the area + the owned registry + the
/// model id.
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
// SEAM-GATE #9 — the ship-gate.
// ───────────────────────────────────────────────────────────────────────

/// Drive the production character-typing surface with THREE cursors and
/// assert the §9.3 / INV12 "type once → insert at every cursor" contract.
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
/// the end — so the model reads "AAAAA BBBBB CCCCCX" and BOTH the text and
/// the per-cursor advance assertions fail. The gate GREENs when the
/// migration wires `handle_text_input` to the per-cursor sink.
#[test]
fn seam_gate_9_multi_cursor_type_inserts_at_every_cursor() {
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
        assert_eq!(initial.len(), 1, "fresh Caret has exactly one cursor");
        assert_eq!(initial[0].position, 0, "fresh cursor sits at offset 0");

        area.probe().add_cursor(5, false);
        area.probe().add_cursor(10, false);

        openapp_signals::SignalRuntime::settle_derived();

        let placed = cursors_signal.peek();
        let placed_positions: Vec<usize> = placed.iter().map(|c| c.position).collect();
        assert_eq!(
            placed_positions,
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

        // CANONICAL ASSERTION (§9.3 / INV12): "X" inserted at ALL 3 cursors.
        let final_text = area.plaintext_for_test();
        assert_eq!(
            final_text, "XAAAAAX BBBBXB CCCCC",
            "[SEAM #9 / §9.3 / INV12] type-once must insert at EVERY cursor. \
             Production `handle_text_input` does `model.replace(len..len, text)` \
             (single end-of-document append, never reads cursors()), yielding \
             'AAAAA BBBBB CCCCCX'. The every-cursor logic lives only in the \
             test-only `__test_multi_cursor_type` shim and is UNWIRED from the \
             production typing surface. RED until the migration moves it into \
             `handle_text_input`."
        );

        // CANONICAL ASSERTION (cursor advance): each cursor lands right after
        // the "X" it inserted, accounting for earlier (lower-offset)
        // insertions' cumulative shift → [1, 7, 13], written via the batched
        // `Caret::for_each_cursor` collect-then-replace primitive.
        openapp_signals::SignalRuntime::settle_derived();
        let final_cursors = cursors_signal.peek();
        let final_positions: Vec<usize> = final_cursors.iter().map(|c| c.position).collect();
        assert_eq!(
            final_positions,
            vec![1, 7, 13],
            "[SEAM #9 / §9.3] each cursor must advance by its own + earlier \
             insertions' cumulative shift via `Caret::for_each_cursor`. \
             Production advances only the single caret past one end-append, so \
             the secondary cursors never move. RED until migration. Got {:?}.",
            final_positions
        );
    });
}
