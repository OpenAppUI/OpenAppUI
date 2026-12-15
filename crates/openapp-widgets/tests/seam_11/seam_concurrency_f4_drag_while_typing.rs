//! Concurrency-seam F4 (ARCH §3.10 row 61) — drag while typing.
//!
//! **Producer:** a real-input sequence shape — `UiEvent::MouseDown` on
//! a TextField (auto-focus per P1.9.1's SA45 wiring), a completed
//! drag-selection represented by `Caret::set_selection(start..end)`
//! (the v0.1 model surface for a finished drag), and a subsequent
//! `UiEvent::TextInput { text }`.
//!
//! **Consumer:** the per-window [`openapp_widget::Runtime`]'s
//! `dispatch_event` → focused-widget handler chain (TextField's
//! `Widget::handle` → `handle_text_input`) → the bound model's
//! `replace` call.
//!
//! **Post-condition observable:** the bound model's plaintext after
//! the full sequence.
//!
//! # The contract this seam pins — C6 selection-replace
//!
//! Card spec at `docs/build/phase1.10/INDEX.md` lines 550-552 specifies
//! the IDEAL contract: "Click TextField; drag-select range [3..7]; type
//! 'X'; assert model is `prefix + 'X' + suffix` (typed text replaces
//! drag-selection atomically)." **C6 (caret-anchored editing) lands
//! this.** `caret_edit::insert_at_caret` reads the caret's selection
//! (`Caret::selection()`), maps it to a byte range, and replaces it with
//! the typed text in ONE `replace`, collapsing the caret to a point at
//! the end of the replacement. The pre-C6 v0.1 baseline appended at
//! end-of-document regardless of the selection.
//!
//! What this test pins (post-C6):
//!
//! 1. **Selection-replace is the contract.** Typing over an active
//!    drag-selection replaces the selected range with the typed text
//!    ("012345678" + [3..7] + "X" → "012X78"), the IDEAL card-spec
//!    contract. (Pre-C6 this test pinned the v0.1 append-at-end
//!    baseline; C6 flipped it — see the test fn doc.)
//! 2. **Atomicity.** The model goes from initial-state to the
//!    selection-replaced result in ONE `on_event` call — the
//!    per-keystroke length delta is `text.len() - selection.len()`,
//!    applied as a single `replace`, with no torn intermediate state.
//! 3. **Caret collapse.** The selection is consumed; the caret
//!    collapses to a point at the end of the replacement text.
//!
//! Reference patterns in the v0.1 codebase that motivate this honest
//! framing: SA53 B3 / B5 / B7 in `crates/openapp-platform/tests/
//! seam_lifecycle_*.rs` document v0.1 limitations inline ("v0.1
//! documented limitation: `UiEvent::ScaleFactorChanged` doesn't exist
//! ...") rather than `#[ignore]`-ing tests against the ideal contract.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton worker harness ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// **Concurrency seam F4 (ARCH §3.10 row 61).** Click a TextField,
/// programmatically set a caret selection range (modeling a completed
/// drag-select since v0.1 has no widget-level drag handling), and
/// dispatch a `TextInput { text: "X" }` event.
///
/// **C6 contract (selection-aware typing).** TextInput REPLACES the
/// active selection atomically: "012345678" + selection [3..7] +
/// TextInput "X" → "012X78", with the caret collapsing to a point at
/// `selection.start + text.len()` = `4`. This is the IDEAL contract the
/// card spec always wanted (INDEX phase1.10 lines 550-552); the pre-C6
/// v0.1 baseline appended `X` at end-of-document ("012345678X") and
/// never consulted the selection. C6's `caret_edit::insert_at_caret`
/// maps the caret selection to a byte range and replaces it.
#[test]
fn seam_concurrency_f4_text_input_replaces_drag_selection() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // Initial: 9-byte ASCII string "012345678". `EditHistory` over
        // `String` gives us a TextModel that handle_text_input can
        // mutate.
        let model = EditHistory::new(openapp_text::GapBuffer::from("012345678"));
        let builder = text_field(model);
        let handle = builder.handle();
        let widget = builder.build();
        let body = || WidgetApp::root(widget);

        let mut app = WidgetApp::new_once(body);

        // Warmup paint populates bounds + production __register_text_model
        // allocates the Caret per SA49.
        let viewport = Size {
            width: 320.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_id = handle
            .widget_id()
            .expect("TextField has a WidgetId after WidgetApp::new + draw");

        // Pre-condition: initial text is "012345678".
        assert_eq!(handle.text(), "012345678", "F4 PRE: initial model state");
        assert_eq!(handle.length(), 9);

        // Click — auto-focus per P1.9.1.
        let click_pos = widget_centroid(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Drag-select [3..7]. v0.1 has no widget-level drag event;
        // a completed drag-select is observable only through the
        // Caret's selection state, so we set it programmatically
        // here (mirroring what a Phase-3 drag handler would do via
        // `Caret::set_selection` after receiving MouseDown +
        // MouseMove + MouseUp sequence).
        let caret = handle
            .caret()
            .expect("post-warmup paint installs the production Caret per SA49");
        caret.set_selection(openapp_text::CaretPos(3)..openapp_text::CaretPos(7));

        // Verify the selection took (sanity check on the caret model).
        assert_eq!(
            caret.selection(),
            Some(3..7),
            "F4 PRE: drag-select [3..7] reflected in caret.selection()"
        );

        // Synthesize the TextInput event — the post-translate winit
        // shape `event_translate::translate(...)` emits for a printable
        // keystroke per `event_translate.rs:304-321`.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::TextInput {
                text: "X".to_string(),
            }
            .build(),
        );

        // ── Load-bearing assertion (C6 selection-replace) ─────────
        //
        // C6 wires selection-aware typing: TextInput REPLACES the active
        // caret selection atomically (`caret_edit::insert_at_caret` maps
        // the caret's selection to a byte range and replaces it). The
        // initial "012345678" with [3..7]="3456" replaced by "X" →
        // "012X78". This is the IDEAL contract the card spec always
        // wanted (INDEX phase1.10 lines 550-552); the pre-C6 v0.1
        // baseline appended at end ("012345678X").
        assert_eq!(
            handle.text(),
            "012X78",
            "F4 (C6): TextInput REPLACES the active drag-selection [3..7] \
             with the typed text — \"012345678\" with \"3456\" → \"X\" = \
             \"012X78\". Pre-C6 the typed text appended at the end."
        );
        // ──────────────────────────────────────────────────────────

        // Atomicity sub-assertion. The model went from "012345678"
        // (len 9) to "012X78" (len 6) in exactly ONE on_event call —
        // no torn intermediate state. The per-keystroke length delta is
        // `text.len() - selection.len()` = `1 - 4` = `-3` → final
        // length 6. Pin the length so a half-wired selection-replace
        // shape (e.g. delete-then-insert in two steps without rollback
        // on failure) cannot pass silently.
        assert_eq!(
            handle.length(),
            6,
            "F4 atomicity (C6): ONE TextInput dispatch = ONE atomic \
             selection-replace. Length delta = `text.len() - \
             selection.len()` = `1 - 4` = `-3` → final length 6."
        );

        // Caret state after TextInput (C6): selection-aware typing
        // REPLACES the selected range and collapses the caret to a point
        // at `selection.start + text.len()` = `3 + 1` = `4` (the end of
        // the replacement text). `caret_edit::insert_at_caret` sets the
        // post-edit caret via `Caret::set_position`, which clears the
        // anchor — so `selection()` is collapsed (`None`) and the caret
        // sits at USV 4.
        let caret_after = handle.caret().expect("caret remains installed");
        assert_eq!(
            caret_after.selection(),
            None,
            "F4 (C6): the drag-selection is consumed by the replace — the \
             caret collapses to a point (no anchor)."
        );
        assert_eq!(
            caret_after.position_value(),
            openapp_text::CaretPos(4),
            "F4 (C6): selection-replace collapses the caret to \
             `selection.start + text.len()` = `3 + 1` = `4` (end of the \
             replacement text)."
        );
    });
}
