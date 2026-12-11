//! PROPERTY / FUZZ witness — Card **G-focus-commit-reactive-publish** (P1).
//!
//! Drives random `text_field_bound(sig)` compositions through a real
//! focus-change / click-away / cancel transition and asserts ONE invariant:
//!
//!   * `prop_bound_signal_tracks_model_across_focus_commit` — after a
//!     compose-then-(Tab | Shift+Tab | programmatic-focus | click-away) COMMIT
//!     followed by a draw tick, the bound `Signal` equals the model text; and
//!     after a compose-then-CANCEL (window `FocusLost` | Cmd+Z undo-chord) the
//!     bound `Signal` equals the pre-composition text — which, since the cancel
//!     reverts the model, is likewise the model text. So the unified invariant
//!     is simply `sig.peek() == handle.text().with(str::to_owned)` after EVERY transition.
//!
//! Pre-fix this diverges the instant a focus-change / click-away commit lands:
//! `commit_ime_composition_for_widget` advances the model but never fires
//! `ime_commit_notify`, so the bound `Signal` stays frozen while the model
//! carries the committed preedit.
//!
//! Run the hardening pass at density:
//!   `PROPTEST_CASES=2048 cargo nextest run -p openapp-widgets \
//!      --features __test-support --test prop_focus_commit_bound_signal`
//!
//! ## AP#18
//! Reverting the `widget.ime_commit_notify()` call added to
//! `commit_ime_composition_for_widget` re-REDs the property at the first COMMIT
//! transition of any nonempty preedit (model advances, bound Signal frozen).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{App, ImeState, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{column, text_field, text_field_bound};
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::install_default_text_model_registry_factory();
    });
}

/// Adversarial preedit alphabet — the historical bug triggers plus empty.
const ALPHABET: &[&str] = &[
    "a",         // ASCII
    "日本",      // CJK word
    "こん",      // Hiragana
    "😀",        // astral emoji (UTF-16 surrogate pair)
    "👨‍👩‍👧",        // ZWJ family sequence
    "e\u{0301}", // combining acute accent
    "\u{0301}",  // a bare combining mark
    "مرحبا",     // Arabic (RTL)
    "",          // empty
];

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 160.0,
};

// ── Null painter ────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// The transition that blurs the composing field (drives a commit or cancel).
#[derive(Clone, Copy, Debug)]
enum Transition {
    Tab,
    ShiftTab,
    Programmatic,
    ClickAway,
    WindowFocusLost,
    UndoChord,
}

impl Transition {
    fn from_u8(n: u8) -> Self {
        match n % 6 {
            0 => Transition::Tab,
            1 => Transition::ShiftTab,
            2 => Transition::Programmatic,
            3 => Transition::ClickAway,
            4 => Transition::WindowFocusLost,
            _ => Transition::UndoChord,
        }
    }
}

fn centroid(app: &mut WidgetApp, id: WidgetId) -> Point {
    let runtime = app.runtime_mut(WindowId::MAIN).expect("MAIN runtime");
    let rect = runtime
        .bounds_for_test_support()
        .get(id)
        .expect("post-layout bounds");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// Mount A = `text_field_bound(sig)` + plain B, compose `preedit` into A, apply
/// `transition`, draw, and return `(bound_signal_value, model_text)`.
fn run_case(preedit: &str, transition: Transition) -> (String, String) {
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

    // Focus A, compose the preedit.
    let a_centroid = centroid(&mut app, a_id);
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
            preedit: preedit.to_string(),
            cursor: Some((0, preedit.len())),
        },
    );

    // Apply the transition.
    match transition {
        Transition::Tab => {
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
        Transition::ShiftTab => {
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
        Transition::Programmatic => {
            app.runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime")
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(b_id));
        }
        Transition::ClickAway => {
            let pos = centroid(&mut app, b_id);
            {
                let __w606_input_0 = &mut app;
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
        Transition::WindowFocusLost => {
            let _ = app.on_event(WindowId::MAIN, &UiEvent::FocusLost);
        }
        Transition::UndoChord => {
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

    // The machine must have settled either way (no dangling composition).
    let settled = matches!(
        app.runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .ime_state(),
        ImeState::Idle
    );
    assert!(
        settled,
        "[{transition:?}/{preedit:?}] machine must settle to Idle"
    );

    (sig.peek(), handle_a.text().with(str::to_owned))
}

fn transition_strategy() -> impl Strategy<Value = (usize, u8)> {
    (0usize..ALPHABET.len(), 0u8..6)
}

proptest! {
    /// After EVERY compose-then-transition (commit OR cancel) plus a draw tick,
    /// the bound `Signal` mirrors the model text.
    #[test]
    fn prop_bound_signal_tracks_model_across_focus_commit((idx, tr) in transition_strategy()) {
        let preedit = ALPHABET[idx];
        let transition = Transition::from_u8(tr);
        let (bound, model) = on_main(move || run_case(preedit, transition));
        prop_assert_eq!(
            &bound, &model,
            "the bound Signal ({bound:?}) diverged from the model ({model:?}) after a \
             {transition:?} transition of preedit {preedit:?}: a focus-change / click-away \
             commit must fire the reactive publish so the bound Signal tracks the committed \
             model text",
            bound = bound, model = model, transition = transition, preedit = preedit
        );
    }
}

// ── Pinned shrunk regression ──────────────────────────────────────────────
// The tightest witness the property shrinks to when the reactive publish is
// missing: a minimal compose→Tab-away commit of the astral emoji leaves the
// model at "😀" while the bound Signal stays "". Pinned so the case runs even
// at low PROPTEST_CASES.
#[test]
fn pinned_shrunk_tab_away_astral_tracks_bound_signal() {
    let (bound, model) = on_main(|| run_case("😀", Transition::Tab));
    assert_eq!(
        model, "😀",
        "pinned: the model committed the astral preedit"
    );
    assert_eq!(
        bound, "😀",
        "pinned: the bound Signal must track the model after a Tab-away commit"
    );
}
