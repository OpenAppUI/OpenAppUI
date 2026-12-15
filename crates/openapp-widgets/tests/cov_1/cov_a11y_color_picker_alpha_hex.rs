//! **a11y coverage (Wave 3) — `ColorPicker`'s alpha-enabled `#RRGGBBAA`
//! value read-out.**
//!
//! `ColorPicker::accessibility()` (color_picker.rs:725) formats the published
//! `ColorWell` node's `value` two ways: `#RRGGBB` when `!alpha` (the covered
//! arm) and `#RRGGBBAA` when the alpha channel is enabled (the DARK arm,
//! color_picker.rs:728-733). This pins the alpha-hex arm through the REAL
//! publish path — an `.alpha(true)` picker mounted in a runtime surfaces a
//! `ColorWell` node whose `value` is the 8-digit hex of the bound color — and
//! proves the read-out is LIVE by flipping the bound `Signal<Color>` and
//! re-publishing (a hardcoded value cannot track the flip). A sibling
//! no-alpha picker is the negative control (`#RRGGBB`, 6 digits).
//!
//! Band-aid-immune: asserts the translated `accesskit::Node.value()` in the
//! published tree. AP#18: reverting the `self.alpha` branch to always emit the
//! 6-digit form REDs the alpha assertions; reverting the `self.color.get()`
//! read (color_picker.rs:726) freezes the value and REDs the state-flip.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{color_picker, column};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 400.0,
    height: 320.0,
};

/// The `value` of the first published `ColorWell` node, if any.
fn color_well_value(update: &accesskit::TreeUpdate) -> Option<String> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ColorWell)
        .and_then(|(_, n)| n.value().map(str::to_string))
}

/// Mount a runtime whose root is built (session-only, phase7.3) inside
/// `scope_run` by `build`, then run one tick/layout/paint cycle.
fn mount(win: u64, build: impl FnOnce() -> openapp_widgets::Column) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
    let root = runtime.scope_run(build);
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
    runtime
}

/// Re-run a tick/layout/paint cycle so a signal write re-publishes.
fn repaint(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
}

#[test]
fn alpha_picker_publishes_eight_digit_hex_and_tracks_the_bound_signal() {
    on_main(|| {
        SignalScope::new().run(|| {
            let color = Signal::new(Color::rgba(0x12, 0x34, 0x56, 0x78));
            let mut runtime = mount(0xC0_10, || column().child(color_picker(color.clone()).alpha(true)));

            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                color_well_value(&update).as_deref(),
                Some("#12345678"),
                "an alpha-enabled ColorWell must publish the 8-digit #RRGGBBAA hex"
            );

            // Flip the bound signal — a hardcoded read-out cannot track this.
            color.set(Color::rgba(0xAB, 0xCD, 0xEF, 0x10));
            repaint(&mut runtime);
            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                color_well_value(&update).as_deref(),
                Some("#ABCDEF10"),
                "the alpha ColorWell value must track the bound Signal<Color> (incl. the alpha byte)"
            );
        });
    });
}

/// Negative control: without `.alpha(true)` the read-out is the 6-digit
/// `#RRGGBB` — the alpha byte is NOT spoken (would-be `AA` absent).
#[test]
fn no_alpha_picker_publishes_six_digit_hex() {
    on_main(|| {
        SignalScope::new().run(|| {
            // A distinctive alpha byte (0x78) that must NOT leak into the read-out.
            let color = Signal::new(Color::rgba(0x12, 0x34, 0x56, 0x78));
            let runtime = mount(0xC0_12, || column().child(color_picker(color)));

            let update = runtime.publish_full_ax_tree().into_accesskit();
            assert_eq!(
                color_well_value(&update).as_deref(),
                Some("#123456"),
                "a no-alpha ColorWell publishes the 6-digit #RRGGBB (alpha byte omitted)"
            );
        });
    });
}
