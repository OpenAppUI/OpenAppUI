//! Seam #5 — Theme → Widget construction (boundary test).
//!
//! **Producer:** `button_theme_light()` / `text_field_theme_light()`
//! constructors in `openapp-style::theme`.
//! **Consumer:** `Button::new` / `text_field` widget constructors in
//! `openapp-widgets` (post-SA30 / post-SA31 default-theme application).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test asserts the widget's RESOLVED-AT-PAINT-TIME background carries
//! the theme's base background paint.
//!
//! Strategy: the widgets' Style fields are private; instead, we paint
//! the freshly-constructed widget into a [`MockPainter`] and inspect
//! the recorded `fill_rrect` background paint. Pre-SA30 the paint was
//! `Paint::TRANSPARENT` (invisible buttons) — the regression target.
//! Post-SA30 the paint is the Apple-system-blue solid fill from
//! `button_theme_light().base.background`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Painter};
use openapp_signals::SignalScope;
use openapp_style::Style;

// CARD B1 — the sub-theme ctors are gone; a widget's default `base` Style is the
// token-driven default pack (`openapp_style::defaults`). These reconstruct the
// exact `base` Style the retired `button_theme_light()` / `text_field_theme_light()`
// carried, so the seam assertions below are unchanged in intent.
struct BasePack {
    base: Style,
}
fn button_theme_light() -> BasePack {
    BasePack {
        base: openapp_style::defaults::button_slots(
            &openapp_style::Theme::light(),
            openapp_style::ButtonVariantKind::Primary,
        )
        .base
        .expect("base"),
    }
}
fn text_field_theme_light() -> BasePack {
    BasePack {
        base: openapp_style::defaults::text_field_slots(&openapp_style::Theme::light())
            .base
            .expect("base"),
    }
}
use openapp_text::EditHistory;
use openapp_widget::WidgetArena;
use openapp_widgets::{button, text_field};

// ── Singleton worker ──────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

/// SEAM #5a — `Button::new` / `button()` applies `button_theme_light()`
/// at construction.
///
/// Pre-SA30: every Button's base background was `Paint::TRANSPARENT` →
/// invisible buttons (the user-side reproduction was: "I see the click
/// area but no button"). SA30 made `Button::new` apply
/// `button_theme_light().base` as the default. This test enforces the
/// contract: the first `fill_rrect` recorded by the spy painter must
/// carry the Apple-system-blue solid color.
#[test]
fn seam_button_theme_default_applies_at_construction() {
    on_main(|| {
        // P3.7b: Button paint reads `AccessibilityPreferences::signal().get()`
        // via M1; reset the cached signal handle so this test's
        // SignalScope holds a fresh slot (otherwise a prior test's
        // scope-drop would have freed the underlying slot).
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            // Producer: theme.
            let theme = button_theme_light();
            let expected_bg_color = match theme
                .base
                .background
                .as_ref()
                .map(|b| b.resolve(&openapp_style::Theme::light()))
            {
                Some(openapp_paint::Paint::Solid(c)) => c,
                _ => panic!(
                    "button_theme_light().base.background must be a \
                     Paint::Solid (the Apple-system-blue rgb(0x00, 0x7A, \
                     0xFF)) for this seam test to interpret. Got {:?}",
                    theme.base.background
                ),
            };

            // Consumer: button construction.
            let widget = button("Increment");

            // Drive paint into spy.
            let mut spy = MockPainter::default();
            let computed = openapp_style::Theme::light();
            // P3.7b: free-standing paint — fresh arena+id; arena bits 0
            // so the default-state cascade applies (no pseudo-state
            // overlays).
            let arena = WidgetArena::new();
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            {
                let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                    &mut spy as &mut dyn Painter,
                    &computed,
                    1.0,
                    widget_id,
                    &arena,
                );
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 200.0,
                        height: 60.0,
                    },
                };
                let _geometry_owner =
                    prepared_body_fixture::paint(&widget, &mut ctx, bounds, bounds.size);
            }

            // Observable: the FIRST rect-fill the spy recorded is the
            // button background (Button::paint draws fill_rrect first).
            let fills: Vec<(
                openapp_geo::space::Rect<openapp_geo::space::Committed>,
                Color,
            )> = spy
                .rect_fill_calls()
                .filter_map(|(r, p)| paint_solid_color(p).map(|c| (r, c)))
                .collect();
            assert!(
                !fills.is_empty(),
                "Theme→Button seam: button paint must produce at least one \
                 solid rect/rrect fill (the background). SA30 regression \
                 target: pre-SA30 the background was Paint::TRANSPARENT."
            );
            let (_first_rect, first_color) = fills[0];

            // The button paint folds opacity into the background alpha
            // (`paint_with_opacity`). Default state has no hover/active/
            // disabled, so opacity is 1.0 and the resolved color is the
            // theme color verbatim.
            assert_eq!(
                first_color, expected_bg_color,
                "Theme→Button seam: Button::new must paint with \
                 button_theme_light().base background = {:?}. Got = {:?}. \
                 SA30 regression target — pre-SA30 the default was \
                 Paint::TRANSPARENT (invisible button).",
                expected_bg_color, first_color
            );
        });
    })
}

/// SEAM #5b — `text_field` applies `text_field_theme_light()` at
/// construction.
///
/// Pre-SA31: TextField's base background was `Paint::TRANSPARENT` →
/// invisible text fields. SA31 made `text_field` apply
/// `text_field_theme_light().base` as the default. This test enforces
/// the contract.
#[test]
fn seam_text_field_theme_default_applies_at_construction() {
    on_main(|| {
        // P3.7b: TextField paint reads `AccessibilityPreferences::signal().get()`
        // via M1; reset cached signal handle (same rationale as the
        // sibling button test above).
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let scope = SignalScope::new();
        scope.run(|| {
            let theme = text_field_theme_light();
            let expected_bg_color = match theme
                .base
                .background
                .as_ref()
                .map(|b| b.resolve(&openapp_style::Theme::light()))
            {
                Some(openapp_paint::Paint::Solid(c)) => c,
                _ => panic!(
                    "text_field_theme_light().base.background must be a \
                     Paint::Solid (white rgb(0xFF, 0xFF, 0xFF)) for this \
                     seam test to interpret. Got {:?}",
                    theme.base.background
                ),
            };

            let model = EditHistory::new(openapp_text::GapBuffer::from("hello"));
            let widget = text_field(model).build();

            let mut spy = MockPainter::default();
            let computed = openapp_style::Theme::light();
            // P3.7b: free-standing paint — fresh arena+id; arena bits 0
            // so the default-state cascade applies (no pseudo-state
            // overlays).
            let arena = WidgetArena::new();
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            {
                let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                    &mut spy as &mut dyn Painter,
                    &computed,
                    1.0,
                    widget_id,
                    &arena,
                );
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: 220.0,
                        height: 30.0,
                    },
                };
                let _geometry_owner =
                    prepared_body_fixture::paint(&widget, &mut ctx, bounds, bounds.size);
            }

            let fills: Vec<(
                openapp_geo::space::Rect<openapp_geo::space::Committed>,
                Color,
            )> = spy
                .rect_fill_calls()
                .filter_map(|(r, p)| paint_solid_color(p).map(|c| (r, c)))
                .collect();
            assert!(
                !fills.is_empty(),
                "Theme→TextField seam: text_field paint must produce at \
                 least one solid rect/rrect fill (the background). \
                 SA31 regression target: pre-SA31 the background was \
                 Paint::TRANSPARENT."
            );
            let (_first_rect, first_color) = fills[0];

            assert_eq!(
                first_color, expected_bg_color,
                "Theme→TextField seam: text_field must paint with \
                 text_field_theme_light().base background = {:?}. \
                 Got = {:?}. SA31 regression target.",
                expected_bg_color, first_color
            );
        });
    })
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
