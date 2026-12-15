//! **Phase 4.6 (P4.6.4) — `Switch` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c44_switch_struct_exists` /
//! `c45_switch_builder_api_exists`
//! (`spec_red_widgets-catalog-controls_3.rs`) pin *that the §7 surface was
//! built* (they string-match `struct Switch` / `impl Switch` / `fn value` in
//! source). They go GREEN the moment the symbols exist with the right names —
//! they do NOT pin behavior.
//!
//! This file is the **behavioral** half of the P4.6.4 acceptance gate
//! (card ACs #3–#6 + the AP#18 revert-replay arm). Each test asserts the
//! REAL mechanism — the observed signal flip + the handler-received value +
//! the disabled no-op + the paint reflecting the on/off state + the
//! `AxRole::Switch` publish — so reverting `Switch::activate`'s
//! `self.value.set(next)` write (the AP#18 arm) drives the toggle tests RED.
//! They are GREEN-on-landing witnesses written in the same atomic commit as
//! the widget.
//!
//! # AP#18 revert-replay arm (card §"Diagnostic plan")
//!
//! Reverting the production state-write in `Switch::activate`
//! (`crates/openapp-widgets/src/switch.rs`):
//!
//! ```ignore
//! fn activate(&self) {
//!     let next = !self.value.peek();
//!     self.value.set(next);   // ← DELETE THIS LINE to arm the revert-replay
//!     (self.on_change)(next);
//! }
//! ```
//!
//! drives these tests RED:
//! - `click_toggles_bound_signal_and_fires_on_change` — the bound signal
//!   stays at its seed; the post-click `assert!` fires.
//! - `paint_reflects_bound_value_signal` — both paints would read the same
//!   state, so the thumb geometry would be identical; the `assert_ne!` fires.
//! - `keyboard_space_toggles_and_fires` — same as the click test for the
//!   keyboard path.
//!
//! Reverting the paint-side `Signal::get()` read of `self.value` (the
//! `let is_on = self.value.get();` line in `Switch::paint`) drives
//! `paint_reflects_bound_value_signal` RED (the thumb would not slide).
//!
//! Reverting the `AxRole::Switch` publish in `Switch::accessibility` drives
//! `accessibility_publishes_switch_role_with_on_off_state` RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{switch, Switch};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A modest surface that comfortably fits a single-label switch.
const SURFACE_W: f32 = 240.0;
const SURFACE_H: f32 = 40.0;

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a **deliberately-leaked** `SignalScope` so its cached
/// thread-local handle's owning scope never drops.
///
/// `Switch::paint` (like every controls-foundation paint body) reads
/// `AccessibilityPreferences::signal().get()`. That signal is lazily
/// allocated in whatever `SignalScope` is active on the FIRST call and then
/// cached in a `thread_local!`. Under the shared `on_main` worker thread,
/// if the first paint happens inside a per-test `SignalScope` that later
/// drops, the cached handle dangles and the NEXT paint trips the
/// dropped-scope `debug_assert` in `Signal::get`. Priming it here in a
/// `mem::forget`-ed scope makes the cached handle's scope outlive every
/// test, removing the cross-test ordering hazard. The `f()` body then runs
/// in its own per-test scope as usual.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        // Force the lazy construction of the prefs signal in THIS scope.
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    // Leak the priming scope so the cached signal handle never dangles.
    std::mem::forget(prime);
    f()
}

/// Mount a single `Switch` as the runtime root, laid out to the standard
/// surface. Returns the runtime + a click point inside the track (the left
/// edge of the widget where the track is painted; hit-test routes any
/// in-bounds primary click to the leaf, so the exact x is not load-bearing).
fn mount(rt_seed: u64, sw: Switch) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(sw));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let hit = openapp_geo::space::Point::new(12.0, SURFACE_H / 2.0);
    (runtime, hit)
}

// ─────────────────────────────────────────────────────────────────────────
// AC#3/AC#4 — Signal round-trip: a click toggles the bound signal AND
//   on_change fires with the post-toggle value (the controlled-mode contract
//   + the AP#18 toggle arm). Card §"Behavioral tests" item 1.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Switch::activate writes self.value.set(!peek) + fires on_change — observed bound-signal flip + handler-spy through runtime click dispatch; AP#18: revert the set() → RED
#[test]
fn click_toggles_bound_signal_and_fires_on_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The caller-owned signal IS the source of truth (controlled
            // mode). `Switch::value(sig)` binds it.
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let sw = Switch::new(state.clone()).label("Wi-Fi");

            let (mut runtime, hit) = mount(9201, sw);

            // Pre-click: the bound signal is the constructor seed (false/off).
            assert!(
                !state.peek(),
                "P4.6.4 AC#3 — pre-click: bound on/off state must be off (false)"
            );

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
                state.peek(),
                "P4.6.4 AC#4 — after one click the bound `Signal<bool>` must \
                 flip off→on (the controlled-mode write in Switch::activate: \
                 `self.value.set(!peek)`). If still false, the handle's \
                 state-write was reverted (AP#18)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[true],
                "P4.6.4 AC#4 — first click fires on_change(true) (post-toggle \
                 value). Got {:?}.",
                received.borrow()
            );

            // The toggle is symmetric — a second click flips it back and
            // fires on_change(false). An external reader of the same signal
            // observes every flip (the controlled-mode two-way binding).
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
                !state.peek(),
                "P4.6.4 AC#4 — second click must flip on→off (the toggle is \
                 symmetric, not a one-shot)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[true, false],
                "P4.6.4 AC#4 — second click fires on_change(false). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 (Paint-dirty on signal write) — paint reflects the bound value
//   signal: the thumb geometry differs between off and on (the slide reaches
//   the visual; writing the signal drives the new appearance). Card
//   §"Behavioral tests" item 4.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Switch::paint reads value.get() — the painted track fill / thumb side differs between off and on (MockPainter vector capture); AP#18: pin is_on read → frames equal → assert_ne! fires
#[test]
fn paint_reflects_bound_value_signal() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let state = Signal::<bool>::new(false);
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };

                // Capture the GEOMETRY of every fill call the paint body
                // recorded (rect origin + size, quantized to dodge f32 noise).
                // The thumb is right-aligned when ON and left-aligned when OFF,
                // so its recorded origin.x differs — a real witness that
                // `value.get()` reaches the visual (the slide).
                let fill_geom = |mock: &common::MockPainter| -> Vec<(i32, i32, i32, i32)> {
                    mock.calls
                        .iter()
                        .filter_map(|c| c.rect())
                        .map(|r| {
                            (
                                (r.origin.x * 100.0).round() as i32,
                                (r.origin.y * 100.0).round() as i32,
                                (r.size.width * 100.0).round() as i32,
                                (r.size.height * 100.0).round() as i32,
                            )
                        })
                        .collect()
                };

                // Paint OFF: state = false.
                let sw_off = Switch::new(state.clone());
                let mock_off = paint_into_mock(&sw_off, bounds);
                let off_geom = fill_geom(&mock_off);

                // Flip the bound signal and re-paint ON: state = true. Writing
                // the signal is exactly the `Signal write → repaint` seam — a
                // fresh paint reads the new value.
                state.set(true);
                let sw_on = Switch::new(state.clone());
                let mock_on = paint_into_mock(&sw_on, bounds);
                let on_geom = fill_geom(&mock_on);

                assert_ne!(
                    off_geom, on_geom,
                    "P4.6.4 AC#6 — the painted switch must differ between off \
                     (state=false) and on (state=true): the thumb slides from \
                     the left edge (off) to the right edge (on). If equal, \
                     paint() ignored `self.value.get()` (the state never \
                     reached the visual).\n  off={off_geom:?}\n  on ={on_geom:?}"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P4.9.1 p46a-9 (C1) — SPEC-contract pin replacing the impl-shaped
//   `paint_reflects_bound_value_signal` differential.
// ─────────────────────────────────────────────────────────────────────────
//
// The legacy `paint_reflects_bound_value_signal` test asserts only
// `assert_ne!(off_geom, on_geom)` — "the recorded fill geometry differs
// SOMEWHERE between off and on". That passes even if the ON thumb slid to
// the WRONG half, and FAILS on a legit tick-as-path-vs-rrect / fill-count
// refactor. C1 pins the actual WIDGETS.md §7 contract: the thumb is
// RIGHT-half when value=true and LEFT-half when value=false — reading the
// thumb's recorded GEOMETRY (centroid x vs the track midpoint), not the
// call sequence.
//
// AP#18 revert-replay (two independent arms, both named in the card):
//   (a) Revert `Switch::paint`'s `let is_on = self.value.get();` read → both
//       centroids collapse to the same half → C1 RED.
//   (b) INVERSION-DIVERGENCE: invert the on/off branch (paint the thumb LEFT
//       when on) → C1 RED, while the legacy `assert_ne!` stays GREEN (the
//       geometry still differs). That divergence is the precise proof C1 is
//       an independent spec pin, not a same-commit call-sequence echo.
//
// The thumb is the rounded fill whose width≈height (a circle); the track is
// the wider fill (width ≈ 1.75 × height, per `Switch::paint`). C1 reads the
// thumb centroid x and the track midpoint x from the recorded fills.

/// Pull the (track_mid_x, thumb_centroid_x) the paint body recorded.
/// The track is the widest FillRrect; the thumb is the (only) square-ish
/// FillRrect (width≈height). Returns `None` if either is absent (a no-op
/// paint).
fn track_mid_and_thumb_centroid(mock: &common::MockPainter) -> Option<(f32, f32)> {
    let fills: Vec<Rect> = mock.calls.iter().filter_map(|c| c.rect()).collect();
    // Track = widest fill (track_w = 1.75 × track_h).
    let track = fills
        .iter()
        .max_by(|a, b| a.size.width.partial_cmp(&b.size.width).unwrap())?;
    let track_mid_x = track.origin.x + track.size.width / 2.0;
    // Thumb = a square-ish fill (|w-h| small) that is NOT the track.
    let thumb = fills.iter().find(|r| {
        (r.size.width - r.size.height).abs() < 1.0
            && r.size.width > 1.0
            && r.size.width < track.size.width - 1.0
    })?;
    let thumb_centroid_x = thumb.origin.x + thumb.size.width / 2.0;
    Some((track_mid_x, thumb_centroid_x))
}

// SEAM-TEST-TAXONOMY: ship-gate
#[test]
fn switch_thumb_position_tracks_value() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };

                // OFF: value=false → thumb left-half of the track.
                let state_off = Signal::<bool>::new(false);
                let mock_off = paint_into_mock(&Switch::new(state_off), bounds);
                let (mid_off, thumb_off) = track_mid_and_thumb_centroid(&mock_off).expect(
                    "P4.9.1 C1 — Switch::paint must record a track fill + a square thumb fill (off)",
                );

                // ON: value=true → thumb right-half of the track.
                let state_on = Signal::<bool>::new(true);
                let mock_on = paint_into_mock(&Switch::new(state_on), bounds);
                let (mid_on, thumb_on) = track_mid_and_thumb_centroid(&mock_on).expect(
                    "P4.9.1 C1 — Switch::paint must record a track fill + a square thumb fill (on)",
                );

                assert!(
                    thumb_off < mid_off,
                    "P4.9.1 C1 — value=false ⇒ the thumb centroid ({thumb_off:.1}) must lie in \
                     the LEFT half of the track (< track mid {mid_off:.1}) per WIDGETS.md §7. \
                     If not, the on/off branch is inverted or the thumb did not slide left."
                );
                assert!(
                    thumb_on > mid_on,
                    "P4.9.1 C1 — value=true ⇒ the thumb centroid ({thumb_on:.1}) must lie in the \
                     RIGHT half of the track (> track mid {mid_on:.1}) per WIDGETS.md §7. If not, \
                     `Switch::paint`'s `is_on` read was reverted, or the on branch is inverted — \
                     neither of which the legacy `assert_ne!(off_geom,on_geom)` catches."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 (Disabled gate) — a disabled click does NOT toggle and does NOT fire
//   on_change; a disabled Space is likewise a no-op. Card §"Behavioral
//   tests" item 2.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Switch::handle disabled gate (switch.rs:535) suppresses click + Space — bound signal stays put, on_change never fires (observed); AP#18: delete the gate → activates → RED
#[test]
fn disabled_click_does_not_toggle_or_fire() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let sw = Switch::new(state.clone())
                .label("Airplane Mode")
                .disabled(true);

            let (mut runtime, hit) = mount(9202, sw);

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
                !state.peek(),
                "P4.6.4 — a click on a `.disabled(true)` switch must NOT toggle \
                 the bound signal (Switch::handle short-circuits on \
                 `is_disabled.get()`). The signal stayed off only if the \
                 disabled short-circuit fired."
            );
            assert!(
                received.borrow().is_empty(),
                "P4.6.4 — a disabled click must NOT fire on_change. Got {:?}.",
                received.borrow()
            );

            // A keyboard Space on a disabled switch is likewise a no-op.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                !state.peek() && received.borrow().is_empty(),
                "P4.6.4 — Space on a disabled switch is a no-op (no toggle, no \
                 on_change)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 (Keyboard) — Space (and Return) activation toggles + fires;
//   is_focusable() is true.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Switch::handle KeyDown(Space/Enter) arm reaches activate() on the focused switch — observed bound-signal flip + on_change; AP#18: revert the set() → RED
#[test]
fn keyboard_space_toggles_and_fires() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let sw = Switch::new(state.clone());

            // is_focusable() must be true — proved structurally here and
            // operationally by the click-to-focus below routing keyboard
            // events to this widget.
            assert!(
                <Switch as openapp_widget::Widget>::is_focusable(&Switch::new(Signal::new(false))),
                "P4.6.4 — Switch::is_focusable() must return true"
            );

            let (mut runtime, hit) = mount(9203, sw);

            // Click once to give the switch keyboard focus via the runtime's
            // click-to-focus fallback. That click also toggles the bit once
            // (off→on) and fires on_change(true).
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
            assert!(state.peek(), "P4.6.4 — focusing click toggles on (true)");

            // Space activates the focused switch (on→off).
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                !state.peek(),
                "P4.6.4 — Space on the focused switch flips the bit (on→off), \
                 the standard two-state activation gesture. If unchanged, the \
                 KeyDown arm of Switch::handle did not fire activate()."
            );

            // Return also activates (the card's "conventionally Return"
            // gesture) — flips it back on→… here off→on.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                state.peek(),
                "P4.6.4 — Return on the focused switch also toggles (off→on)."
            );

            // The handler observed each post-toggle value: click=true,
            // Space=false, Return=true.
            assert_eq!(
                received.borrow().as_slice(),
                &[true, false, true],
                "P4.6.4 — on_change fires with the post-toggle value on every \
                 activation (pointer + Space + Return). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 (A11y publish) — AxRole::Switch + on/off (checked) + disabled state;
//   NO new AxRole variant + NO openapp-a11y edit. Card §"Behavioral tests"
//   item 3.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Switch::accessibility publishes AxRole::Switch + AxState.checked = Some(on/off) tracking the bound signal + disabled flag (observed node fields); AP#18: revert the checked-publish → on/off asserts RED
#[test]
fn accessibility_publishes_switch_role_with_on_off_state() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let sw = Switch::new(state.clone()).label("Wi-Fi");

            // Off: role = Switch, checked = Some(false), not disabled, name = label.
            let node = <Switch as Widget>::accessibility(&sw)
                .expect("P4.6.4 AC#5 — Switch publishes an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::Switch,
                "P4.6.4 AC#5 — Switch publishes the EXISTING AxRole::Switch (no \
                 new AxRole variant). Got {:?}.",
                node.role
            );
            assert_eq!(
                node.state.checked,
                Some(openapp_widget::AxToggle::Off),
                "P4.6.4 AC#5 — off → AxState.checked = Some(false). Got {:?}.",
                node.state.checked
            );
            assert!(
                !node.state.disabled,
                "P4.6.4 AC#5 — a non-disabled switch publishes disabled=false"
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Wi-Fi"),
                "P4.6.4 AC#5 — the optional label is the AT name. Got {:?}.",
                node.name
            );

            // On: the published on/off value TRACKS the bound signal so AT
            // (VoiceOver) re-announces the switch as on.
            state.set(true);
            let node_on = <Switch as Widget>::accessibility(&sw)
                .expect("P4.6.4 AC#5 — node still published when on");
            assert_eq!(
                node_on.state.checked,
                Some(openapp_widget::AxToggle::On),
                "P4.6.4 AC#5 — on → AxState.checked = Some(true), tracking the \
                 bound signal so AT re-announces. Got {:?}.",
                node_on.state.checked
            );

            // Disabled: the published disabled flag tracks `.disabled(true)`.
            let sw_disabled = Switch::new(Signal::new(false)).disabled(true);
            let node_dis = <Switch as Widget>::accessibility(&sw_disabled)
                .expect("P4.6.4 AC#5 — disabled node published");
            assert!(
                node_dis.state.disabled,
                "P4.6.4 AC#5 — a `.disabled(true)` switch publishes \
                 AxState.disabled = true"
            );
            // No label → no AT name.
            assert_eq!(
                node_dis.name, None,
                "P4.6.4 AC#5 — a label-less switch publishes name = None. Got {:?}.",
                node_dis.name
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// D10 — the `switch()` free fn IS BUILT and constructs the real widget
//   (the free fn is the canonical v0.1 shorthand, symmetric with the other
//   house free fns; the documented WIDGETS.md §7 L2206 example surface).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=the switch() free fn constructs a real bindable Switch (publishes AxRole::Switch), not a stub — observed AT node; AP#18: stub the free fn → no node → RED
#[test]
fn switch_free_fn_constructs_real_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(true);
            // `switch().value(...).label(...)` is the documented WIDGETS.md §7
            // L2206 example surface — it must build a real, bindable Switch
            // (NOT a stub).
            let sw = switch(state.clone()).label("Wi-Fi").disabled(false);
            let node = <Switch as Widget>::accessibility(&sw)
                .expect("P4.6.4 D10 — switch() builds a real Switch");
            assert_eq!(
                node.role,
                AxRole::Switch,
                "P4.6.4 D10 — the free fn `switch()` constructs the same widget \
                 as `Switch::new` (publishes AxRole::Switch)."
            );
            assert_eq!(
                node.state.checked,
                Some(openapp_widget::AxToggle::On),
                "P4.6.4 D10 — `switch().value(sig)` binds the caller's signal \
                 (seeded true → on). Got {:?}.",
                node.state.checked
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Thumb-slide animation — a user activation launches the 0↔1 slide
//   (`Animated<f32>` driven from `Switch::activate`); no animation exists
//   before any user toggle (lazily minted, so the initial render and
//   external two-way-binding writes draw the settled side directly).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=behavioral; mechanism=Switch::activate launches the thumb-slide Animated<f32> (animate_to toward the post-toggle side); AP#18: delete the slide launch in activate → RED
#[test]
fn user_toggle_launches_thumb_slide_animation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let sw = Switch::new(state.clone());

            // Before any user activation: no slide (lazily minted → the
            // initial render draws the settled side, not a slide-in).
            assert!(
                !sw.slide_animating_for_test(),
                "switch-anim — no thumb slide before any user activation \
                 (the animation is lazily minted by the first real toggle)"
            );

            // A user toggle (off → on) flips the signal AND launches the
            // thumb slide toward the ON side.
            sw.activate_for_test();
            openapp_signals::SignalRuntime::flush();
            assert!(
                state.peek(),
                "switch-anim — activate still flips the bound signal \
                 (the slide launch must not disturb the toggle mechanism)"
            );
            assert!(
                sw.slide_animating_for_test(),
                "switch-anim — a user toggle must launch the thumb-slide \
                 animation (animate_to in Switch::activate)"
            );
        });
    });
}
