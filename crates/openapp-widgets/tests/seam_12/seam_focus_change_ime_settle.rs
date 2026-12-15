//! **Card C-focus-change-ime-settle (P1) — Tab / Shift+Tab / programmatic
//! intra-window focus change mid-composition must commit the in-flight
//! preedit AND reset the per-runtime `ImeStateMachine` to `Idle`.**
//!
//! # The defect this seam pins
//!
//! `Runtime::drive_ime_disabled` (the hook that settles the per-runtime
//! `ImeStateMachine` + reverts an in-flight preedit on focus loss) is wired
//! ONLY into the `dispatch_event_inner` `UiEvent::FocusLost` arm — a WINDOW
//! focus loss. An INTRA-window focus hand-off (Tab → `focus.focus_next()`,
//! Shift+Tab → `focus.focus_prev()`, or a programmatic `focus.focus(handle)`)
//! enqueues its `FocusLost`/`FocusGained` onto the `FocusManager`'s pending
//! queue, which is drained via `dispatch::dispatch` — bypassing
//! `dispatch_event_inner` and therefore `drive_ime_disabled`. Result: after
//! Tab-ing away from a composing field, the `ImeStateMachine` is stuck
//! `Composing` and the blurred field retains a marked `composition_range`
//! that never settles.
//!
//! # The contract (matches the MouseDown click-away arm)
//!
//! The `MouseDown` click-away arm (`runtime.rs` C2 / SA58) already COMMITS
//! an in-flight preedit into the blurred field and resets the machine to
//! `Idle` ("commit-then-focus", macOS-native). A Tab / programmatic focus
//! hand-off must do the same. This test drives that contract for BOTH Tab
//! arms and the programmatic path, across adversarial preedits (CJK, astral
//! emoji / surrogate pairs, ZWJ sequences, combining marks, RTL).
//!
//! # Band-aid-immune observables (never source strings)
//!
//! After the focus change + a paint pass:
//!   * `runtime.ime_state()` == `ImeState::Idle` (the machine settled).
//!   * A's registry `ime_composition_range(token)` == `None` (the marked
//!     preedit was finalized, not left dangling).
//!   * A's model text == the preedit (COMMIT, not cancel — distinguishes
//!     this card's commit-on-blur from a revert; a cancel would leave A "").
//!   * focus moved to B.
//!
//! # No-shortcut discipline
//!
//! Production-path events only: a real `MouseDown`/`MouseUp` to focus A, a
//! real `ImeComposition` to enter `Composing`, then a real `KeyDown(Tab)` /
//! `KeyDown(Shift+Tab)` — or, for the programmatic arm, the public
//! `FocusManager::focus(handle)` the framework's own focus-by-id callers
//! use. No programmatic IME-state mutation. Harness mirrors
//! `seam_gate_4_ime_disable_on_focus_loss.rs`.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, ImeState, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{column, text_field};

// ── Singleton main-thread worker (winit/AppKit thread affinity) ─────────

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

/// Read field `id`'s registry composition range (the marked-preedit span the
/// commit/revert helpers finalize). `None` == no in-flight composition.
fn composition_range(app: &mut WidgetApp, id: WidgetId) -> Option<std::ops::Range<usize>> {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let arena = runtime.arena();
    let token = arena
        .ime_text_model_for(id)
        .expect("the composing field must own a registered IME text-model token");
    arena.text_registry().ime_composition_range(token)
}

/// How the intra-window focus change from A → B is driven.
#[derive(Clone, Copy, Debug)]
enum Change {
    /// `KeyDown(Tab)` → the runtime's `focus.focus_next()` arm.
    Tab,
    /// `KeyDown(Shift+Tab)` → the runtime's `focus.focus_prev()` arm.
    ShiftTab,
    /// Public `FocusManager::focus(handle_b)` — the programmatic path a
    /// framework focus-by-id caller uses (no keyboard event at all).
    Programmatic,
}

/// Drive the full scenario for `preedit` under focus-change `change`, and
/// assert the commit-then-focus + machine-reset contract.
///
/// Scenario (all production-path):
///   1. Two focusable `TextField`s A, B stacked in a `column`.
///   2. Click A (production focus).
///   3. `ImeComposition(preedit)` → machine `Composing`, A holds the marked
///      preedit (precondition asserted).
///   4. Focus change A → B (Tab / Shift+Tab / programmatic `focus(B)`).
///   5. A paint pass drains the focus-event queue.
///
/// Asserts (RED at HEAD — the intra-window focus hand-off never settles the
/// machine): machine `Idle`, A's `composition_range` `None`, A committed the
/// preedit, B focused.
fn run_settle_scenario(preedit: &str, change: Change) {
    let preedit = preedit.to_string();
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();

        // Two TextFields A, B, each with its own EditHistory<openapp_text::GapBuffer>.
        let model_a = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_a = text_field(model_a);
        let handle_a = builder_a.handle();
        let field_a = builder_a.build();

        let model_b = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_b = text_field(model_b);
        let handle_b = builder_b.handle();
        let field_b = builder_b.build();

        // Stack them in a column so they occupy disjoint vertical regions;
        // ring order (DFS pre-order) is [A, B]. `focus_next` from A → B,
        // `focus_prev` from A wraps to the last entry = B, and a programmatic
        // `focus(B)` → B — every arm lands on B.
        let body = move || WidgetApp::root(column().child(field_a).child(field_b));

        let mut app = WidgetApp::new_once(body);
        let viewport = Size {
            width: 320.0,
            height: 160.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_a_id = handle_a
            .widget_id()
            .expect("field A must have a WidgetId after WidgetApp::new + draw");
        let field_b_id = handle_b
            .widget_id()
            .expect("field B must have a WidgetId after WidgetApp::new + draw");

        // ── Step 1 — production focus on A via a real click. ─────────────
        let click = widget_centroid(&mut app, field_a_id);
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

        // ── Step 2 — drive the IME preedit into A → machine Composing. ───
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((0, preedit.len())),
            },
        );

        // ── Preconditions (the test's PREMISE, not the RED assertions). ──
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            assert!(
                matches!(runtime.ime_state(), ImeState::Composing { .. }),
                "[{change:?}/{preedit:?}] precondition: machine must be Composing after \
                 a preedit is dispatched to focused A; got {:?}",
                runtime.ime_state()
            );
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(field_a_id),
                "[{change:?}/{preedit:?}] precondition: A must be focused before the change"
            );
        }
        assert!(
            composition_range(&mut app, field_a_id).is_some(),
            "[{change:?}/{preedit:?}] precondition: A must hold a marked composition_range \
             after the preedit"
        );
        assert_eq!(
            handle_a.text(),
            preedit,
            "[{change:?}/{preedit:?}] precondition: the marked preedit is present in A's model"
        );

        // ── Step 3 — intra-window focus change A → B. ────────────────────
        match change {
            Change::Tab => {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Tab,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            }
            Change::ShiftTab => {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Tab,
                        modifiers: Modifiers::NONE.with_shift(true),
                        repeat: false,
                    }
                    .build(),
                );
            }
            Change::Programmatic => {
                let runtime = app
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime must exist");
                runtime
                    .focus_mut()
                    .focus(WidgetHandle::<dyn Widget>::from_id(field_b_id));
            }
        }

        // Drive a paint pass so the focus-event queue drains + any post-event
        // flush completes.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // ── CANONICAL ASSERTIONS (RED until the intra-window focus hand-off
        //    drives the same commit-on-blur the click-away arm uses). ──────
        let ime_state = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist")
            .ime_state();
        assert_eq!(
            ime_state,
            ImeState::Idle,
            "[{change:?}/{preedit:?}] SETTLE: an intra-window focus change while composing \
             MUST reset the ImeStateMachine to Idle. At HEAD the Tab / programmatic focus \
             hand-off enqueues FocusLost/FocusGained that drain via dispatch::dispatch — \
             bypassing dispatch_event_inner + drive_ime_disabled — so the machine stays \
             Composing. Got {ime_state:?}."
        );

        assert_eq!(
            composition_range(&mut app, field_a_id),
            None,
            "[{change:?}/{preedit:?}] SETTLE: A's marked composition_range MUST be cleared \
             after the focus change (the preedit is finalized, not left dangling). At HEAD \
             it stays Some — a stranded composition on the blurred field."
        );

        assert_eq!(
            handle_a.text(),
            preedit,
            "[{change:?}/{preedit:?}] COMMIT-then-focus: A's model MUST retain the committed \
             preedit (macOS-native commit, matching the MouseDown click-away arm). Got {:?}.",
            handle_a.text()
        );

        let focused = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist")
            .focus()
            .focused()
            .map(|h| h.id());
        assert_eq!(
            focused,
            Some(field_b_id),
            "[{change:?}/{preedit:?}] the focus change MUST land on B. Got {focused:?}."
        );

        assert_eq!(
            handle_b.text(),
            "",
            "[{change:?}/{preedit:?}] B must stay empty — the committed preedit belongs to A, \
             the blurred field; the focus change does not route it into B. Got {:?}.",
            handle_b.text()
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// Tab arm — adversarial-input matrix
// ══════════════════════════════════════════════════════════════════════════

/// CJK (Japanese hiragana, 6 bytes UTF-8) — the canonical IME shape.
#[test]
fn tab_commits_ime_cjk() {
    run_settle_scenario("こん", Change::Tab);
}

/// Astral emoji (U+1F600, a surrogate pair in UTF-16 — the historical
/// UTF-16-vs-byte index bug trigger).
#[test]
fn tab_commits_ime_astral_emoji() {
    run_settle_scenario("😀", Change::Tab);
}

/// ZWJ sequence (family emoji — multiple codepoints joined by U+200D).
#[test]
fn tab_commits_ime_zwj_family() {
    run_settle_scenario("👨‍👩‍👧", Change::Tab);
}

/// Combining mark (base 'e' + U+0301 combining acute accent).
#[test]
fn tab_commits_ime_combining_mark() {
    run_settle_scenario("e\u{0301}", Change::Tab);
}

/// RTL script (Arabic) mid-composition.
#[test]
fn tab_commits_ime_rtl_arabic() {
    run_settle_scenario("مرحبا", Change::Tab);
}

// ══════════════════════════════════════════════════════════════════════════
// Shift+Tab arm parity
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn shift_tab_commits_ime_astral_emoji() {
    run_settle_scenario("😀", Change::ShiftTab);
}

#[test]
fn shift_tab_commits_ime_cjk() {
    run_settle_scenario("こん", Change::ShiftTab);
}

// ══════════════════════════════════════════════════════════════════════════
// Programmatic focus(B) — the pure-drain path (no keyboard event)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn programmatic_focus_commits_ime_zwj_family() {
    run_settle_scenario("👨‍👩‍👧", Change::Programmatic);
}

#[test]
fn programmatic_focus_commits_ime_cjk() {
    run_settle_scenario("こん", Change::Programmatic);
}

#[test]
fn programmatic_focus_commits_ime_combining_mark() {
    run_settle_scenario("e\u{0301}", Change::Programmatic);
}

// ══════════════════════════════════════════════════════════════════════════
// Ownership-gated settle — a burst of focus hand-offs between two frames drains
// several FocusLost events in ONE batch. The settle must fire for exactly the
// FocusLost that blurs the COMPOSING field, never a co-drained non-composer's
// (which would reset the machine + strand the composer's marked range).
// ══════════════════════════════════════════════════════════════════════════

/// **A non-composer's `FocusLost` drained AHEAD of the composer's — the exact
/// ordering the ownership guard protects.**
///
/// Sequence, all WITHOUT an intervening paint so the whole focus queue drains
/// in ONE batch:
///   1. Click A (focus=A, non-composer). Enqueues `Gained(A)`.
///   2. Programmatic `focus(B)` → `Lost(A)` + `Gained(B)`, focus=B.
///   3. `ImeComposition("😀")` → B composes (machine `Composing`, B owns the
///      marked range). `on_event` does NOT drain focus events, so the queue
///      still holds `Lost(A)` ahead of B's yet-to-come `Lost`.
///   4. Programmatic `focus(C)` → `Lost(B)` + `Gained(C)`, focus=C.
///   5. `draw` drains `[Gained(A), Lost(A), Gained(B), Lost(B), Gained(C)]`.
///
/// The FIRST `FocusLost` in the batch is A's — a NON-composer — while the
/// machine is `Composing` for B. WITHOUT the ownership guard, `Lost(A)` would
/// reset the machine (`on_disabled()`) and commit A (a no-op), stranding B's
/// still-marked composition (B's `composition_range` stays `Some`, machine
/// `Idle` — desync). The guard keys the settle on token OWNERSHIP, so `Lost(A)`
/// is inert and only B's `Lost` settles B.
#[test]
fn non_composer_focus_lost_ahead_of_composer_does_not_strand_composition() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model_a = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_a = text_field(model_a);
        let handle_a = builder_a.handle();
        let field_a = builder_a.build();

        let model_b = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_b = text_field(model_b);
        let handle_b = builder_b.handle();
        let field_b = builder_b.build();

        let model_c = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_c = text_field(model_c);
        let handle_c = builder_c.handle();
        let field_c = builder_c.build();

        let body = move || WidgetApp::root(column().child(field_a).child(field_b).child(field_c));
        let mut app = WidgetApp::new_once(body);
        let viewport = Size {
            width: 320.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let a_id = handle_a.widget_id().expect("A id");
        let b_id = handle_b.widget_id().expect("B id");
        let c_id = handle_c.widget_id().expect("C id");

        // 1. Click A (non-composer). NO draw — Gained(A) stays queued.
        let click = widget_centroid(&mut app, a_id);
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

        // 2. Programmatic focus(B) — enqueues Lost(A) + Gained(B), focus=B.
        // 3. Compose into B (the composer). on_event does not drain focus.
        // 4. Programmatic focus(C) — enqueues Lost(B) + Gained(C), focus=C.
        app.runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(b_id));
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "😀".into(),
                cursor: Some((0, "😀".len())),
            },
        );
        assert!(
            composition_range(&mut app, b_id).is_some(),
            "precondition: B (the focused composer) holds the marked composition"
        );
        app.runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(c_id));

        // 5. ONE paint pass drains [Gained(A), Lost(A), Gained(B), Lost(B), Gained(C)].
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // B's composition must have SETTLED (not been stranded by Lost(A)).
        assert_eq!(
            composition_range(&mut app, b_id),
            None,
            "guard: B's marked composition MUST be finalized by ITS FocusLost — not stranded \
             by the non-composer A's FocusLost resetting the machine ahead of it"
        );
        let ime_state = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .ime_state();
        assert_eq!(
            ime_state,
            ImeState::Idle,
            "guard: machine Idle after B's composition settled"
        );
        assert_eq!(handle_b.text(), "😀", "guard: B committed its own preedit");
        assert_eq!(
            handle_a.text(),
            "",
            "guard: A (non-composer) never received a committed preedit"
        );
        assert_eq!(handle_c.text(), "", "guard: C stays empty");
        let focused = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .focus()
            .focused()
            .map(|h| h.id());
        assert_eq!(
            focused,
            Some(c_id),
            "guard: focus lands on the final target C"
        );
    });
}
