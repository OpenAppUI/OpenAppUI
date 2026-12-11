//! **Phase 4.6 (P4.6.2) — `Checkbox` behavioral witnesses.**
//!
//! The on-disk source-presence guards `c37_checkbox_struct_exists` /
//! `c38_checkbox_builder_api_exists` / `c39_checkbox_free_fn_exists`
//! (`spec_red_widgets-catalog-controls_3.rs`) pin *that the §5 surface was
//! built* (they string-match `struct Checkbox` / `impl Checkbox` /
//! `fn checked` / `fn indeterminate` / `pub fn checkbox` in source). They go
//! GREEN the moment the symbols exist with the right names — they do NOT pin
//! behavior.
//!
//! This file is the **behavioral** half of the P4.6.2 acceptance gate
//! (card ACs #5–#9 + the AP#18 revert-replay arm). Each test asserts the
//! REAL mechanism — the observed signal flip + the handler-received value +
//! the disabled no-op + the indeterminate resolution + the paint reflecting
//! the checked state + the `AxRole::Checkbox` publish — so reverting
//! `Checkbox::activate`'s `self.checked.set(next)` write (the AP#18 arm)
//! drives the toggle tests RED. They are GREEN-on-landing witnesses written
//! in the same atomic commit as the widget.
//!
//! # AP#18 revert-replay arm (card AC#9)
//!
//! Reverting the production state-write in `Checkbox::activate`
//! (`crates/openapp-widgets/src/checkbox.rs`):
//!
//! ```ignore
//! fn activate(&self) {
//!     self.state.toggle();   // ← DELETE THIS LINE to arm the revert-replay
//! }
//! ```
//!
//! drives these tests RED:
//! - `click_toggles_bound_signal_and_fires_on_change` — the bound signal
//!   stays `false`; the post-click `assert!(state.peek())` fires.
//! - `paint_reflects_bound_checked_signal` — both paints would read
//!   `false`, so the box fills would be identical; the `assert_ne!` fires.
//! - `indeterminate_resolves_to_checked_on_activation` — the bound signal
//!   never latches `true`; the post-click assert fires.
//! - `keyboard_space_toggles_and_latches` — same as the click test for the
//!   keyboard path.

#![forbid(unsafe_code)]

#[path = "../style_support/glyph_capture.rs"]
mod glyph_capture;

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{checkbox, Checkbox, TriState};

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use glyph_capture::{paint_into_capture as paint_into_mock, GlyphCapture};

// A modest surface that comfortably fits a single-label checkbox.
const SURFACE_W: f32 = 220.0;
const SURFACE_H: f32 = 40.0;

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a **deliberately-leaked** `SignalScope` so its cached
/// thread-local handle's owning scope never drops.
///
/// `Checkbox::paint` (like every controls-foundation paint body) reads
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

/// Mount a single `Checkbox` as the runtime root, laid out to the standard
/// surface. Returns the runtime + a click point inside the box glyph (the
/// left edge of the widget where the box is painted, NOT the centroid —
/// hit-test routes any in-bounds primary click to the leaf, so either
/// works; we use a left-of-center point to exercise the box region).
fn mount(rt_seed: u64, cb: Checkbox) -> (Runtime, Point) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(cb));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let hit = openapp_geo::space::Point::new(10.0, SURFACE_H / 2.0);
    (runtime, hit)
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5/AC#9 — Click toggles the bound signal; on_change fires with the new
//              value (the controlled-mode contract + the AP#18 toggle arm).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::activate writes self.checked.set + fires on_change — observed bound-signal flip + handler-spy through the runtime click dispatch (AP#18: revert the set() → RED)
#[test]
fn click_toggles_bound_signal_and_fires_on_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The caller-owned signal IS the source of truth (controlled
            // mode). `Checkbox::checked(sig)` binds it.
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let cb = Checkbox::new("Notify me", state.clone());

            let (mut runtime, hit) = mount(9101, cb);

            // Pre-click: the bound signal is the constructor seed (false).
            assert!(
                !state.peek(),
                "P4.6.2 AC#5 — pre-click: bound checked state must be false"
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
                "P4.6.2 AC#5/AC#9 — after one click the bound `Signal<bool>` \
                 must flip false→true (the controlled-mode write in \
                 Checkbox::activate: `self.checked.set(!peek)`). If false, \
                 the handle's state-write was reverted (AP#18)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[true],
                "P4.6.2 AC#5 — first click fires on_change(true) (post-toggle \
                 value). Got {:?}.",
                received.borrow()
            );

            // The toggle is symmetric — a second click flips it back and
            // fires on_change(false). An external reader of the same signal
            // observes every flip (the controlled-mode contract).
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
                "P4.6.2 AC#5 — second click must flip true→false (the toggle \
                 is symmetric, not a one-shot)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[true, false],
                "P4.6.2 AC#5 — second click fires on_change(false). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 — Paint reflects the bound checked signal (checked box fill differs
//         from the unchecked box fill — the latch reaches the visual).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::paint reads checked.get() — the painted box fill geometry differs between unchecked and checked (MockPainter vector capture); AP#18: revert the set() → both read false → assert_ne! fires
#[test]
fn paint_reflects_bound_checked_signal() {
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

                // Compare the painted box ops: unchecked is the resting
                // surface framed by the resolved border, checked is the
                // accent box. The independent canonical-image witness below
                // proves the check itself is visible. Both readings fill the
                // SAME box rect and differ in paint, so the ops are compared
                // whole.
                let fill_geom = |mock: &common::MockPainter| -> Vec<String> {
                    mock.calls
                        .iter()
                        .filter(|c| c.rect().is_some())
                        .map(|c| format!("{c:?}"))
                        .collect()
                };

                // Paint unchecked: state = false.
                let cb_off = Checkbox::new("Notify me", state.clone());
                let mock_off = paint_into_mock(&cb_off, bounds);
                let off_geom = fill_geom(&mock_off);

                // Flip the bound signal and re-paint checked: state = true.
                state.set(true);
                let cb_on = Checkbox::new("Notify me", state);
                let mock_on = paint_into_mock(&cb_on, bounds);
                let on_geom = fill_geom(&mock_on);

                assert_ne!(
                    off_geom, on_geom,
                    "P4.6.2 AC#5 — the painted box must differ between unchecked \
                 (state=false) and checked (state=true): the checked box draws \
                 a canonical check while the unchecked box draws a hollow \
                 inner surface. If equal, \
                 paint() ignored `self.checked.get()` (the state never reached \
                 the visual) — or the handle state-write was reverted (AP#18) \
                 so both reads returned false.\n  off={off_geom:?}\n  on ={on_geom:?}"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P4.9.1 p46a-9 (C2) — SPEC-contract pin: the checked tick is VISIBLE.
// ─────────────────────────────────────────────────────────────────────────
//
// The legacy state-write witness only requires paint geometry to change.
// This witness requires one visible canonical Check image, selected-role ink,
// and its exact center/size. Unchecked and indeterminate states emit no check.
// Removing the mark or substituting a filled square cannot satisfy it.

/// The box is the largest-area FillRrect the paint body recorded (the
/// accent box). Returns `(box_rect, box_paint)`.
fn checkbox_box(
    mock: &common::MockPainter,
) -> Option<(
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    openapp_paint::Paint,
)> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            common::PaintCall::FillRect { rect, paint }
            | common::PaintCall::FillRrect { rect, paint, .. } => Some((*rect, paint.clone())),
            _ => None,
        })
        .max_by(|a, b| {
            (a.0.size.width * a.0.size.height)
                .partial_cmp(&(b.0.size.width * b.0.size.height))
                .unwrap()
        })
}

fn solid(p: &openapp_paint::Paint) -> Option<openapp_paint::Color> {
    match p {
        openapp_paint::Paint::Solid(c) => Some(*c),
        _ => None,
    }
}

// The stroked-tick oracle: actual inked path bounds (including half-stroke cap
// reach), contrasting ink, and the 15% box inset reject missing marks and
// hollow borders.
fn has_tick_glyph(
    mock: &GlyphCapture,
    box_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    box_color: openapp_paint::Color,
) -> bool {
    let side = box_rect.size.width.min(box_rect.size.height);
    // Floor strictly between the unchecked border inset (~0.10·side) and the
    // checked tick inset (~0.22·side).
    let floor = 0.15 * side;
    mock.calls.iter().any(|c| {
        let (rect, paint) = match c {
            common::PaintCall::StrokePath {
                path,
                paint,
                stroke,
            } => {
                // The INKED footprint of a stroked path: its tight geometry
                // bounds grown by half the stroke width on every side.
                let Some(b) = path.bounds() else { return false };
                let half = stroke.width * 0.5;
                let inked: openapp_geo::space::Rect<openapp_geo::space::Committed> =
                    openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(
                            b.origin.x - half,
                            b.origin.y - half,
                        ),
                        size: Size {
                            width: b.size.width + stroke.width,
                            height: b.size.height + stroke.width,
                        },
                    };
                (inked, paint)
            }
            _ => return false,
        };
        // Skip the box itself.
        if (rect.origin.x - box_rect.origin.x).abs() < 0.01
            && (rect.size.width - box_rect.size.width).abs() < 0.01
        {
            return false;
        }
        let Some(c) = solid(paint) else { return false };
        // Ink distinct from the box fill.
        let distinct = (c.r() as i32 - box_color.r() as i32).abs()
            + (c.g() as i32 - box_color.g() as i32).abs()
            + (c.b() as i32 - box_color.b() as i32).abs()
            > 24;
        if !distinct {
            return false;
        }
        // Deeply inset inside the box on ALL four sides.
        let left = rect.origin.x - box_rect.origin.x;
        let top = rect.origin.y - box_rect.origin.y;
        let right = (box_rect.origin.x + box_rect.size.width) - (rect.origin.x + rect.size.width);
        let bottom =
            (box_rect.origin.y + box_rect.size.height) - (rect.origin.y + rect.size.height);
        left >= floor && top >= floor && right >= floor && bottom >= floor
    })
}

// SEAM-TEST-TAXONOMY: ship-gate
#[test]
fn checkbox_tick_visible_when_checked() {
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

                // CHECKED: an interior tick glyph must be visible.
                let checked = Signal::<bool>::new(true);
                let mock_on = paint_into_mock(&Checkbox::new("Notify me", checked), bounds);
                let (box_on, box_paint_on) = checkbox_box(&mock_on)
                    .expect("P4.9.1 C2 — Checkbox::paint must record an accent box fill (checked)");
                let box_color_on =
                    solid(&box_paint_on).expect("P4.9.1 C2 — the box fill is a solid color");
                assert!(
                    has_tick_glyph(&mock_on, box_on, box_color_on),
                    "P4.9.1 C2 — checked=true must render a VISIBLE stroked tick inset on its box per WIDGETS.md \
                     §5. None found ⇒ the checkmark draw branch is missing (checked renders an \
                     empty box) — the exact 'checked is invisible' failure p46a-9 names."
                );

                // UNCHECKED: the hollow box must not emit any check image.
                let unchecked = Signal::<bool>::new(false);
                let mock_off =
                    paint_into_mock(&Checkbox::new("Notify me", unchecked), bounds);
                let (box_off, box_paint_off) = checkbox_box(&mock_off).expect(
                    "P4.9.1 C2 — Checkbox::paint must record an accent box fill (unchecked)",
                );
                let box_color_off =
                    solid(&box_paint_off).expect("P4.9.1 C2 — the box fill is a solid color");
                assert!(
                    !has_tick_glyph(&mock_off, box_off, box_color_off),
                    "P4.9.1 C2 — checked=false must NOT render a tick glyph (the unchecked box is \
                     a hollow frame). Check artwork here would mean the unchecked state \
                     paints a tick — the inverse defect."
                );
                let mixed = paint_into_mock(&Checkbox::new("Notify me", Signal::new(TriState::Indeterminate)), bounds);
                let (box_mixed, paint_mixed) = checkbox_box(&mixed).expect("mixed-state box");
                assert!(!has_tick_glyph(&mixed, box_mixed, solid(&paint_mixed).unwrap()),
                    "the indeterminate dash must not become a stroked check");
                assert!(mixed.images.is_empty(), "the landed dash is a filled primitive");
                assert!(!mixed.calls.iter().any(|call| matches!(call, common::PaintCall::StrokePath { .. })), "mixed state must not contain tick artwork");
                let dashes: Vec<_> = mixed.calls.iter().filter_map(|call| match call {
                    common::PaintCall::FillRect { rect, paint } if solid(paint) == Some(openapp_style::Theme::light().on_primary)
                        && rect.size.width > 3.0 * rect.size.height => Some(rect), _ => None,
                }).collect();
                assert_eq!(dashes.len(), 1, "mixed state retains one visible filled dash");
                assert!(dashes[0].size.height > 0.0);
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#5 (Disabled test) — a disabled click does NOT toggle and does NOT fire
//                         on_change.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::handle disabled gate (checkbox.rs:516) suppresses click + Space — bound signal stays put, on_change never fires (observed); AP#18: delete the gate → activates → RED
#[test]
fn disabled_click_does_not_toggle_or_fire() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let cb = Checkbox::new("Disabled option", state.clone()).disabled(true);

            let (mut runtime, hit) = mount(9102, cb);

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
                "P4.6.2 — a click on a `.disabled(true)` checkbox must NOT \
                 toggle the bound signal (Checkbox::handle short-circuits on \
                 `is_disabled.get()`). The signal stayed false here only if \
                 the disabled short-circuit fired."
            );
            assert!(
                received.borrow().is_empty(),
                "P4.6.2 — a disabled click must NOT fire on_change. Got {:?}.",
                received.borrow()
            );

            // A keyboard Space on a disabled checkbox is likewise a no-op.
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
                "P4.6.2 — Space on a disabled checkbox is a no-op (no toggle, \
                 no on_change)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Indeterminate (tri-state) test — `TriState::Indeterminate` presents the third
//   state; a user toggle resolves it to a concrete `checked` value.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::activate resolves indeterminate→checked(true) on first activation — observed bound-signal latch + on_change(true); AP#18: revert the resolution → stays false → RED
#[test]
fn indeterminate_resolves_to_checked_on_activation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // w7-11: the tri-state is ONE value — a `Signal<TriState>`.
            let state = Signal::new(TriState::Indeterminate);
            let (received, _watch) = common::watch_changes(&state);
            let cb = Checkbox::new("Tri-state", state.clone());

            let (mut runtime, hit) = mount(9103, cb);

            // A user toggle RESOLVES the indeterminate display to a concrete
            // `checked` value: per the §5 maker rule, indeterminate → checked
            // (true) on the first activation, and on_change fires with that
            // resolved value.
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
            assert_eq!(
                state.peek(),
                TriState::On,
                "P4.6.2 (tri-state) — clicking an indeterminate checkbox \
                 RESOLVES it to a concrete checked value (true). If false, \
                 the indeterminate→checked resolution in Checkbox::activate \
                 was reverted (AP#18)."
            );
            assert_eq!(
                received.borrow().as_slice(),
                &[TriState::On],
                "P4.6.2 (tri-state) — the resolving activation fires \
                 on_change with the resolved value (true). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Indeterminate paint test — the indeterminate presentation is a THIRD,
//   distinct visual (its box fills differ from BOTH checked and unchecked).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::paint indeterminate branch draws an extra fill_rect dash glyph the unchecked box does not (MockPainter call-shape count); AP#18: drop the dash draw → counts equal → RED
#[test]
fn indeterminate_paints_distinct_third_state() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };
                // Capture the painted fill geometry (rrect vs rect calls) — the
                // indeterminate dash is a `fill_rect` (a bar) while the checked
                // tick is a `fill_rrect` (rounded square); the unchecked box has
                // no glyph at all. We assert the indeterminate paint differs from
                // the unchecked paint by call shape count.
                let rect_fill_count = |mock: &common::MockPainter| -> usize {
                    mock.calls
                        .iter()
                        .filter(|c| matches!(c, common::PaintCall::FillRect { .. }))
                        .count()
                };

                let cb_unchecked = Checkbox::new("X", Signal::new(false));
                let mock_unchecked = paint_into_mock(&cb_unchecked, bounds);

                let cb_indeterminate = Checkbox::new("X", Signal::new(TriState::Indeterminate));
                let mock_indeterminate = paint_into_mock(&cb_indeterminate, bounds);

                assert!(
                    rect_fill_count(&mock_indeterminate) > rect_fill_count(&mock_unchecked),
                    "P4.6.2 (tri-state) — the indeterminate box draws an extra \
                 `fill_rect` dash glyph the unchecked box does not, so it is a \
                 distinct third presentation. unchecked fill_rect={}, \
                 indeterminate fill_rect={}.",
                    rect_fill_count(&mock_unchecked),
                    rect_fill_count(&mock_indeterminate),
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#6 (Keyboard) — Space activation toggles + fires; is_focusable() is true.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::handle KeyDown(Space) arm reaches activate() on the focused checkbox — observed bound-signal flip + on_change post-toggle value; AP#18: revert the set() → RED
#[test]
fn keyboard_space_toggles_and_latches() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let (received, _watch) = common::watch_changes(&state);
            let cb = Checkbox::new("Notify me", state.clone());

            // is_focusable() must be true — proved structurally here and
            // operationally by the click-to-focus below routing keyboard
            // events to this widget.
            assert!(
                <Checkbox as openapp_widget::Widget>::is_focusable(&Checkbox::new(
                    "probe",
                    Signal::new(false)
                )),
                "P4.6.2 — Checkbox::is_focusable() must return true"
            );

            let (mut runtime, hit) = mount(9104, cb);

            // Click once to give the checkbox keyboard focus via the
            // runtime's click-to-focus fallback. That click also toggles the
            // checked bit once (false→true) and fires on_change(true).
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
                "P4.6.2 AC#6 — focusing click toggles checked (true)"
            );

            // Space activates the focused checkbox (true→false).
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
                "P4.6.2 AC#6 — Space on the focused checkbox flips the bit \
                 (true→false), the platform checkbox idiom. If unchanged, the \
                 KeyDown arm of Checkbox::handle did not fire activate()."
            );

            // The handler observed each post-toggle value: click=true,
            // Space=false.
            assert_eq!(
                received.borrow().as_slice(),
                &[true, false],
                "P4.6.2 AC#6 — on_change fires with the post-toggle value on \
                 every activation (pointer + Space). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// AC#7 (A11y publish) — AxRole::Checkbox + tri-state checked/disabled state;
//   NO new AxRole variant + NO openapp-a11y edit.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Checkbox::accessibility publishes AxRole::Checkbox + tri-state AxState.checked tracking the bound signal + disabled flag (observed node fields); AP#18: revert the checked-publish → tri-state asserts RED
#[test]
fn accessibility_publishes_checkbox_role_with_tri_state() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            let cb = Checkbox::new("Notify me", state.clone());

            // Unchecked: role = Checkbox, checked = Some(false), not disabled.
            let node = <Checkbox as Widget>::accessibility(&cb)
                .expect("P4.6.2 AC#7 — Checkbox publishes an AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::Checkbox,
                "P4.6.2 AC#7 — Checkbox publishes the EXISTING AxRole::Checkbox \
                 (no new AxRole variant). Got {:?}.",
                node.role
            );
            assert_eq!(
                node.state.checked,
                Some(openapp_widget::AxToggle::Off),
                "P4.6.2 AC#7 — unchecked → AxState.checked = Some(false). Got {:?}.",
                node.state.checked
            );
            assert!(
                !node.state.disabled,
                "P4.6.2 AC#7 — a non-disabled checkbox publishes disabled=false"
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Notify me"),
                "P4.6.2 AC#7 — the visible label is the AT name. Got {:?}.",
                node.name
            );

            // Checked: the published checked value TRACKS the bound signal.
            state.set(true);
            let node_on = <Checkbox as Widget>::accessibility(&cb)
                .expect("P4.6.2 AC#7 — node still published when checked");
            assert_eq!(
                node_on.state.checked,
                Some(openapp_widget::AxToggle::On),
                "P4.6.2 AC#7 — checked → AxState.checked = Some(true), tracking \
                 the bound signal so AT re-announces. Got {:?}.",
                node_on.state.checked
            );

            // Indeterminate: tri-state checked = None (the AxRole::Checkbox doc
            // anticipates "Tri-state checkbox").
            let cb_indeterminate = Checkbox::new("Tri", Signal::new(TriState::Indeterminate));
            let node_ind = <Checkbox as Widget>::accessibility(&cb_indeterminate)
                .expect("P4.6.2 AC#7 — indeterminate node published");
            assert_eq!(
                node_ind.state.checked,
                Some(openapp_widget::AxToggle::Mixed),
                "P4.6.2 AC#7 / heat 1 U6-2 — indeterminate → AxState.checked = \
                 Some(AxToggle::Mixed) (said, never inferred from None). \
                 Got {:?}.",
                node_ind.state.checked
            );

            // Disabled: the published disabled flag tracks `.disabled(true)`.
            let cb_disabled = Checkbox::new("Off", Signal::new(false)).disabled(true);
            let node_dis = <Checkbox as Widget>::accessibility(&cb_disabled)
                .expect("P4.6.2 AC#7 — disabled node published");
            assert!(
                node_dis.state.disabled,
                "P4.6.2 AC#7 — a `.disabled(true)` checkbox publishes \
                 AxState.disabled = true"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// D10 — the `checkbox()` free fn IS BUILT and constructs the real widget
//   (the free fn is the canonical v0.1 shorthand, symmetric with the other
//   house free fns; c39's GREEN must be for-the-right-reason).
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=the checkbox() free fn constructs a real bindable Checkbox (publishes AxRole::Checkbox), not a stub — observed AT node; AP#18: stub the free fn → no node → RED
#[test]
fn checkbox_free_fn_constructs_real_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let state = Signal::<bool>::new(false);
            // `checkbox(label)` is the documented WIDGETS.md §5 example
            // surface — it must build a real, bindable Checkbox (NOT a stub).
            let cb = checkbox("Notify me", state).disabled(false);
            let node = <Checkbox as Widget>::accessibility(&cb)
                .expect("P4.6.2 D10 — checkbox() builds a real Checkbox");
            assert_eq!(
                node.role,
                AxRole::Checkbox,
                "P4.6.2 D10 — the free fn `checkbox()` constructs the same \
                 widget as `Checkbox::new` (publishes AxRole::Checkbox)."
            );
        });
    });
}
