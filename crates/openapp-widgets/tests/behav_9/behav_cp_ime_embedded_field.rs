//! Card **CP-command-palette-embed-textfield** (P1) — behavioral IME witnesses.
//!
//! The bug: `command_palette` / `action_palette` back their query with a bare
//! `Signal<String>` and NO embedded, focusable, token-owning `TextField`. The
//! runtime IME pre-dispatch arm (`runtime.rs`
//! `UiEvent::ImeComposition`/`ImeCommit`) resolves the FOCUSED widget's
//! `__ime_text_model_token` and mutates only THAT model. With no focusable text
//! field inside the palette, the composed/committed text reaches no model — a
//! CJK/JP/KR user cannot type into ⌘K/⌘P: no preedit renders, committed
//! candidates are dropped, and the query never filters.
//!
//! These witnesses drive a REAL IME sequence through `Runtime::dispatch_event`
//! against a runtime-mounted (popup-stack) palette and assert the genuine
//! downstream observable: the palette's bound query model + filtered result set.
//! They read the `query_signal()` value + the ranked matcher (the same query the
//! palette filters against), never a source string / trace / return-value proxy.
//!
//! RED at HEAD: with no embedded focusable field, the IME arm finds no token,
//! the query stays empty, and the list never narrows. GREEN after the palette
//! embeds an auto-focused `TextField<EditHistory<openapp_text::GapBuffer>>` whose text drives the
//! query (the find-bar FB2 precedent).
//!
//! AP#18 revert-replay: dropping the embedded field / `.autofocus()` re-REDs
//! these — with no focusable token-owning field, the IME arm again finds no
//! token and the query stays empty.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventResult, Runtime, Widget};
use openapp_widgets::{action_palette, column, CommandPalette};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Install the text-model + findable registry factories once per test binary —
/// the embedded search `TextField` allocates its live `Caret` from the
/// text-model registry at `insert_dyn` (`register_text_model`), so the factory
/// MUST be installed before the palette mounts (mirrors the find-bar FB2
/// harness).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

#[derive(Clone, Debug)]
struct Cmd {
    name: String,
}
impl Cmd {
    fn vec(names: &[&str]) -> Vec<Cmd> {
        names
            .iter()
            .map(|n| Cmd {
                name: n.to_string(),
            })
            .collect()
    }
}
impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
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

/// Mount `palette` as the sole child of a `column` root, open it (visible=true),
/// and pump one layout pass so the signal-driven popup-stack mount + autofocus
/// run (the field becomes the focused IME-model target).
fn mount_open(runtime: &mut Runtime, palette: CommandPalette<Cmd>) {
    let root = runtime.scope_run(|| column().child(palette));
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    openapp_signals::SignalRuntime::flush();
    runtime.layout(VIEWPORT);
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "opening the palette must mount its body on the popup stack"
    );
}

/// Count how many of `labels` the DEFAULT matcher keeps for `query` — the exact
/// ranked-filter predicate the palette applies (`rank::score_label_match`).
fn matched_count(labels: &[&str], query: &str) -> usize {
    labels
        .iter()
        .filter(|l| openapp_widgets::command_palette::rank::score_label_match(query, l).is_some())
        .count()
}

// ── IME commit lands in the query ───────────────────────────────────────────
#[test]
fn ime_commit_lands_in_query() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(&["ファイル", "編集", "表示"]));
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items);
        let query = palette.query_signal();

        let mut runtime = Runtime::new(wid(9101));
        mount_open(&mut runtime, palette);

        // Drive a real IME sequence for "ファイル" through dispatch_event: the
        // preedit + the commit target the FOCUSED embedded field's model.
        let _ = runtime.dispatch_event(&ime_composition("ファイル"));
        let _ = runtime.dispatch_event(&ime_commit("ファイル"));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            query.peek(),
            "ファイル",
            "an IME commit driven through dispatch_event must land in the \
             palette's bound query model — proving a real focusable, \
             token-owning search field received focus + IME"
        );
    });
}

// ── IME commit narrows the ranked filter set ────────────────────────────────
#[test]
fn ime_commit_narrows_filtered_set() {
    common::on_main(|| {
        install_defaults();
        let labels = ["ファイル", "編集", "表示"];
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(&labels));
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items);
        let query = palette.query_signal();

        let mut runtime = Runtime::new(wid(9102));
        mount_open(&mut runtime, palette);

        // Empty query keeps every row.
        assert_eq!(
            matched_count(&labels, &query.peek()),
            3,
            "empty query keeps all"
        );

        let _ = runtime.dispatch_event(&ime_composition("ファイル"));
        let _ = runtime.dispatch_event(&ime_commit("ファイル"));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(query.peek(), "ファイル", "commit landed in the query");
        assert_eq!(
            matched_count(&labels, &query.peek()),
            1,
            "the committed query 'ファイル' must narrow the ranked set to the \
             single matching row"
        );
    });
}

// ── ASCII still works through the focused field ─────────────────────────────
#[test]
fn ascii_text_input_lands_in_query() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(&["Alpha", "Beta", "Cherry"]));
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible).items(items);
        let query = palette.query_signal();

        let mut runtime = Runtime::new(wid(9104));
        mount_open(&mut runtime, palette);

        // A real typed character (TextInput) must fall through the palette body
        // (which yields editing keys) to the focused embedded field.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            query.peek(),
            "b",
            "a typed character (TextInput) must reach the focused embedded field \
             and update the bound query"
        );
    });
}

// ── Up/Down/Enter still navigate the LIST (not the field) ───────────────────
#[test]
fn arrows_and_enter_navigate_the_list() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(&["Alpha", "Beta", "Cherry"]));
        let visible = Signal::new(true);
        let chosen: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let cb = chosen.clone();
        let palette = CommandPalette::new(visible).items(items);
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *cb.borrow_mut() = Some(c.name.clone()));
        let selected = palette.cursor_signal();

        let mut runtime = Runtime::new(wid(9105));
        mount_open(&mut runtime, palette);

        assert_eq!(selected.peek(), Some(0), "selection starts at row 0");
        assert_eq!(
            runtime.dispatch_event(&{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            }),
            EventResult::Handled,
            "ArrowDown is claimed by the palette list, not the field"
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            Some(1),
            "ArrowDown advanced the LIST selection"
        );

        runtime.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            Some(0),
            "ArrowUp moved the LIST selection back"
        );

        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            chosen.borrow().as_deref(),
            Some("Alpha"),
            "Enter selects the highlighted LIST row (fires on_select)"
        );
    });
}

// ── action_palette parity — it returns CommandPalette, so it inherits ───────
#[test]
fn action_palette_takes_ime_commit() {
    common::on_main(|| {
        install_defaults();
        // Register two actions so the projection has rows; one title contains
        // the committed text so the commit narrows the list.
        openapp_platform_services::register_action(openapp_platform_services::ActionDef::new(
            openapp_platform_services::ActionId::from("cp.ime.open"),
            "ファイルを開く",
        ));
        openapp_platform_services::register_action(openapp_platform_services::ActionDef::new(
            openapp_platform_services::ActionId::from("cp.ime.edit"),
            "編集",
        ));

        let visible = Signal::new(true);
        let palette = action_palette(visible);
        let query = palette.query_signal();

        let mut runtime = Runtime::new(wid(9106));
        let root = runtime.scope_run(|| column().child(palette));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        openapp_signals::SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        assert_eq!(runtime.popup_stack_depth(), 1, "action_palette mounted");

        let _ = runtime.dispatch_event(&ime_composition("ファイル"));
        let _ = runtime.dispatch_event(&ime_commit("ファイル"));
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            query.peek(),
            "ファイル",
            "action_palette (which returns a CommandPalette) must inherit the \
             embedded-field IME path — the commit lands in its query"
        );
    });
}
