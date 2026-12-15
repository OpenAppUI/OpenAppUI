//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — Phase 4.10 / P4.10.8 (IME disable §9.4 unwired)
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until Phase 4.10 P4.10.8** (card:
//! `docs/build/phase4.10/p4-10-8-ime-disable-on-focus-loss.md`).
//!
//! This is an AP#15 behavioral RED witness. It drives the **production**
//! event-dispatch path (`App::on_event` over a real `WidgetApp` + `TextField`)
//! and asserts the **genuine spec-mandated downstream effect** via two
//! observables that no return-value/trace proxy can satisfy:
//!
//!   1. the runtime's per-window `ImeStateMachine` state
//!      (`Runtime::ime_state()` — real owned `ImeState`), and
//!   2. the focused field's **bound text model content** (`handle.text()` —
//!      the marked-preedit text the runtime wrote into the model via
//!      `ime_set_composition`).
//!
//! **Contract update:** a window focus loss now COMMITS the in-flight
//! composition, the same outcome as an intra-window focus move, through one
//! helper on every platform (the OS `Ime::Disabled` path keeps its revert).
//! Assertion 2 therefore pins a committed, no-longer-marked preedit; the
//! cancel wording below is the history of the original gap.
//!
//! It is **un-`#[ignore]`'d** and **MUST COMPILE** today — both ends of the
//! seam are shipping public API; only the WIRING between them is absent, so
//! this is a runtime assertion failure, not a build/setup error.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Spec mandate (the canonical contract — ARCH §9.4)
//!
//! ARCHITECTURE.md §9.4 + `crates/openapp-platform/src/ime.rs` module docs
//! and transition table (`ime.rs:170-183`):
//!
//! > `| Composing | on_disabled() | Idle | Disabled |`
//!
//! When keyboard focus leaves an editable widget — the OS emits
//! `winit::event::Ime::Disabled`, and/or the window emits a focus-loss
//! (`WindowEvent::Focused(false)`, surfaced as `UiEvent::FocusLost`) — the
//! runtime's per-window `ImeStateMachine` MUST be driven through
//! `ImeStateMachine::on_disabled()`, which transitions the machine back to
//! `ImeState::Idle` and the runtime MUST drop the in-flight preedit
//! decoration WITHOUT committing it (per `ImeTransition::Disabled`: focus
//! loss is a *cancel*, not an implicit commit). This is the fix for the
//! macOS Cmd-Tab / app-switch ghost-preedit bug (`ime.rs` debt Note:
//! "leaves the per-window ImeStateMachine stuck in Composing with stale
//! preedit text").
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## On-disk gap (evidence re-derived on THIS tree, HEAD 4d2319c)
//!
//! * `crates/openapp-platform/src/event_translate.rs:333-344` — the winit
//!   `Ime::Disabled` arm is discarded:
//!   `winit::event::Ime::Enabled | winit::event::Ime::Disabled =>
//!   TranslateOut::empty()`. It never becomes a `UiEvent`.
//! * `crates/openapp-platform/src/ime.rs:365-373` — `on_disabled()` is
//!   correct (`Composing → Idle`, returns `ImeTransition::Disabled`), but a
//!   repo-wide grep over `crates/**/src` (excluding `ime.rs` itself) finds
//!   ZERO production callers: it is invoked only from unit/fuzz/seam *tests*
//!   (always on a locally-constructed `sm`, never via a `Runtime`).
//! * `crates/openapp-widget/src/runtime.rs:3986-3996` — the
//!   `UiEvent::FocusLost` dispatch arm touches ONLY drag state
//!   (`runtime_active_drag.take()`, `active_drag_payload.take()`,
//!   `pending_drag = None`); it never consults or resets the IME state
//!   machine. So a focus-loss while composing leaves the machine stuck in
//!   `ImeState::Composing` and the marked preedit live in the model.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## Why RED today
//!
//! The dispatch arm at `runtime.rs:3986` does not call
//! `self.ime_state_machine.borrow_mut().on_disabled()` and does not clear
//! the model's marked composition range, so:
//!   - `runtime.ime_state()` stays `Composing { preedit_text: "こん", .. }`
//!     (FAILS assertion 1), and
//!   - the bound model still holds the marked preedit "こん"
//!     (FAILS assertion 2 — the ghost preedit).
//!
//! ## Why it greens ONLY on genuine wiring (band-aid-immune)
//!
//! Assertion 1 reads the REAL `ImeStateMachine` the runtime owns (not a
//! return value): only an actual `on_disabled()` call (or `reset()`) flips
//! it to `Idle`. Assertion 2 reads the REAL model content: only the
//! production `ImeTransition::Disabled` model-clear path (the existing
//! `dispatch_ime_composition` `Disabled` arm at `runtime.rs:4480-4516`:
//! `ime_replace(token, range, "")` + `ime_commit_composition`) drops the
//! marked preedit. A band-aid that merely resets the state machine WITHOUT
//! clearing the model leaves assertion 2 RED — so the wiring must drive the
//! full §9.4 effect, not just the enum flip. Conversely a band-aid that
//! commits the preedit (so `text()=="こん"`) leaves assertion 2 RED too —
//! disable is a cancel, never a commit.
//!
//! ## No-shortcut discipline
//!
//! Drives ONLY production-path events: a real `MouseDown`/`MouseUp` to focus
//! the field (no `Runtime::focus_mut().focus(...)`), a real `ImeComposition`
//! to enter `Composing`, then a real `FocusLost`. No programmatic IME-state
//! mutation. Readback via the public `Runtime::ime_state()` +
//! `TextFieldHandle::text()`.
//!
//! ────────────────────────────────────────────────────────────────────────
//! ## AP#18 revert-replay arm
//!
//! If P4.10.8 is reverted, re-running this witness reproduces the RED:
//! `ime_state()` returns `Composing` and `handle.text()` returns "こん"
//! after the production `FocusLost`. The two-observable form keeps the
//! revert-replay signal sharp (a partial revert that resets the state
//! machine but not the model still trips assertion 2).
//!
//! ## DO NOT DELETE / DO NOT `#[ignore]`
//!
//! This witness is the ship-gate for P4.10.8. It must stay un-`#[ignore]`'d
//! and RED until the wiring lands, then it flips GREEN and PINS the wiring
//! against regression. Removing or ignoring it silently re-opens
//! architectural_debt.md Entry 8.
//!
//! ## Registry pointer
//!
//! See `docs/build/phase4.10/INDEX.md` (P4.10.8) and
//! `docs/build/phase4.10/p4-10-8-ime-disable-on-focus-loss.md`.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::text_field;

// ── Singleton main-thread worker (winit/AppKit thread affinity) ─────────
//
// Mirrors the sibling `seam_gate_4_ime_disable_on_focus_loss.rs` /
// `seam_edge_c2_click_during_ime_composing.rs` harness: the platform layer
// requires the App to be driven on the same thread the (notional) winit
// event loop owns.

use openapp_widgets_testkit::on_main;

// ── Null painter (drives layout/paint without a Skia surface) ───────────

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: WidgetId) -> Point {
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

/// **P4.10.8 — focus-loss while composing must drive `on_disabled()`, reset
/// the IME state machine to `Idle`, AND commit the preedit so no marked
/// range is left in the model.**
///
/// Scenario (all production-path events):
///   1. `MouseDown`/`MouseUp` over a `TextField` → production focus.
///   2. `ImeComposition` preedit "こん" → state machine enters `Composing`
///      and the runtime writes the marked preedit into the bound model.
///   3. `FocusLost` → the canonical §9.4 wiring drives
///      `ImeStateMachine::on_disabled()` (state → `Idle`) AND clears the
///      commits the model's marked composition (text → "こん", unmarked).
///
/// Two band-aid-immune observables:
///   - `runtime.ime_state() == ImeState::Idle` (the state machine reset), and
///   - `handle.text() == "こん"` with `composition_range() == None` (the
///     preedit committed, no ghost marked range).
///
/// **RED today:** `runtime.rs:3986-3996` only cancels drags on `FocusLost`;
/// it never consults the IME machine. The machine stays `Composing` and the
/// model keeps the ghost preedit "こん".
#[test]
fn p4_10_8_focus_loss_while_composing_resets_machine_and_commits_preedit() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // A single focusable TextField with an empty model.
        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let builder = text_field(model);
        let handle = builder.handle();
        let field = builder.build();

        let body = || WidgetApp::root(field);
        let mut app = WidgetApp::new_once(body);

        let viewport = Size {
            width: 320.0,
            height: 48.0,
        };
        let mut painter = MockPainter::default();
        // First draw lays out + assigns bounds so the centroid hit-test
        // resolves to the field.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_id = handle
            .widget_id()
            .expect("field must have a WidgetId after WidgetApp::new + draw");

        // Step 1 — production-path focus via a real click (no programmatic
        // focus call).
        let click = widget_centroid(&mut app, field_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Step 2 — drive an IME preedit "こん" (Japanese hiragana, 6 bytes
        // UTF-8). The state machine transitions Idle → Composing and the
        // runtime writes the marked preedit into the bound model.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "こん".into(),
                cursor: Some((0, 6)),
            },
        );

        // ── Preconditions (NOT the RED assertions — the test's premise).
        // If either of these ever stops holding, the witness is mis-set-up
        // and we want a loud failure that is distinguishable from the RED.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { .. }),
                "PRECONDITION: IME state machine must be Composing after a \
                 preedit was dispatched to the focused field; got {:?}. \
                 (Test premise broken, NOT the RED gap.)",
                runtime.ime_state()
            );
        }
        assert_eq!(
            handle.text(),
            "こん",
            "PRECONDITION: the dispatched preedit must be written into the \
             bound model as marked text before focus-loss; got {:?}. \
             (Test premise broken, NOT the RED gap.)",
            handle.text()
        );

        // Step 3 — the window loses focus mid-compose. winit's
        // Ime::Disabled and WindowEvent::Focused(false) both land here as a
        // production UiEvent::FocusLost (the §9.4 disable trigger).
        let _ = app.on_event(WindowId::MAIN, &UiEvent::FocusLost);

        // Drive a paint pass so any post-event flush completes.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── CANONICAL ASSERTION 1 — state machine reset to Idle ──────────
        // (RED until FocusLost → ImeStateMachine::on_disabled is wired.)
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert_eq!(
                runtime.ime_state(),
                ImeState::Idle,
                "P4.10.8 (ARCH §9.4): a focus-loss while composing MUST drive \
                 ImeStateMachine::on_disabled() and return the machine to \
                 Idle. At HEAD the UiEvent::FocusLost dispatch arm \
                 (runtime.rs:3986-3996) only cancels in-flight drags and \
                 never resets the IME state machine, so the machine stays \
                 Composing — RED until the migration wires FocusLost (and the \
                 discarded winit Ime::Disabled at event_translate.rs:333-344) \
                 to on_disabled(). Got {:?}.",
                runtime.ime_state()
            );
        }

        // ── CANONICAL ASSERTION 2 — the preedit is COMMITTED, not left marked
        // A window focus loss commits the in-flight composition, the same
        // outcome as an intra-window focus move (one helper on every
        // platform). The band-aid-immune half: a wiring that resets only the
        // state machine (assertion 1) but leaves "こん" MARKED in the model
        // still fails, because the marked composition range must be gone.
        assert_eq!(
            handle.text(),
            "こん",
            "P4.10.8 corollary: a window focus loss commits the in-flight \
             preedit into the field's text model. Got field text = {:?}.",
            handle.text()
        );
        assert_eq!(
            handle.composition_range(),
            None,
            "P4.10.8 corollary: the committed preedit is no longer marked \
             (no ghost preedit after the window loses focus)"
        );
    });
}
