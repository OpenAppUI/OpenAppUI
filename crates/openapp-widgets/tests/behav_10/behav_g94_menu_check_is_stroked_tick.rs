//! G94 — a menu check is canonical artwork, never a font-dependent text glyph.
//! w4-05 preserves the historical test names while replacing stroke internals
//! with exact Check raster, count, center, size and resolved-ink assertions.
//! Resting, disabled and selected rows retain their own semantic ink sources.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};

use crate::glyph_capture::GlyphCapture;
use openapp_platform_services::MenuItem;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::Menu;

#[allow(unused_imports)]
use crate::common;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

fn prime_prefs() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    let _ = openapp_style::AccessibilityPreferences::signal();
}

// ─── Menu / bounds fixtures ────────────────────────────────────────────

const MENU_W: f32 = 200.0;
const MENU_H: f32 = 30.0;
const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: MENU_W,
        height: MENU_H,
    },
};

/// A theme whose foreground is `fg` over an opaque known backdrop (the
/// default app theme's white `surface`).
fn theme_with_fg(fg: Color) -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()).inherited(|style| {
        *style = openapp_style::cascade_inherited(
            style,
            &openapp_style::Style::default().with_color(fg),
        );
    })
}

fn seeded_arena() -> (impl std::ops::Deref<Target = WidgetArena>, WidgetId) {
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, 0); // seed sidecar entry
    (arena, widget_id)
}

// ─── op-shape recording painter ────────────────────────────────────────

fn assert_check(rec: &GlyphCapture, ink: Color) {
    // The menu check is a stroked two-segment tick; keep exact ink, size,
    // gutter and single-mark checks.
    assert_eq!(rec.paragraph_calls().count(), 1, "only the label is text");
    assert!(rec.images.is_empty(), "a tick must not also emit an image");
    let ticks: Vec<_> = rec
        .calls
        .iter()
        .filter_map(|op| match op {
            common::PaintCall::StrokePath {
                path,
                paint,
                stroke,
            } => Some((path, paint, stroke)),
            _ => None,
        })
        .collect();
    assert_eq!(ticks.len(), 1, "checked row emits exactly one stroked tick");
    let (path, paint, stroke) = ticks[0];
    assert!(
        matches!(paint, Paint::Solid(color) if *color == ink),
        "tick follows resolved row ink"
    );
    assert_eq!(stroke.cap, openapp_paint::StrokeCap::Round);
    assert_eq!(stroke.join, openapp_paint::StrokeJoin::Round);
    assert_eq!(stroke.width, 1.1);
    let mark = path.bounds().expect("nonempty tick geometry");
    let font = openapp_style::Theme::light().type_scale.small;
    let expected = [
        font * 0.72,
        font * 0.52,
        openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH + 12.0 + 7.0,
        4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH + 12.0,
    ];
    for (actual, expected) in [
        mark.size.width,
        mark.size.height,
        mark.origin.x + mark.size.width * 0.5,
        mark.origin.y + mark.size.height * 0.5,
    ]
    .into_iter()
    .zip(expected)
    {
        assert!(
            (actual - expected).abs() < 0.0001,
            "tick size/center: {actual} != {expected}"
        );
    }
}

/// Build a one-row menu whose sole row is a checked `Action`, optionally
/// disabled, optionally highlighted, and record its op stream under `fg`.
fn record_ops(
    fg: Color,
    disabled: bool,
    highlighted: bool,
    highlighted_ink: Option<Color>,
) -> GlyphCapture {
    let mut painter = GlyphCapture::new();
    let theme = theme_with_fg(fg);
    let (arena, widget_id) = seeded_arena();

    let mut row = MenuItem::item("Show Ruler", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_g94_menu_check_is_stroked_tick.rs:101", openapp_signals::Event::new()).checked(Signal::new(true));
    if disabled {
        row = row.enabled_when(Signal::new(false));
    }
    let mut menu = Menu::new(vec![row]);
    if let Some(ink) = highlighted_ink {
        // styleable-adoption family 4 RE-POINT: the highlighted row is the
        // menu's `selected` slot (it retired `row_highlighted_style`).
        menu = openapp_style::Styleable::selected_style(
            menu,
            openapp_style::Style::default().with_color(ink),
        );
    }
    if highlighted {
        menu.set_highlighted_for_test(Some(0));
    }
    {
        let mut ctx = theme
            .clone()
            .scale_factor(1.0)
            .context(&mut painter, widget_id, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, &menu, BOUNDS);
    }
    painter
}

// SEAM-TEST-TAXONOMY: cell=G94×Menu; kind=ship-gate; mechanism=one nonempty stroked tick plus one label, with exact gutter geometry; no text or duplicate image tick.
#[test]
fn menu_check_paints_as_stroked_path_not_text_run() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            let ink = Color::rgb(0, 0, 0);
            assert_check(&record_ops(ink, false, false, None), ink);
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=G94×Menu; kind=ship-gate; mechanism=actual tick path tracks resting, disabled-alpha and selected row ink; fixed ink or missing path fails.
#[test]
fn menu_check_ink_tracks_the_row_ink() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            for ink in [Color::rgb(0, 0, 0), Color::rgb(0x1E, 0x64, 0xC8)] {
                assert_check(&record_ops(ink, false, false, None), ink);
            }
            let resting = Color::rgb(0x20, 0x24, 0x2A);
            let dim = openapp_paint::with_opacity(
                resting,
                openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light()),
            );
            assert!(
                dim.a() < resting.a(),
                "disabled fixture must actually dim the ink"
            );
            let disabled = record_ops(resting, true, false, None);
            assert_check(&disabled, dim);
            let selected = Color::rgb(0xF0, 0x10, 0x80);
            let highlighted = record_ops(resting, false, true, Some(selected));
            assert_check(&highlighted, selected);
            assert_ne!(
                dim, selected,
                "disabled resting ink and selected ink must be distinguishable"
            );
        });
    });
}
