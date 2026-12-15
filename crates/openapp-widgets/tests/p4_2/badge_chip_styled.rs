//! **badge-chip-styled — `.color` means INK on a Badge and a Chip, as on every
//! `Styled` widget.**
//!
//! `docs/build/style-axes/badge-chip-styled.md`. `Badge::color` / `Chip::color`
//! set the FILL — a private meaning of the shared `Styled::color` name, and on
//! the Badge one field shared with `.severity(..)` ("whichever is called last
//! wins"). Both widgets adopt `Styled`: `.background` is the fill, `.color` is
//! the label ink, a `.severity(..)` is only the DEFAULT fill + ink, and a
//! property beats it in either call order.
//!
//! Recorded paint (a `MockPainter`) of real widgets under the stock light
//! theme: the pill's fill is its first solid rounded-rect fill; the label's
//! ink is read off its paragraph key.
//!
//! AP#18: routing `.color` back to the fill re-REDs every row.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_style::{defaults, ComputedStyle, Theme};
use openapp_widget::{Styled as _, Widget};
use openapp_widgets::{chip, Badge, Severity};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const MARK: Color = Color::rgb(0x12, 0x9A, 0x3C);

fn rgba(c: Color) -> u32 {
    (u32::from(c.r()) << 24) | (u32::from(c.g()) << 16) | (u32::from(c.b()) << 8) | u32::from(c.a())
}

/// Paint `widget` at its own size under `theme`; `(pill fill, label inks)`.
fn paint(theme: &Theme, widget: &dyn Widget) -> (Option<Color>, Vec<u32>) {
    let computed = ComputedStyle::from_theme(theme);
    let size = widget
        .intrinsic_size(&openapp_widget::MeasureCtx::new(
            &computed,
            openapp_geo::LayoutDirection::Ltr,
            1.0,
        ))
        .map(|i| i.size())
        .unwrap_or(Size {
            width: 80.0,
            height: 28.0,
        });
    let mut painter = MockPainter::new();
    let fixture = openapp_widgets_testkit::PaintFixture::new(theme);
    openapp_widgets_testkit::paint_prepared_fixture(
        (
            widget,
            openapp_geo::space::Rect::new(10.0, 10.0, size.width, size.height),
            &fixture,
        ),
        &mut painter,
    );
    let fill = painter.calls.iter().find_map(|c| match c {
        PaintCall::FillRrect { paint, .. } => paint_solid_color(paint),
        _ => None,
    });
    let inks = painter
        .paragraph_records
        .iter()
        .filter_map(|r| r.cache_key.as_ref())
        .map(|k| k.paragraph_inputs_for_test().3)
        .collect();
    (fill, inks)
}

fn check(
    offenders: &mut Vec<String>,
    what: &str,
    (fill, inks): (Option<Color>, Vec<u32>),
    want_fill: Color,
    want_ink: Color,
) {
    if fill != Some(want_fill) {
        offenders.push(format!("{what}: fill {fill:?}, want {want_fill:?}"));
    }
    if !inks.contains(&rgba(want_ink)) {
        offenders.push(format!(
            "{what}: label inks {inks:08X?}, want {:08X}",
            rgba(want_ink)
        ));
    }
}

/// A Badge's `.color(..)` is its glyph ink; the fill stays the severity's —
/// whichever order `.severity(..)` and `.color(..)` are called in.
#[test]
fn a_badge_color_is_its_glyph_ink_in_either_order() {
    on_main(|| {
        let theme = Theme::light();
        let mut offenders = Vec::new();
        check(
            &mut offenders,
            "Badge::count(5).color(MARK)",
            paint(&theme, &Badge::count(5u32).color(MARK)),
            defaults::badge_fill(&theme),
            MARK,
        );
        // The Warning severity's default fill is the `warning` role.
        let warning = theme.warning;
        check(
            &mut offenders,
            ".severity(Warning).color(MARK)",
            paint(
                &theme,
                &Badge::count(5u32).severity(Severity::Warning).color(MARK),
            ),
            warning,
            MARK,
        );
        check(
            &mut offenders,
            ".color(MARK).severity(Warning)",
            paint(
                &theme,
                &Badge::count(5u32).color(MARK).severity(Severity::Warning),
            ),
            warning,
            MARK,
        );
        assert!(
            offenders.is_empty(),
            "`.color` is INK on a Badge (the fill is `.background`, the severity \
             only a default):\n  {}",
            offenders.join("\n  ")
        );
    });
}

/// A Chip's `.color(..)` is its label ink; the fill stays the stock neutral.
#[test]
fn a_chip_color_is_its_label_ink() {
    on_main(|| {
        let theme = Theme::light();
        let mut offenders = Vec::new();
        check(
            &mut offenders,
            "chip(\"NEW\").color(MARK)",
            paint(&theme, &chip("NEW").color(MARK)),
            defaults::neutral_fill(&theme),
            MARK,
        );
        assert!(
            offenders.is_empty(),
            "`.color` is INK on a Chip (the fill is `.background`):\n  {}",
            offenders.join("\n  ")
        );
    });
}
