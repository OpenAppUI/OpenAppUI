//! **phase6.3-PickersVisualControls p63-07 — ColorPicker LIVE drag →
//! signal-write + on_change + a11y behavioral acceptance gate (the
//! band-aid-immune downstream observables the execution maker authors the
//! moment `color_picker(..)` links).**
//!
//! This is the BEHAVIORAL upgrade of the source-presence stand-ins
//! `color_picker_sv_drag_round_trip.rs` (RED-registry #12) and
//! `color_picker_accessibility_publishes_colorwell.rs` (#14). It drives the
//! REAL production paths over the self-managing prod-mount path (`insert_dyn`
//! / `set_root` / `layout` / `paint` / `dispatch_event`, NO `finalize()`, NO
//! reactive node):
//!
//!   (a) **SV drag → bound-signal write + on_change.** Seed `Signal<Color>`
//!       to a known color, paint once to populate `sv_rect`, dispatch a
//!       pointer drag to the TOP-RIGHT of the SV field (`s≈1, v≈1` → the pure
//!       hue). Read back `color.peek()`: it CHANGED to a saturated, bright
//!       color (s and v both high) AND the on_change spy saw the SAME final
//!       color. AP#18: reverting `self.color.set(recomposed)` leaves
//!       `color.peek()` frozen at the seed.
//!
//!   (b) **Channel preservation.** An SV drag PRESERVES the seed's hue (the
//!       recompose threads `cur.hue()` through `from_hsv`). AP#18: reverting
//!       the current-color hue read clobbers the hue on an SV drag.
//!
//!   (c) **External `color.set(new)` round-trips.** Writing the bound signal
//!       externally re-paints the field from the new color (the picker reads
//!       `color.get()` in its own paint) and re-publishes the a11y value.
//!
//!   (d) **A11y publish tracks the bound signal.** `<ColorPicker as
//!       Widget>::accessibility(&picker)` publishes `role ==
//!       AxRole::ColorWell` and a `value` carrying the `#`-hex string; after
//!       `color.set(new)` a re-query reflects the NEW color (a live
//!       `color.get()` read, NOT a frozen literal). SEPARATELY,
//!       `ax_role_to_accesskit(AxRole::ColorWell) == accesskit::Role::ColorWell`.
//!       AP#18: reverting the `color.get()` read freezes the value; switching
//!       the role to `AxRole::Generic` re-REDs the role; reverting the
//!       translator arm fails the round-trip.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test color_picker_drag_behavior
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{color_picker, ColorPicker};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

const SURFACE_W: f32 = 200.0;
const SURFACE_H: f32 = 240.0;

/// Mount a single `ColorPicker` as the runtime root, laid out + painted so its
/// `sv_rect`/`hue_rect` caches (the per-sub-control hit geometry) are populated
/// before any event is dispatched. The self-managing prod-mount path
/// (`insert_dyn` / `set_root` / `layout` / `paint`) — NO `finalize()`, NO
/// reactive node — mirroring `behav_p63_range_slider_two_thumb.rs:201`.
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

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL (a)+(b) — SV drag writes the bound `Signal<Color>` + fires
//   on_change + preserves the hue, driven LIVE over the prod-mount path.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sv_drag_writes_bound_color_signal_fires_on_change_and_preserves_hue() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Seed to a DESATURATED, DARK red (hue 0°, s=0.3, v=0.3) so an SV
            // drag to the top-right (s≈1, v≈1) makes BOTH saturation and value
            // jump up — a visible, band-aid-immune change.
            let seed = Color::from_hsv(0.0, 0.3, 0.3, 1.0);
            let color = Signal::new(seed);
            let (received, _watch) = common::watch_changes(&color);
            let picker = color_picker(color.clone());

            let mut runtime = mount_painted(0x6307_0001, picker);

            // The SV field is the leading width×height-limited square. Press +
            // drag to its TOP-RIGHT (s≈1, v≈1). The SV field's top is near y=0;
            // use a small top inset so v stays high.
            let press = Point::new(SURFACE_W * 0.95, 8.0);
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: press,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: press,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();

            let now = color.peek();
            // (a) The bound signal CHANGED away from the seed.
            assert!(
                now != seed,
                "p63-07 BEHAVIORAL (a): an SV-field drag must WRITE the bound `Signal<Color>` \
                 (color.peek() != seed). Got color.peek() = #{:02X}{:02X}{:02X}, seed = \
                 #{:02X}{:02X}{:02X}. AP#18: reverting `self.color.set(recomposed)` leaves it \
                 frozen at the seed.",
                now.r(),
                now.g(),
                now.b(),
                seed.r(),
                seed.g(),
                seed.b()
            );
            // (a) The drag to top-right pushed saturation + value HIGH: the
            // result is a bright, saturated color (value ≈ max → a high
            // channel; saturation high → a large channel spread).
            assert!(
                now.value() > 0.8,
                "p63-07 BEHAVIORAL (a): a drag to the SV top edge (v≈1) must raise value > 0.8. \
                 Got value = {} (color #{:02X}{:02X}{:02X}).",
                now.value(),
                now.r(),
                now.g(),
                now.b()
            );
            assert!(
                now.saturation() > 0.8,
                "p63-07 BEHAVIORAL (a): a drag to the SV right edge (s≈1) must raise saturation \
                 > 0.8. Got saturation = {} (color #{:02X}{:02X}{:02X}).",
                now.saturation(),
                now.r(),
                now.g(),
                now.b()
            );

            // (b) Channel preservation — the seed hue (0° = red) survives the SV
            // drag (the recompose threads `cur.hue()` through `from_hsv`). A red
            // hue means R is the dominant channel.
            assert!(
                now.r() > now.g() && now.r() > now.b(),
                "p63-07 BEHAVIORAL (b): an SV drag must PRESERVE the bound color's hue (red, 0°) \
                 — the recompose threads `cur.hue()` through `from_hsv`. Got \
                 #{:02X}{:02X}{:02X} (R must dominate for a red hue). AP#18: reverting the \
                 current-color hue read clobbers the hue.",
                now.r(),
                now.g(),
                now.b()
            );

            // (a) on_change fired with the SAME final color.
            openapp_signals::SignalRuntime::flush();
            let observed = received.borrow().clone();
            assert!(
                !observed.is_empty(),
                "p63-07 BEHAVIORAL (a): on_change must fire on the SV drag write-back."
            );
            assert_eq!(
                *observed.last().unwrap(),
                now,
                "p63-07 BEHAVIORAL (a): the last on_change color must equal the recomposed color \
                 written to the signal. on_change observed {observed:?}, signal = \
                 #{:02X}{:02X}{:02X}.",
                now.r(),
                now.g(),
                now.b()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// BEHAVIORAL (d) — the a11y publish: role == AxRole::ColorWell, value tracks
//   the bound signal across an external `color.set(new)`, and the published
//   role survives the PRODUCTION translator to accesskit::Role::ColorWell.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn accessibility_publishes_colorwell_role_and_tracks_bound_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Signal::new(Color::rgba(0x10, 0x20, 0x30, 0xFF));
            let picker = color_picker(color.clone());

            let node = <ColorPicker as Widget>::accessibility(&picker)
                .expect("ColorPicker must publish an accessibility node (not the default None)");
            assert_eq!(
                node.role,
                openapp_a11y::AxRole::ColorWell,
                "p63-07 BEHAVIORAL (d): ColorPicker::accessibility() must publish \
                 role == AxRole::ColorWell. AP#18: switching to AxRole::Generic re-REDs this."
            );
            let v0 = node
                .value
                .clone()
                .expect("the color-well node must carry a value string");
            assert!(
                v0.contains("#10") || v0.contains("#1020") || v0.to_uppercase().contains("102030"),
                "p63-07 BEHAVIORAL (d): the published value must carry the current color's hex \
                 (#102030). Got {v0:?}."
            );

            // External write → the value TRACKS the bound signal (live
            // `color.get()` read, not a frozen literal).
            color.set(Color::rgba(0xAB, 0xCD, 0xEF, 0xFF));
            let node2 = <ColorPicker as Widget>::accessibility(&picker)
                .expect("accessibility node after color.set");
            let v1 = node2.value.clone().expect("value string after color.set");
            assert!(
                v1.to_uppercase().contains("ABCDEF"),
                "p63-07 BEHAVIORAL (d): after `color.set(#ABCDEF)`, a re-queried accessibility() \
                 value must reflect the NEW color (a live `color.get()` read). Got {v1:?}. \
                 AP#18: a frozen literal hex stays at the old value."
            );
            assert_ne!(
                v0, v1,
                "p63-07 BEHAVIORAL (d): the a11y value must change after an external color.set \
                 (it tracks the bound signal)."
            );

            // The published role survives the PRODUCTION translator
            // (`ax_node_to_accesskit` → `accesskit::Node::role()`), the public
            // a11y seam the ProgressBar / Slider witnesses use.
            let ak = openapp_a11y::__private::ax_node_to_accesskit(&node2);
            assert_eq!(
                ak.role(),
                accesskit::Role::ColorWell,
                "p63-07 BEHAVIORAL (d): the published AxRole::ColorWell must translate through the \
                 PRODUCTION `ax_node_to_accesskit` to accesskit::Role::ColorWell. AP#18: reverting \
                 the translation arm re-REDs this."
            );
        });
    });
}
