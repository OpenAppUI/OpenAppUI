//! **Ghost-click gate — the release-inside-bounds half of the click contract,
//! across the click-firing widget class.**
//!
//! Regression coverage for the pointer-capture "ghost click" fix
//! (`origin/main` 933149e41). Pointer capture (bug #12, `5ed7b525e`) delivers
//! the terminating `MouseUp` to the CAPTURED press target via its ancestor
//! chain instead of a fresh hit-test, so a press→drag-OUT→release-OUTSIDE used
//! to fire the widget's activation anyway (the "ghost click"). The fix has the
//! runtime compute `EventCtx::press_released_outside` (true iff a captured
//! `MouseUp` releases outside the captured target's bounds) and the click-firing
//! widgets CANCEL their activation when it is set — restoring the native
//! "slid off before releasing → cancel" behavior.
//!
//! # What this file pins
//!
//! The existing ship-gate
//! `seam_d9_l3_state_machine_transitions::button_press_then_drag_out_cancels_click`
//! pins the **Button** case. This file extends the guarantee to the whole
//! click-firing class the fix touched — **Button, ToggleButton, Checkbox,
//! Switch, Container** — and adds the two boundary cases a too-broad or
//! too-narrow gate would break:
//!
//! - **A. Normal click** (press inside → release inside) → activation FIRES.
//!   Positive control: also proves the widget's bounds actually contain the
//!   press point, so a geometry mistake fails loudly instead of green-by-luck.
//! - **B. Ghost click** (press inside → drag OUT → release OUTSIDE) → activation
//!   does NOT fire. This is the fix.
//! - **C. Re-arm** (press inside → drag out → drag BACK in → release inside) →
//!   activation FIRES. The release-INSIDE point re-arms the click, exactly like
//!   a native control — proving the gate keys on the release position, not on
//!   "the pointer ever left the bounds".
//!
//! # What this file deliberately does NOT re-pin
//!
//! The complementary "capture must still DELIVER the terminating `MouseUp` so a
//! drag consumer can finalize" guarantee is pinned end-to-end by
//! `openapp-widget/tests/behav_pointer_capture_drag_outside_bounds.rs`
//! (`pointer_capture_thumb_drag_follows_cursor_outside_bounds`): a real
//! `ScrollArea` thumb drag whose terminating `MouseUp` lands OUTSIDE the panel
//! still finalizes (offset stable, capture released). The fix leaves that green
//! because a drag consumer ignores `press_released_outside`; only click-firing
//! widgets consult it.
//!
//! # Regression shape (revert-replay)
//!
//! Revert any widget's `if ctx.press_released_outside() { return
//! EventResult::Handled; }` guard → that widget's scenario B flips RED
//! (activation fires on the out-of-bounds release). Widen the gate to suppress
//! on release-inside → scenario A/C flip RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{guarded_effect, EffectHandle, Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{button, checkbox, container, switch, toggle_button};

// ─── Singleton main-thread worker (openapp-signals is main-thread-pinned) ──────

use openapp_widgets_testkit::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(9001));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── Geometry ──────────────────────────────────────────────────────────────
//
// Identical to the Button ship-gate: a 200×60 surface. A root widget laid out
// to this size fills it (bounds = (0,0,200,60)), so INSIDE is contained and
// OUTSIDE (y = 200, well past the 60-tall surface) is not.

const SURFACE: Size = Size {
    width: 200.0,
    height: 60.0,
};
const INSIDE: Point = Point::new(100.0, 30.0);
const OUTSIDE: Point = Point::new(10.0, 200.0);

/// Drive the three-scenario sequence (normal-click / ghost-click / re-arm)
/// against the already-mounted-and-laid-out `rt`, asserting the shared
/// activation `count` after each. `count` is incremented once per activation by
/// the widget's `on_click` / `on_change` / `on_toggle` handler.
fn assert_drag_out_gate(widget: &str, rt: &mut Runtime, count: &Arc<AtomicU32>) {
    // ── A. Normal click: press inside → release inside → ACTIVATES.
    //    (Also the geometry positive control — if the press point missed the
    //    widget bounds this would stay 0 and fail here, not silently pass B.)
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "{widget}: a normal press-release-INSIDE must fire the activation \
         (positive control — also proves INSIDE={INSIDE:?} is within the \
         widget's laid-out bounds)."
    );

    // ── B. Ghost click: press inside → drag OUT → release OUTSIDE → NO activation.
    //    THE FIX. Pointer capture still delivers this terminating MouseUp to the
    //    widget, but `EventCtx::press_released_outside` is set, so the widget
    //    cancels its activation. A regression (reverting the widget's
    //    `press_released_outside` guard) fires the activation → count == 2.
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = OUTSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = OUTSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "{widget}: press→drag-OUT→release-OUTSIDE must NOT activate (the \
         pointer-capture ghost click). The user pressed the control, slid off \
         to OUTSIDE={OUTSIDE:?}, and released outside its bounds — the \
         activation must be cancelled. If this regresses, the widget's MouseUp \
         arm stopped consulting `EventCtx::press_released_outside`."
    );

    // ── C. Re-arm: press inside → drag out → drag BACK in → release inside → ACTIVATES.
    //    The gate keys on the RELEASE position, not on "the pointer ever left":
    //    returning to the control before releasing re-arms the click (native
    //    parity). A too-broad gate (suppress whenever the pointer left the
    //    bounds during the press) would leave this at count == 1 and fail.
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = OUTSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(rt);
        let __w606_input_1 = INSIDE;
        let rt: &mut Runtime = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "{widget}: releasing back INSIDE after a drag-out must RE-ARM the click \
         (the gate keys on the release position, not on whether the pointer \
         ever left the bounds). Expected a second activation."
    );
}

// ─── Button ────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=regression-gate; mechanism=Button::handle MouseUp consults EventCtx::press_released_outside — press→drag-out→release-outside cancels on_click, release-inside re-arms (pointer-capture ghost-click fix 933149e41)
#[test]
fn button_drag_out_cancels_click_and_release_inside_rearms() {
    on_main(|| {
        let count = Arc::new(AtomicU32::new(0));
        let cc = count.clone();
        let scope = SignalScope::new();
        scope.run(|| {
            let w = button("Go");
            let _sub_w_clicked = w.clicked().subscribe(move |_e| {
                cc.fetch_add(1, Ordering::SeqCst);
            });
            let mut rt = fresh_runtime();
            let (id, _h) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(id);
            rt.layout(SURFACE);
            assert_drag_out_gate("Button", &mut rt, &count);
        });
    });
}

/// Owner ruling #1: an activation of a two-state control IS a write of its
/// bound Signal — count those writes with an effect (registration run skipped)
/// exactly where the old `on_toggle` / `on_change` spies counted invocations.
fn count_activations(state: &Signal<bool>, count: Arc<AtomicU32>) -> EffectHandle {
    let sig = state.clone();
    let first = std::cell::Cell::new(true);
    guarded_effect(move || {
        let _ = sig.get();
        if first.replace(false) {
            return;
        }
        count.fetch_add(1, Ordering::SeqCst);
    })
}

// ─── ToggleButton ────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=regression-gate; mechanism=ToggleButton::handle MouseUp consults EventCtx::press_released_outside — drag-out release-outside does not toggle (on_toggle counts activations), release-inside re-arms
#[test]
fn toggle_button_drag_out_cancels_toggle_and_release_inside_rearms() {
    on_main(|| {
        let count = Arc::new(AtomicU32::new(0));
        let cc = count.clone();
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::new(false);
            let _watch = count_activations(&state, cc);
            let w = toggle_button("T", state);
            let mut rt = fresh_runtime();
            let (id, _h) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(id);
            rt.layout(SURFACE);
            assert_drag_out_gate("ToggleButton", &mut rt, &count);
        });
    });
}

// ─── Checkbox ────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=regression-gate; mechanism=Checkbox::handle MouseUp consults EventCtx::press_released_outside — drag-out release-outside does not toggle the checked bit (on_change counts activations), release-inside re-arms
#[test]
fn checkbox_drag_out_cancels_toggle_and_release_inside_rearms() {
    on_main(|| {
        let count = Arc::new(AtomicU32::new(0));
        let cc = count.clone();
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::new(false);
            let _watch = count_activations(&state, cc);
            let w = checkbox("Agree", state);
            let mut rt = fresh_runtime();
            let (id, _h) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(id);
            rt.layout(SURFACE);
            assert_drag_out_gate("Checkbox", &mut rt, &count);
        });
    });
}

// ─── Switch ──────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=regression-gate; mechanism=Switch::handle MouseUp consults EventCtx::press_released_outside — drag-out release-outside does not toggle the on/off bit (on_change counts activations), release-inside re-arms
#[test]
fn switch_drag_out_cancels_toggle_and_release_inside_rearms() {
    on_main(|| {
        let count = Arc::new(AtomicU32::new(0));
        let cc = count.clone();
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::new(false);
            let _watch = count_activations(&state, cc);
            let w = switch(state);
            let mut rt = fresh_runtime();
            let (id, _h) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(id);
            rt.layout(SURFACE);
            assert_drag_out_gate("Switch", &mut rt, &count);
        });
    });
}

// ─── Container (clickable) ────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=regression-gate; mechanism=Container::handle MouseUp consults EventCtx::press_released_outside — the deferred "cancel-on-mouse-up-outside" (ARCH §5.1) is now enforced: drag-out release-outside does not fire on_click, release-inside re-arms
#[test]
fn container_drag_out_cancels_click_and_release_inside_rearms() {
    on_main(|| {
        let count = Arc::new(AtomicU32::new(0));
        let cc = count.clone();
        let scope = SignalScope::new();
        scope.run(|| {
            // An empty `FillContainer` fills the root viewport, so its bounds
            // are (0,0,200,60) — INSIDE/OUTSIDE resolve the same as the leaf
            // controls above.
            let w = container();
            let _sub_w_clicked = w.clicked().subscribe(move |_e| {
                cc.fetch_add(1, Ordering::SeqCst);
            });
            let mut rt = fresh_runtime();
            let (id, _h) = rt.insert_dyn_scoped(Box::new(w));
            rt.set_root(id);
            rt.layout(SURFACE);
            assert_drag_out_gate("Container", &mut rt, &count);
        });
    });
}
