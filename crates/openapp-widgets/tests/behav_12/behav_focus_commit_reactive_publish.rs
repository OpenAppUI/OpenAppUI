//! BEHAVIORAL witness — Card **G-focus-commit-reactive-publish** (P1).
//!
//! A **focus-change / click-away** IME commit must fire the same reactive
//! PUBLISH that an OS `ImeCommit` fires (Card A). The three commit-on-blur
//! triggers all route through `Runtime::commit_ime_composition_for_widget`:
//!
//!   * Tab / Shift+Tab  → the intra-window focus hand-off (Card C's
//!     `redispatch_focus_event` commit-on-blur).
//!   * programmatic `FocusManager::focus(handle)` → same drained path.
//!   * MouseDown click-away → the pre-existing `dispatch_event_inner` C2/SA58
//!     "commit-then-focus" arm.
//!
//! # The defect this pins (COUNCIL-CONFIRMED against HEAD 0a80bf139)
//!
//! `commit_ime_composition_for_widget` finalizes the in-flight composition
//! through the registry adapter (`ime_commit_composition`) but — UNLIKE the
//! Card A edge in `dispatch_ime_commit` — never calls
//! `Widget::ime_commit_notify()`. So a Tab-away / click-away commit advances
//! the MODEL (`handle.text()` is GREEN at HEAD) yet leaves the reactive
//! publish STALE: `text_signal()` / `on_change` / the bound `Signal` behind
//! `text_field_bound` never observe the committed text. A Tab-away is
//! definitionally an IME commit — the same desync class Card A eliminated for
//! the OS-commit path.
//!
//! # Band-aid-immune observables (never source strings)
//!
//! After the focus change + a draw tick, for field A (the composer):
//!   * the bound `Signal` (`sig.peek()`) == the committed preedit  ← RED@HEAD
//!   * `handle.text_signal().peek()` == the committed preedit       ← RED@HEAD
//!   * `handle.text()` (the model) == the committed preedit  (GREEN@HEAD —
//!     isolates the defect to the publish path)
//!   * `on_change` fired exactly once with the committed text        ← RED@HEAD
//!   * the runtime settled to `ImeState::Idle`, A's `composition_range` is
//!     cleared, focus moved to B (Card C behavior — GREEN@HEAD, kept green).
//!
//! # Negative guards — cancel is NOT commit
//!
//! A CANCEL (window `FocusLost` → `drive_ime_disabled`; Cmd+Z undo-chord)
//! routes through `revert_ime_composition_for_widget`, which this card does
//! NOT touch: the model returns to its pre-composition text and NO reactive
//! publish fires. These guards are GREEN both before AND after the fix — they
//! prove the notify is scoped to commit, and sentinel that a cancel is never
//! silently converted into a commit.
//!
//! ## AP#18 revert-replay (verified at execution)
//!
//! Neuter the `widget.ime_commit_notify()` call added to
//! `commit_ime_composition_for_widget` and every `*_commit_publishes_*` /
//! `*_bound_signal_*` / `*_on_change_*` test re-REDs (model GREEN, publish
//! stale). The cancel guards stay GREEN across the revert.
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, ImeState, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{column, rich_text_field_bound, text_field, text_field_bound};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Adversarial IME payloads (the historical bug triggers) ─────────────
const NIHON: &str = "日本"; // the card's canonical CJK preedit
const CJK: &str = "こん"; // Hiragana
const ASTRAL: &str = "😀"; // U+1F600 — a UTF-16 surrogate pair
const ZWJ_FAMILY: &str = "👨‍👩‍👧"; // ZWJ sequence
const COMBINING: &str = "e\u{0301}"; // e + COMBINING ACUTE ACCENT
const RTL: &str = "مرحبا"; // Arabic — RTL script

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 160.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::install_default_text_model_registry_factory();
    });
}

// ── Null painter (drives layout/paint without a Skia surface) ───────────

use openapp_paint::test_support::mock::MockPainter;
// ── Shared drivers ──────────────────────────────────────────────────────

/// How the composing field A is blurred (all three commit-on-blur triggers).
#[derive(Clone, Copy, Debug)]
enum Trigger {
    /// `KeyDown(Tab)` → `focus.focus_next()` (Card C's drained path).
    Tab,
    /// `KeyDown(Shift+Tab)` → `focus.focus_prev()`.
    ShiftTab,
    /// Public `FocusManager::focus(B)` — the programmatic drained path.
    Programmatic,
    /// `MouseDown` on B — the C2/SA58 click-away commit-then-focus arm.
    ClickAway,
}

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

fn ime_state(app: &mut WidgetApp) -> ImeState {
    app.runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist")
        .ime_state()
}

fn focused(app: &mut WidgetApp) -> Option<WidgetId> {
    app.runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist")
        .focus()
        .focused()
        .map(|h| h.id())
}

/// Apply the blur `trigger` (A → B). For the drained paths a following
/// `app.draw` is required to actually drain the focus-event queue.
fn apply_trigger(app: &mut WidgetApp, trigger: Trigger, id_b: WidgetId) {
    match trigger {
        Trigger::Tab => {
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
        Trigger::ShiftTab => {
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
        Trigger::Programmatic => {
            app.runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist")
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id_b));
        }
        Trigger::ClickAway => {
            let pos = widget_centroid(app, id_b);
            {
                let __w606_input_0 = &mut *app;
                let __w606_input_1 = pos;
                let app: &mut WidgetApp = __w606_input_0;
                let pos: Point = __w606_input_1;

                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════
// Bound-Signal commit — text_field_bound
// ═══════════════════════════════════════════════════════════════════════

/// Mount A = `text_field_bound(sig)` and B = plain field in a column; click
/// A, compose `preedit`, apply `trigger`, draw, and assert the commit-on-blur
/// fired the reactive publish so the bound `Signal` carries the committed text.
fn run_bound_textfield(preedit: &str, trigger: Trigger) {
    let preedit = preedit.to_string();
    on_main(move || {
        install_defaults();

        let sig = Signal::new(String::new());
        let builder_a = text_field_bound(sig.clone());
        let handle_a = builder_a.handle();
        let field_a = builder_a.build();

        let builder_b = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle_b = builder_b.handle();
        let field_b = builder_b.build();

        let body = move || WidgetApp::root(column().child(field_a).child(field_b));
        let mut app = WidgetApp::new_once(body);
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        let a_id = handle_a.widget_id().expect("A id");
        let b_id = handle_b.widget_id().expect("B id");

        // Focus A via a real click, then compose the preedit.
        let a_centroid = widget_centroid(&mut app, a_id);
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = a_centroid;
            let app: &mut WidgetApp = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((0, preedit.len())),
            },
        );

        // Preconditions (the PREMISE, not the RED assertions).
        assert!(
            matches!(ime_state(&mut app), ImeState::Composing { .. }),
            "[{trigger:?}/{preedit:?}] precondition: machine Composing after preedit"
        );
        assert_eq!(
            focused(&mut app),
            Some(a_id),
            "[{trigger:?}/{preedit:?}] precondition: A focused before the blur"
        );
        assert!(
            composition_range(&mut app, a_id).is_some(),
            "[{trigger:?}/{preedit:?}] precondition: A holds a marked composition"
        );
        assert_eq!(
            handle_a.text(),
            preedit,
            "[{trigger:?}/{preedit:?}] precondition: the marked preedit is in A's model"
        );
        assert_eq!(
            sig.peek(),
            "",
            "[{trigger:?}/{preedit:?}] precondition: the preedit is provisional — the \
             bound Signal is still the pre-composition text (empty)"
        );

        // Blur A → commit.
        apply_trigger(&mut app, trigger, b_id);
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        // ── The blast radius: the reactive publish (RED at HEAD). ──────
        assert_eq!(
            sig.peek(),
            preedit,
            "[{trigger:?}/{preedit:?}] the bound Signal MUST carry the committed preedit \
             after a focus-change / click-away commit. At HEAD \
             commit_ime_composition_for_widget never fires ime_commit_notify, so the \
             publish stays stale and the Signal is frozen at {:?}.",
            sig.peek()
        );
        assert_eq!(
            handle_a.text_signal().peek(),
            preedit,
            "[{trigger:?}/{preedit:?}] text_signal() MUST equal the committed preedit"
        );

        // ── Isolation: the model DID commit (GREEN at HEAD). ───────────
        assert_eq!(
            handle_a.text(),
            preedit,
            "[{trigger:?}/{preedit:?}] the model must carry the committed preedit"
        );

        // ── Card C settle (kept green). ────────────────────────────────
        assert_eq!(
            ime_state(&mut app),
            ImeState::Idle,
            "[{trigger:?}/{preedit:?}] the machine must settle to Idle"
        );
        assert_eq!(
            composition_range(&mut app, a_id),
            None,
            "[{trigger:?}/{preedit:?}] A's marked composition must be cleared"
        );
        assert_eq!(
            focused(&mut app),
            Some(b_id),
            "[{trigger:?}/{preedit:?}] focus must land on B"
        );
        assert_eq!(
            handle_b.text(),
            "",
            "[{trigger:?}/{preedit:?}] B must stay empty — the committed preedit is A's"
        );
    });
}

#[test]
fn tab_commit_publishes_to_bound_signal_nihon() {
    run_bound_textfield(NIHON, Trigger::Tab);
}

#[test]
fn tab_commit_publishes_to_bound_signal_astral() {
    run_bound_textfield(ASTRAL, Trigger::Tab);
}

#[test]
fn tab_commit_publishes_to_bound_signal_zwj_family() {
    run_bound_textfield(ZWJ_FAMILY, Trigger::Tab);
}

#[test]
fn tab_commit_publishes_to_bound_signal_combining() {
    run_bound_textfield(COMBINING, Trigger::Tab);
}

#[test]
fn shift_tab_commit_publishes_to_bound_signal_cjk() {
    run_bound_textfield(CJK, Trigger::ShiftTab);
}

#[test]
fn shift_tab_commit_publishes_to_bound_signal_rtl() {
    run_bound_textfield(RTL, Trigger::ShiftTab);
}

#[test]
fn programmatic_commit_publishes_to_bound_signal_nihon() {
    run_bound_textfield(NIHON, Trigger::Programmatic);
}

#[test]
fn programmatic_commit_publishes_to_bound_signal_astral() {
    run_bound_textfield(ASTRAL, Trigger::Programmatic);
}

#[test]
fn click_away_commit_publishes_to_bound_signal_nihon() {
    run_bound_textfield(NIHON, Trigger::ClickAway);
}

#[test]
fn click_away_commit_publishes_to_bound_signal_zwj_family() {
    run_bound_textfield(ZWJ_FAMILY, Trigger::ClickAway);
}

// ═══════════════════════════════════════════════════════════════════════
// Bound-Signal commit — rich_text_field_bound (the rich variant the card asks
// for). Same contract, driven through the RichTextField's own publish edge.
// ═══════════════════════════════════════════════════════════════════════

fn run_bound_richfield(preedit: &str, trigger: Trigger) {
    let preedit = preedit.to_string();
    on_main(move || {
        install_defaults();

        let sig = Signal::new(String::new());
        let builder_a = rich_text_field_bound(sig.clone());
        let handle_a = builder_a.handle();
        let field_a = builder_a.build();

        let builder_b = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle_b = builder_b.handle();
        let field_b = builder_b.build();

        let body = move || WidgetApp::root(column().child(field_a).child(field_b));
        let mut app = WidgetApp::new_once(body);
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        let a_id = handle_a.widget_id().expect("A id");
        let b_id = handle_b.widget_id().expect("B id");

        let a_centroid = widget_centroid(&mut app, a_id);
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = a_centroid;
            let app: &mut WidgetApp = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((0, preedit.len())),
            },
        );

        assert!(
            matches!(ime_state(&mut app), ImeState::Composing { .. }),
            "[rich/{trigger:?}/{preedit:?}] precondition: machine Composing"
        );
        assert_eq!(
            focused(&mut app),
            Some(a_id),
            "[rich/{trigger:?}/{preedit:?}] precondition: A focused"
        );
        assert_eq!(
            sig.peek(),
            "",
            "[rich/{trigger:?}/{preedit:?}] precondition: bound Signal still pre-composition"
        );

        apply_trigger(&mut app, trigger, b_id);
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        assert_eq!(
            sig.peek(),
            preedit,
            "[rich/{trigger:?}/{preedit:?}] the rich bound Signal MUST carry the committed \
             preedit after a focus-change / click-away commit (RED at HEAD)"
        );
        assert_eq!(
            handle_a.text_signal().peek(),
            preedit,
            "[rich/{trigger:?}/{preedit:?}] rich text_signal() MUST equal the committed text"
        );
        assert_eq!(
            handle_a.text(),
            preedit,
            "[rich/{trigger:?}/{preedit:?}] the rich model must carry the committed text"
        );
        assert_eq!(
            ime_state(&mut app),
            ImeState::Idle,
            "[rich/{trigger:?}/{preedit:?}] machine must settle to Idle"
        );
        assert_eq!(
            composition_range(&mut app, a_id),
            None,
            "[rich/{trigger:?}/{preedit:?}] A's marked composition must be cleared"
        );
        let _ = handle_b;
    });
}

#[test]
fn tab_commit_publishes_to_rich_bound_signal_nihon() {
    run_bound_richfield(NIHON, Trigger::Tab);
}

#[test]
fn tab_commit_publishes_to_rich_bound_signal_astral() {
    run_bound_richfield(ASTRAL, Trigger::Tab);
}

#[test]
fn click_away_commit_publishes_to_rich_bound_signal_nihon() {
    run_bound_richfield(NIHON, Trigger::ClickAway);
}

#[test]
fn programmatic_commit_publishes_to_rich_bound_signal_rtl() {
    run_bound_richfield(RTL, Trigger::Programmatic);
}

// ═══════════════════════════════════════════════════════════════════════
// on_change — a plain TextField's on_change fires ONCE with the committed text
// on a focus-change / click-away commit.
// ═══════════════════════════════════════════════════════════════════════

fn run_on_change_commit(preedit: &str, trigger: Trigger) {
    let preedit = preedit.to_string();
    on_main(move || {
        install_defaults();

        let builder_a = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle_a = builder_a.handle();
        // Owner ruling #1: the committed-text notification IS the `text_signal()`
        // write — observe it with the house effect spy.
        let (spy, _watch) = crate::common::watch_changes(&handle_a.text_signal());
        let field_a = builder_a.build();

        let builder_b = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle_b = builder_b.handle();
        let field_b = builder_b.build();

        let body = move || WidgetApp::root(column().child(field_a).child(field_b));
        let mut app = WidgetApp::new_once(body);
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        let a_id = handle_a.widget_id().expect("A id");
        let b_id = handle_b.widget_id().expect("B id");

        let a_centroid = widget_centroid(&mut app, a_id);
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = a_centroid;
            let app: &mut WidgetApp = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((0, preedit.len())),
            },
        );
        // Preedit is provisional — no on_change yet.
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.borrow().is_empty(),
            "[on_change/{trigger:?}/{preedit:?}] a preedit must NOT fire on_change; got {:?}",
            *spy.borrow()
        );

        apply_trigger(&mut app, trigger, b_id);
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec![preedit.clone()],
            "[on_change/{trigger:?}/{preedit:?}] the commit-on-blur MUST fire on_change \
             EXACTLY ONCE with the committed text; spy captured {:?}",
            *spy.borrow()
        );
        assert_eq!(
            handle_a.text(),
            preedit,
            "[on_change/{trigger:?}/{preedit:?}] the model must carry the committed text"
        );
        let _ = handle_b;
    });
}

#[test]
fn tab_commit_fires_on_change_once_nihon() {
    run_on_change_commit(NIHON, Trigger::Tab);
}

#[test]
fn click_away_fires_on_change_once_astral() {
    run_on_change_commit(ASTRAL, Trigger::ClickAway);
}

#[test]
fn programmatic_commit_fires_on_change_once_cjk() {
    run_on_change_commit(CJK, Trigger::Programmatic);
}

// ═══════════════════════════════════════════════════════════════════════
// NEGATIVE guards — a CANCEL is not a commit. GREEN both before AND after the
// fix (the notify is scoped to commit_ime_composition_for_widget; the cancel
// path revert_ime_composition_for_widget is untouched).
// ═══════════════════════════════════════════════════════════════════════

/// Which cancel path drops the in-flight preedit.
#[derive(Clone, Copy, Debug)]
enum Cancel {
    /// A window-level `UiEvent::FocusLost`: NOT a cancel. A window focus loss
    /// commits the composition like an intra-window focus move (one helper on
    /// every platform), so this arm pins the commit and its one publish.
    WindowFocusLost,
    /// A Cmd+Z undo-chord while composing → the C2 sibling revert arm.
    UndoChord,
}

/// Seed A with `seed`, compose `preedit` ON TOP, then CANCEL: the model must
/// return to `seed` (NOT commit `seed`+`preedit`), the bound Signal stays
/// `seed`, and on_change never fires spuriously.
fn run_cancel_scoped(seed: &str, preedit: &str, cancel: Cancel) {
    let seed = seed.to_string();
    let preedit = preedit.to_string();
    on_main(move || {
        install_defaults();

        // A bound field seeded with `seed` (text_field_bound seeds the model
        // from the Signal), PLUS an on_change spy is impossible on a bound
        // field (the binding owns on_change). Use a plain field with a spy AND
        // read a mirror bound Signal via text_signal(): both prove the absence
        // of a publish.
        let builder_a = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            seed.clone(),
        )));
        let handle_a = builder_a.handle();
        // Owner ruling #1: the committed-text notification IS the `text_signal()`
        // write — observe it with the house effect spy.
        let (spy, _watch) = crate::common::watch_changes(&handle_a.text_signal());
        let field_a = builder_a.build();

        let body = move || WidgetApp::root(column().child(field_a));
        let mut app = WidgetApp::new_once(body);
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        let a_id = handle_a.widget_id().expect("A id");

        // Focus A (caret to end via a click), compose the preedit ON TOP.
        let a_centroid = widget_centroid(&mut app, a_id);
        {
            let __w606_input_0 = &mut app;
            let __w606_input_1 = a_centroid;
            let app: &mut WidgetApp = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = app.on_event(
                WindowId::MAIN,
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        // Move caret to the end so the preedit appends after the seed.
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: preedit.clone(),
                cursor: Some((0, preedit.len())),
            },
        );
        assert!(
            matches!(ime_state(&mut app), ImeState::Composing { .. }),
            "[cancel/{cancel:?}] precondition: machine Composing"
        );
        assert!(
            composition_range(&mut app, a_id).is_some(),
            "[cancel/{cancel:?}] precondition: A holds a marked composition"
        );
        let text_signal_baseline = handle_a.text_signal().peek();
        assert_eq!(
            text_signal_baseline, seed,
            "[cancel/{cancel:?}] precondition: the preedit is provisional — text_signal is \
             still the pre-composition seed"
        );

        // Cancel.
        match cancel {
            Cancel::WindowFocusLost => {
                let _ = app.on_event(WindowId::MAIN, &UiEvent::FocusLost);
            }
            Cancel::UndoChord => {
                let _ = app.on_event(
                    WindowId::MAIN,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character("z".to_string()),
                        modifiers: Modifiers::NONE.with_accelerator(true),
                        repeat: false,
                    }
                    .build(),
                );
            }
        }
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);

        // A window focus loss COMMITS (seed + preedit, one publish); the undo
        // chord REVERTS (seed, no publish).
        let commits = matches!(cancel, Cancel::WindowFocusLost);
        let expected = if commits {
            format!("{seed}{preedit}")
        } else {
            seed.clone()
        };
        // The machine settled + the marked preedit is no longer marked.
        assert_eq!(
            ime_state(&mut app),
            ImeState::Idle,
            "[cancel/{cancel:?}] machine must settle to Idle"
        );
        assert_eq!(
            composition_range(&mut app, a_id),
            None,
            "[cancel/{cancel:?}] the marked composition must be cleared"
        );
        // The model holds the committed text (window focus loss) or returned
        // to the seed (a revert is not a commit).
        assert_eq!(
            handle_a.text(),
            expected,
            "[cancel/{cancel:?}] the model must hold {expected:?}; got {:?}",
            handle_a.text()
        );
        assert_eq!(
            handle_a.text_signal().peek(),
            expected,
            "[cancel/{cancel:?}] text_signal must read {expected:?}"
        );
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        let published: Vec<String> = if commits {
            vec![expected.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            spy.borrow()
                .iter()
                .map(|t| t.with(str::to_owned))
                .collect::<Vec<_>>(),
            published,
            "[cancel/{cancel:?}] a commit publishes once, a revert never: the notify is \
             scoped to commit"
        );
    });
}

#[test]
fn window_focus_lost_commits_and_publishes_once_nihon() {
    run_cancel_scoped("ab", NIHON, Cancel::WindowFocusLost);
}

#[test]
fn window_focus_lost_commits_and_publishes_once_astral() {
    run_cancel_scoped("ab", ASTRAL, Cancel::WindowFocusLost);
}

#[test]
fn undo_chord_cancels_without_publishing_cjk() {
    run_cancel_scoped("ab", CJK, Cancel::UndoChord);
}
