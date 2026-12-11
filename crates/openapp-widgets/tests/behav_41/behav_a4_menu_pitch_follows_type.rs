//! **CARD A4 — the menu row BAND follows the resolved type, and every menu
//! geometry path agrees on it.**
//!
//! Before A4 the row PITCH was a frozen `24.0` literal (`MENU_ITEM_ROW_HEIGHT`)
//! while the row's TEXT already scaled with the cascaded
//! `ComputedStyle::font_size` (the sibling `behav_menu_family_type_and_chrome_ssot`
//! pins the text half). So a themed body face — a `Theme::font_size_body` of
//! `16`, or any `with_theme`/cascade scale — grew the label INSIDE a fixed
//! `24px` band and the ink overflowed. `menu_chrome.rs` documented exactly this.
//!
//! A4 gives the layout pass read access to the resolved cascade (the new
//! `Widget::layout_style_resolved`) so the pitch can DERIVE from the resolved
//! row type plus a fixed vertical padding — today's default row type (`13`)
//! plus that padding is still exactly `24.0`, so nothing moves at the default
//! cascade, but a scaled cascade grows the band in lockstep with the ink.
//!
//! Card `w3-24` replaced the fixed padding with the density: the pitch is the
//! resolved row type × the theme's density (`openapp_style::defaults::row_pitch`;
//! Small 13 → 23 at regular).
//!
//! # Assertion discipline
//!
//! Relationships + the ONE absolute the card sanctions (the default pitch is
//! exactly the rule's stock Small row — was `24.0`), never a scaled literal. The "no overlap" arm compares the
//! LAID band against the PAINTED label height at the SAME cascade — the
//! invariant, not a pixel. The "no drift" arm proves the cascade-less geometry
//! paths (the public `row_anchor_rect`, the pointer hit-test) report the SAME
//! pitch the last paint laid, so a themed menu cannot hit-test one band while
//! painting another.

#![forbid(unsafe_code)]

use crate::common::{on_main, MockPainter, PaintCall};

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Painter;
use openapp_platform_services::MenuItem;
use openapp_style::Theme;
use openapp_widget::{WidgetArena, WidgetId};
use openapp_widgets::Menu;

/// `MENU_PANEL_INSET_Y` — the panel's symmetric vertical content inset (chrome,
/// `pub(crate)` in `menu_chrome`; restated here as the documented value the
/// panel reserves above the first row and below the last).
const INSET_Y: f32 = 4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;
/// The default menu row pitch — the default cascade must reproduce the rule
/// exactly.
/// The stock Small row (the Small row type × the density).
fn default_row_pitch() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

fn cascade_with_font(size: f32) -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&Theme::light()).inherited(|cs| cs.font_size = size)
}

/// Measure a detached `Menu` leaf against an explicit cascade (the channel a
/// `with_theme` scope / a themed body face rides) through its size door — the
/// closure the connected solve calls, which also stamps the panel inset the
/// paint walk reads. Heat 3 / U5-1 b2: was `Renderable::layout` on a
/// hand-built `LayoutCtx`; `max` was never below the menu (no clamp to keep).
fn lay_menu(menu: &Menu, cascade: &openapp_widgets_testkit::PaintFixture, max: Size) -> Size {
    let ctx = openapp_widget::MeasureCtx::new(
        cascade.computed_style(),
        openapp_geo::LayoutDirection::Ltr,
        1.0,
    );
    let measure =
        openapp_widget::Widget::measure_context(menu, &ctx).expect("Menu declares a measure door");
    let size = measure(openapp_widget::MeasureInput::new(None, None)).size;
    assert!(
        size.width <= max.width && size.height <= max.height,
        "fixture: the menu fits {max:?}"
    );
    size
}

/// Paint a detached `Menu` under an explicit cascade (records the resolved row
/// type the cascade-less geometry paths read back).
fn paint_menu(
    menu: &Menu,
    bounds: Rect,
    cascade: openapp_widgets_testkit::PaintFixture,
) -> MockPainter {
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx =
            cascade
                .clone()
                .scale_factor(1.0)
                .context(&mut painter as &mut dyn Painter, id, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, menu, bounds);
    }
    painter
}

/// The tallest `draw_paragraph` intrinsic height — the row's painted label
/// extent at the cascade it was painted under.
fn tallest_label(mock: &MockPainter) -> f32 {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.height),
            _ => None,
        })
        .fold(0.0_f32, f32::max)
}

/// A generous box so neither the row count nor a wrap clamps the laid height.
fn big() -> Size {
    Size {
        width: 400.0,
        height: 2000.0,
    }
}

/// **The default cascade reproduces the stock Small row, exactly** (the row
/// type × the density).
#[test]
fn menu_row_pitch_at_the_default_cascade_is_the_small_row_times_the_density() {
    on_main(|| {
        let menu = Menu::new(vec![
            MenuItem::item("first", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_menu_pitch_follows_type.rs:117", openapp_signals::Event::new()),
            MenuItem::item("second", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_menu_pitch_follows_type.rs:118", openapp_signals::Event::new()),
        ]);
        let laid = lay_menu(
            &menu,
            &openapp_widgets_testkit::PaintFixture::new(&Theme::light()),
            big(),
        );
        // Two label rows + the symmetric panel inset.
        let pitch = (laid.height - 2.0 * INSET_Y) / 2.0;
        assert_eq!(
            pitch,
            default_row_pitch(),
            "the default menu row pitch must be exactly the stock Small row {} \
             (laid height {}, inset {INSET_Y})",
            default_row_pitch(),
            laid.height
        );
    });
}

/// **A scaled cascade grows the band — and the band never falls short of its
/// own label.**
///
/// RED before A4: the pitch is the frozen `24.0` literal, so the two laid
/// heights are equal (the relationship fails) AND the `28`-face label overflows
/// the `24px` band (the no-overlap arm fails).
#[test]
fn menu_row_pitch_follows_type_and_never_overlaps_the_label() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_menu_pitch_follows_type.rs:142", openapp_signals::Event::new())]);
        let small = lay_menu(&menu, &cascade_with_font(14.0), big());
        let large = lay_menu(&menu, &cascade_with_font(28.0), big());

        assert!(
            large.height > small.height,
            "the row band must follow the resolved type size: a doubled cascade \
             font left the laid height unchanged ({} vs {})",
            small.height,
            large.height
        );

        // No overlap: the laid band (one row, minus the panel inset) must be at
        // least as tall as the label the SAME cascade paints into it.
        let band = large.height - 2.0 * INSET_Y;
        let label = tallest_label(&paint_menu(
            &menu,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 240.0,
                    height: large.height,
                },
            },
            cascade_with_font(28.0),
        ));
        assert!(label > 0.0, "the fixture must paint a label");
        assert!(
            band >= label,
            "the row band ({band}) must not be shorter than the label it houses \
             ({label}) — the ink would overflow the band"
        );
    });
}

/// **Every menu geometry path agrees on the scaled pitch (no drift).**
///
/// The public `row_anchor_rect` and the pointer hit-test resolve their pitch
/// WITHOUT a cascade in hand (the anchor's signature is pinned; the event ctx
/// carries no cascade). They read the row type the last paint recorded, so a
/// menu painted at a themed face reports the SAME per-row height the layout
/// laid. RED before A4: the anchor reports the frozen `24.0` while the layout
/// (post-fix) scales — the two disagree.
#[test]
fn row_anchor_and_layout_agree_on_the_scaled_pitch() {
    on_main(|| {
        let mut menu = Menu::new(vec![
            MenuItem::item("first", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_menu_pitch_follows_type.rs:189", openapp_signals::Event::new()),
            MenuItem::item("second", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_menu_pitch_follows_type.rs:190", openapp_signals::Event::new()),
        ]);
        // Lay + paint at the SAME themed cascade.
        let cascade = cascade_with_font(28.0);
        let laid = lay_menu(&menu, &cascade, big());
        let panel = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 240.0,
                height: laid.height,
            },
        };
        // b46801d00 moved the panel bounds onto the runtime-published
        // `layout_bounds` signal (paint no longer stamps them), and
        // `row_anchor_rect` returns None for an unbound menu by design
        // (menu_widget.rs:978). Bind geometry the sanctioned way so the anchor
        // has a window-local band; the paint below re-stamps `row_type` from the
        // themed (font-28) cascade so the reported pitch follows the layout.
        let _bounds_source = crate::common::prepare_widget_geometry(&mut menu, panel);
        let _ = paint_menu(&menu, panel, cascade);

        let laid_pitch = (laid.height - 2.0 * INSET_Y) / 2.0;
        let r0 = menu.row_anchor_rect(0).expect("painted menu has an anchor");
        let r1 = menu.row_anchor_rect(1).expect("painted menu has an anchor");
        assert_eq!(
            r0.size.height, laid_pitch,
            "the public row anchor must report the SAME pitch the layout laid at \
             the themed cascade (anchor {} vs laid {laid_pitch})",
            r0.size.height
        );
        assert_eq!(
            r1.size.height, laid_pitch,
            "every row anchor must track the painted cascade, not a frozen literal"
        );
    });
}
