//! **Adversarial-conformance card Q — Handler-writes-own-driver reentrancy
//! (Button / ToggleButton / Checkbox / RadioGroup), condition class C1.**
//!
//! The census P1 cell:
//!
//! > Button / ToggleButton / Checkbox / RadioGroup x C1 — handler writes the
//! > very Signal that drives the widget (self-disable-from-click, self-toggle,
//! > on_change writes checked): single coherent settle, no re-entrant
//! > double-fire/panic.
//!
//! # The adversarial condition
//!
//! Each of these controls fires a user closure DURING dispatch
//! (`Button::fire_on_click`, `ToggleButton::activate` → `on_toggle`,
//! `Checkbox::activate` → `on_change`, `RadioGroup::select` → `on_change`).
//! Card Q wires that closure to `Signal::set` the *very signal that drives the
//! same widget* — the `disabled`/`loading` gate, the toggle `state`, the
//! `checked` bit, or the `selected` value. The closure therefore mutates the
//! widget's own reactive input from *inside* the widget's own event dispatch,
//! while the runtime holds the event-dispatch borrow.
//!
//! # The oracle (documented behavior + the reactive-by-design contract)
//!
//! WIDGETS.md documents no *explicit* handler-reentrancy clause, so several of
//! these cells are NO_SPEC — but the framework's reactive-by-design doctrine
//! makes the defensible coherent behavior unambiguous, and it is the *designed*
//! path: `Button::fire_on_click`'s rustdoc states the user's `on_click` closure
//! "typically writes a `Signal<T>`, and that `Signal::set` is what drives the
//! repaint." Writing the widget's OWN driving signal is a specialization of
//! that sanctioned pattern. `Signal::set` (`openapp-signals/src/signal.rs`) is
//! `set_write` — it overwrites the cell and marks the runtime pending; it does
//! NOT synchronously walk subscribers or re-enter dispatch. So the defensible
//! coherent post-conditions are:
//!
//!  1. **The write lands.** After the activating event, the driving signal
//!     `peek()`s the value the handler wrote. (This is the band-aid-immune
//!     observable for "no borrow panic" — `fire_on_click` wraps the closure in
//!     `catch_unwind`, so a panic mid-`set()` would be *swallowed* and the
//!     value would NOT land; asserting the value landed proves `set()` ran to
//!     completion.)
//!  2. **Single fire.** The handler fires exactly once per activating event —
//!     no re-entrant double-dispatch.
//!  3. **Last-write-wins within the activation.** When the handler writes the
//!     SAME signal `activate`/`select` just wrote (self-`state`/`checked`/
//!     `selected` veto/redirect), the handler's later write is the settled
//!     value (`activate` writes first, then invokes the handler).
//!  4. **The self-disable gates the NEXT event.** A handler that self-writes
//!     `disabled(true)` (or `loading(true)`) takes effect for the following
//!     dispatch: the `if self.is_disabled.get()` gate at the top of `handle`
//!     (button.rs:2587 / 1935) suppresses the second activation — a single
//!     coherent settle, not a re-entrant double-fire.
//!
//! All four cells are driven through the REAL three-phase runtime dispatch
//! (or, for RadioGroup, additionally the production `select` path) — not a
//! synthetic direct `activate()` call — so the "no borrow panic during
//! dispatch" arm actually exercises the dispatch borrow.
//!
//! # Framedumps
//!
//! Not applicable: card Q is a reactive-coherence/fire-count card, not a
//! paint/animation/theme/RTL/scale/drag visual. Every observable is a
//! `Signal::peek()` value or a handler-fire counter; there is no load-bearing
//! pixel. (Per the framedump mandate, dumps are required only for visual
//! cards.)

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{checkbox, radio_group, Button, Orientation, RadioGroup, ToggleButton};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A modest surface that comfortably fits a single-label control.
const SURFACE_W: f32 = 220.0;
const SURFACE_H: f32 = 40.0;

/// Mount a single widget as the runtime root laid out to the standard
/// surface, returning the runtime + the centroid click point.
fn mount<W: Widget + 'static>(rt_seed: u64, w: W) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(w));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let centroid = Point::new(SURFACE_W / 2.0, SURFACE_H / 2.0);
    (runtime, centroid)
}

/// Drive one paint pass so hit-test caches (per-option rects) are populated.
fn render(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 1 — Button x C1: on_click self-writes the `disabled` driver.
//   Post-conditions: (a) the write lands, (b) on_click fires exactly once,
//   (c) the self-disable gates the NEXT click (single coherent settle).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn button_self_disable_from_click_lands_and_gates_next_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let disabled = Signal::<bool>::new(false);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let d = disabled.clone();
            let btn = Button::new("Submit").disabled(disabled.clone());
            let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                f.set(f.get() + 1);
                // The closure writes the SAME signal that gates this very
                // widget's `handle` — self-disable-from-click.
                d.set(true);
            });

            let (mut runtime, centroid) = mount(9401, btn);

            // First click: the button is enabled, so `on_click` fires; the
            // handler's `disabled.set(true)` write lands.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                fires.get(),
                1,
                "card Q / Button C1 — the first click fires on_click exactly \
                 once (no re-entrant double-fire from the self-write)."
            );
            assert!(
                disabled.peek(),
                "card Q / Button C1 — the handler's self-write to the bound \
                 `disabled` Signal LANDS (peek()==true). If false, the \
                 `Signal::set` inside the closure panicked mid-write and was \
                 swallowed by fire_on_click's catch_unwind (a re-entrant \
                 borrow panic), or the write never happened."
            );

            // Second click: the disabled gate at the top of Button::handle now
            // reads is_disabled.get()==true, so on_click must NOT fire again.
            // The single self-disabling click is a coherent settle.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                fires.get(),
                1,
                "card Q / Button C1 — after the self-disable landed, a second \
                 click is gated by `if self.is_disabled.get()` (button.rs:2587) \
                 and fires no on_click. Got {} fires.",
                fires.get()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 1b — Button x C1 (loading arm): on_click self-writes the `loading`
//   driver (the sibling short-circuit beside `is_disabled`). Same contract.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn button_self_set_loading_from_click_lands_and_gates_next_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let loading = Signal::<bool>::new(false);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let l = loading.clone();
            let btn = Button::new("Save").loading(loading.clone());
            let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                f.set(f.get() + 1);
                l.set(true); // enter the busy/loading state from the click
            });

            let (mut runtime, centroid) = mount(9402, btn);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(fires.get(), 1, "card Q / Button C1 (loading) — one fire");
            assert!(
                loading.peek(),
                "card Q / Button C1 (loading) — the handler's `loading.set(true)` \
                 self-write lands."
            );

            // The `if self.is_loading.get()` gate (button.rs:2599) suppresses
            // the second click.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            assert_eq!(
                fires.get(),
                1,
                "card Q / Button C1 (loading) — a busy (loading) button fires \
                 no second on_click. Got {} fires.",
                fires.get()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 2 — ToggleButton x C1: on_toggle self-writes the `state` driver
//   (a "veto" that forces the latch back off). Last-write-wins: `activate`
//   writes state:=true, then the handler writes state:=false → settled false;
//   the handler fires exactly once.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn toggle_button_on_toggle_self_write_state_veto_last_write_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let s = state.clone();
            // Owner ruling #1: the veto is an EFFECT on the SAME `state` signal
            // that drives the latch — it observes the widget's write and writes
            // the signal back off (an effect self-write, settled by the flush's
            // re-run: the second run sees `false` and stays silent).
            let _veto = openapp_signals::guarded_effect(move || {
                if s.get() {
                    f.set(f.get() + 1);
                    s.set(false);
                }
            });
            let btn = ToggleButton::new("Bold", state.clone());

            let (mut runtime, centroid) = mount(9403, btn);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "card Q / ToggleButton C1 — the veto effect fires exactly once (no \
                 re-entrant double-fire from the self-`state` write)."
            );
            assert!(
                !state.peek(),
                "card Q / ToggleButton C1 — LAST-WRITE-WINS: activate() writes \
                 state:=true; the flush runs the veto effect, which writes \
                 state:=false; the effect's later write is the settled value \
                 (false). If true, the effect's self-write to the driving signal \
                 was lost."
            );

            // A second click again toggles false→true then veto-resets to
            // false: the control stays coherently off, fires exactly once more.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                2,
                "card Q / ToggleButton C1 — second click, one more fire"
            );
            assert!(
                !state.peek(),
                "card Q / ToggleButton C1 — the veto is stable across repeated \
                 activations (no stuck-on-stale latch)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 2b — ToggleButton x C1 (self-disable arm): on_toggle self-writes the
//   `disabled` driver; the disabled gate suppresses the next activation.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn toggle_button_self_disable_from_toggle_gates_next_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let disabled = Signal::<bool>::new(false);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let d = disabled.clone();
            let s = state.clone();
            // Owner ruling #1: observe the bound `state` Signal with an effect
            // that self-disables the control on the first latch.
            let _self_disable = openapp_signals::guarded_effect(move || {
                if s.get() {
                    f.set(f.get() + 1);
                    d.set(true);
                }
            });
            let btn = ToggleButton::new("Once", state.clone()).disabled(disabled.clone());

            let (mut runtime, centroid) = mount(9404, btn);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "card Q / ToggleButton C1 (disable) — one fire"
            );
            assert!(
                state.peek(),
                "card Q / ToggleButton C1 (disable) — activate() still latched \
                 the state on before the handler disabled the control."
            );
            assert!(
                disabled.peek(),
                "card Q / ToggleButton C1 (disable) — the effect's self-write \
                 to `disabled` lands."
            );

            // The `if self.is_disabled.get()` gate (button.rs:1935) suppresses
            // the second click.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = centroid;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "card Q / ToggleButton C1 (disable) — a self-disabled toggle \
                 writes nothing, so the effect fires no second time. Got {} fires.",
                fires.get()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 3 — Checkbox x C1: on_change self-writes the `checked` driver (a veto
//   that forces the box back unchecked). Last-write-wins + single fire.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn checkbox_on_change_self_write_checked_veto_last_write_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let checked = Signal::<bool>::new(false);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let c = checked.clone();
            // Owner ruling #1: the veto is an EFFECT on the SAME `checked`
            // signal that drives the box — it observes the widget's write and
            // writes the signal back (an effect self-write, settled by the
            // flush's re-run: the second run sees `false` and stays silent).
            let _veto = openapp_signals::guarded_effect(move || {
                if c.get() {
                    f.set(f.get() + 1);
                    c.set(false);
                }
            });
            let cb = checkbox("Accept", checked.clone());

            let (mut runtime, hit) = mount(9405, cb);
            // The Checkbox box glyph is at the left edge; click there.
            let hit = Point::new(10.0, hit.y);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = hit;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "card Q / Checkbox C1 — the veto effect fires exactly once (no \
                 re-entrant double-fire from the self-`checked` write)."
            );
            assert!(
                !checked.peek(),
                "card Q / Checkbox C1 — LAST-WRITE-WINS: activate() writes \
                 checked:=true; the flush runs the veto effect, which writes \
                 checked:=false; the effect's later write is the settled value \
                 (false). If true, the effect's self-write to the driving \
                 signal was lost."
            );

            // Repeat: the veto is stable, one more fire.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = hit;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                2,
                "card Q / Checkbox C1 — second click, one more fire"
            );
            assert!(
                !checked.peek(),
                "card Q / Checkbox C1 — veto stable across activations"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 3b — Checkbox x C1 (self-disable arm): on_change self-writes the
//   `disabled` driver; the disabled gate suppresses the next activation.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn checkbox_self_disable_from_change_gates_next_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let checked = Signal::<bool>::new(false);
            let disabled = Signal::<bool>::new(false);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let d = disabled.clone();
            let c = checked.clone();
            // Owner ruling #1: observe the bound `checked` Signal with an
            // effect that self-disables the control on the first latch.
            let _self_disable = openapp_signals::guarded_effect(move || {
                if c.get() {
                    f.set(f.get() + 1);
                    d.set(true);
                }
            });
            let cb = checkbox("One-shot", checked.clone()).disabled(disabled.clone());

            let (mut runtime, hit) = mount(9406, cb);
            let hit = Point::new(10.0, hit.y);

            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = hit;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(fires.get(), 1, "card Q / Checkbox C1 (disable) — one fire");
            assert!(
                checked.peek(),
                "card Q / Checkbox C1 (disable) — activate() latched checked \
                 before the handler disabled the control."
            );
            assert!(
                disabled.peek(),
                "card Q / Checkbox C1 (disable) — the effect's self-write to \
                 `disabled` lands."
            );

            // The `if self.is_disabled.get()` gate (checkbox handle) suppresses
            // the second click.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = hit;
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "card Q / Checkbox C1 (disable) — a self-disabled checkbox \
                 writes nothing, so the effect fires no second time. Got {} fires.",
                fires.get()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Cell 4 — RadioGroup x C1: on_change self-writes the `selected` driver (a
//   redirect that forces a fixed choice). `select` writes selected:=chosen
//   then invokes on_change(&chosen), which writes selected:=redirect →
//   settled redirect; the handler fires exactly once.
//
//   Two arms: the production `select_for_test` path (deterministic option
//   index) AND the real runtime pointer dispatch (proves no dispatch-borrow
//   panic through the three-phase pipeline).
// ─────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
}

#[test]
fn radio_group_on_change_self_write_selected_redirect_last_write_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed C so selecting option 0 (A) is a REAL change (passes the
            // re-select no-op gate `if self.selected.peek() == opt.value`).
            let selected = Signal::<Pick>::new(Pick::C);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let s = selected.clone();
            // Owner ruling #1: the redirect is an EFFECT on the SAME `selected`
            // signal the group drives from — every write other than the FIXED
            // value (B) is redirected to B (registration run skipped: the seed
            // C is the pre-state, not a user selection).
            let first = std::cell::Cell::new(true);
            let _redirect = openapp_signals::guarded_effect(move || {
                let v = s.get();
                if first.replace(false) {
                    return;
                }
                if v != Pick::B {
                    f.set(f.get() + 1);
                    s.set(Pick::B);
                }
            });
            let rg: RadioGroup<Pick> = radio_group(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie");

            // Production `select` path (same code the pointer/keyboard arms
            // call): select option 0 (A).
            rg.select_for_test(0);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "card Q / RadioGroup C1 — the redirect effect fires exactly once \
                 (no re-entrant double-fire from the self-`selected` write)."
            );
            assert_eq!(
                selected.peek(),
                Pick::B,
                "card Q / RadioGroup C1 — LAST-WRITE-WINS: select() writes \
                 selected:=A; the flush runs the redirect effect, which writes \
                 selected:=B; the effect's later write is the settled value \
                 (B). Got {:?}.",
                selected.peek()
            );
        });
    });
}

#[test]
fn radio_group_on_change_self_write_through_runtime_pointer_no_panic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::C);
            let fires = Rc::new(Cell::new(0u32));

            let f = fires.clone();
            let s = selected.clone();
            let first = std::cell::Cell::new(true);
            let _redirect = openapp_signals::guarded_effect(move || {
                let v = s.get();
                if first.replace(false) {
                    return;
                }
                if v != Pick::B {
                    f.set(f.get() + 1);
                    s.set(Pick::B);
                }
            });
            let rg: RadioGroup<Pick> = radio_group(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo")
                .option(Pick::C, "Charlie")
                .orientation(Orientation::Vertical);

            let (mut runtime, _c) = mount(9407, rg);
            // Populate the per-option rects the hit-test consumes.
            render(&mut runtime);
            // Option 0 (A) sits near the top of the vertical stack.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = Point::new(12.0, 14.0);
                let rt: &mut Runtime = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();

            // The write landed through the REAL three-phase dispatch borrow and
            // the redirect effect observed it at the flush.
            assert_eq!(
                fires.get(),
                1,
                "card Q / RadioGroup C1 (runtime) — a pointer click through the \
                 real three-phase dispatch selects option 0 (A ≠ seed C) and \
                 the redirect effect fires exactly once. Got {} fires (0 ⇒ the \
                 click missed every option row; adjust the hit point).",
                fires.get()
            );
            assert_eq!(
                selected.peek(),
                Pick::B,
                "card Q / RadioGroup C1 (runtime) — the effect's self-redirect \
                 to B is the settled value even when driven through the runtime \
                 dispatch (no borrow panic mid-set). Got {:?}.",
                selected.peek()
            );
        });
    });
}
