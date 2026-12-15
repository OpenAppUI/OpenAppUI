//! Card **CB-combobox-embed-textfield** (P1) — behavioral keyboard + IME witnesses.
//!
//! The bug: `Combobox` (and `FontPicker`, built on it) back their input with a
//! bare `Signal<String>` and NO focusable, token-owning `TextField`. The combobox
//! never overrides `is_focusable`, never `register_ime` / `register_text_model`,
//! and its dropdown body carries no focusable descendant — so a click that opens
//! the dropdown focuses nothing that owns a model. The runtime IME pre-dispatch
//! arm resolves the FOCUSED widget's registered `TextModel` and mutates only THAT
//! model; the focused-widget three-phase walk delivers `TextInput` to the focused
//! widget's own edit path. With no focusable field, a typed character reaches no
//! model and a composed/committed CJK candidate is dropped: type-to-filter is DEAD
//! in production (keyboard AND IME).
//!
//! These witnesses drive a REAL open + type / IME sequence through
//! `HeadlessHarness::dispatch_event` (the production runtime) against a mounted
//! combobox, and assert the genuine downstream observable: the combobox's bound
//! `text` model + the substring-filter predicate it narrows the option pool with.
//! They read the caller-owned `text` Signal value (the query the combobox filters
//! against), never a source string / trace / return-value proxy.
//!
//! RED at HEAD: opening the dropdown mounts a FIELDLESS list body with no focusable
//! descendant, so a typed / committed character reaches no model and the bound
//! `text` stays empty. GREEN after the combobox embeds an auto-focused
//! `TextField<EditHistory<openapp_text::GapBuffer>>` in its dropdown body whose text two-way-binds
//! the shared `text` SSOT (the command-palette CP-command-palette-embed-textfield
//! precedent).
//!
//! AP#18 revert-replay: dropping the embedded field / `.autofocus()` re-REDs these
//! — with no focusable token-owning field the IME arm finds no model and `text`
//! stays empty.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::sync::Once;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, Combobox};

use common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Install the text-model + findable registry factories once per test binary —
/// the embedded search `TextField` allocates its live `Caret` from the text-model
/// registry at `insert_dyn` (`register_text_model`), so the factory MUST be
/// installed before the combobox's dropdown mounts (the find-bar / command-palette
/// harness precedent).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// The combobox's DEFAULT matcher is substring case-insensitive; replicate its
/// keep predicate so a witness can assert the filtered COUNT the combobox narrows
/// `labels` to for `query` (the exact ranked-filter predicate `recompute_filtered`
/// applies via `default_substring_matcher`).
fn matched_count(labels: &[&str], query: &str) -> usize {
    if query.is_empty() {
        return labels.len();
    }
    let q = query.to_lowercase();
    labels
        .iter()
        .filter(|l| l.to_lowercase().contains(&q))
        .count()
}

fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

fn make_harness(
    labels: &[&str],
    text: Signal<String>,
) -> HeadlessHarness<impl openapp_platform::App + use<>> {
    let opts: Vec<String> = labels.iter().map(|s| s.to_string()).collect();
    let options: Signal<Vec<String>> = Signal::new(opts);
    let app = WidgetApp::new_once(move || {
        let combo = Combobox::new(text)
            .options(options)
            .option_label(|s: &String| s.clone());
        WidgetApp::root(column().child(combo))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ── ASCII typing lands in the bound text + narrows the filter set ────────────
#[test]
fn ascii_text_input_lands_and_filters() {
    on_main(|| {
        install_defaults();
        let labels = ["Apple", "Apricot", "Banana"];
        let text: Signal<String> = Signal::new(String::new());
        let mut h = make_harness(&labels, text.clone());
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The trigger sits at the top-left of the column; a click well inside its box
            // (width clamps to [120,180], height 28) opens the dropdown.
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        // Empty query keeps all three.
        assert_eq!(
            matched_count(&labels, &text.peek()),
            3,
            "empty query keeps all"
        );

        // Two real typed characters (the OS insertText path) must fall through to
        // the auto-focused embedded field and update the bound `text`.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "a";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "p";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            text.peek(),
            "ap",
            "typed characters (TextInput) must reach the combobox's auto-focused \
             embedded field and update the bound `text` — proving a real \
             focusable, token-owning input received focus + keyboard"
        );
        assert_eq!(
            matched_count(&labels, &text.peek()),
            2,
            "the typed query 'ap' must narrow the substring-filtered set to \
             {{Apple, Apricot}} (Banana has no 'ap')"
        );
    });
}

// ── IME commit lands in the bound text + narrows the filter set ──────────────
#[test]
fn ime_commit_lands_and_filters() {
    on_main(|| {
        install_defaults();
        let labels = ["数据", "编辑", "显示"];
        let text: Signal<String> = Signal::new(String::new());
        let mut h = make_harness(&labels, text.clone());
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The trigger sits at the top-left of the column; a click well inside its box
            // (width clamps to [120,180], height 28) opens the dropdown.
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        assert_eq!(
            matched_count(&labels, &text.peek()),
            3,
            "empty query keeps all"
        );

        // Drive a real IME sequence for "数据" through dispatch_event: the preedit
        // + the commit target the FOCUSED embedded field's registered model.
        let _ = h.dispatch_event(&ime_composition("数据"));
        let _ = h.dispatch_event(&ime_commit("数据"));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            text.peek(),
            "数据",
            "an IME commit driven through dispatch_event must land in the \
             combobox's bound `text` — proving a real focusable, token-owning \
             field received focus + IME (the runtime IME arm mutates only the \
             FOCUSED widget's registered model)"
        );
        assert_eq!(
            matched_count(&labels, &text.peek()),
            1,
            "the committed query '数据' must narrow the filtered set to the single \
             matching option"
        );
    });
}

// ── The IME preedit alone does NOT commit into the bound text (mid-composition
//    the marked text lives in the field's model, not the committed SSOT) ──────
#[test]
fn ime_preedit_is_not_yet_committed_to_text() {
    on_main(|| {
        install_defaults();
        let labels = ["数据", "编辑", "显示"];
        let text: Signal<String> = Signal::new(String::new());
        let mut h = make_harness(&labels, text.clone());
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The trigger sits at the top-left of the column; a click well inside its box
            // (width clamps to [120,180], height 28) opens the dropdown.
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let _ = h.dispatch_event(&ime_composition("数据"));
        openapp_signals::SignalRuntime::flush();

        // A preedit is NOT a commit: the committed SSOT stays empty until commit.
        assert_eq!(
            text.peek(),
            "",
            "an in-flight IME preedit must not commit into the bound `text` — the \
             marked composition lives in the field's model until commit"
        );

        let _ = h.dispatch_event(&ime_commit("数据"));
        openapp_signals::SignalRuntime::flush();
        assert_eq!(text.peek(), "数据", "the commit lands the composed text");
    });
}

// ── Adversarial input — astral emoji (surrogate pairs) + a ZWJ grapheme cluster
//    commit through the focused field lands byte-exact ─────────────────────────
#[test]
fn ime_commit_astral_and_zwj_lands_byte_exact() {
    on_main(|| {
        install_defaults();
        // A plain astral scalar (🎉, U+1F389 — a UTF-16 surrogate pair) and a
        // multi-codepoint ZWJ family cluster (👨‍👩‍👧‍👦) — the byte / surrogate /
        // grapheme edge cases the field's model + the runtime IME path must carry
        // through un-mangled.
        let composed = "🎉👨‍👩‍👧‍👦";
        let labels = ["🎉 party", "编辑", "显示"];
        let text: Signal<String> = Signal::new(String::new());
        let mut h = make_harness(&labels, text.clone());
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The trigger sits at the top-left of the column; a click well inside its box
            // (width clamps to [120,180], height 28) opens the dropdown.
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let _ = h.dispatch_event(&ime_commit(composed));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            text.peek(),
            composed,
            "an IME commit of an astral-emoji + ZWJ-cluster string must land \
             byte-exact in the bound `text` (no surrogate / grapheme mangling)"
        );
    });
}

// ── Backspace through the focused field deletes a grapheme from the bound text ─
#[test]
fn backspace_edits_the_focused_field() {
    on_main(|| {
        install_defaults();
        let labels = ["Apple", "Apricot", "Banana"];
        let text: Signal<String> = Signal::new(String::new());
        let mut h = make_harness(&labels, text.clone());
        {
            let __w606_input_0 = &mut h;
            let h = __w606_input_0;
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            // The trigger sits at the top-left of the column; a click well inside its box
            // (width clamps to [120,180], height 28) opens the dropdown.
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Point::new(30.0, 14.0);
                let pos: Point = __w606_input_0;
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let _ = h.dispatch_event(&{
            let __w606_input_0 = "ap";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(text.peek(), "ap", "typed text lands");

        // Backspace yields from the dropdown body to the focused field, whose
        // caret-anchored delete removes the last char.
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            text.peek(),
            "a",
            "Backspace must reach the focused embedded field (the dropdown body \
             yields editing keys) and delete the last char from the bound `text`"
        );
        assert_eq!(
            matched_count(&labels, &text.peek()),
            3,
            "the narrowed query 'a' matches all three options (Apple, Apricot, \
             Banana all contain 'a')"
        );
    });
}
