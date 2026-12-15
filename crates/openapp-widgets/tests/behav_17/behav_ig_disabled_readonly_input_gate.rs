//! BEHAVIORAL witness — Card **IG-disabled-readonly-input-gate** (P1).
//!
//! Two adjacent input-gate defects on the framework's editable text widgets,
//! driven through the REAL runtime dispatch pipeline (never a synthetic
//! direct-`handle` call):
//!
//! ## Defect #10 (P1) — a `disabled(true)` field must be inert to ALL input
//!
//! Pre-fix `is_focusable()` returned `true` unconditionally and the
//! auto-focus-at-mount path honored a disabled field's initial-focus request,
//! so a disabled field could gain focus; its `TextInput` arm + the IME
//! commit/composition dispatch then MUTATED the model. The fix's chosen focus
//! contract is **not-focusable**: `is_focusable()` returns `!disabled`, the
//! `.auto_focus(true)` initial-focus registration is gated on `!disabled`, and
//! (defense-in-depth) `Widget::handle` short-circuits every event when
//! disabled — so a stray click's `request_focus` (which bypasses
//! `is_focusable`) also never focuses it, and even a force-focused disabled
//! field mutates nothing.
//!
//! ## Defect #12/#16 (P2/P3) — a `read_only` field must be INERT to IME
//!
//! A `read_only` field stays focusable + selectable + copyable, but pre-fix it
//! registered its IME text-model token UNCONDITIONALLY, so
//! `dispatch_ime_composition` / `dispatch_ime_commit` ran even though the
//! read-only model ADAPTER no-oped the actual text edit: the dispatcher still
//! collapsed the active selection, moved the caret, advanced the IME state
//! machine, and bumped the version (republish / repaint). The fix gates the
//! IME model path on EDITABILITY (`Widget::accepts_text_input()`, read at
//! dispatch time in `Runtime::focused_is_ime_model_target`), not merely on
//! token presence — so IME pre-edit AND commit are fully inert.
//!
//! ## Band-aid-immune observables (never source strings)
//!
//! - the bound model plaintext via `handle.text()`,
//! - the live `Caret`'s selection (`caret.selection()`) + position
//!   (`caret.position_value().0`),
//! - the runtime's `ImeState` machine (`runtime.ime_state()`),
//! - an edge-counter `effect` subscribed to the paint-subscribed
//!   `caret_snapshot` signal (`handle.caret_signal()`) — the version-bump /
//!   republish anchor,
//! - the per-window `FocusManager` (`runtime.focus().focused()`),
//! - a captured `on_change` payload buffer.
//!
//! ## AP#18 revert-replay (verified at execution)
//!
//! - Restore `TextField::is_focusable` to `true` + un-gate the `.auto_focus`
//!   registration + drop the `handle` disabled short-circuit → the disabled
//!   tests re-RED (the field focuses and its model mutates).
//! - Drop the `accepts_text_input` arm of `Runtime::focused_is_ime_model_target`
//!   (or make the widget override return `true`) → the read_only tests re-RED
//!   (composition advances the state machine to `Composing`, the selection
//!   collapses, the caret moves, the version bumps).
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{guarded_effect, Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{ImeState, Runtime, Widget};
use openapp_widgets::{rich_text_area_bound, rich_text_field_bound, text_area, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Adversarial IME payloads (the historical bug triggers) ─────────────
const CJK: &str = "か"; // U+304B Hiragana — the canonical IME char
const ASTRAL: &str = "😀"; // U+1F600 — a surrogate pair in UTF-16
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

/// Mount `widget` as the root of a fresh per-window [`Runtime`] and run the
/// first layout pass (which honors any `.auto_focus(true)` initial-focus
/// request). Returns the runtime + the widget's canonical id.
fn mount(win: u64, widget: Box<dyn Widget>) -> (Runtime, WidgetId) {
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

fn focused_id(runtime: &Runtime) -> Option<WidgetId> {
    runtime.focus().focused().map(|h| h.id())
}

// ═══════════════════════════════════════════════════════════════════════
// Defect #10 — DISABLED field is inert to ALL input.
// ═══════════════════════════════════════════════════════════════════════

/// A `disabled(true).auto_focus(true)` field must NOT receive
/// auto-focus-on-mount — the chosen "disabled is not focusable" contract.
#[test]
fn disabled_text_field_declines_auto_focus() {
    on_main(|| {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .disabled(true)
            .auto_focus(true)
            .build();
        let (runtime, id) = mount(0xD001, Box::new(field));
        assert_ne!(
            focused_id(&runtime),
            Some(id),
            "[IG-#10] a disabled field must NOT be auto-focused at mount \
             (disabled ⇒ not focusable)"
        );
        assert_eq!(
            focused_id(&runtime),
            None,
            "[IG-#10] nothing else is focusable, so focus must be empty"
        );
    });
}

/// A disabled field (auto-focus requested) must be inert to a typed keystroke
/// AND to an IME commit: the model stays empty, `on_change` never fires, and
/// the IME state machine never leaves `Idle`.
#[test]
fn disabled_text_field_is_inert_to_keyboard_and_ime() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .disabled(true)
            .auto_focus(true);
        let handle = builder.handle();
        // Owner ruling #1: the committed-text notification IS the `text_signal()`
        // write — observe it with the house effect spy.
        let (spy, _watch) = crate::common::watch_changes(&handle.text_signal());
        let field = builder.build();
        let (mut runtime, _id) = mount(0xD002, Box::new(field));

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "x";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(&ime_composition(CJK));
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(&ime_commit(CJK));
        SignalRuntime::flush();

        assert_eq!(
            handle.text(),
            "",
            "[IG-#10] a disabled field must be inert to keyboard + IME (model \
             must stay empty)"
        );
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "[IG-#10] a disabled field must never drive the IME state machine"
        );
        assert!(
            spy.borrow().is_empty(),
            "[IG-#10] a disabled field must fire no on_change; spy captured {:?}",
            *spy.borrow()
        );
    });
}

/// The handle-level defense-in-depth arm: a plain click bypasses
/// `is_focusable` (it flows through the field's own `request_focus`), so the
/// disabled field's `handle` must short-circuit the click. Paired with an
/// ENABLED control at the same coordinates that DOES focus — proving the click
/// actually lands on the field (non-vacuity).
#[test]
fn disabled_text_field_click_does_not_focus_but_enabled_does() {
    on_main(|| {
        // Control: enabled field focuses on a click at (12, 12).
        let enabled = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
        let (mut rt_e, id_e) = mount(0xD003, Box::new(enabled));
        let _ = rt_e.dispatch_event(&{
            let __w606_input_0 = 12.0;
            let __w606_input_1 = 12.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            focused_id(&rt_e),
            Some(id_e),
            "[IG-#10 control] an ENABLED field must focus on a click at (12,12) \
             — proves the click lands on the field"
        );

        // Disabled field at the same coordinates must NOT focus.
        let disabled = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .disabled(true)
            .build();
        let (mut rt_d, id_d) = mount(0xD004, Box::new(disabled));
        let _ = rt_d.dispatch_event(&{
            let __w606_input_0 = 12.0;
            let __w606_input_1 = 12.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_ne!(
            focused_id(&rt_d),
            Some(id_d),
            "[IG-#10] a disabled field must NOT focus on a click (its handle \
             must short-circuit the focus request)"
        );
    });
}

/// TextArea parity — a disabled multi-line field is equally inert.
#[test]
fn disabled_text_area_is_inert_to_keyboard_and_ime() {
    on_main(|| {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
            .disabled(true)
            .auto_focus(true);
        let handle = builder.handle();
        let area = builder.build();
        let (mut runtime, id) = mount(0xD011, Box::new(area));

        assert_ne!(
            focused_id(&runtime),
            Some(id),
            "[IG-#10] a disabled TextArea must decline auto-focus"
        );

        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "y";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(&ime_commit(RTL));
        SignalRuntime::flush();

        assert_eq!(
            handle.text(),
            "",
            "[IG-#10] a disabled TextArea must be inert to keyboard + IME"
        );
        assert_eq!(runtime.ime_state(), ImeState::Idle);
    });
}

// ═══════════════════════════════════════════════════════════════════════
// Defect #12/#16 — READ-ONLY field is INERT to IME (but stays focusable +
// selectable).
// ═══════════════════════════════════════════════════════════════════════

/// The full read-only IME-inertness witness on `TextField`: a focused,
/// fully-selected read-only field fed an IME composition then commit must
/// preserve the model, the selection, the caret, the version (no republish),
/// and never advance the IME state machine.
#[test]
fn read_only_text_field_ime_is_fully_inert() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("hello")))
            .read_only(true)
            .auto_focus(true);
        let handle = builder.handle();
        let field = builder.build();
        let (mut runtime, id) = mount(0x5001, Box::new(field));

        // read_only stays focusable + selectable (unlike disabled).
        assert_eq!(
            focused_id(&runtime),
            Some(id),
            "[IG-#12] a read_only field must STILL be focusable"
        );

        // Seed a full selection (read_only permits selection).
        handle.select_all();
        SignalRuntime::flush();
        let caret = handle.caret().expect("caret installed after mount");
        let pos_before = caret.position_value().0;
        let sel_before = caret.selection();
        assert_eq!(
            sel_before,
            Some(0..5),
            "[IG-#12] select_all must select the whole \"hello\" content \
             (non-vacuity)"
        );

        // Version-bump / republish edge-counter on the paint-subscribed
        // caret_snapshot signal.
        let repaint = handle.caret_signal();
        let bumps = Signal::new(0_u32);
        let value = bumps.clone();
        let _watch = guarded_effect(move || {
            let _ = repaint.get();
            // PEEK-IN-SCOPE-OK: self-incrementing edge counter — subscribing `bumps` inside the effect that writes it would self-loop.
            value.set(value.peek() + 1);
        });
        SignalRuntime::flush();
        let bumps_before = bumps.peek();

        // ── IME pre-edit — must NOT advance the machine or touch the field.
        let _ = runtime.dispatch_event(&ime_composition(CJK));
        SignalRuntime::flush();
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "[IG-#12] a read_only field must NOT drive the IME state machine to \
             Composing"
        );
        assert_eq!(
            handle.caret().unwrap().selection(),
            sel_before,
            "[IG-#12] read_only IME pre-edit must NOT collapse the selection"
        );
        assert_eq!(
            handle.caret().unwrap().position_value().0,
            pos_before,
            "[IG-#12] read_only IME pre-edit must NOT move the caret"
        );

        // ── IME commit — equally inert.
        let _ = runtime.dispatch_event(&ime_commit(CJK));
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "hello",
            "[IG-#16] read_only model must be unchanged after an IME commit"
        );
        assert_eq!(
            handle.caret().unwrap().selection(),
            sel_before,
            "[IG-#16] read_only IME commit must NOT collapse the selection"
        );
        assert_eq!(
            handle.caret().unwrap().position_value().0,
            pos_before,
            "[IG-#16] read_only IME commit must NOT move the caret"
        );
        assert_eq!(
            bumps.peek(),
            bumps_before,
            "[IG-#16] read_only IME must NOT bump the version / republish (the \
             caret_snapshot repaint anchor must not re-fire)"
        );
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "[IG-#16] the machine must remain Idle across a read_only commit"
        );
    });
}

/// Compact read-only IME-inertness parity for `TextArea`.
#[test]
fn read_only_text_area_ime_is_inert() {
    on_main(|| {
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from("hello")))
            .read_only(true)
            .auto_focus(true);
        let handle = builder.handle();
        let area = builder.build();
        let (mut runtime, _id) = mount(0x5011, Box::new(area));

        handle.select_all();
        SignalRuntime::flush();
        let sel_before = handle.caret().unwrap().selection();
        assert_eq!(sel_before, Some(0..5));

        let _ = runtime.dispatch_event(&ime_composition(ASTRAL));
        SignalRuntime::flush();
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "[IG-#12] read_only TextArea must not advance the IME machine"
        );
        assert_eq!(
            handle.caret().unwrap().selection(),
            sel_before,
            "[IG-#12] read_only TextArea composition must not collapse selection"
        );

        let _ = runtime.dispatch_event(&ime_commit(ASTRAL));
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "hello",
            "[IG-#16] read_only TextArea model unchanged after commit"
        );
    });
}

/// Compact read-only IME-inertness parity for `RichTextField`.
#[test]
fn read_only_rich_text_field_ime_is_inert() {
    on_main(|| {
        let builder = rich_text_field_bound(Signal::new(String::from("hello")))
            .read_only(true)
            .auto_focus(true);
        let handle = builder.handle();
        let field = builder.build();
        let (mut runtime, _id) = mount(0x5021, Box::new(field));

        handle.select_all();
        SignalRuntime::flush();
        let sel_before = handle.caret().unwrap().selection();
        assert_eq!(sel_before, Some(0..5));

        let _ = runtime.dispatch_event(&ime_composition(CJK));
        SignalRuntime::flush();
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "[IG-#12] read_only RichTextField must not advance the IME machine"
        );
        assert_eq!(
            handle.caret().unwrap().selection(),
            sel_before,
            "[IG-#12] read_only RichTextField composition must not collapse selection"
        );

        let _ = runtime.dispatch_event(&ime_commit(CJK));
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "hello",
            "[IG-#16] read_only RichTextField model unchanged after commit"
        );
    });
}

/// Compact read-only IME-inertness parity for `RichTextArea`.
#[test]
fn read_only_rich_text_area_ime_is_inert() {
    on_main(|| {
        let builder = rich_text_area_bound(Signal::new(String::from("hello")))
            .read_only(true)
            .auto_focus(true);
        let handle = builder.handle();
        let area = builder.build();
        let (mut runtime, _id) = mount(0x5031, Box::new(area));

        handle.select_all();
        SignalRuntime::flush();
        let sel_before = handle.caret().unwrap().selection();
        assert_eq!(sel_before, Some(0..5));

        let _ = runtime.dispatch_event(&ime_composition(RTL));
        SignalRuntime::flush();
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "[IG-#12] read_only RichTextArea must not advance the IME machine"
        );
        assert_eq!(
            handle.caret().unwrap().selection(),
            sel_before,
            "[IG-#12] read_only RichTextArea composition must not collapse selection"
        );

        let _ = runtime.dispatch_event(&ime_commit(RTL));
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "hello",
            "[IG-#16] read_only RichTextArea model unchanged after commit"
        );
    });
}

/// A disabled `RichTextField` / `RichTextArea` must also decline focus (the
/// shared not-focusable contract), proving the gate lands on all four widgets.
#[test]
fn disabled_rich_widgets_decline_focus() {
    on_main(|| {
        let rtf = rich_text_field_bound(Signal::new(String::new()))
            .disabled(true)
            .auto_focus(true)
            .build();
        let (rt1, id1) = mount(0xD021, Box::new(rtf));
        assert_ne!(
            focused_id(&rt1),
            Some(id1),
            "[IG-#10] a disabled RichTextField must decline auto-focus"
        );

        let rta = rich_text_area_bound(Signal::new(String::new()))
            .disabled(true)
            .auto_focus(true)
            .build();
        let (rt2, id2) = mount(0xD031, Box::new(rta));
        assert_ne!(
            focused_id(&rt2),
            Some(id2),
            "[IG-#10] a disabled RichTextArea must decline auto-focus"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// Positive guard — the fix must NOT over-gate: a normal (enabled, editable)
// field still accepts keyboard + IME. GREEN before AND after the fix.
// ═══════════════════════════════════════════════════════════════════════

#[test]
fn enabled_text_field_still_accepts_keyboard_and_ime() {
    on_main(|| {
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new())).auto_focus(true);
        let handle = builder.handle();
        let field = builder.build();
        let (mut runtime, id) = mount(0xE001, Box::new(field));
        assert_eq!(
            focused_id(&runtime),
            Some(id),
            "an enabled editable field IS focusable + auto-focuses"
        );

        // Keyboard still edits.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "a";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "a",
            "enabled field accepts a typed keystroke"
        );

        // IME pre-edit still drives the framework model path (machine advances).
        let _ = runtime.dispatch_event(&ime_composition(CJK));
        openapp_signals::SignalRuntime::flush();
        assert!(
            matches!(runtime.ime_state(), ImeState::Composing { .. }),
            "an enabled field must STILL drive the IME state machine (no over-gate)"
        );

        // IME commit still lands.
        let _ = runtime.dispatch_event(&ime_commit(CJK));
        SignalRuntime::flush();
        assert_eq!(
            handle.text(),
            "aか",
            "enabled field accepts an IME commit after a keystroke"
        );
        assert_eq!(runtime.ime_state(), ImeState::Idle);
    });
}
