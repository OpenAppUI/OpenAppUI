//! **Phase 6.3 (p63-07) — ColorPicker COVERAGE-CLOSE behavioral suite.**
//!
//! Additive coverage for `crates/openapp-widgets/src/color_picker.rs`. Every
//! assertion is BAND-AID-IMMUNE: it reads a real downstream observable — the
//! bound `Signal<Color>` value (`color.peek()`), the production-painted cached
//! sub-rect geometry (`*_rect_for_test`, populated by the real `paint()` body),
//! the recomposed-color the `on_change` spy received, the
//! `Widget::handle` `EventResult`, or the published `AccessibilityNode` —
//! NEVER a source string.
//!
//! It closes the regions the existing `color_picker_*` tests leave uncovered:
//!
//!   - **The ALPHA channel.** `.alpha(true)` mounts a fourth draggable strip.
//!     A real alpha-strip drag drives `hit_target` → `drag_to(Alpha)` →
//!     `drag_alpha` (read current color, map cursor → α, recompose via
//!     `from_hsv` PRESERVING h/s/v), the bound signal's alpha changes, and
//!     `on_change` fires. The `#RRGGBBAA` a11y value format is exercised too.
//!   - **`Renderable::layout`.** The intrinsic-size method with alpha OFF
//!     (one strip budget) and ON (two strip budgets), constrained loose + tight.
//!   - **The `ArrowDown` key arm** (the one arrow the keyboard witness omits).
//!   - **The `EventResult::Ignored` arms**: a `MouseDown` that misses every
//!     sub-rect, a `MouseUp` with no active drag, an unhandled key, a repeat
//!     key (the `if !*repeat` guard), and a non-mouse/non-key event.
//!   - **The `*_for_test` drag helpers** (`drag_sv_to_for_test`).
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_p63_color_picker_coverage
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::Color;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{color_picker, ColorPicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, solved_size};

const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 260.0;

// ═════════════════════════════════════════════════════════════════════════
// ALPHA strip — drag writes the bound signal's alpha, PRESERVES h/s/v, and
//   fires on_change. Drives hit_target → drag_to(Alpha) → drag_alpha.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn alpha_strip_drag_writes_alpha_preserves_hsv_and_fires_on_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed a saturated mid-bright orange (hue ~30°) at HALF alpha so a
            // drag to the LEFT end (α≈0) is an unambiguous, large change AND the
            // preserved hue/sat/val stay observable.
            let seed = Color::from_hsv(30.0, 0.8, 0.7, 0.5);
            let color = Signal::new(seed);
            let (received, _watch) = common::watch_changes(&color);
            let picker = color_picker(color.clone())
                .alpha(true);

            // Paint once so the alpha strip's hit rect is populated, then read
            // its REAL painted geometry and land the press at its far-LEFT edge
            // (α≈0). Drive MouseDown → MouseMove → MouseUp directly through a
            // bare EventCtx (the established crate idiom, avoiding the runtime
            // hit-gate so the press lands exactly on the painted alpha band).
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);
            let alpha_rect = picker.alpha_rect_for_test();
            assert!(
                alpha_rect.size.width > 0.0 && alpha_rect.size.height > 0.0,
                "precondition: .alpha(true) must paint a non-degenerate alpha strip. Got {alpha_rect:?}."
            );
            // Far-left of the alpha strip → α≈0; vertical centre of the band.
            let press = openapp_geo::space::Point::new (
                 alpha_rect.origin.x + 1.0,
                 alpha_rect.origin.y + alpha_rect.size.height * 0.5,
            );

            let mut interception = InterceptionStack::default();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let down = picker.handle(
                &mut ctx,
                &openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }.build(),
            );
            assert_eq!(
                down,
                EventResult::Handled,
                "p63-07 ALPHA: a MouseDown inside the alpha strip must be Handled (begins an alpha drag)."
            );
            let _ = picker.handle(
                &mut ctx,
                &openapp_platform::input_recipe::MouseMove {
                    pos: press,
                    modifiers: Modifiers::NONE,
                }.build(),
            );
            let _ = picker.handle(
                &mut ctx,
                &openapp_platform::input_recipe::MouseUp {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }.build(),
            );

            let now = color.peek();
            // Alpha dropped toward 0 (the drag landed at the LEFT edge).
            assert!(
                now.a() < seed.a(),
                "p63-07 ALPHA: a drag to the LEFT of the alpha strip must LOWER alpha. seed α=0x{:02X} \
                 → 0x{:02X}. AP#18: reverting drag_alpha's color.set leaves it frozen.",
                seed.a(),
                now.a()
            );
            assert!(
                now.a() < 0x20,
                "p63-07 ALPHA: a drag to the far-left (α≈0) must drop alpha near zero. Got α=0x{:02X}.",
                now.a()
            );
            // h/s/v PRESERVED — drag_alpha threads cur.hue()/saturation()/value().
            assert!(
                (now.hue() - 30.0).abs() < 6.0,
                "p63-07 ALPHA: an alpha drag must PRESERVE hue (~30°). Got {}.",
                now.hue()
            );
            assert!(
                (now.saturation() - 0.8).abs() < 0.06,
                "p63-07 ALPHA: an alpha drag must PRESERVE saturation (~0.8). Got {}.",
                now.saturation()
            );
            assert!(
                (now.value() - 0.7).abs() < 0.06,
                "p63-07 ALPHA: an alpha drag must PRESERVE value (~0.7). Got {}.",
                now.value()
            );
            // on_change fired with the final color.
            openapp_signals::SignalRuntime::flush();
            let observed = received.borrow().clone();
            assert!(
                !observed.is_empty(),
                "p63-07 ALPHA: on_change must fire on the alpha drag write-back."
            );
            assert_eq!(
                *observed.last().unwrap(),
                now,
                "p63-07 ALPHA: the last on_change color must equal the recomposed signal value."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// The alpha strip's cached rect (production-painted) sits below the hue strip
//   and is non-degenerate when .alpha(true) — confirms the band the drag above
//   targets is real, and exercises alpha_rect_for_test.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn alpha_enabled_paints_three_distinct_bands() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgba(0x20, 0x80, 0xC0, 0x80));
            let picker = color_picker(color).alpha(true);
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);

            let sv = picker.sv_rect_for_test();
            let hue = picker.hue_rect_for_test();
            let alpha = picker.alpha_rect_for_test();

            assert!(
                alpha.size.width > 0.0 && alpha.size.height > 0.0,
                "p63-07 ALPHA: with .alpha(true) the alpha strip rect must be non-degenerate. Got {alpha:?}."
            );
            // Bands are stacked SV → hue → alpha, top to bottom.
            assert!(
                hue.origin.y > sv.origin.y + sv.size.height - 0.01,
                "p63-07 ALPHA: the hue strip must sit BELOW the SV field. sv={sv:?}, hue={hue:?}."
            );
            assert!(
                alpha.origin.y > hue.origin.y + hue.size.height - 0.01,
                "p63-07 ALPHA: the alpha strip must sit BELOW the hue strip. hue={hue:?}, alpha={alpha:?}."
            );
            // All bands fit inside bounds.
            assert!(
                alpha.origin.y + alpha.size.height <= SURFACE_H + 0.01,
                "p63-07 ALPHA: the alpha strip must stay within bounds. alpha bottom = {}, bounds.height = {SURFACE_H}.",
                alpha.origin.y + alpha.size.height
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// A11y value carries the #RRGGBBAA (8-digit) hex when .alpha(true), and tracks
//   the bound signal's alpha across an external color.set.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn accessibility_value_is_eight_digit_hex_when_alpha_enabled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgba(0x12, 0x34, 0x56, 0x78));
            let picker = color_picker(color.clone()).alpha(true);

            let node = <ColorPicker as Widget>::accessibility(&picker)
                .expect("ColorPicker must publish an accessibility node");
            let v0 = node.value.clone().expect("value string");
            assert_eq!(
                v0.to_uppercase(),
                "#12345678",
                "p63-07 ALPHA: with .alpha(true) the a11y value must be 8-digit #RRGGBBAA. Got {v0:?}."
            );

            // The alpha digit-pair TRACKS the bound signal (live get()).
            color.set(Color::rgba(0x12, 0x34, 0x56, 0x00));
            let node2 = <ColorPicker as Widget>::accessibility(&picker).expect("node after set");
            let v1 = node2.value.clone().expect("value after set");
            assert_eq!(
                v1.to_uppercase(),
                "#12345600",
                "p63-07 ALPHA: the #RRGGBBAA value must reflect a NEW alpha after color.set. Got {v1:?}."
            );
            assert_ne!(v0, v1, "the alpha-bearing a11y value must change after the external set");
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Renderable::layout — intrinsic size with alpha OFF (one strip budget) and
//   ON (two strip budgets), under both a loose and a tight constraint.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn layout_intrinsic_size_reserves_one_strip_without_alpha() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
            let picker = || color_picker(color.clone()); // alpha OFF
            // Loose: a generous max so the intrinsic survives (constrain returns
            // the intrinsic clamped to <= max).
            let loose = BoxConstraints::loose(Size {
                width: 1000.0,
                height: 1000.0,
            });
            let size = solved_size(loose, picker);
            // Intrinsic width is the SV side; height is SV side + ONE (gap +
            // strip) band. The alpha-on case is strictly taller.
            assert!(
                (size.width - 160.0).abs() < 0.01,
                "p63-07 LAYOUT: intrinsic width must be the SV side (160). Got {}.",
                size.width
            );
            assert!(
                (size.height - (160.0 + 8.0 + 16.0)).abs() < 0.01,
                "p63-07 LAYOUT: alpha-OFF intrinsic height must reserve ONE (gap+strip) below the SV \
                 field = 160 + 8 + 16 = 184. Got {}.",
                size.height
            );
        });
    });
}

#[test]
fn layout_intrinsic_size_reserves_two_strips_with_alpha() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
            let picker_no_alpha = || color_picker(Signal::new(Color::rgb(0x20, 0x80, 0xC0)));
            let picker = || color_picker(color.clone()).alpha(true); // alpha ON
            let loose = BoxConstraints::loose(Size {
                width: 1000.0,
                height: 1000.0,
            });
            let with_alpha = solved_size(loose, picker);
            let without_alpha = solved_size(loose, picker_no_alpha);

            assert!(
                (with_alpha.height - (160.0 + 2.0 * (8.0 + 16.0))).abs() < 0.01,
                "p63-07 LAYOUT: alpha-ON intrinsic height must reserve TWO (gap+strip) bands = 160 + \
                 2*(8+16) = 208. Got {}.",
                with_alpha.height
            );
            // Alpha ON is taller than alpha OFF by exactly one (gap+strip).
            assert!(
                (with_alpha.height - without_alpha.height - (8.0 + 16.0)).abs() < 0.01,
                "p63-07 LAYOUT: enabling alpha must add exactly ONE (gap+strip = 24) of height. \
                 off={}, on={}.",
                without_alpha.height,
                with_alpha.height
            );
        });
    });
}

#[test]
fn layout_constrains_intrinsic_down_to_a_tight_max() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
            let picker = || color_picker(color.clone());
            // A tight constraint smaller than the intrinsic: constrain clamps DOWN.
            let tight = BoxConstraints::tight(Size {
                width: 100.0,
                height: 120.0,
            });
            let size = solved_size(tight, picker);
            assert_eq!(
                size,
                Size {
                    width: 100.0,
                    height: 120.0,
                },
                "p63-07 LAYOUT: a tight constraint must clamp the intrinsic down to the max. Got {size:?}."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// ArrowDown — the one arrow arm the keyboard witness omits: LOWERS value,
//   PRESERVES hue.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn arrow_down_lowers_value_and_preserves_hue() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed a bright mid-saturated cyan (hue 180°, v=0.6) so ArrowDown can
            // drop value without clamping at 0.
            let seed = Color::from_hsv(180.0, 0.6, 0.6, 1.0);
            let color = Signal::new(seed);
            let picker = color_picker(color.clone());
            let mut interception = InterceptionStack::default();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

            let before = color.peek().value();
            let r = picker.handle(
                &mut ctx,
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            assert_eq!(
                r,
                EventResult::Handled,
                "p63-07 KEY: ArrowDown on a ColorPicker must be Handled."
            );
            let after = color.peek();
            assert!(
                after.value() < before - 0.005,
                "p63-07 KEY: ArrowDown must LOWER value. {before} → {}.",
                after.value()
            );
            assert!(
                (after.hue() - 180.0).abs() < 6.0,
                "p63-07 KEY: ArrowDown must PRESERVE hue (180°). Got {}.",
                after.hue()
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// EventResult::Ignored arms — driven directly through a bare EventCtx (the
//   established crate idiom, behav_p62_group_box_coverage.rs:351), which avoids
//   the runtime hit-gate so these reach the widget's fall-through arms.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn handle_ignores_missed_mousedown_orphan_mouseup_and_non_actionable_events() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
            let picker = color_picker(color.clone());
            // Paint once into a mock so the sub-rects are populated at the surface
            // origin — then a MouseDown FAR outside them misses every sub-rect.
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);

            let mut interception = InterceptionStack::default();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);

            // (1) MouseDown that misses every sub-rect → Ignored (no drag begins).
            let miss = openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new (
                     10_000.0,
                     10_000.0,
                ),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }.build();
            assert_eq!(
                picker.handle(&mut ctx, &miss),
                EventResult::Ignored,
                "p63-07: a MouseDown that misses every sub-control must be Ignored (no drag begins)."
            );

            // (2) MouseUp with NO active drag → Ignored.
            let orphan_up = openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new (  50.0,  50.0 ),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }.build();
            assert_eq!(
                picker.handle(&mut ctx, &orphan_up),
                EventResult::Ignored,
                "p63-07: a MouseUp with no active drag must be Ignored."
            );

            // (3) A non-actionable KEY (a character) → the KeyDown inner `_` arm.
            let other_key = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }.build();
            assert_eq!(
                picker.handle(&mut ctx, &other_key),
                EventResult::Ignored,
                "p63-07: an unhandled key (a character) must be Ignored by the KeyDown inner match."
            );

            // (4) A REPEAT arrow → the `if !*repeat` guard fails, falling to the
            //     outer `_` arm → Ignored, AND the color must NOT change.
            let before = color.peek();
            let repeat_arrow = openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::NONE,
                repeat: true,
            }.build();
            assert_eq!(
                picker.handle(&mut ctx, &repeat_arrow),
                EventResult::Ignored,
                "p63-07: an OS auto-repeat KeyDown must be Ignored (the `if !*repeat` guard)."
            );
            assert_eq!(
                color.peek(),
                before,
                "p63-07: a repeat KeyDown must NOT edit any channel (the guard ignores it)."
            );

            // (5) A non-mouse/non-key event → the outer `_` arm → Ignored.
            let focus = UiEvent::FocusGained;
            assert_eq!(
                picker.handle(&mut ctx, &focus),
                EventResult::Ignored,
                "p63-07: a non-pointer/non-key event (FocusGained) must hit the outer `_ => Ignored`."
            );

            // No focus was requested by any of the ignored events.
            assert_eq!(
                focus_request.focus_request, None,
                "p63-07: the Ignored arms must not request focus."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// A real MouseDown on the HUE strip drives hit_target → Some(Hue) →
//   drag_to(Hue) → drag_hue: the bound hue CHANGES while s/v are preserved.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn hue_strip_mousedown_drives_hit_target_and_drag_to_hue_arm() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed red (hue 0°) with mid s/v so a hue drag toward the strip
            // centre (~180°, cyan) is an unambiguous hue change.
            let seed = Color::from_hsv(0.0, 0.7, 0.7, 1.0);
            let color = Signal::new(seed);
            let picker = color_picker(color.clone());
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);
            let hue = picker.hue_rect_for_test();
            assert!(
                hue.size.width > 0.0 && hue.size.height > 0.0,
                "precondition: the hue strip must paint a non-degenerate rect. Got {hue:?}."
            );
            // The vertical centre of the hue strip, ~halfway along (~180°).
            let press = openapp_geo::space::Point::new(
                hue.origin.x + hue.size.width * 0.5,
                hue.origin.y + hue.size.height * 0.5,
            );

            let mut interception = InterceptionStack::default();
            let mut focus_request = openapp_widget::DispatchEffects::default();
            let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
            let r = picker.handle(
                &mut ctx,
                &openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                r,
                EventResult::Handled,
                "p63-07 HUE: a MouseDown on the hue strip must be Handled (hit_target → Some(Hue))."
            );
            let now = color.peek();
            // Hue moved well away from red (0°) toward the strip centre.
            assert!(
                now.hue() > 90.0 && now.hue() < 270.0,
                "p63-07 HUE: a MouseDown at the hue-strip centre must set a mid-spectrum hue \
                 (drive drag_to's Hue arm → drag_hue). Got hue {} (color #{:02X}{:02X}{:02X}).",
                now.hue(),
                now.r(),
                now.g(),
                now.b()
            );
            // s/v preserved (drag_hue threads cur.saturation()/value()).
            assert!(
                (now.saturation() - 0.7).abs() < 0.06 && (now.value() - 0.7).abs() < 0.06,
                "p63-07 HUE: a hue drag must PRESERVE s/v (~0.7/0.7). Got s={}, v={}.",
                now.saturation(),
                now.value()
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Widget identity accessors: type_name + is_focusable (the Tab-ring opt-in
//   that makes the keyboard arm reachable).
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn type_name_and_is_focusable_contract() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgb(0x20, 0x80, 0xC0));
            let picker = color_picker(color);
            assert_eq!(
                <ColorPicker as Widget>::type_name(&picker),
                "ColorPicker",
                "p63-07: ColorPicker::type_name must be \"ColorPicker\"."
            );
            assert!(
                <ColorPicker as Widget>::is_focusable(&picker),
                "p63-07: ColorPicker must be focusable (it joins the Tab focus ring so the keyboard \
                 arm is reachable)."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════
// The test-only drag helpers (drag_sv_to_for_test) drive the SAME production
//   path the MouseMove arm uses — writing the bound signal + firing on_change.
// ═════════════════════════════════════════════════════════════════════════
#[test]
fn drag_sv_to_for_test_helper_writes_signal_through_production_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seed = Color::from_hsv(270.0, 0.3, 0.3, 1.0); // dark, desaturated purple
            let color = Signal::new(seed);
            let (received, _watch) = common::watch_changes(&color);
            let picker = color_picker(color.clone());

            // Paint so sv_rect is populated, then read it to compute a top-right
            // point (s≈1, v≈1) and drive the SV drag through the for-test helper.
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new (  0.0,  0.0 ),
                size: Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                },
            };
            openapp_widgets_testkit::refresh_widget_geometry(&picker, bounds);
            let _ = paint_into_mock(&picker, bounds);
            let sv = picker.sv_rect_for_test();
            let top_right = openapp_geo::space::Point::new (
                 sv.origin.x + sv.size.width - 1.0,
                 sv.origin.y + 1.0,
            );
            picker.drag_sv_to_for_test(top_right);
            openapp_signals::SignalRuntime::flush();

            let now = color.peek();
            assert!(
                now != seed,
                "p63-07: drag_sv_to_for_test must WRITE the bound signal (drives the same drag_sv path)."
            );
            assert!(
                now.saturation() > 0.8 && now.value() > 0.8,
                "p63-07: a top-right SV drag must raise s and v high. Got s={}, v={}.",
                now.saturation(),
                now.value()
            );
            openapp_signals::SignalRuntime::flush();
            assert!(
                !received.borrow().is_empty(),
                "p63-07: the for-test SV drag must fire on_change (same write() path)."
            );
        });
    });
}

// Each tested picker is painted once, then interacted with through the same
// bound canonical geometry source. No paint-created origin-zero fallback.
fn paint_into_mock(
    widget: &dyn openapp_widget::Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_paint::test_support::MockPainter {
    let theme = std::rc::Rc::new(openapp_style::Theme::light());
    let mut fixture = common::FixtureGeometry::default();
    fixture.publish_with_theme(
        widget,
        bounds,
        openapp_style::ComputedStyle::from_theme(&theme),
        theme.clone(),
        openapp_geo::LayoutDirection::Ltr,
        common::produced_pseudo_state(widget),
    );
    common::refresh_widget_geometry(widget, bounds);
    let mut painter = openapp_paint::test_support::MockPainter::new();
    let arena = openapp_widget::WidgetArena::new();
    // Fixture id: inert explicit detached fixture identity, not a runtime recipient.
    let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let mut ctx = common::themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
    fixture.paint(&mut ctx, widget);
    drop(ctx);
    painter
}
