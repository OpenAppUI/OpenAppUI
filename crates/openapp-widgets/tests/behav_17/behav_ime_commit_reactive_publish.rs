//! BEHAVIORAL witness — Card **A-ime-commit-reactive-publish** (P1).
//!
//! A genuine IME commit (CJK, dead-key accent, astral emoji, ZWJ family,
//! combining mark, RTL) dispatched through the REAL runtime pre-dispatch
//! arm must fire the focused registered-model text widget's REACTIVE
//! PUBLISH — the same edge a typed keystroke fires:
//!
//!   1. `observation.text` (readable via `handle.text_signal()`) updates.
//!   2. `on_change` fires exactly once with the committed plaintext
//!      (`TextField` / `TextArea` only — the rich widgets ship no
//!      `on_change` surface).
//!   3. The bound `Signal` behind `text_field_bound` / `text_area_bound`
//!      / `rich_text_field_bound` / `rich_text_area_bound` receives the
//!      committed text.
//!
//! ## Why RED before the fix (band-aid-immune observable)
//!
//! `Runtime::dispatch_ime_commit` mutates the shared `Rc<RefCell<M>>`
//! model THROUGH the per-runtime registry adapter (`ime_replace` +
//! `ime_commit_composition`), so the MODEL always carried the committed
//! text (`handle.text().with(str::to_owned)` was already GREEN pre-fix — asserted here to
//! isolate the defect to the publish path). But the commit path never
//! reached the widget's own commit-convergence site
//! (`bump_version_and_publish` / `publish_observation`) — so
//! `text_signal()` / `on_change` / the bound `Signal` all stayed STALE.
//! These assertions read those real observables (a captured `on_change`
//! payload buffer + `Signal::peek()`), never a source string / return
//! value / trace proxy.
//!
//! ## AP#18 revert-replay (verified at execution)
//!
//! Neuter the commit-notify hook — either the `widget.ime_commit_notify()`
//! call in `Runtime::dispatch_ime_commit` (`runtime.rs`) OR the
//! per-widget `fn ime_commit_notify` override body — and every
//! `*_fires_on_change*` / `*_bound_signal_*` / `*_text_signal_*` test in
//! this file re-REDs: the model still mutates (`handle.text().with(str::to_owned)` GREEN) but
//! the publish never fires (`text_signal()` / spy / bound `Signal` stay
//! empty). The preedit-only + empty-commit guards stay GREEN across the
//! revert (they assert the ABSENCE of a fire).
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the
//! assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    rich_text_area_bound, rich_text_field_bound, text_area, text_area_bound, text_field,
    text_field_bound,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Adversarial IME payloads (the historical bug triggers) ─────────────
const CJK: &str = "か"; // U+304B Hiragana — the canonical IME char
const CJK_WORD: &str = "日本語"; // 3 CJK ideographs
const ASTRAL: &str = "😀"; // U+1F600 — a surrogate pair in UTF-16
const ZWJ_FAMILY: &str = "👨‍👩‍👧"; // ZWJ sequence (man+ZWJ+woman+ZWJ+girl)
const COMBINING: &str = "e\u{0301}"; // e + COMBINING ACUTE ACCENT (é decomposed)
const RTL: &str = "مرحبا"; // Arabic "hello" — RTL script

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// An IME pre-edit (in-progress composition) of `preedit`, caret at end.
fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

/// An IME commit of `text`.
fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

/// Mount `widget` as the focused root of a fresh per-window [`Runtime`].
/// The widget MUST be built with `.auto_focus(true)` — the layout pass
/// honors the one-shot initial-focus request, so it becomes the focused
/// IME-model target the commit dispatcher resolves.
fn mount_focused(win: u64, widget: Box<dyn Widget>) -> (Runtime, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(wid(win));
    let (id, _handle) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(id);
    runtime.layout(Size {
        width: 320.0,
        height: 160.0,
    });
    (runtime, id)
}

/// Drive one full compose→commit of `text` and flush the reactive graph
/// (so the `*_bound` `root_effect`s propagate).
fn compose_commit(runtime: &mut Runtime, text: &str) {
    let _ = runtime.dispatch_event(&ime_composition(text));
    openapp_signals::SignalRuntime::flush();
    let _ = runtime.dispatch_event(&ime_commit(text));
    SignalRuntime::flush();
}

// ═══════════════════════════════════════════════════════════════════════
// TextField — on_change fires once + text_signal tracks, per adversarial
// payload.
// ═══════════════════════════════════════════════════════════════════════

/// Build a plain focused `TextField` with an `on_change` spy; return
/// `(spy, handle, runtime)`.
#[allow(clippy::type_complexity)] // a 3-tuple test fixture reads clearer inline than a named struct
fn text_field_with_spy(
    win: u64,
) -> (
    Rc<RefCell<Vec<String>>>,
    openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    Runtime,
    openapp_signals::EffectHandle,
) {
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
    let handle = builder.handle();
    // Owner ruling #1: the committed-text notification IS the `text_signal()`
    // write — observe it with the house effect spy.
    let (spy, watch) = crate::common::watch_changes(&openapp_signals::derived({
        let text = handle.text_signal();
        move || text.get().with(str::to_owned)
    }));
    let field = builder.build();
    let (runtime, _id) = mount_focused(win, Box::new(field));
    (spy, handle, runtime, watch)
}

fn assert_commit_publishes(win: u64, payload: &str) {
    let (spy, handle, mut runtime, _watch) = text_field_with_spy(win);
    compose_commit(&mut runtime, payload);

    // The model always carried the commit (pre-fix GREEN) — isolates the
    // defect to the publish path.
    assert_eq!(
        handle.text().with(str::to_owned),
        payload,
        "[card-A] the model must carry the committed text"
    );
    // The reactive publish — the bug's blast radius.
    assert_eq!(
        handle.text_signal().peek(),
        payload,
        "[card-A] text_signal must equal the committed text after IME commit"
    );
    openapp_signals::SignalRuntime::flush();
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        *spy.borrow(),
        vec![payload.to_string()],
        "[card-A] on_change must fire EXACTLY ONCE with the committed text \
         (payload {payload:?}); spy captured {:?}",
        *spy.borrow()
    );
}

#[test]
fn text_field_ime_commit_publishes_cjk() {
    on_main(|| assert_commit_publishes(0xA001, CJK));
}

#[test]
fn text_field_ime_commit_publishes_cjk_word() {
    on_main(|| assert_commit_publishes(0xA002, CJK_WORD));
}

#[test]
fn text_field_ime_commit_publishes_astral_emoji() {
    on_main(|| assert_commit_publishes(0xA003, ASTRAL));
}

#[test]
fn text_field_ime_commit_publishes_zwj_family() {
    on_main(|| assert_commit_publishes(0xA004, ZWJ_FAMILY));
}

#[test]
fn text_field_ime_commit_publishes_combining_mark() {
    on_main(|| assert_commit_publishes(0xA005, COMBINING));
}

#[test]
fn text_field_ime_commit_publishes_rtl() {
    on_main(|| assert_commit_publishes(0xA006, RTL));
}

/// Two commits accumulate at the advancing caret AND each fires on_change
/// once with the fresh cumulative text — proving the publish is per-commit,
/// in order, not a one-shot.
#[test]
fn text_field_two_commits_fire_in_order_and_accumulate() {
    on_main(|| {
        let (spy, handle, mut runtime, _watch) = text_field_with_spy(0xA007);
        compose_commit(&mut runtime, CJK); // "か"
        compose_commit(&mut runtime, "な"); // -> "かな"

        assert_eq!(handle.text().with(str::to_owned), "かな");
        assert_eq!(handle.text_signal().peek(), "かな");
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec!["か".to_string(), "かな".to_string()],
            "[card-A] each IME commit must fire on_change once with the fresh \
             cumulative text, in order; spy captured {:?}",
            *spy.borrow()
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// TextArea — on_change fires once + text_signal tracks.
// ═══════════════════════════════════════════════════════════════════════

fn assert_area_commit_publishes(win: u64, payload: &'static str) {
    on_main(move || {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
        let handle = builder.handle();
        // Owner ruling #1: the committed-text notification IS the `text_signal()`
        // write — observe it with the house effect spy.
        let (spy, _watch) = crate::common::watch_changes(&openapp_signals::derived({
            let text = handle.text_signal();
            move || text.get().with(str::to_owned)
        }));
        let area = builder.build();
        let (mut runtime, _id) = mount_focused(win, Box::new(area));
        compose_commit(&mut runtime, payload);

        assert_eq!(
            handle.text().with(str::to_owned),
            payload,
            "[card-A] TextArea model carries commit"
        );
        assert_eq!(
            handle.text_signal().peek(),
            payload,
            "[card-A] TextArea text_signal must track the committed text"
        );
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec![payload.to_string()],
            "[card-A] TextArea on_change must fire once with the committed text \
             ({payload:?}); spy captured {:?}",
            *spy.borrow()
        );
    });
}

#[test]
fn text_area_ime_commit_publishes_cjk() {
    assert_area_commit_publishes(0xA011, CJK);
}

#[test]
fn text_area_ime_commit_publishes_astral_emoji() {
    assert_area_commit_publishes(0xA012, ASTRAL);
}

#[test]
fn text_area_ime_commit_publishes_zwj_family() {
    assert_area_commit_publishes(0xA013, ZWJ_FAMILY);
}

#[test]
fn text_area_ime_commit_publishes_rtl() {
    assert_area_commit_publishes(0xA014, RTL);
}

// ═══════════════════════════════════════════════════════════════════════
// Bound-Signal variants — the committed text reaches the EXTERNAL Signal
// behind `*_bound`. Read via `Signal::peek()`, not source.
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn text_field_bound_signal_receives_ime_commit() {
    on_main(|| {
        for (win, payload) in [(0xB001u64, CJK), (0xB002, ASTRAL), (0xB003, RTL)] {
            let sig = Signal::new(String::new());
            let field = text_field_bound(sig.clone()).auto_focus(true).build();
            let (mut runtime, _id) = mount_focused(win, Box::new(field));
            compose_commit(&mut runtime, payload);
            assert_eq!(
                sig.peek(),
                payload,
                "[card-A] text_field_bound Signal must receive the committed \
                 text ({payload:?})"
            );
        }
    });
}

#[test]
fn text_area_bound_signal_receives_ime_commit() {
    on_main(|| {
        for (win, payload) in [(0xB011u64, CJK), (0xB012, ASTRAL), (0xB013, ZWJ_FAMILY)] {
            let sig = Signal::new(String::new());
            let area = text_area_bound(sig.clone()).auto_focus(true).build();
            let (mut runtime, _id) = mount_focused(win, Box::new(area));
            compose_commit(&mut runtime, payload);
            assert_eq!(
                sig.peek(),
                payload,
                "[card-A] text_area_bound Signal must receive the committed \
                 text ({payload:?})"
            );
        }
    });
}

#[test]
fn rich_text_field_bound_signal_receives_ime_commit() {
    on_main(|| {
        for (win, payload) in [(0xB021u64, CJK), (0xB022, ASTRAL), (0xB023, COMBINING)] {
            let sig = Signal::new(String::new());
            let field = rich_text_field_bound(sig.clone()).auto_focus(true).build();
            let (mut runtime, _id) = mount_focused(win, Box::new(field));
            compose_commit(&mut runtime, payload);
            assert_eq!(
                sig.peek(),
                payload,
                "[card-A] rich_text_field_bound Signal must receive the \
                 committed text ({payload:?})"
            );
        }
    });
}

#[test]
fn rich_text_area_bound_signal_receives_ime_commit() {
    on_main(|| {
        for (win, payload) in [(0xB031u64, CJK), (0xB032, ASTRAL), (0xB033, RTL)] {
            let sig = Signal::new(String::new());
            let area = rich_text_area_bound(sig.clone()).auto_focus(true).build();
            let (mut runtime, _id) = mount_focused(win, Box::new(area));
            compose_commit(&mut runtime, payload);
            assert_eq!(
                sig.peek(),
                payload,
                "[card-A] rich_text_area_bound Signal must receive the \
                 committed text ({payload:?})"
            );
        }
    });
}

// ═══════════════════════════════════════════════════════════════════════
// Regression guards — the ABSENCE of a fire. GREEN both before AND after
// the fix (so they gate against over-firing, not the bug itself).
// ═══════════════════════════════════════════════════════════════════════

/// A preedit-ONLY sequence (composition, no commit) must NOT fire
/// on_change and must NOT publish `text_signal` — the composition is
/// provisional. Bracketed by a real commit that DOES fire, so the clause
/// is not vacuously green. (The "IME-commit-DOES-fire" arm the card asks
/// for, alongside the preedit-no-fire guard.)
#[test]
fn preedit_only_does_not_fire_then_commit_does() {
    on_main(|| {
        let (spy, handle, mut runtime, _watch) = text_field_with_spy(0xC001);

        // Preedit only — no commit.
        let _ = runtime.dispatch_event(&ime_composition(CJK));
        SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.borrow().is_empty(),
            "[card-A] a preedit-only composition must NOT fire on_change; spy \
             captured {:?}",
            *spy.borrow()
        );
        assert_eq!(
            handle.text_signal().peek(),
            "",
            "[card-A] a preedit-only composition must NOT publish text_signal \
             (the preedit is provisional)"
        );

        // Now commit — DOES fire, exactly once.
        let _ = runtime.dispatch_event(&ime_commit(CJK));
        SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec![CJK.to_string()],
            "[card-A] the commit after a preedit must fire on_change once"
        );
        assert_eq!(handle.text_signal().peek(), CJK);
    });
}

/// An EMPTY commit (composition cancelled — the `NoChange` transition)
/// mutates nothing, so it must NOT bump the publish: no on_change fire, no
/// text_signal change. Bracketed by a real commit to prove non-vacuity.
#[test]
fn empty_commit_does_not_fire() {
    on_main(|| {
        let (spy, handle, mut runtime, _watch) = text_field_with_spy(0xC002);

        // Seed a real commit so the field is non-empty and on_change fired once.
        compose_commit(&mut runtime, CJK);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(*spy.borrow(), vec![CJK.to_string()]);
        let baseline_signal = handle.text_signal().peek();

        // An empty commit (cancel) must fire NOTHING more.
        let _ = runtime.dispatch_event(&ime_composition("")); // clear preedit
        let _ = runtime.dispatch_event(&ime_commit("")); // empty -> NoChange
        SignalRuntime::flush();

        openapp_signals::SignalRuntime::flush();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            *spy.borrow(),
            vec![CJK.to_string()],
            "[card-A] an empty (NoChange) commit must NOT fire on_change again; \
             spy captured {:?}",
            *spy.borrow()
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            handle.text_signal().peek(),
            baseline_signal,
            "[card-A] an empty commit must not change text_signal"
        );
    });
}

// Out-of-scope note: `code_area` (G18 opt-out, no framework TextModel)
// handles `ImeCommit` in its OWN `Widget::handle` and is a NON-model target
// — the runtime never enters `dispatch_ime_commit` for it, so this card's
// fix is structurally inert on that path. The existing `opus_codearea_ime`
// suite is the neighbor witness kept green for it (run alongside this file).
