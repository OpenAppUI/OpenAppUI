//! **badge-chip-styled — a selected Chip looks selected.**
//!
//! `Chip::value` binds selection presentation, and the paint body's
//! "selected: punch up the label color" branch resolved to the SAME ink as
//! the unselected one: a selected chip painted pixel-for-pixel like an
//! unselected one (`conf_style_interaction_inks`: "Chip selection paints
//! NOTHING"). The selection is now the ENGAGED phase of the shared slot
//! resolution — the `ToggleButton::latched_style` mechanism — over a stock
//! look derived from the `primary` role, with the hover / press wash
//! composited on top of it.
//!
//! Recorded paint of a real Chip: the pill's fill, the state layer over it,
//! and the label's ink.
//!
//! Card `w3-13` re-point: a pointer state is a translucent LAYER painted over
//! the fill (a second fill of the same pill), and `selected` resolves BELOW
//! it. So "hover / press compose over the selected look" now reads exactly:
//! the selected FILL survives the pointer, and a layer inked with the ground
//! it lands on (`primary` → `on_primary`) at the `Theme::wash` alpha is
//! painted over it.
//!
//! AP#18: dropping the engaged overlay re-REDs every row.

#![forbid(unsafe_code)]

use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_style::defaults::{self, WashState};
use openapp_style::{GroundRole, Theme};
use openapp_widgets::{chip, Chip};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Paint `chip` under `theme` with the given arena pseudo-state bit;
/// `(pill fill, state layer over it, label ink)`.
fn paint(
    theme: &Theme,
    chip: Chip,
    bit: openapp_widget::PseudoBits,
) -> (Option<Color>, Option<Color>, Option<u32>) {
    let mut painter = MockPainter::new();
    let fixture = openapp_widgets_testkit::PaintFixture::new(theme).pseudo_state(bit);
    openapp_widgets_testkit::paint_prepared_fixture(
        (
            &chip,
            openapp_geo::space::Rect::new(10.0, 10.0, 90.0, 28.0),
            &fixture,
        ),
        &mut painter,
    );
    let mut fills = painter.calls.iter().filter_map(|c| match c {
        PaintCall::FillRrect { paint, .. } => paint_solid_color(paint),
        _ => None,
    });
    let fill = fills.next();
    let layer = fills.next();
    let ink = painter
        .paragraph_records
        .iter()
        .find_map(|r| r.cache_key.as_ref())
        .map(|k| k.paragraph_inputs_for_test().3);
    (fill, layer, ink)
}

fn rgba(c: Color) -> u32 {
    (u32::from(c.r()) << 24) | (u32::from(c.g()) << 16) | (u32::from(c.b()) << 8) | u32::from(c.a())
}

fn selected(
    theme: &Theme,
    bit: openapp_widget::PseudoBits,
) -> (Option<Color>, Option<Color>, Option<u32>) {
    paint(theme, chip("Tag").value(Signal::new(true)), bit)
}

#[test]
fn a_selected_chip_paints_the_primary_role_and_composes_with_the_pointer() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (name, mut theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            // A brand primary: the selected look must FOLLOW the role.
            theme.primary = Color::rgb(0x00, 0x7A, 0x6E);
            theme.on_primary = Color::rgb(0xFF, 0xF3, 0xE0);
            let idle = paint(&theme, chip("Tag").value(Signal::new(false)), 0);
            let on = selected(&theme, 0);
            if on.0 == idle.0 && on.2 == idle.2 {
                offenders.push(format!(
                    "{name}: a selected chip paints exactly like an unselected one \
                     (fill {:?}, ink {:?})",
                    on.0, on.2
                ));
            }
            if on.0 != Some(theme.primary) {
                offenders.push(format!(
                    "{name}: the selected fill is {:?}, not the `primary` role {:?}",
                    on.0, theme.primary
                ));
            }
            if on.2 != Some(rgba(theme.on_primary)) {
                offenders.push(format!(
                    "{name}: the selected label ink is {:08X?}, not `on_primary` {:08X}",
                    on.2,
                    rgba(theme.on_primary)
                ));
            }
            if on.1.is_some() {
                offenders.push(format!(
                    "{name}: a RESTING selected chip paints a state layer ({:?})",
                    on.1
                ));
            }
            // The pointer layers compose ON TOP of the selected fill: the fill
            // survives, and the layer is the one for the ground it lands on.
            for (what, bit, state) in [
                ("hover", openapp_widget::pseudo::HOVER, WashState::Hover),
                ("press", openapp_widget::pseudo::PRESSED, WashState::Pressed),
            ] {
                let washed = selected(&theme, bit);
                let expected = defaults::wash(&theme, GroundRole::Primary, state).resolve(&theme);
                if washed.1 != Some(expected) {
                    offenders.push(format!(
                        "{name}: a selected chip under {what} paints the layer {:?}, not the \
                         primary-grounded {what} layer {expected:?}",
                        washed.1
                    ));
                }
                if washed.0 != on.0 {
                    offenders.push(format!(
                        "{name}: {what} REPLACED the selected fill ({:?} -> {:?}) instead of \
                         layering over it",
                        on.0, washed.0
                    ));
                }
                if washed.2 != on.2 {
                    offenders.push(format!(
                        "{name}: {what} changed the selected label ink ({:08X?})",
                        washed.2
                    ));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "a selected Chip takes the `primary` role (the engaged phase), and \
             hover / press compose over it:\n  {}",
            offenders.join("\n  ")
        );
    });
}
