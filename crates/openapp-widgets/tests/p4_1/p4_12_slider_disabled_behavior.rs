//! **INTENTIONAL RED — Phase 4.12 Slider disabled behavioral no-op (C2).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: slider-disabled-handle-gate>.
//!
//! # What this witnesses
//!
//! A `Slider::new(v).disabled(true)` mounted in a REAL `Runtime` must IGNORE
//! a `MouseDown`-track-click + drag AND an Arrow / Home / End `KeyDown`: the
//! bound `Signal<f32>` must stay PINNED at its initial value and `on_change`
//! must NEVER fire. This is the C2 behavioral ship-gate "a disabled control
//! does not adjust", the exact sibling of the Checkbox/Switch C2 witnesses in
//! `p4_9_2_controls_disabled.rs:315-388` — mirrored here onto the Slider,
//! for which Phase 4.9 authored NO behavioral disabled witness: it ROUTED the
//! Slider to Phase 4.12 because the control had NO `.disabled()` builder and
//! NO `handle()` disabled gate (see `p4_9_2_controls_disabled.rs:22-39`). The
//! `.disabled()` builder + `is_disabled` field now exist (the Phase 4.12
//! AP#11 public surface in `crates/openapp-widgets/src/slider.rs`, landed
//! alongside this witness); the `handle()` gate that CONSUMES that field is
//! the missing wiring this RED pins.
//!
//! # Why this is RED today (the gap)
//!
//! GAP: `Slider::handle` (crates/openapp-widgets/src/slider.rs, the
//! `impl Widget for Slider` body, ~line 748 — before its `match event`)
//! has NO
//! `is_disabled` gate. Its `MouseDown` arm calls `self.drag_to(*pos)` and its
//! `KeyDown` arm calls `self.step_by(±1)` / `self.jump_to(min|max)`
//! UNCONDITIONALLY — none consults `self.is_disabled.get()`. So a
//! `.disabled(true)` slider still processes the runtime-dispatched
//! drag/keyboard, `drag_to` / `step_by` / `jump_to` reach the shared
//! `Slider::write_value` (slider.rs, ~line 381) → `self.value.set(value)`
//! MOVES the bound
//! signal off its seed AND fires `on_change`. The post-event
//! `assert!(value unchanged && on_change never fired)` therefore trips at
//! RUNTIME against the REAL bound `Signal<f32>` value and the real handler
//! spy (`Rc<RefCell<Vec<f32>>>`) — a genuine band-aid-immune state
//! observable, NOT a compile / setup / precondition error. (The slider mounts,
//! lays out, paints, and dispatches cleanly; only the disabled no-op contract
//! is violated.)
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Add, at the TOP of `Slider::handle` (slider.rs, ~line 748, before the
//! `match event`):
//!
//! ```ignore
//! if self.is_disabled.get() {
//!     return EventResult::Ignored;
//! }
//! ```
//!
//! mirroring `Checkbox::handle` (checkbox.rs:537) / `Switch::handle`
//! (switch.rs). Trace end-to-end: builder `.disabled(true)` → `is_disabled`
//! field = `Static(true)` → `handle()` reads `self.is_disabled.get() == true`
//! → early `return EventResult::Ignored` BEFORE the `MouseDown`/`KeyDown`
//! arms → `drag_to`/`step_by`/`jump_to` are NEVER reached → `write_value`
//! never runs → `self.value` keeps its seed → `on_change` never fires →
//! both assertions hold. This RED is GREENABLE by exactly that gate and only
//! that gate (the bound-signal value + the handler spy are the observables;
//! no return-value / trace / NextWake proxy stands between the gate and the
//! assert).
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the gate lands, DELETE the `if self.is_disabled.get() { return
//! EventResult::Ignored; }` early-return at the top of `Slider::handle`
//! (slider.rs, ~line 748). The disabled slider then processes the drag + keys
//! again →
//! `write_value` moves the bound signal and fires `on_change` → the
//! "stays pinned / never fires" assertions trip RED again.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 Slider `handle()` disabled-gate production wiring lands.
//! Removing or ignoring it silently drops a behavioral ship-gate. Registry
//! pointer: `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::Slider;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
// Mirrors `p4_9_2_controls_disabled.rs:74-116`: a single worker thread is
// the only thread to touch the signals runtime (which enforces single-
// threaded access via a process-global `OnceLock<ThreadId>`).

use openapp_widgets_testkit::on_main;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` so its cached thread-local handle's
/// owning scope never drops — `Slider::paint` reads it, and the cached handle
/// must outlive every per-test scope under the shared worker thread. Mirrors
/// `slider_behavior.rs:73-80`.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

// A modest surface that comfortably fits a horizontal slider.
const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 32.0;

/// Mount a single `Slider` as the runtime root, laid out + painted so the
/// widget's `cached_bounds` (the drag-position mapping geometry) is populated
/// before any event is dispatched. Mirrors `slider_behavior.rs:86-99`.
fn mount_painted(rt_seed: u64, s: Slider) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(s));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    // Paint once so the slider caches its painted bounds (the `handle` drag
    // arm reads `cached_bounds` to map a cursor → value).
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    runtime
}

// SEAM-TEST-TAXONOMY: cell=P4.12-C2×Slider; kind=diagnostic→ship-gate; mechanism=a disabled Slider's handle() gate (Slider::handle, slider.rs ~line 748: `if self.is_disabled.get() { return EventResult::Ignored }`) suppresses MouseDown-drag + Arrow/Home/End — the bound Signal<f32> stays at its seed and on_change never fires. AP#18: delete the gate → the disabled slider drags/steps → the signal moves + on_change fires → no-op asserts RED.
#[test]
fn disabled_slider_ignores_drag_and_keyboard() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Seed at the center of [0, 100], step 10 — any drag toward an
                // edge or any Arrow/Home/End would move it off 50 if the
                // disabled gate were absent.
                const SEED: f32 = 50.0;
                let value = Signal::<f32>::new(SEED);
                let (fired, _watch) = openapp_widgets_testkit::watch_changes(&value);
                let slider = Slider::new(value.clone())
                    .range(0.0, 100.0)
                    .step(10.0)
                    .disabled(true);

                let mut rt = mount_painted(0x4120, slider);

                // (1) MouseDown near the FAR RIGHT of the track (a track-click
                //     that, ungated, both starts a drag AND jumps the value to
                //     ~max), then drag back toward the left, then release. Each
                //     ungated step writes the bound signal.
                let press = Point::new(SURFACE_W - 4.0, SURFACE_H / 2.0);
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: press,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: press,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let mid = Point::new(SURFACE_W * 0.5, SURFACE_H / 2.0);
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: mid,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: mid,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                // (2) Keyboard adjustment — ArrowRight (step +10), ArrowLeft
                //     (step -10), End (jump to max 100), Home (jump to min 0).
                //     Each ungated key writes the bound signal.
                for key in [Key::ArrowRight, Key::ArrowLeft, Key::End, Key::Home] {
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }

                // The band-aid-immune observables: the REAL bound signal value
                // and the REAL handler spy. A disabled slider must move
                // neither.
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    (value.peek() - SEED).abs() < 1e-3 && fired.borrow().is_empty(),
                    "P4.12 C2 — a `.disabled(true)` Slider must IGNORE \
                     MouseDown-drag + Arrow/Home/End: the bound Signal<f32> \
                     must stay pinned at its seed ({SEED}) and on_change must \
                     never fire (the Slider::handle gate, slider.rs ~line \
                     748). Got \
                     value={}, fired={:?}. The disabled slider processed the \
                     drag/keys because `Slider::handle` has no \
                     `if self.is_disabled.get() {{ return EventResult::Ignored }}` \
                     gate — `drag_to`/`step_by`/`jump_to` reached `write_value` \
                     → `self.value.set` moved the signal + fired on_change. \
                     AP#18: deleting that gate (once landed) re-REDs this.",
                    value.peek(),
                    fired.borrow()
                );
            });
        });
    });
}
