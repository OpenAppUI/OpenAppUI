//! **Phase 4.9 — P4.9.2 Group C: disabled overlay reaches paint (C1) +
//! disabled behavioral no-op (C2) (p46d-7).**
//!
//! Maps to `docs/build/phase4.9/p4-9-2-controls-goldens-pseudo-matrix-
//! subscription.md` §"Group C".
//!
//! # Production-reachability finding (verified empirically while authoring)
//!
//! Every 4.6 control's paint body opens with
//! `ctx.arena.poll_disabled(ctx.widget_id, <value>)` =
//! `set_pseudo_state_bit(id, DISABLED, <value>)`. The poll runs BEFORE the
//! `let disabled = (bits & DISABLED)` read, so an injected DISABLED bit is
//! CLEARED for any control that polls `false`. The DISABLED state is
//! production-reachable ONLY through a control's OWN `.disabled()` builder,
//! which makes `poll_disabled(id, is_disabled.get()=true)` SET the bit:
//!
//!   - **Checkbox** (checkbox.rs:347/516) and **Switch** (switch.rs:334/535)
//!     have a `.disabled()` builder AND a `handle()` disabled gate. Their
//!     0.5-opacity dim (C1) and their click/key no-op (C2) are BOTH
//!     production-reachable and witnessed here.
//!
//!   - **Slider / RadioGroup / ToggleButton** have NO `.disabled()` builder,
//!     poll a HARDCODED `false`, and have NO `is_disabled` gate in
//!     `handle()` (slider.rs:684 / radio.rs:543 / button.rs:967 — verified
//!     `grep -c "is_disabled" = 0` in each handle body). Their disabled
//!     overlay (slider.rs:516 / radio.rs:446) is **unreachable through any
//!     production-feasible widget-level path** today, and their disabled
//!     no-op is enforced at the RUNTIME event-routing layer (the runtime
//!     does not dispatch to a disabled leaf — P4.9.7's keyboard-dispatch /
//!     routing domain), NOT at the widget `handle()`. A C1/C2 witness for
//!     these three would be a guaranteed false-RED that can only green with
//!     a product fix (add a `.disabled()` builder + paint/handle gate) —
//!     a confirmed-defect-fix-ships-with-its-witness case (INDEX D2), OUT
//!     of this test-hardening card (D1: no product code). They are
//!     therefore **routed**, NOT fabricated as false-RED here. This is a
//!     routing, not an honest-RED residual (no half-open diagnostic on
//!     disk). The card's C1 (slider/radio) + C2 (toggle/slider) premise
//!     assumed a widget-level disabled mechanism that those three controls
//!     do not have.
//!
//! # AP#19 kinds
//!
//! - C1 — ship-gate (the 0.5-opacity dim must reach the painted pixel).
//! - C2 — diagnostic→ship-gate (the disabled handle-gate no-op).
//!
//! # AP#18 load-bearing reverts
//!
//! - C1: `let opacity = if disabled {0.5} else {1.0}` → constant `1.0`
//!   (checkbox.rs:374 / switch.rs:360) → the disabled frame equals the
//!   enabled frame → the `assert!(distinct ...)` fires.
//! - C2: delete the `if self.is_disabled.get() { return Ignored; }`
//!   early-return in `handle()` (checkbox.rs:516 / switch.rs:535) → a
//!   disabled control activates → the bound signal flips / the handler
//!   fires → the no-op assertions trip RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Point;
use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{checkbox, switch, Checkbox, Switch};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ════════════════════════════════════════════════════════════════════════
// === C1 — disabled-overlay-reaches-paint pixel pin (Checkbox + Switch)
// ════════════════════════════════════════════════════════════════════════

const SURFACE_H: i32 = 40;

type Rgba = (u8, u8, u8, u8);

fn distinct(a: Rgba, b: Rgba, tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > tol || d(a.1, b.1) > tol || d(a.2, b.2) > tol || d(a.3, b.3) > tol
}

// The accent-fill sample points (from the Group-B scanline probe): the
// checkbox accent box left edge (x=4) and the switch "on" accent track
// (x=10), both at the vertical center y=20.
const CHECKBOX_ACCENT: (i32, i32) = (4, 20);
const SWITCH_ACCENT: (i32, i32) = (10, 20);

// SEAM-TEST-TAXONOMY: cell=P4.9.2-C1×Checkbox; kind=ship-gate; mechanism=Checkbox .disabled(true) → poll_disabled sets DISABLED → opacity 0.5 dims the accent box fill (checkbox.rs:374) — Skia raster accent-edge sample distinct from enabled. AP#18: `if disabled {0.5}`→`1.0` collapses disabled→enabled → RED.
#[test]
fn checkbox_disabled_overlay_reaches_paint() {
    let enabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        CHECKBOX_ACCENT,
        0,
        |ctx, b| {
            openapp_widgets_testkit::paint_node(ctx, &checkbox("X", Signal::new(true)), b);
        },
    );
    let disabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        CHECKBOX_ACCENT,
        openapp_widget::pseudo::DISABLED,
        |ctx, b| {
            openapp_widgets_testkit::paint_node(
                ctx,
                &checkbox("X", Signal::new(true)).disabled(true),
                b,
            );
        },
    );
    assert!(
        distinct(enabled, disabled, 2),
        "P4.9.2 C1 (p46d-7) — the Checkbox `.disabled(true)` 0.5-opacity dim \
         must REACH the painted accent pixel: disabled {disabled:?} must differ \
         from enabled {enabled:?} at the accent box edge {CHECKBOX_ACCENT:?} \
         (the with_opacity(accent, 0.5) wash at checkbox.rs:374/378). If equal, \
         the dim did not reach paint — AP#18 `if disabled {{0.5}}`→`1.0` \
         collapses disabled onto enabled → this assert fires."
    );
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-C1×Switch; kind=ship-gate; mechanism=Switch .disabled(true) → poll_disabled sets DISABLED → opacity 0.5 dims the accent track fill (switch.rs:360) — Skia raster accent-track sample distinct from enabled. AP#18: `if disabled {0.5}`→`1.0` collapses disabled→enabled → RED.
#[test]
fn switch_disabled_overlay_reaches_paint() {
    let enabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        SWITCH_ACCENT,
        0,
        |ctx, b| {
            openapp_widgets_testkit::paint_node(ctx, &switch(Signal::new(true)), b);
        },
    );
    let disabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        SWITCH_ACCENT,
        openapp_widget::pseudo::DISABLED,
        |ctx, b| {
            openapp_widgets_testkit::paint_node(ctx, &switch(Signal::new(true)).disabled(true), b);
        },
    );
    assert!(
        distinct(enabled, disabled, 2),
        "P4.9.2 C1 (p46d-7) — the Switch `.disabled(true)` 0.5-opacity dim must \
         REACH the painted accent pixel: disabled {disabled:?} must differ from \
         enabled {enabled:?} at the on-track sample {SWITCH_ACCENT:?} (the \
         with_opacity(accent, 0.5) wash at switch.rs:360/364). If equal, the \
         dim did not reach paint — AP#18 `if disabled {{0.5}}`->`1.0` -> RED."
    );
}

// ════════════════════════════════════════════════════════════════════════
// === C2 — disabled behavioral no-op (Checkbox + Switch handle-gate)
// === (ToggleButton/Slider/RadioGroup routed: no widget-level disabled gate
// ===  — see the module-level production-reachability finding.)
// ════════════════════════════════════════════════════════════════════════

const RT_SURFACE_W: f32 = 220.0;
const RT_SURFACE_H: f32 = 40.0;

fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

fn mount_checkbox(seed: u64, cb: Checkbox) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(cb));
    runtime.set_root(id);
    runtime.layout(Size {
        width: RT_SURFACE_W,
        height: RT_SURFACE_H,
    });
    (runtime, Point::new(10.0, RT_SURFACE_H / 2.0))
}

fn mount_switch(seed: u64, sw: Switch) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(sw));
    runtime.set_root(id);
    runtime.layout(Size {
        width: RT_SURFACE_W,
        height: RT_SURFACE_H,
    });
    (runtime, Point::new(10.0, RT_SURFACE_H / 2.0))
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-C2×Checkbox; kind=diagnostic→ship-gate; mechanism=a disabled Checkbox's handle() gate (checkbox.rs:516 `if self.is_disabled.get() { return Ignored }`) suppresses click + Space activation — the bound signal stays put and on_change never fires. AP#18: delete the gate → disabled control activates → no-op asserts RED.
#[test]
fn disabled_checkbox_ignores_click_and_space() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let state = Signal::<bool>::new(false);
                let (fired, _watch) = openapp_widgets_testkit::watch_changes(&state);
                let cb = checkbox("Off", state.clone()).disabled(true);
                let (mut rt, hit) = mount_checkbox(0x9211, cb);

                {
                    let __w606_input_0 = &mut rt;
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
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Space,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !state.peek() && fired.borrow().is_empty(),
                    "P4.9.2 C2 (p46d-7) — a `.disabled(true)` Checkbox must IGNORE \
                     click + Space: the bound signal must stay false and \
                     on_change must never fire (the handle() gate at \
                     checkbox.rs:516). Got state={}, fired={:?}. AP#18: deleting \
                     the gate lets the disabled control activate → this asserts \
                     RED.",
                    state.peek(),
                    fired.borrow()
                );
            });
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-C2×Switch; kind=diagnostic→ship-gate; mechanism=a disabled Switch's handle() gate (switch.rs:535 `if self.is_disabled.get() { return Ignored }`) suppresses click + Space/Enter activation — the bound signal stays put and on_change never fires. AP#18: delete the gate → disabled control activates → no-op asserts RED.
#[test]
fn disabled_switch_ignores_click_and_space() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let value = Signal::<bool>::new(false);
                let (fired, _watch) = openapp_widgets_testkit::watch_changes(&value);
                let sw = switch(value.clone()).disabled(true);
                let (mut rt, hit) = mount_switch(0x9212, sw);

                {
                    let __w606_input_0 = &mut rt;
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
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Space,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !value.peek() && fired.borrow().is_empty(),
                    "P4.9.2 C2 (p46d-7) — a `.disabled(true)` Switch must IGNORE \
                     click + Space: the bound signal must stay false and \
                     on_change must never fire (the handle() gate at \
                     switch.rs:535). Got value={}, fired={:?}. AP#18: deleting \
                     the gate lets the disabled control activate → this asserts \
                     RED.",
                    value.peek(),
                    fired.borrow()
                );
            });
        });
    });
}
