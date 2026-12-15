//! **Phase 4.6 (P4.6.1) — `ToggleButton` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c35_toggle_button_struct_present`
//! (`spec_red_widgets-catalog-controls_2.rs`) +
//! `c36_toggle_button_builder_api_exists`
//! (`spec_red_widgets-catalog-controls_3.rs`) pin *that the v0.1 surface
//! was built* (they string-match `ToggleButton` / `impl ToggleButton` /
//! `fn on_toggle` / `fn state` in source). They go GREEN the moment the
//! symbols exist with the right names — they do NOT pin behavior.
//!
//! This file is the **behavioral** half of the P4.6.1 acceptance gate
//! (card ACs #4–#7 + the AP#18 revert-replay arm). Each test asserts the
//! REAL mechanism — the observed signal flip + the handler-received value
//! + the paint reflecting the latch + the a11y checked/role publish — so
//!   reverting `ToggleButton::handle`'s `self.state.set(next)` toggle (the
//!   AP#18 arm) drives the controlled/uncontrolled tests RED. They are
//!   GREEN-on-landing witnesses written in the same atomic commit as the
//!   widget (they fail to compile only because the type did not exist yet).
//!
//! # AP#18 revert-replay arm (card AC#11)
//!
//! Reverting the production state-write in `ToggleButton::activate`
//! (`crates/openapp-widgets/src/button.rs`):
//!
//! ```ignore
//! fn activate(&self) {
//!     let next = !self.state.peek();
//!     self.state.set(next);   // ← DELETE THIS LINE to arm the revert-replay
//!     (self.on_toggle)(next);
//! }
//! ```
//!
//! drives these tests RED:
//! - `controlled_state_binding_flips_on_click` — the bound signal stays
//!   `false`; the post-click `assert!(state.peek())` fires.
//! - `controlled_paint_reflects_bound_signal_value` — both paints would
//!   read `false`, so the on/off background fills would be identical; the
//!   `assert_ne!` fires.
//! - `uncontrolled_default_off_and_handler_receives_post_toggle_value` —
//!   the handler still receives the locally-computed `next`, but the
//!   internal-signal-backed paint never latches; the
//!   `assert!(internal_latched_on())` half fires.
//! - `keyboard_space_and_return_activate_and_latch` — same as the click
//!   test for the keyboard path.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{ButtonVariant, ToggleButton};

#[allow(unused_imports)]
use crate::common;
use common::{new_skia_surface, on_main, render_one_frame};

// A modest surface that comfortably fits a single-label toggle button.
const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 40.0;

// Integer surface dimensions for the Skia raster pixel pin (Phase 5.8
// p58-06). `render_one_frame` paints the widget into the FULL surface
// bounds (`common/mod.rs`), so the background-fill sample point below
// lands inside the Primary-variant accent rrect.
const PX_W: u32 = SURFACE_W as u32;
const PX_H: u32 = SURFACE_H as u32;

/// Background-fill sample point: well inside the Primary-variant blue
/// rrect, away from the left-padded label glyphs and the 6px corner
/// rounding. (The toggle fills the full bounds with the accent; x near
/// the right edge at the vertical center is clean accent fill.)
const BG_SAMPLE: (i32, i32) = ((SURFACE_W as i32) - 20, (SURFACE_H as i32) / 2);

/// Read a single RGBA pixel from a Skia surface at (x, y).
///
/// Reads through an explicit `RGBA8888` / `Premul` `ImageInfo` so the
/// returned channel order is deterministic regardless of the surface's
/// native `n32` byte order (which is platform/build-dependent — relying on
/// a BGRA-vs-RGBA assumption silently swaps R/B for non-symmetric colors
/// like system-blue). Mirrors the card-protected
/// `p4_12_toggle_button_disabled.rs:198-210` canonical conversion.
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let canonical = skia_safe::ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&canonical, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[0], buf[1], buf[2], buf[3])
}

/// Render `btn` into a fresh white-cleared Skia surface and sample the
/// background-fill pixel at [`BG_SAMPLE`].
///
/// This is the REAL composited observable under the Phase 5.8 p58-06
/// group-opacity reroute: a ToggleButton's "on" latch renders the variant
/// palette's `:active` overlay, which is `opacity: Some(0.7)` (`theme.rs`)
/// — collapsed into `computed.opacity` and applied to the WHOLE widget as
/// a `push_layer(0.7)` / `pop_layer()` group composite
/// (`pseudo_state_paint::with_disabled_dim_layer`). The recorded
/// background FILL paint is byte-identical between off and on (full-alpha
/// system-blue); the selected dim is observable ONLY in the rasterized
/// pixel after the Skia `save_layer_alpha_f` composite over the white
/// clear. `render_one_frame` paints into a fresh arena (all pseudo-state
/// bits 0), so the only state driving the difference is the latch
/// `state` signal the ToggleButton reads via `self.state.get()`.
fn sample_toggle_bg(btn: &ToggleButton) -> (u8, u8, u8, u8) {
    let mut slot = Some(new_skia_surface(PX_W, PX_H));
    render_one_frame(btn, &mut slot);
    let mut surface = slot.expect("render_one_frame returns the surface");
    read_pixel(&mut surface, BG_SAMPLE.0, BG_SAMPLE.1)
}

/// Prime the process-global `AccessibilityPreferences::signal()` in a
/// **deliberately-leaked** `SignalScope` so its cached thread-local handle's
/// owning scope never drops (the exact pattern `switch_behavior.rs` /
/// `checkbox_behavior.rs` use). `ToggleButton::paint` reads
/// `AccessibilityPreferences::signal().get()`; under the shared
/// `on_main` worker, if the first paint allocates the prefs signal in a
/// per-test scope that later drops, a subsequent painting test reads a
/// dangling handle. Priming here removes that cross-test ordering hazard —
/// needed once P4.9.1's C3 adds a SECOND painting test to this binary.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `ToggleButton` as the runtime root, laid out to the
/// standard surface. Returns the runtime + the centroid click point.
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
// AC#4 — Controlled state binding works (click flips the caller's signal).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ToggleButton::activate writes self.state.set(!peek) on click — observed controlled bound-signal flip through runtime click dispatch; AP#18: revert the set() → RED
#[test]
fn controlled_state_binding_flips_on_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The caller-owned signal IS the source of truth (controlled
            // mode). `ToggleButton::value(sig)` binds it.
            let state = Signal::<bool>::new(false);
            let btn = ToggleButton::new("Bold", state.clone());

            let (mut runtime, centroid) = mount(8801, btn);

            // Pre-click: the bound signal is the constructor seed (false).
            assert!(
                !state.peek(),
                "P4.6.1 AC#4 — pre-click: bound state must be false"
            );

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
                "P4.6.1 AC#4 — after one click the bound `Signal<bool>` \
                 must flip false→true (the controlled-mode write in \
                 ToggleButton::activate: `self.state.set(!peek)`). If \
                 false, the handle's state-write was reverted (AP#18)."
            );

            // The latch is symmetric — a second click flips it back.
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
                "P4.6.1 AC#4 — second click must flip true→false \
                 (the latch is symmetric, not a one-shot)."
            );

            // An EXTERNAL reader of the same signal observes the flips —
            // this is the controlled-mode contract (the caller's signal is
            // the source of truth other code reads elsewhere).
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
                "P4.6.1 AC#4 — third click → true; an external reader of \
                 the bound signal sees every flip."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#4 — Paint reflects the bound signal value (the on/off visual differs).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ToggleButton::paint reads state.get() — the FINAL COMPOSITED background pixel (pressed/selected group-opacity overlay) differs between off and on (Skia raster pixel sample); AP#18: pin is_on read → frames equal → assert_ne! fires
//
// Phase 5.8 p58-06: the "on" latch's `:active` overlay (`opacity: 0.7`) no
// longer folds into the recorded background-fill alpha (the retired
// `paint_with_opacity` path). It is applied to the whole widget as a
// `push_layer(0.7)` group composite, so the recorded fill paint is now
// byte-identical between off and on (full-alpha system-blue). The dim is
// observable ONLY in the rasterized pixel — so this test samples the FINAL
// COMPOSITED PIXEL from a Skia raster surface (mirrors the card-protected
// `p4_12_toggle_button_disabled.rs` raster-pixel pattern).
#[test]
fn controlled_paint_reflects_bound_signal_value() {
    on_main(|| {
        // P4.9.1: prime prefs (leaked scope) so this paint test and the new
        // C3 paint test (`toggle_button_on_reads_as_selected_overlay`) do not
        // race over the process-global prefs-signal scope on the shared
        // `on_main` worker.
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let state = Signal::<bool>::new(false);
                // Default Primary variant: the "on" latch renders as the
                // variant palette's pressed/selected overlay (lower opacity
                // than the "off" base), so the COMPOSITED background pixel
                // differs between off and on.

                // Paint "off": state = false → opaque accent-blue pixel.
                let btn_off = ToggleButton::new("Bold", state.clone());
                let off_fill = sample_toggle_bg(&btn_off);

                // Flip the bound signal and re-paint "on": state = true → the
                // `:active` 0.7-opacity selected wash composites lighter.
                state.set(true);
                let btn_on = ToggleButton::new("Bold", state.clone());
                let on_fill = sample_toggle_bg(&btn_on);

                assert_ne!(
                    off_fill, on_fill,
                    "P4.6.1 AC#4 — the painted background pixel must differ between \
                 the off (state=false) and on (state=true) latch: the 'on' \
                 state renders as the variant palette's pressed/selected \
                 overlay (WIDGETS.md §4 — `:active` opacity 0.7 composited via \
                 the p58-06 push_layer group dim). off={off_fill:?} on={on_fill:?} \
                 at {BG_SAMPLE:?}. If equal, paint() ignored `self.state.get()` \
                 (the latch never reaches the visual) — or the handle \
                 state-write was reverted (AP#18) so both reads returned false."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P4.9.1 p46a-9 (C3) — SPEC-contract pin: the ON latch reads as the
//   variant's pressed/selected overlay (DIRECTIONAL), not merely `!=`.
// ─────────────────────────────────────────────────────────────────────────
//
// The legacy `controlled_paint_reflects_bound_signal_value` test asserts
// only `assert_ne!(off_fill, on_fill)` — the background pixel differs between
// off and on. That passes even if the ON latch rendered the WRONG direction,
// as long as it differed. C3 pins the WIDGETS.md §4 contract: for the default
// Primary variant the ON latch renders the palette's `:active` overlay
// (`opacity: 0.7` over the same system-blue base, `theme.rs`), i.e. a
// LOWER-opacity selected wash — a DIRECTIONAL comparison, not a bare
// inequality.
//
// Phase 5.8 p58-06: the `:active` overlay's opacity (0.7) no longer folds
// into the background-fill ALPHA (the retired `paint_with_opacity` path) — it
// is applied to the whole widget as a `push_layer(0.7)` group composite. The
// recorded fill paint is now byte-identical between off and on, so the
// directional observable moved into the rasterized pixel: the ON look is the
// primary with its `on_primary` (white) press layer baked in, so it reads
// LIGHTER than the opaque OFF blue (each channel moves toward white). The
// base hue is the AA primary blue `(0,105,219)`. The source-over equation,
// computed from the `Theme::wash` token (card `w3-13`; it was an opacity 0.7
// over white), pins the hue as well as the direction of the change.
//
// AP#18 revert-replay: revert the `pressed: pressed || is_on` branch in
// `ToggleButton::paint` (so the on latch no longer applies the active
// overlay) → on-pixel == off-pixel (both opaque blue) → the `on lighter than
// off` assert fails → C3 RED. INVERSION-DIVERGENCE: swap on/off so the OFF
// state renders the overlay → off-pixel is the lighter one → C3 RED while the
// legacy `assert_ne!` stays GREEN (the pixels still differ). That divergence
// is the proof C3 is an independent directional spec pin, not a same-commit
// `!=` echo.

// SEAM-TEST-TAXONOMY: ship-gate
#[test]
fn toggle_button_on_reads_as_selected_overlay() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // OFF (state=false): the Primary base fill → opaque accent-blue.
                let state = Signal::<bool>::new(false);
                let off = sample_toggle_bg(&ToggleButton::new("Bold", state.clone()));

                // ON (state=true): the SELECTED look — card `w3-13`: the
                // primary FILL with the press layer (`on_primary` at the
                // `Theme::wash` token's pressed alpha) baked in → a lighter
                // blue. It was an `opacity: 0.7` group dim over white, which
                // the pointer rungs could overwrite once `selected` resolved
                // below them.
                let state = Signal::<bool>::new(true);
                let on = sample_toggle_bg(&ToggleButton::new("Bold", state.clone()));

                // DIRECTIONAL: the ON pixel is the primary with the white
                // (`on_primary`) press layer over it — strictly LIGHTER than the
                // opaque OFF base (all channels move toward white), not merely a
                // different color.
                assert!(
                    on.0 > off.0 && on.1 > off.1,
                    "P4.9.1 C3 — the ON latch must render the Primary variant's selected look: \
                 the primary with its `on_primary` press layer baked in, LIGHTER than the \
                 resting primary (on R,G > off R,G) — card `w3-13`. \
                 off={off:?} on={on:?} at {BG_SAMPLE:?}. If `on` is not lighter, the on \
                 latch renders identical-or-DARKER than off (the `pressed: pressed || is_on` \
                 branch was reverted, or the on/off direction is inverted) — neither of which the \
                 legacy `assert_ne!` catches.",
                );
                // The source-over of the press layer on the primary, from the
                // TOKEN (never a baked RGB), so a retune moves the expectation.
                let theme = openapp_style::Theme::light();
                let a = f32::from(theme.wash.pressed) / 255.0;
                let ink = theme.on_primary;
                for (channel, base, selected, ink) in [
                    ("R", off.0, on.0, ink.r()),
                    ("G", off.1, on.1, ink.g()),
                    ("B", off.2, on.2, ink.b()),
                ] {
                    let expected = (f32::from(base) * (1.0 - a) + f32::from(ink) * a).round() as u8;
                    assert!(
                        selected.abs_diff(expected) <= 2,
                        "P4.9.1 C3 — selected {channel} must be the SAME primary hue \
                         with the `on_primary` press layer at `theme.wash.pressed` over it \
                         (rounding tolerance ±2): expected {expected}, off={off:?}, on={on:?}"
                    );
                }
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 — Keyboard activation latches (Space + Return toggle + fire handler);
//        is_focusable() is true.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ToggleButton::handle KeyDown(Space/Return) arm reaches activate() on the focused button — observed latch flip + on_toggle through runtime key dispatch; AP#18: revert the set() → RED
#[test]
fn keyboard_space_and_return_activate_and_latch() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let btn = ToggleButton::new("Bold", state.clone());

            // is_focusable() must be true (card AC#6) — proved structurally
            // here and operationally by the click-to-focus below routing
            // keyboard events to this widget.
            assert!(
                <ToggleButton as openapp_widget::Widget>::is_focusable(&ToggleButton::new(
                    "probe",
                    Signal::new(false)
                )),
                "P4.6.1 AC#6 — ToggleButton::is_focusable() must return true"
            );

            let (mut runtime, centroid) = mount(8803, btn);

            // Click once (left MouseDown) to give the toggle keyboard
            // focus via the runtime's click-to-focus fallback. That click
            // also toggles the latch once (false→true) and fires the
            // handler with `true`.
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
                "P4.6.1 AC#6 — focusing click latches on (true)"
            );

            // Space activates the focused toggle (true→false).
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
                "P4.6.1 AC#6 — Space on the focused toggle flips the latch \
                 (true→false), the same activation contract Button \
                 implements. If unchanged, the KeyDown arm of \
                 ToggleButton::handle did not fire activate()."
            );

            // Return activates the focused toggle (false→true).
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
                "P4.6.1 AC#6 — Return on the focused toggle flips the latch \
                 (false→true)."
            );

            // The handler observed each post-toggle value: click=true,
            // Space=false, Return=true.
            assert_eq!(
                received.borrow().as_slice(),
                &[true, false, true],
                "P4.6.1 AC#6 — the Signal observer sees the post-toggle value on \
                 every activation (pointer + Space + Return). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#7 — a11y publish: AxRole::Button + checked/toggled value tracking the
//        state signal; NO new AxRole variant.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=ToggleButton::accessibility publishes AxRole::Button + AxState.checked = Some(state) (a button-with-pressed-state) tracking the latch (observed node fields); AP#18: revert the checked-publish → asserts RED
#[test]
fn accessibility_publishes_button_role_with_checked_state() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let btn = ToggleButton::new("Bold", state.clone()).variant(ButtonVariant::Toolbar);

            // Off: role = Button, checked = Some(false).
            let node = <ToggleButton as Widget>::accessibility(&btn)
                .expect("P4.6.1 AC#7 — ToggleButton publishes an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::Button,
                "P4.6.1 AC#7 — a ToggleButton is a button-with-a-pressed-state: \
                 it reuses AxRole::Button (NO new AxRole variant). Got {:?}.",
                node.role
            );
            assert_eq!(
                node.state.checked,
                Some(openapp_widget::AxToggle::Off),
                "P4.6.1 AC#7 — the latch is published as the AT checked/toggled \
                 value; off → Some(false). Got {:?}.",
                node.state.checked
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Bold"),
                "P4.6.1 AC#7 — the visible label is the AT name. Got {:?}.",
                node.name
            );

            // On: checked tracks the state signal → Some(true).
            state.set(true);
            let node_on = <ToggleButton as Widget>::accessibility(&btn)
                .expect("P4.6.1 AC#7 — node still published when on");
            assert_eq!(
                node_on.state.checked,
                Some(openapp_widget::AxToggle::On),
                "P4.6.1 AC#7 — the published checked value TRACKS the state \
                 signal (Some(true) after the latch flips on), so AT \
                 re-announces on/off as the latch changes. Got {:?}.",
                node_on.state.checked
            );
        });
    });
}
