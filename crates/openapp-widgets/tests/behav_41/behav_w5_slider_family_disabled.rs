//! **CARD W5 / A3-05 — Dial / RangeSlider / LcdDisplay gain a `.disabled()`
//! builder that actually disables.**
//!
//! Before this fix the three widgets had NO `.disabled()` builder (only
//! `Slider` did) and their paint bodies hard-coded `poll_disabled(.., false)` —
//! which CLEARS the arena DISABLED bit every paint, so the 0.5-opacity dim
//! branch was dead-by-construction and a dial could not be disabled at all.
//!
//! The fix mirrors `Slider`: a `.disabled(impl Into<MaybeSignal<bool>>)` builder
//! feeding (1) `poll_disabled(.., self.is_disabled.get())` in paint, (2) a
//! top-of-`handle` gate (Dial/RangeSlider), and (3) `AxState.disabled` carry.
//!
//! # Band-aid-immune observables (through the REAL runtime)
//!
//!   * **Keyboard-inert:** a Tab-focused `.disabled(true)` Dial / RangeSlider
//!     receives ArrowUp/ArrowRight via `Runtime::dispatch_event` and the bound
//!     `Signal` does NOT move (an ENABLED control DOES move — the control arm).
//!   * **DISABLED bit set:** after a paint, the arena DISABLED pseudo-bit is set
//!     for a `.disabled(true)` widget and clear for `.disabled(false)` (proving
//!     the poll forwards the real value, not the dead `false`).
//!   * **a11y carry:** `Widget::accessibility().state.disabled` is `true`.
//!
//! AP#18 revert-replay (each REDs an arm):
//!   * revert the `handle` disabled gate → the ArrowUp moves the signal.
//!   * revert `poll_disabled(.., self.is_disabled.get())` back to `false` → the
//!     arena DISABLED bit stays clear.
//!   * revert the `AxState { disabled: .. }` carry → `state.disabled` is false.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{pseudo, Runtime, Widget, WidgetId};
use openapp_widgets::{dial, lcd_display, range_slider};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const SURFACE: Size = Size {
    width: 200.0,
    height: 48.0,
};

fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a widget as root, laid out + painted (caches bounds), tab ring built.
fn mount(seed: u64, w: impl Widget + 'static) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = rt.insert_dyn_scoped(Box::new(w));
    rt.set_root(id);
    rt.layout(SURFACE);
    let mut warm = MockPainter::new();
    rt.paint(&mut warm);
    rt.rebuild_focus_tab_ring_for_test_support();
    (rt, id)
}

fn disabled_bit(rt: &mut Runtime, id: WidgetId) -> bool {
    let mut mock = MockPainter::new();
    rt.paint(&mut mock);
    (rt.arena().pseudo_state_bits(id) & pseudo::DISABLED) != 0
}

// ════════════════════════════════════════════════════════════════════════
// DIAL
// ════════════════════════════════════════════════════════════════════════
#[test]
fn disabled_dial_ignores_arrow_key_enabled_dial_moves() {
    on_main(|| {
        with_primed_prefs(|| {
            // Disabled — ArrowUp must NOT move the signal.
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let (mut rt, _id) = mount(
                    0xD15A_0001,
                    dial(value.clone()).range(0.0, 1.0).step(0.1).disabled(true),
                );
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Tab,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = Key::ArrowUp;
                    let rt: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    value.peek(),
                    0.5,
                    "A3-05: a `.disabled(true)` Dial must ignore ArrowUp — the \
                     bound Signal stays at its seed (0.5)."
                );
            });
            // Enabled control — ArrowUp DOES move (the keyboard path works; the
            // gate is what blocks it above).
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let (mut rt, _id) =
                    mount(0xD15A_0002, dial(value.clone()).range(0.0, 1.0).step(0.1));
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Tab,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = Key::ArrowUp;
                    let rt: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert!(
                    value.peek() > 0.5,
                    "control: an ENABLED Dial's ArrowUp DOES move the signal \
                     (got {}) — proving the disabled arm above is the gate, not a \
                     broken keyboard path.",
                    value.peek()
                );
            });
        });
    });
}

#[test]
fn disabled_dial_sets_arena_bit_and_ax_carry() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new(0.5_f32);
                let (mut rt_on, id_on) = mount(
                    0xD15A_0003,
                    dial(value.clone()).range(0.0, 1.0).disabled(true),
                );
                assert!(
                    disabled_bit(&mut rt_on, id_on),
                    "A3-05: a `.disabled(true)` Dial's paint must SET the arena \
                     DISABLED bit (poll forwards the real value)."
                );

                let value2 = Signal::new(0.5_f32);
                let (mut rt_off, id_off) = mount(0xD15A_0004, dial(value2.clone()).range(0.0, 1.0));
                assert!(
                    !disabled_bit(&mut rt_off, id_off),
                    "control: an enabled Dial leaves the DISABLED bit clear."
                );

                // a11y carry.
                let d = dial(Signal::new(0.5_f32)).range(0.0, 1.0).disabled(true);
                let node = Widget::accessibility(&d).expect("dial publishes a node");
                assert!(
                    node.state.disabled,
                    "A3-05: a `.disabled(true)` Dial publishes AxState.disabled = true."
                );
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// RANGE SLIDER
// ════════════════════════════════════════════════════════════════════════
#[test]
fn disabled_range_slider_ignores_arrow_key_and_carries_ax() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::new((20.0_f32, 80.0_f32));
                let (mut rt, _id) = mount(
                    0x2A5A_0001,
                    range_slider(value.clone())
                        .range(0.0, 100.0)
                        .step(5.0)
                        .disabled(true),
                );
                {
                    let __w606_input_0 = &mut rt;
                    let rt: &mut Runtime = __w606_input_0;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Tab,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = Key::ArrowRight;
                    let rt: &mut Runtime = __w606_input_0;
                    let k: Key = __w606_input_1;
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                assert_eq!(
                    value.peek(),
                    (20.0, 80.0),
                    "A3-05: a `.disabled(true)` RangeSlider must ignore ArrowRight — \
                     the bound pair stays at its seed."
                );

                let rs = range_slider(Signal::new((20.0_f32, 80.0_f32)))
                    .range(0.0, 100.0)
                    .disabled(true);
                let node = Widget::accessibility(&rs).expect("range slider node");
                assert!(
                    node.state.disabled,
                    "A3-05: a `.disabled(true)` RangeSlider publishes AxState.disabled = true."
                );
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// LCD DISPLAY (family parity — no handle; the observables are the arena bit +
// the a11y carry).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn disabled_lcd_display_sets_arena_bit_and_ax_carry() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let (mut rt_on, id_on) = mount(0x1CD0_0001, lcd_display("42").disabled(true));
                assert!(
                    disabled_bit(&mut rt_on, id_on),
                    "A3-05: a `.disabled(true)` LcdDisplay's paint must SET the arena \
                     DISABLED bit (the dim branch is now reachable)."
                );

                let (mut rt_off, id_off) = mount(0x1CD0_0002, lcd_display("42"));
                assert!(
                    !disabled_bit(&mut rt_off, id_off),
                    "control: an enabled LcdDisplay leaves the DISABLED bit clear."
                );

                let lcd = lcd_display("42").disabled(true);
                let node = Widget::accessibility(&lcd).expect("lcd publishes a node");
                assert!(
                    node.state.disabled,
                    "A3-05: a `.disabled(true)` LcdDisplay publishes AxState.disabled = true."
                );
            });
        });
    });
}
