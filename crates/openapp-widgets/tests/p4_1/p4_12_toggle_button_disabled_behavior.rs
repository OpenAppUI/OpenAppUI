//! **INTENTIONAL RED — Phase 4.12 ToggleButton disabled behavioral no-op (C2).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: toggle-button-disabled-gate>.
//!
//! # What this witnesses
//!
//! A `ToggleButton::new(label).disabled(true)` mounted in a real `Runtime`
//! must IGNORE pointer click AND Space/Return: the latching `Signal<bool>`
//! stays put (no false→true flip) AND `on_toggle` NEVER fires. This is the
//! C2 ship-gate "disabled control is a behavioral no-op" contract — the
//! exact sibling of the Checkbox/Switch witnesses in
//! `p4_9_2_controls_disabled.rs:314-388`
//! (`disabled_checkbox_ignores_click_and_space` /
//! `disabled_switch_ignores_click_and_space`), mirrored here onto
//! ToggleButton, for which Phase 4.9 authored NO disabled witness (it ROUTED
//! ToggleButton to Phase 4.12 — `p4_9_2_controls_disabled.rs:22-39` and
//! `docs/build/phase4.9/p4-9-2-controls-goldens-pseudo-matrix-subscription.md`
//! §"Group C2": "ToggleButton has 0 disabled tests"). The Runtime mount
//! mirrors `toggle_button_behavior.rs` (same `click()` three-phase dispatch,
//! same `mount()` root-arena insert + layout).
//!
//! This is the BEHAVIORAL (C2) half of the ToggleButton-disabled gate. Its
//! PAINT (C1) sibling — the 0.5-opacity dim reaching the rendered pixel —
//! lives in `p4_12_toggle_button_disabled.rs`. The two share one prerequisite
//! (the `is_disabled` field + `.disabled()` builder, button.rs) but pin two
//! DIFFERENT remaining gaps: C1 = the `poll_disabled` paint wiring
//! (button.rs:898), C2 = the `handle()` event gate (button.rs ~967, this file).
//!
//! # Why this is RED today (the gap)
//!
//! GAP: `<ToggleButton as Widget>::handle` (`button.rs` ~967) has NO
//! disabled gate. Its FIRST arm is the `MouseUp { Left }` → `self.activate()`
//! arm and its keyboard arm is `KeyDown { Space | Enter }` → `self.activate()`
//! — UNCONDITIONALLY (verified: `is_disabled` appears 0 times inside the
//! `ToggleButton` `handle` body). `activate()` (`button.rs` ~793) does
//! `self.state.set(!peek)` AND `(self.on_toggle)(next)`. So a `.disabled(true)`
//! ToggleButton, when clicked / Space'd in the Runtime, STILL flips the latch
//! `false→true` and STILL fires `on_toggle(true)`. The witness's two
//! band-aid-immune observables — the bound `Signal<bool>` (`state.peek()`)
//! and the handler-spy `Rc<RefCell<Vec<bool>>>` (`fired`) — therefore both
//! change, the `assert!(!state.peek() && fired.is_empty())` FIRES at runtime,
//! and this is a genuine runtime activation observation (NOT a compile/setup
//! error). The `.disabled(true)` builder + `is_disabled: MaybeSignal<bool>`
//! field exist on disk (button.rs) so the witness COMPILES and drives the
//! real builder→field path; the missing piece is the handle gate that
//! CONSUMES the field.
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Add the early-return disabled gate at the TOP of
//! `<ToggleButton as Widget>::handle` (`button.rs` ~967), exactly
//! mirroring `Button::handle` (`button.rs:1368`) / `Checkbox` (checkbox.rs:516)
//! / `Switch` (switch.rs:535):
//!
//! ```ignore
//! fn handle(&self, _ctx: &mut EventCtx<'_>, e: &UiEvent) -> EventResult {
//!     if self.is_disabled.get() {
//!         return EventResult::Ignored;   // ← ADD THIS to green the witness
//!     }
//!     match e { /* MouseUp / KeyDown arms unchanged */ }
//! }
//! ```
//!
//! Trace end-to-end: `.disabled(true)` builder → `is_disabled` field set
//! `true` → the new gate reads `self.is_disabled.get() == true` → `handle`
//! returns `EventResult::Ignored` BEFORE reaching either `activate()` arm →
//! `state.set` is never called (latch stays `false`) AND `(self.on_toggle)`
//! is never invoked (`fired` stays empty) → the C2 assert passes. This is
//! GREENABLE by exactly that gate (the only mechanism; the field + builder
//! that feed it already exist on disk). The disabled `false` default path
//! falls through to the existing arms and activates as normal, so the
//! enabled witnesses in `toggle_button_behavior.rs` stay GREEN — the gate
//! pins the DIFFERENTIAL (also asserted here as the enabled-control check).
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the gate lands, DELETE the
//! `if self.is_disabled.get() { return EventResult::Ignored; }` early-return
//! from `<ToggleButton as Widget>::handle`. Then a disabled
//! ToggleButton falls straight through to the `MouseUp`/`KeyDown` →
//! `activate()` arms → the latch flips `false→true` and `on_toggle(true)`
//! fires → `state.peek() == true` / `fired == [true, ...]` → the
//! `assert!(!state.peek() && fired.is_empty())` fires RED again.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 ToggleButton `.disabled()` handle-gate production wiring lands.
//! Removing or ignoring it silently drops a ship-gate. Registry pointer:
//! `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::ToggleButton;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A modest surface that comfortably fits a single-label toggle button —
// matches `toggle_button_behavior.rs`.
const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 40.0;

/// Prime the process-global `AccessibilityPreferences::signal()` in a
/// **deliberately-leaked** `SignalScope` so its cached thread-local handle's
/// owning scope never drops (the pattern `toggle_button_behavior.rs` /
/// `switch_behavior.rs` use). Removes any cross-test ordering hazard on the
/// shared `on_main` worker (the Runtime first-paint allocates the prefs
/// signal lazily).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `ToggleButton` as the runtime root, laid out to the
/// standard surface. Returns the runtime + the centroid click point. Mirrors
/// `toggle_button_behavior.rs::mount`.
fn mount(rt_seed: u64, btn: ToggleButton) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(btn));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let centroid = Point::new(SURFACE_W / 2.0, SURFACE_H / 2.0);
    (runtime, centroid)
}

// ─────────────────────────────────────────────────────────────────────────
// C2 — a `.disabled(true)` ToggleButton is a behavioral no-op: pointer click
//      AND Space/Return are both IGNORED — the bound latch stays put and
//      on_toggle never fires.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.12-C2×ToggleButton; kind=diagnostic→ship-gate; mechanism=a disabled ToggleButton's handle() gate (button.rs ~967 `if self.is_disabled.get() { return EventResult::Ignored }` — MISSING today) must suppress click + Space/Return activation: the bound latch Signal<bool> stays false and on_toggle never fires. AP#18: delete the gate → disabled toggle activates → latch flips / handler fires → no-op asserts RED.
#[test]
fn disabled_toggle_button_ignores_click_and_keys() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // The caller-owned latch is the band-aid-immune observable
                // (controlled mode) — `state.peek()` reads the real signal
                // the production `activate()` writes via `state.set(!peek)`.
                let state = Signal::<bool>::new(false);
                // The handler-spy is the SECOND band-aid-immune observable —
                // a real Vec the production `(self.on_toggle)(next)` pushes to.
                let (fired, _watch) = common::watch_changes(&state);

                let btn = ToggleButton::new("Bold", state.clone()).disabled(true);

                let (mut rt, centroid) = mount(0x94120, btn);

                // Pre-activation sanity: the latch is the constructor seed
                // (false) and no activation has been observed.
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !state.peek() && fired.borrow().is_empty(),
                    "P4.12 C2 — pre-activation: latch must be false and \
                     on_toggle unfired (setup invariant). Got state={}, \
                     fired={:?}.",
                    state.peek(),
                    fired.borrow()
                );

                // (a) Pointer click on the disabled toggle. The MouseDown
                //     also focuses it so the KeyDown below targets it.
                {
                    let __w606_input_0 = &mut rt;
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

                // (b) Space on the (now-focused) disabled toggle.
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Space,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                // (c) Return on the disabled toggle.
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Enter,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();

                // The band-aid-immune observables: a `.disabled(true)`
                // ToggleButton must IGNORE every one of those activations.
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !state.peek() && fired.borrow().is_empty(),
                    "P4.12 C2 (p46d-7, ToggleButton) — a `.disabled(true)` \
                     ToggleButton must IGNORE pointer click + Space + Return: \
                     the bound latch Signal<bool> must stay false and \
                     on_toggle must NEVER fire (the handle() disabled gate at \
                     button.rs ~967 — `if self.is_disabled.get() {{ return \
                     EventResult::Ignored; }}`). Got state={}, fired={:?}. \
                     RED today because that gate is ABSENT, so `handle` falls \
                     through to the MouseUp/KeyDown → activate() arms and the \
                     disabled toggle still flips the latch + fires the handler. \
                     AP#18: deleting the gate after it lands re-REDs this.",
                    state.peek(),
                    fired.borrow()
                );

                // The enabled differential — proof the no-op is the
                // DISABLED gate, not a dead toggle. The SAME mount logic
                // with `.disabled(false)` MUST activate (this stays GREEN
                // before AND after the gate lands: the gate only short-
                // circuits when `is_disabled.get() == true`).
                let state2 = Signal::<bool>::new(false);
                let (fired2, _watch2) = common::watch_changes(&state2);
                let enabled = ToggleButton::new("Bold", state2.clone()).disabled(false);
                let (mut rt2, centroid2) = mount(0x94121, enabled);
                {
                    let __w606_input_0 = &mut rt2;
                    let __w606_input_1 = centroid2;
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
                openapp_signals::SignalRuntime::flush();
                assert!(
                    state2.peek() && fired2.borrow().as_slice() == [true],
                    "P4.12 C2 — enabled differential: the SAME mount with \
                     `.disabled(false)` MUST activate on click (latch \
                     false→true, on_toggle(true) fired) — this proves the \
                     disabled no-op above is the GATE, not an inert toggle. \
                     Got state2={}, fired2={:?}.",
                    state2.peek(),
                    fired2.borrow()
                );

                // is_focusable() must be true so the keyboard path above is
                // genuinely routed to the toggle (the runtime targets the
                // focused widget for non-spatial events).
                assert!(
                    <ToggleButton as Widget>::is_focusable(&ToggleButton::new(
                        "probe",
                        Signal::new(false)
                    )),
                    "P4.12 C2 — ToggleButton::is_focusable() must be true so \
                     the disabled-Space/Return arms above genuinely reach \
                     handle() (else the keyboard no-op would be vacuous)."
                );
            });
        });
    });
}
