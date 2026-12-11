//! COVERAGE witness — Card **IG** disabled/read-only inert-gate EDGE lines the
//! main `behav_ig_disabled_readonly_input_gate.rs` suite does not exercise.
//!
//! Two genuinely-reachable edge lines the IG suite misses, driven through the
//! REAL runtime dispatch pipeline (never a synthetic direct-`handle` call) and
//! the REAL boxed-widget forward — both asserted against band-aid-immune
//! observables (the per-window `FocusManager`, the bound model plaintext, the
//! `ImeState` machine, a captured `on_change` buffer, the boxed
//! `accepts_text_input()` return), never source strings.
//!
//! ## `text_area.rs:4522` — `TextArea::handle` disabled short-circuit
//!
//! The IG suite's `disabled_text_area_is_inert_to_keyboard_and_ime` drives only
//! keyboard + IME, which route to the FOCUSED widget — and a disabled area is
//! not focusable, so those events never reach `TextArea::handle` and the
//! `if self.is_disabled.peek() { return EventResult::Ignored }` gate is never
//! executed. A plain left-click, however, hit-tests to the area (hit-testing is
//! focus-independent) and IS dispatched to `handle`. There the gate fires.
//!
//! LOAD-BEARING: the gate is what keeps a disabled area click-inert. Without it
//! the click flows into the normal `MouseDown` arm, which calls
//! `ctx.request_focus(handle)` — and the runtime applies an EXPLICIT focus
//! request UNCONDITIONALLY (`runtime.rs` focus-request arm has no
//! `is_focusable` check; only the auto-focus FALLBACK checks focusability). So
//! removing the gate would let a disabled area's own `request_focus` focus it.
//! The paired ENABLED control (which DOES focus at the same coordinates) proves
//! the click actually lands on the area (non-vacuity) — so the disabled area's
//! click reaches `handle` and executes line 4522.
//!
//! ## `widget.rs:2487-2489` — `Box<dyn Widget>::accepts_text_input` forward
//!
//! The IME editability gate is a per-event reader the runtime reads off the
//! arena-stored `Box<dyn Widget>`. An UNFORWARDED default on the blanket
//! `impl Widget for Box<dyn Widget>` would bind the permissive `true`, wrongly
//! treating a boxed read_only / disabled field as edit-accepting. The forward
//! is exercised by binding a concrete field as `Box<dyn Widget>` and calling
//! `accepts_text_input()` on THAT binding (method resolution picks the blanket
//! impl before deref). A disabled / read_only field must report `false` through
//! the box; the paired ENABLED field reporting `true` proves the forward
//! returns the INNER widget's real value, not a constant.
//!
//! ## `text_area.rs:4203` — NOT tested (documented-equivalent)
//!
//! The `read_only` early-return in `RcRefCellModel::abort_composition` is
//! symmetric defense-in-depth with NO band-aid-immune observable in production:
//!  - The only production caller of the adapter's `abort_composition` is
//!    `Runtime::revert_ime_composition_for_widget` → `registry
//!    .ime_abort_composition(token)`, which early-returns unless
//!    `ime_composition_range(token)` is `Some`. A read_only area never registers
//!    an in-flight composition (IME dispatch is gated on `accepts_text_input()`
//!    at `focused_is_ime_model_target`, AND the adapter's own `set_composition`
//!    is read_only-guarded), so that range is ALWAYS `None` for read_only — the
//!    abort is never called on a read_only adapter.
//!  - Even if it WERE called, both branches are no-ops for a read_only field:
//!    the guard returns, and the forward reaches `inner.abort_composition()` on
//!    a composition-less `EditHistory`, which is itself an inert no-op (proven
//!    by `openapp-text`'s `abort_composition_without_active_is_noop`). So no
//!    observable distinguishes guard-present from guard-absent; a "covering"
//!    test would be GREEN with or without the line — a band-aid. Classified as a
//!    documented-equivalent rather than contrived.
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::{ImeState, Runtime, Widget};
use openapp_widgets::{text_area, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

/// Mount `widget` as the root of a fresh per-window [`Runtime`] and run the
/// first layout pass. Returns the runtime + the widget's canonical id.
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
// text_area.rs:4522 — the disabled `TextArea::handle` short-circuit.
// ═══════════════════════════════════════════════════════════════════════

/// A left-click at a disabled `TextArea`'s rect reaches its `handle` (hit-test
/// is focus-independent) and MUST short-circuit to `EventResult::Ignored`: the
/// area does not focus, its model is untouched, `on_change` never fires, and
/// the IME machine stays `Idle`. The paired ENABLED control focusing at the
/// same coordinates proves the click lands on the area (non-vacuity), so the
/// disabled area's click genuinely executes line 4522.
#[test]
fn disabled_text_area_click_short_circuits_handle_no_focus() {
    on_main(|| {
        // ── Control: an ENABLED area focuses on a click at (12, 12) — proves
        // the click at these coordinates lands on the area's `handle`.
        let enabled = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
        let (mut rt_e, id_e) = mount(0x4A01, Box::new(enabled));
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
            "[IG-cov] control: an ENABLED TextArea must focus on a click at \
             (12,12) — proves the click reaches `handle`"
        );

        // ── The disabled area at the same coordinates must be click-inert.
        let builder =
            text_area(EditHistory::new(openapp_text::GapBuffer::from("seed"))).disabled(true);
        let handle = builder.handle();
        // Owner ruling #1: the committed-text notification IS the `text_signal()`
        // write — observe it with the house effect spy.
        let (spy, _watch) = crate::common::watch_changes(&handle.text_signal());
        let area = builder.build();
        let (mut rt_d, id_d) = mount(0x4A02, Box::new(area));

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
        SignalRuntime::flush();

        assert_ne!(
            focused_id(&rt_d),
            Some(id_d),
            "[IG-cov #4522] a disabled TextArea must NOT focus on a click — its \
             `handle` must short-circuit before the MouseDown arm's \
             `request_focus` (which the runtime applies UNCONDITIONALLY)"
        );
        assert_eq!(
            focused_id(&rt_d),
            None,
            "[IG-cov #4522] nothing else is focusable, so focus stays empty"
        );
        assert_eq!(
            handle.text(),
            "seed",
            "[IG-cov #4522] a click on a disabled TextArea must not mutate its \
             model"
        );
        assert!(
            spy.borrow().is_empty(),
            "[IG-cov #4522] a disabled TextArea must fire no on_change; spy \
             captured {:?}",
            *spy.borrow()
        );
        assert_eq!(
            rt_d.ime_state(),
            ImeState::Idle,
            "[IG-cov #4522] a disabled TextArea click must not touch the IME \
             machine"
        );
    });
}

/// Reinforcement: with the disabled area force-mounted, a subsequent typed
/// keystroke dispatched after the inert click still leaves the model empty of
/// the keystroke — the gate holds across the whole dispatch, not just the
/// focus arm. (The click never focused it, so the TextInput has no focused
/// target either; both layers keep the model at its seed.)
#[test]
fn disabled_text_area_click_then_keystroke_leaves_model_at_seed() {
    on_main(|| {
        let builder =
            text_area(EditHistory::new(openapp_text::GapBuffer::from("seed"))).disabled(true);
        let handle = builder.handle();
        let area = builder.build();
        let (mut rt, id) = mount(0x4A03, Box::new(area));

        let _ = rt.dispatch_event(&{
            let __w606_input_0 = 20.0;
            let __w606_input_1 = 20.0;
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
        let _ = rt.dispatch_event(&{
            let __w606_input_0 = "z";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        SignalRuntime::flush();

        assert_ne!(
            focused_id(&rt),
            Some(id),
            "[IG-cov #4522] the disabled area stays unfocused after a click"
        );
        assert_eq!(
            handle.text(),
            "seed",
            "[IG-cov #4522] neither the click nor the keystroke mutates a \
             disabled TextArea"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════
// widget.rs:2487-2489 — the `Box<dyn Widget>::accepts_text_input` forward.
// ═══════════════════════════════════════════════════════════════════════

/// A disabled / read_only field boxed as `Box<dyn Widget>` must report
/// `accepts_text_input() == false` THROUGH the blanket-impl forward — the
/// runtime reads this off the arena-stored box to gate the IME model path.
/// The paired ENABLED fields reporting `true` through the same boxed path prove
/// the forward returns the inner widget's real value, not a constant `false`.
#[test]
fn boxed_disabled_and_read_only_fields_report_not_accepts_text_input() {
    on_main(|| {
        // ── disabled — false through the box (both widgets).
        let disabled_area: Box<dyn Widget> = Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::new()))
                .disabled(true)
                .build(),
        );
        assert!(
            !disabled_area.accepts_text_input(),
            "[IG-cov #2487] a boxed disabled TextArea must report \
             accepts_text_input()==false through the Box<dyn Widget> forward"
        );
        let disabled_field: Box<dyn Widget> = Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .disabled(true)
                .build(),
        );
        assert!(
            !disabled_field.accepts_text_input(),
            "[IG-cov #2487] a boxed disabled TextField must report \
             accepts_text_input()==false through the boxed forward"
        );

        // ── read_only — false through the box (both widgets). read_only stays
        // focusable/selectable but IME-editability is false.
        let read_only_area: Box<dyn Widget> = Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from("hello")))
                .read_only(true)
                .build(),
        );
        assert!(
            !read_only_area.accepts_text_input(),
            "[IG-cov #2487] a boxed read_only TextArea must report \
             accepts_text_input()==false through the boxed forward"
        );
        let read_only_field: Box<dyn Widget> = Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from("hello")))
                .read_only(true)
                .build(),
        );
        assert!(
            !read_only_field.accepts_text_input(),
            "[IG-cov #2487] a boxed read_only TextField must report \
             accepts_text_input()==false through the boxed forward"
        );

        // ── Non-vacuity: an ENABLED editable field reports TRUE through the
        // SAME boxed forward — so `false` above is the inner value, not a
        // swallowed constant.
        let enabled_area: Box<dyn Widget> =
            Box::new(text_area(EditHistory::new(openapp_text::GapBuffer::new())).build());
        assert!(
            enabled_area.accepts_text_input(),
            "[IG-cov #2487] an enabled boxed TextArea must report \
             accepts_text_input()==true — the forward returns the inner value"
        );
        let enabled_field: Box<dyn Widget> =
            Box::new(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build());
        assert!(
            enabled_field.accepts_text_input(),
            "[IG-cov #2487] an enabled boxed TextField must report \
             accepts_text_input()==true — the forward returns the inner value"
        );
    });
}
