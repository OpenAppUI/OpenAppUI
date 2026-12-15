//! PROPERTY / FUZZ witness — Card **A-ime-commit-reactive-publish** (P1).
//!
//! Drives random interleavings of `TextInput` / `ImeComposition` /
//! `ImeCommit` (with adversarial Unicode: astral emoji surrogate pairs,
//! ZWJ family sequences, combining marks, CJK, RTL, empty) through the
//! REAL `Runtime::dispatch_event` pipeline against mounted `*_bound`
//! widgets, and asserts two invariants that only hold once the IME
//! commit path fires the widget's reactive publish (this card's fix):
//!
//!   * `prop_bound_signal_tracks_model_across_ime` — after EVERY complete
//!     action (a unit that leaves no composition pending), for each of the
//!     four bound constructors, `handle.text().with(str::to_owned)` (the model) equals the
//!     bound `Signal`'s value (`peek()`). Pre-fix this diverges the instant
//!     an IME commit lands: the model advances but the bound `Signal`
//!     stays frozen.
//!   * `prop_on_change_fires_once_per_change_across_ime` — a plain
//!     `TextField` with an `on_change` spy fires EXACTLY ONCE per
//!     text-changing action, with the fresh committed text, in order, and
//!     never on a no-op / cancelled composition. Pre-fix an IME commit
//!     changes the model but pushes nothing to the spy.
//!
//! Run the hardening pass at density:
//!   `PROPTEST_CASES=2048 cargo nextest run -p openapp-widgets \
//!      --features __test-support \
//!      --test prop_ime_commit_bound_signal_tracks_model`
//! (Config is left at proptest's default so the `PROPTEST_CASES` env var is
//! honored.) A shrunk counterexample is pinned as an explicit `#[test]`
//! below.
//!
//! ## AP#18
//! Reverting the commit-notify hook (the `widget.ime_commit_notify()` call
//! in `Runtime::dispatch_ime_commit`, or a per-widget override body) re-REDs
//! both properties at the FIRST `ImeCommit` action of any nonempty text.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    rich_text_area_bound, rich_text_field_bound, text_area_bound, text_field, text_field_bound,
};
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Adversarial IME alphabet — the historical bug triggers plus empty.
const ALPHABET: &[&str] = &[
    "a",         // ASCII
    "か",        // CJK Hiragana
    "中",        // CJK ideograph
    "😀",        // astral emoji (UTF-16 surrogate pair)
    "👨‍👩‍👧",        // ZWJ family sequence
    "e\u{0301}", // combining acute accent (é decomposed)
    "\u{0301}",  // a bare combining mark
    "م",         // Arabic (RTL)
    "",          // empty
];

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A fresh, never-reused non-zero window id (isolates each mounted runtime).
fn next_win() -> WindowId {
    static COUNTER: AtomicU64 = AtomicU64::new(0x5000_0000);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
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

fn mount_focused(widget: Box<dyn Widget>) -> Runtime {
    install_defaults();
    let mut runtime = Runtime::new(next_win());
    let (id, _handle) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(id);
    runtime.layout(Size {
        width: 320.0,
        height: 160.0,
    });
    runtime
}

/// Drive one COMPLETE action (leaving no composition pending) of `s`:
///   0 = plain typed input           (`TextInput`)
///   1 = IME compose-then-commit      (`ImeComposition` + `ImeCommit`)
///   _ = IME compose-then-CANCEL      (`ImeComposition` + clear + empty commit)
fn drive(runtime: &mut Runtime, kind: u8, s: &str) {
    match kind {
        0 => {
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = s;
                let text: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: text.to_string(),
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
        }
        1 => {
            let _ = runtime.dispatch_event(&ime_composition(s));
            openapp_signals::SignalRuntime::flush();
            let _ = runtime.dispatch_event(&ime_commit(s));
            openapp_signals::SignalRuntime::flush();
        }
        _ => {
            let _ = runtime.dispatch_event(&ime_composition(s));
            openapp_signals::SignalRuntime::flush();
            let _ = runtime.dispatch_event(&ime_composition("")); // clear preedit
            let _ = runtime.dispatch_event(&ime_commit("")); // NoChange
        }
    }
    SignalRuntime::flush();
}

/// One of the four bound constructors. Returns the runtime plus a
/// type-erased reader of the widget's live model text.
fn mount_bound(kind: u8, sig: Signal<String>) -> (Runtime, Box<dyn Fn() -> String>) {
    match kind {
        0 => {
            let b = text_field_bound(sig).auto_focus(true);
            let h = b.handle();
            let rt = mount_focused(Box::new(b.build()));
            (rt, Box::new(move || h.text().with(str::to_owned)))
        }
        1 => {
            let b = text_area_bound(sig).auto_focus(true);
            let h = b.handle();
            let rt = mount_focused(Box::new(b.build()));
            (rt, Box::new(move || h.text().with(str::to_owned)))
        }
        2 => {
            let b = rich_text_field_bound(sig).auto_focus(true);
            let h = b.handle();
            let rt = mount_focused(Box::new(b.build()));
            (rt, Box::new(move || h.text().with(str::to_owned)))
        }
        _ => {
            let b = rich_text_area_bound(sig).auto_focus(true);
            let h = b.handle();
            let rt = mount_focused(Box::new(b.build()));
            (rt, Box::new(move || h.text().with(str::to_owned)))
        }
    }
}

/// The bound-Signal invariant, applied to one widget kind under one action
/// sequence. Returns `Err(index)` at the first divergence.
fn check_bound_invariant(kind: u8, actions: &[(u8, usize)]) -> Result<(), (usize, String, String)> {
    let sig = Signal::new(String::new());
    let (mut runtime, text_of) = mount_bound(kind, sig.clone());
    for (i, &(k, idx)) in actions.iter().enumerate() {
        drive(&mut runtime, k, ALPHABET[idx]);
        let model = text_of();
        let bound = sig.peek();
        if model != bound {
            return Err((i, model, bound));
        }
    }
    Ok(())
}

/// The on_change fire-sequence invariant for a plain `TextField`. Returns
/// the (actual, expected) fire sequences.
fn on_change_fire_sequences(actions: &[(u8, usize)]) -> (Vec<String>, Vec<String>) {
    let b = text_field(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
    let handle = b.handle();
    // Owner ruling #1: the committed-text notification IS the `text_signal()`
    // write — observe it with the house effect spy.
    let (spy, _watch) = crate::common::watch_changes(&openapp_signals::derived({
        let text = handle.text_signal();
        move || text.get().with(str::to_owned)
    }));
    let mut runtime = mount_focused(Box::new(b.build()));

    let mut prev = handle.text().with(str::to_owned);
    let mut expected: Vec<String> = Vec::new();
    for &(k, idx) in actions {
        drive(&mut runtime, k, ALPHABET[idx]);
        let cur = handle.text().with(str::to_owned);
        if cur != prev {
            expected.push(cur.clone());
        }
        prev = cur;
    }
    openapp_signals::SignalRuntime::flush();
    let actual = spy.borrow().clone();
    (actual, expected)
}

fn action_strategy() -> impl Strategy<Value = Vec<(u8, usize)>> {
    prop::collection::vec((0u8..3, 0usize..ALPHABET.len()), 0..12)
}

proptest! {
    /// For EVERY bound constructor, after every complete action the bound
    /// `Signal` mirrors the model text.
    #[test]
    fn prop_bound_signal_tracks_model_across_ime(actions in action_strategy()) {
        let result = on_main(move || {
            for kind in 0u8..4 {
                if let Err((i, model, bound)) = check_bound_invariant(kind, &actions) {
                    return Err((kind, i, model, bound));
                }
            }
            Ok(())
        });
        if let Err((kind, i, model, bound)) = result {
            prop_assert!(
                false,
                "bound Signal diverged from the model at action #{i} for widget \
                 kind {kind}: model = {model:?}, bound Signal = {bound:?}"
            );
            openapp_signals::SignalRuntime::flush();
        }
    }

    /// A plain `TextField::on_change` fires EXACTLY ONCE per text-changing
    /// action with the fresh text, in order — never on a no-op / cancelled
    /// composition.
    #[test]
    fn prop_on_change_fires_once_per_change_across_ime(actions in action_strategy()) {
        let (actual, expected) = on_main(move || on_change_fire_sequences(&actions));
        prop_assert_eq!(
            actual, expected,
            "on_change must fire exactly once per text-changing action with the \
             fresh committed text, and never on a no-op / cancelled composition"
        );
    }
}

// ── Pinned shrunk regression (see the shrink hunt in the card report) ──
// A minimal compose→commit of the astral emoji is the tightest witness the
// property shrinks to when the reactive publish is missing: the model gains
// "😀" while the bound Signal / on_change spy stay empty. Pinned as an
// explicit `#[test]` so the shrunk case runs even at low PROPTEST_CASES.
#[test]
fn pinned_shrunk_astral_commit_publishes_to_bound_and_on_change() {
    on_main(|| {
        // Bound-Signal leg (text_field_bound).
        let sig = Signal::new(String::new());
        let b = text_field_bound(sig.clone()).auto_focus(true);
        let h = b.handle();
        let mut rt = mount_focused(Box::new(b.build()));
        drive(&mut rt, 1, "😀"); // compose+commit astral emoji
        assert_eq!(h.text().with(str::to_owned), "😀");
        assert_eq!(sig.peek(), "😀", "pinned: bound Signal must carry 😀");

        // on_change leg (plain TextField).
        let (actual, expected) = on_change_fire_sequences(&[(1, 3)]); // idx 3 = 😀
        assert_eq!(actual, vec!["😀".to_string()]);
        assert_eq!(actual, expected);
    });
}
