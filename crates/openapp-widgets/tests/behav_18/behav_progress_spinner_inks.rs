//! **The ProgressSpinner's inks are ROLES** (card `w3-03`, owner ruling
//! 2026-09-20).
//!
//! The stock ARC is `defaults::indicator(theme)` and the stock TRACK is
//! `defaults::track(indicator(theme), theme)`; neither follows the
//! inherited text ink. A host that embeds a spinner inside coloured
//! chrome passes its ink explicitly through `arc_style` — the loading
//! Button does, so a loading Primary button's arc is its label ink.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_style::{defaults, Style, Theme};
use openapp_widget::build_arena::detached_build;
use openapp_widget::Widget;
use openapp_widgets::{button, ProgressSpinner};
use openapp_widgets_testkit::{paint_prepared_fixture, PaintFixture};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The solid stroke colours a widget paints, in paint order.
fn strokes(
    widget: &dyn Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    fixture: &PaintFixture,
) -> Vec<Color> {
    let mut painter = MockPainter::new();
    paint_prepared_fixture((widget, bounds, fixture), &mut painter);
    painter
        .calls
        .iter()
        .filter_map(|call| match call {
            PaintCall::StrokePath {
                paint: Paint::Solid(c),
                ..
            } => Some(*c),
            _ => None,
        })
        .collect()
}

fn spinner_strokes(fixture: &PaintFixture) -> (Color, Color) {
    let spinner = detached_build(ProgressSpinner::new);
    let s = strokes(
        &spinner,
        openapp_geo::space::Rect::new(0.0, 0.0, 48.0, 48.0),
        fixture,
    );
    assert_eq!(
        s.len(),
        2,
        "precondition: the spinner strokes a track then a head arc ({s:?})"
    );
    (s[0], s[1])
}

#[test]
fn a_standalone_spinner_arc_and_track_read_the_derived_indicator() {
    on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            let (track, arc) = spinner_strokes(&PaintFixture::new(&theme));
            // The derived role keeps the stock-token vocabulary.
            assert_eq!(
                arc,
                defaults::indicator(&theme),
                "the stock arc is the derived indicator role"
            );
            assert_eq!(
                track,
                defaults::track(defaults::indicator(&theme), &theme),
                "Was: rule ink; the stock track is derived from its indicator"
            );
        }
    });
}

#[test]
fn a_parent_text_ink_does_not_recolour_the_spinner() {
    on_main(|| {
        let theme = Theme::light();
        let magenta = Color::rgba(0xE6, 0x19, 0xC8, 0xFF);
        let fixture = PaintFixture::new(&theme).inherited(|style| {
            *style = openapp_style::cascade_inherited(style, &Style::default().with_color(magenta));
        });
        let (track, arc) = spinner_strokes(&fixture);
        assert_eq!(
            arc,
            defaults::indicator(&theme),
            "a parent `.color(..)` never reaches the arc"
        );
        assert_eq!(
            track,
            defaults::track(defaults::indicator(&theme), &theme),
            "a parent `.color(..)` never reaches the track"
        );
    });
}

#[test]
fn a_theme_with_another_primary_recolours_the_arc() {
    on_main(|| {
        let mut theme = Theme::light();
        theme.primary = Color::rgba(0x1F, 0x7A, 0x3D, 0xFF);
        let (_, arc) = spinner_strokes(&PaintFixture::new(&theme));
        // A custom primary feeds the derived progress role.
        assert_eq!(
            arc,
            defaults::indicator(&theme),
            "the arc follows the theme-derived indicator"
        );
    });
}

/// Control / host contract: the loading Primary button passes its LABEL ink
/// through `arc_style`, so its arc is `on_primary`, not `primary` (which would
/// vanish on the primary fill) — and its track is the rule of the BUTTON's
/// ground (`defaults::rule_on`), not the page's rule (card `w3-03`).
#[test]
fn a_loading_primary_buttons_arc_is_its_label_ink() {
    on_main(|| {
        let theme = Theme::light();
        let loading = detached_build(|| button("OK").loading(true));
        let s = strokes(
            &loading,
            openapp_geo::space::Rect::new(0.0, 0.0, 120.0, 32.0),
            &PaintFixture::new(&theme),
        );
        let arc = *s.last().expect("the loading button strokes its spinner");
        assert_eq!(
            arc, theme.on_primary,
            "a loading Primary button's arc is its label ink"
        );
        let track = s[s.len() - 2];
        assert_eq!(
            track,
            defaults::rule_on(&theme, openapp_style::GroundRole::Primary).resolve(&theme),
            "a loading Primary button's track is the rule of its own ground"
        );
        assert_ne!(track, defaults::rule(&theme), "not the page's rule");
    });
}
