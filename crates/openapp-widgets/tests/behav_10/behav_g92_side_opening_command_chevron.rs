//! G92: side-opening Action and Command rows share the canonical submenu icon.
//! w4-05 preserves historical test names and the flag/count/ink contracts,
//! replacing retired path internals with actual canonical image bytes.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;

use crate::glyph_capture::GlyphCapture;
use openapp_platform_services::{register_action, ActionDef, MenuItem};
use openapp_signals::SignalScope;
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

/// Register the fixture's command id (idempotent last-write-wins) so a
/// `Command` row resolves to a real title rather than the ⟨id⟩ diagnostic.
fn register_fixture_command() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::commands::actions"])
            .expect("reset after fixture teardown")
    };
    register_action(ActionDef::new("g92.table", "Table size"));
}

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

// ─── op-shape recording painter (F4 idiom) ─────────────────────────────

fn assert_chevron(rec: &GlyphCapture, ink: Color) {
    assert_eq!(rec.filled_paths, 0, "no handwritten filled chevron");
    assert_eq!(
        rec.paragraph_calls().count(),
        1,
        "side-opening row paints exactly its label as text"
    );
    assert_eq!(
        rec.images.len(),
        1,
        "side-opening row requires exactly one canonical chevron"
    );
    assert!(
        !rec.calls
            .iter()
            .any(|op| matches!(op, common::PaintCall::StrokePath { .. })),
        "the retired hand-painted chevron must not accompany the image"
    );
    let side = openapp_style::Theme::light().type_scale.small * 1.25;
    rec.images[0].assert_canonical(openapp_icons::OpenIcon::ChevronRight, side, 1.0, ink);
    rec.images[0].assert_centered(
        openapp_geo::space::Point::new(
            MENU_W - openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH - 12.0 - 3.0,
            4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH + 24.0 * 0.5,
        ),
        side,
        1.0,
    );
}

/// Paint a one-row menu whose sole row is `item`, with foreground `fg`, and
/// return the recorded ops. A detached `Menu` paints through the inline
/// `paint_item` loop — the exact code the live registered `MenuRow` calls.
fn record_ops(item: MenuItem, fg: Color) -> GlyphCapture {
    let mut painter = GlyphCapture::new();
    let theme = theme_with_fg(fg);
    let (arena, widget_id) = seeded_arena();
    {
        let mut ctx = theme
            .clone()
            .scale_factor(1.0)
            .context(&mut painter, widget_id, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, &Menu::new(vec![item]), BOUNDS);
    }
    painter
}

// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=G92×Menu; kind=ship-gate; mechanism=side-opening Command paints one canonical chevron in the resolved ink and one label.
#[test]
fn side_opening_command_row_emits_a_chevron_path_op() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            register_fixture_command();
            let ink = Color::rgb(0, 0, 0);
            assert_chevron(
                &record_ops(MenuItem::command("g92.table").side_opening(), ink),
                ink,
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=G92×Menu; kind=ship-gate; mechanism=the same Command without the flag paints its label and no indicator image or handwritten path.
#[test]
fn plain_command_row_emits_no_chevron_path_op() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            register_fixture_command();
            let rec = record_ops(MenuItem::command("g92.table"), Color::rgb(0, 0, 0));
            assert_eq!(
                rec.filled_paths, 0,
                "plain Command must not paint a filled chevron"
            );
            assert!(
                rec.images.is_empty(),
                "plain Command must not paint a chevron image"
            );
            assert!(
                !rec.calls
                    .iter()
                    .any(|op| matches!(op, common::PaintCall::StrokePath { .. })),
                "plain Command must not paint a chevron path"
            );
            assert_eq!(
                rec.paragraph_calls().count(),
                1,
                "plain Command label must remain"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=G92×Menu; kind=ship-gate; mechanism=the Action flag reaches the same canonical indicator/count/ink/placement contract as Command and Submenu.
#[test]
fn side_opening_action_row_emits_a_chevron_path_op() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            let ink = Color::rgb(0, 0, 0);
            assert_chevron(&record_ops(MenuItem::item("Table size", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_g92_side_opening_command_chevron.rs:136", openapp_signals::Event::new()).side_opening(), ink), ink);
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=G92×Menu; kind=ship-gate; mechanism=canonical chevron image bytes track two distinct foreground inks; missing or fixed-tint art fails.
#[test]
fn side_opening_chevron_ink_tracks_the_row_foreground() {
    on_main(|| {
        prime_prefs();
        SignalScope::new().run(|| {
            register_fixture_command();
            for ink in [Color::rgb(0, 0, 0), Color::rgb(0x1E, 0x64, 0xC8)] {
                assert_chevron(
                    &record_ops(MenuItem::command("g92.table").side_opening(), ink),
                    ink,
                );
            }
        });
    });
}
