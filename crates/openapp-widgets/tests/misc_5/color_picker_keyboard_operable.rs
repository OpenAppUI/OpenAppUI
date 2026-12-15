//! **CP-3 (P2) regression — the focusable ColorPicker must be KEYBOARD-operable.**
//!
//! `ColorPicker::is_focusable()` returns `true`, so the widget joins the Tab
//! focus ring. Before the fix, `handle()` matched only `MouseDown`/`MouseMove`/
//! `MouseUp` and fell through to `_ => Ignored` for everything else — a
//! keyboard user could focus the control but could not edit ANY channel
//! (saturation/value/hue/alpha), a WCAG keyboard-operability gap diverging from
//! the sibling `Slider` (which has a working arrow/Home/End arm on the SAME
//! dispatch path).
//!
//! The fix adds a `KeyDown` arm mirroring the slider idiom: ArrowRight/Left
//! nudge saturation, ArrowUp/Down nudge value, Home/End jump the SV field to
//! its corners — each recomposing via the channel-preserving `from_hsv` path so
//! the seed hue + alpha survive, writing the bound `Signal<Color>` + firing
//! `on_change`, exactly like a drag.
//!
//! **Band-aid-immune.** It drives KeyDown through the REAL `Runtime::dispatch_event`
//! → `Widget::handle` path (after a click-to-focus, the same path the
//! slider keyboard witness uses) and asserts on `color.peek()`: an arrow press
//! CHANGES the channel it targets, PRESERVES the hue (recompose threads
//! `cur.hue()`), and `on_change` observed the write. AP#18: reverting the
//! `KeyDown` arm in `handle` leaves `color.peek()` unchanged after every arrow.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test color_picker_keyboard_operable
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Color;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{color_picker, ColorPicker};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 240.0;

/// Mount + layout + paint a single `ColorPicker` as the runtime root (the
/// self-managing prod-mount path — NO `finalize()`, NO reactive node).
fn mount_painted(rt_seed: u64, picker: ColorPicker) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(picker));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    runtime
}

#[test]
fn arrow_keys_nudge_sv_and_preserve_hue_and_fire_on_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed a mid green (hue 120°, mid s/v) so an arrow can move a
            // channel in BOTH directions without immediately saturating, and
            // the preserved hue (green) is unambiguous.
            let seed = Color::from_hsv(120.0, 0.5, 0.5, 1.0);
            let color = Signal::new(seed);
            let (received, _watch) = common::watch_changes(&color);
            let picker = color_picker(color.clone());

            let mut runtime = mount_painted(0x6307_3001, picker);
            { let __w606_input_0 = &mut runtime; let runtime: &mut Runtime = __w606_input_0;

    let center = Point::new (
         SURFACE_W * 0.5,
         SURFACE_W * 0.5, // inside the SV field (the leading square)
    );
    let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseMove {
        pos: center,
        modifiers: Modifiers::NONE,
    }.build());
    openapp_signals::SignalRuntime::flush();
    let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseDown {
        pos: center,
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
        click_count: 1,
    }.build());
    openapp_signals::SignalRuntime::flush();
    let _ = runtime.dispatch_event(&openapp_platform::input_recipe::MouseUp {
        pos: center,
        button: MouseButton::Left,
        modifiers: Modifiers::NONE,
    }.build());

};

            // The click landed at the SV center → saturation/value ≈ 0.5/0.5.
            let base = color.peek();
            let base_sat = base.saturation();
            let base_val = base.value();
            let seed_hue = base.hue();
            assert!(
                (seed_hue - 120.0).abs() < 5.0,
                "precondition: the focus-click preserves the green hue. Got hue {seed_hue}."
            );

            // ArrowRight raises saturation; hue is preserved.
            {
    let __w606_input_0 = &mut runtime; let __w606_input_1 = Key::ArrowRight; let runtime: &mut Runtime = __w606_input_0; let k: Key = __w606_input_1;
    let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build());
};
            let after_right = color.peek();
            assert!(
                after_right.saturation() > base_sat + 0.005,
                "CP-3: ArrowRight on the focused ColorPicker must RAISE saturation. {base_sat} → \
                 {} (color #{:02X}{:02X}{:02X}). AP#18: reverting the KeyDown arm leaves it \
                 unchanged.",
                after_right.saturation(),
                after_right.r(),
                after_right.g(),
                after_right.b()
            );
            assert!(
                (after_right.hue() - 120.0).abs() < 6.0,
                "CP-3: a keyboard nudge must PRESERVE the hue (green, 120°) — the recompose threads \
                 cur.hue(). Got hue {} after ArrowRight.",
                after_right.hue()
            );

            // ArrowUp raises value.
            {
    let __w606_input_0 = &mut runtime; let __w606_input_1 = Key::ArrowUp; let runtime: &mut Runtime = __w606_input_0; let k: Key = __w606_input_1;
    let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build());
};
            let after_up = color.peek();
            assert!(
                after_up.value() > base_val + 0.005,
                "CP-3: ArrowUp must RAISE value. {base_val} → {} (color #{:02X}{:02X}{:02X}).",
                after_up.value(),
                after_up.r(),
                after_up.g(),
                after_up.b()
            );

            // ArrowLeft lowers saturation (back below the post-Right value).
            {
    let __w606_input_0 = &mut runtime; let __w606_input_1 = Key::ArrowLeft; let runtime: &mut Runtime = __w606_input_0; let k: Key = __w606_input_1;
    let _ = runtime.dispatch_event(&openapp_platform::input_recipe::KeyDown { key: k, modifiers: Modifiers::NONE, repeat: false, }.build());
};
            let after_left = color.peek();
            assert!(
                after_left.saturation() < after_right.saturation() + 1e-4,
                "CP-3: ArrowLeft must LOWER saturation from the post-ArrowRight value. {} → {}.",
                after_right.saturation(),
                after_left.saturation()
            );

            // on_change fired for the keyboard edits.
            openapp_signals::SignalRuntime::flush();
            assert!(
                !received.borrow().is_empty(),
                "CP-3: on_change must fire on a keyboard channel edit (it writes the bound signal \
                 like a drag)."
            );
        });
    });
}

#[test]
fn home_and_end_jump_sv_corners_preserving_hue() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed a blue (hue 240°) so the preserved hue is unambiguous.
            let seed = Color::from_hsv(240.0, 0.5, 0.5, 1.0);
            let color = Signal::new(seed);
            let picker = color_picker(color.clone());
            let mut runtime = mount_painted(0x6307_3002, picker);
            {
                let __w606_input_0 = &mut runtime;
                let runtime: &mut Runtime = __w606_input_0;

                let center = Point::new(
                    SURFACE_W * 0.5,
                    SURFACE_W * 0.5, // inside the SV field (the leading square)
                );
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: center,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: center,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                openapp_signals::SignalRuntime::flush();
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: center,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            // End → top-right of the SV field (s=1, v=1: the pure hue).
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = Key::End;
                let runtime: &mut Runtime = __w606_input_0;
                let k: Key = __w606_input_1;
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            };
            let end = color.peek();
            assert!(
                end.saturation() > 0.95 && end.value() > 0.95,
                "CP-3: End must jump the SV field to the top-right corner (s≈1, v≈1). Got s={}, \
                 v={}.",
                end.saturation(),
                end.value()
            );
            assert!(
                (end.hue() - 240.0).abs() < 6.0,
                "CP-3: End must preserve the blue hue (240°). Got hue {}.",
                end.hue()
            );

            // Home → top-left of the SV field (s=0, v=1: white). At s=0 the hue
            // is achromatic/undefined, so we only assert the SV corner here.
            {
                let __w606_input_0 = &mut runtime;
                let __w606_input_1 = Key::Home;
                let runtime: &mut Runtime = __w606_input_0;
                let k: Key = __w606_input_1;
                let _ = runtime.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
            };
            let home = color.peek();
            assert!(
                home.saturation() < 0.05 && home.value() > 0.95,
                "CP-3: Home must jump the SV field to the top-left corner (s≈0, v≈1: white). Got \
                 s={}, v={}.",
                home.saturation(),
                home.value()
            );
        });
    });
}
