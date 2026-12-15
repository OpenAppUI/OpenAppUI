//! **CARD B6 — the PARTS axis on the menu family (all three KINDS).**
//!
//! The menu is the card's co-flagship: it exercises SURFACE (`panel_style`),
//! INK SURFACE (`row_style` / `row_highlighted_style`) and HAIRLINE
//! (`separator_style`) on ONE widget. Most witnesses drive a direct-drive
//! `Menu` (constructed, NOT arena-inserted, so `Menu::paint` runs its detached
//! row/separator fallback) through a `MockPainter`; the `mounted_arena_*`
//! witnesses at the bottom instead drain the `Menu` into a real `Runtime`
//! arena (minting the `MenuRow` children the way a live `Popup<Menu>` open
//! does) and paint the WHOLE tree, proving the row/separator overrides reach
//! the MOUNTED production paint path (`MenuRow::paint`), not only the detached
//! fallback — the reachability the card requires be witnessed "through the
//! arena" in THIS card. They pin:
//!
//! * **panel isolation** — `panel_style.background` moves the panel surface fill
//!   and leaves the separator hairline untouched.
//! * **separator isolation** — `separator_style.color` moves the hairline ink
//!   and leaves the panel fill untouched; `separator_style.thickness` moves the
//!   hairline's height.
//! * **row background** — `row_style.background` adds an opt-in resting row fill
//!   (none by default), witnessing the INK SURFACE box half.
//! * **identity** — an all-unset override on every part paints a byte-identical
//!   op stream (the token default is the base).
//!
//! App-facing `Popup<Menu>` CONSTRUCTION (letting app code reach these
//! builders) is GAPS G84 (card B7); the paint wiring — detached AND arena — is
//! live now, witnessed here.
//!
//! AP#18: reverting the `resolve_with` threading in `Menu::paint` /
//! `MenuRow::paint` / `menu_chrome` (so paint ignores the overrides) collapses
//! every isolation + background witness — detached AND `mounted_arena_*` — to
//! RED: the overridden op stream equals the base.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, PaintCall};

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::MenuItem;
use openapp_signals::SignalScope;
use openapp_style::Styleable as _;
use openapp_widget::Styled as _;
use openapp_widget::{HairlineStyle, InkSurfaceStyle, Runtime};
use openapp_widgets::Menu;

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

const RED: Color = Color::rgba(0xFF, 0x00, 0x00, 0xFF);
const GREEN: Color = Color::rgba(0x00, 0xC0, 0x00, 0xFF);
const BLUE: Color = Color::rgba(0x00, 0x00, 0xFF, 0xFF);

fn menu() -> Menu {
    Menu::new(vec![
        MenuItem::item(
            "A",
            None,
            "u48.fixture.crates.openapp-widgets.tests.p4_1.b6_menu_parts_axis.rs:68",
            openapp_signals::Event::new(),
        ),
        MenuItem::separator(),
        MenuItem::item(
            "B",
            None,
            "u48.fixture.crates.openapp-widgets.tests.p4_1.b6_menu_parts_axis.rs:70",
            openapp_signals::Event::new(),
        ),
    ])
}

/// All solid fills (FillRect + FillRrect) as `(width, height, color)`.
fn solid_fills(mock: &MockPainter) -> Vec<(f32, f32, Color)> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
                paint_solid_color(paint).map(|col| (rect.size.width, rect.size.height, col))
            }
            _ => None,
        })
        .collect()
}

/// The panel surface fill = the tallest solid fill (it covers the whole panel).
fn panel_fill_color(mock: &MockPainter) -> Color {
    solid_fills(mock)
        .into_iter()
        .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .expect("a menu must paint a panel fill")
        .2
}

/// The separator hairline = the thinnest solid fill (height ≤ 4 by convention).
fn separator_fill(mock: &MockPainter) -> (f32, Color) {
    solid_fills(mock)
        .into_iter()
        .filter(|(_, h, _)| *h <= 4.0)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
        .map(|(_, h, c)| (h, c))
        .expect("a menu with a separator must paint a thin hairline fill")
}

#[test]
fn panel_override_moves_panel_not_separator() {
    on_main(|| {
        let base = paint_into_mock(&menu(), BOUNDS);
        let styled = paint_into_mock(
            // styleable-adoption family 4 RE-POINT: the panel is the menu's
            // base slot (it retired `panel_style`).
            &menu().background(Paint::Solid(RED)),
            BOUNDS,
        );
        assert_ne!(
            panel_fill_color(&base),
            panel_fill_color(&styled),
            "the base slot's background must change the panel fill",
        );
        assert_eq!(
            panel_fill_color(&styled),
            RED,
            "the panel fill must be the override color",
        );
        assert_eq!(
            separator_fill(&base),
            separator_fill(&styled),
            "panel override must NOT touch the separator hairline",
        );
    });
}

#[test]
fn separator_override_moves_separator_not_panel() {
    on_main(|| {
        let base = paint_into_mock(&menu(), BOUNDS);
        let styled = paint_into_mock(
            &menu().separator_style(HairlineStyle::new().color(GREEN).thickness(3.0)),
            BOUNDS,
        );
        let (base_h, base_c) = separator_fill(&base);
        let (styled_h, styled_c) = separator_fill(&styled);
        assert_ne!(
            base_c, styled_c,
            "separator_style.color must change the ink"
        );
        assert_eq!(styled_c, GREEN, "the hairline must be the override color");
        assert_eq!(base_h, 1.0, "the default hairline is 1px thick");
        assert_eq!(
            styled_h, 3.0,
            "separator_style.thickness must set the height"
        );
        assert_eq!(
            panel_fill_color(&base),
            panel_fill_color(&styled),
            "separator override must NOT touch the panel fill",
        );
    });
}

#[test]
fn row_background_override_adds_resting_fill() {
    on_main(|| {
        let base = paint_into_mock(&menu(), BOUNDS);
        let styled = paint_into_mock(
            &menu().row_style(InkSurfaceStyle::new().background(Paint::Solid(BLUE))),
            BOUNDS,
        );
        let base_blue = solid_fills(&base).iter().any(|(_, _, c)| *c == BLUE);
        let styled_blue = solid_fills(&styled)
            .iter()
            .filter(|(_, _, c)| *c == BLUE)
            .count();
        assert!(!base_blue, "the default menu paints NO resting row fill");
        assert!(
            styled_blue >= 1,
            "row_style.background must add an opt-in resting row fill (got {styled_blue})",
        );
    });
}

#[test]
fn identity_override_equals_default() {
    on_main(|| {
        let base = paint_into_mock(&menu(), BOUNDS);
        let identity = paint_into_mock(
            // RE-POINT (family 4): the panel / highlighted row are the base /
            // `selected` slots; an empty declaration is their identity.
            &menu()
                .style(openapp_style::Style::default())
                .row_style(InkSurfaceStyle::new())
                .selected_style(openapp_style::Style::default())
                .separator_style(HairlineStyle::new()),
            BOUNDS,
        );
        assert_eq!(
            format!("{:?}", base.calls),
            format!("{:?}", identity.calls),
            "an all-unset override on every menu part must paint a byte-identical op stream",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// mounted_arena_* — the override reaches the MOUNTED production paint path.
//
// A live menu opens as a `Popup<Menu>` drained into the runtime arena, which
// mints one `MenuRow` arena child per item (`Widget::register_children`) and
// paints them via `MenuRow::paint` under `paint_subtree`. These witnesses drive
// exactly that path (no downcast, no arena poking — a real mount + a real full
// paint) and prove `Menu::separator_style` / `row_style` reach the mounted row,
// closing the "dead until B7" gap. B7/G84 only adds the app-facing
// `Popup<Menu>` construction; the paint wiring is live here.
// ─────────────────────────────────────────────────────────────────────────

const SURFACE: Size = Size {
    width: 200.0,
    height: 300.0,
};

/// Drain `menu` into a real `Runtime` arena (minting the `MenuRow` children),
/// then tick + layout + paint the whole tree into a `MockPainter`. The returned
/// calls therefore include the panel (from `Menu::paint`) AND every row +
/// separator (from `MenuRow::paint`), the live open-a-menu paint path.
fn mount_and_paint(win: u64, build: impl FnOnce() -> Menu) -> MockPainter {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
    let menu = runtime.scope_run(build);
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(menu));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
    painter
}

#[test]
fn mounted_arena_separator_override_reaches_the_row() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            let base = mount_and_paint(0xB6_01, menu);
            let styled = mount_and_paint(0xB6_02, || {
                menu().separator_style(HairlineStyle::new().color(GREEN).thickness(3.0))
            });
            // The separator hairline is painted by `MenuRow::paint` (the mounted
            // path), NOT by `Menu::paint` (which early-returns once rows exist).
            let base_has_green = solid_fills(&base).iter().any(|(_, _, c)| *c == GREEN);
            let styled_green: Vec<_> = solid_fills(&styled)
                .into_iter()
                .filter(|(_, _, c)| *c == GREEN)
                .collect();
            assert!(
                !base_has_green,
                "the default mounted menu paints no green separator",
            );
            assert!(
                !styled_green.is_empty(),
                "separator_style must reach the MOUNTED MenuRow separator paint \
                 (green hairline); got fills {:?}",
                solid_fills(&styled),
            );
            // The override thickness reaches the mounted row too (a hairline is
            // thin — height ≤ 4 — and 3px, not the 1px default).
            assert!(
                styled_green.iter().any(|(_, h, _)| (*h - 3.0).abs() < 0.5),
                "separator_style.thickness must set the mounted hairline height to 3px; \
                 got {styled_green:?}",
            );
        });
    });
}

#[test]
fn mounted_arena_row_background_reaches_the_row() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            let base = mount_and_paint(0xB6_03, menu);
            let styled = mount_and_paint(0xB6_04, || {
                menu().row_style(InkSurfaceStyle::new().background(Paint::Solid(BLUE)))
            });
            let base_blue = solid_fills(&base).iter().any(|(_, _, c)| *c == BLUE);
            let styled_blue = solid_fills(&styled)
                .iter()
                .filter(|(_, _, c)| *c == BLUE)
                .count();
            assert!(
                !base_blue,
                "the default mounted menu paints NO resting row fill",
            );
            assert!(
                styled_blue >= 1,
                "row_style.background must add a resting fill on the MOUNTED rows \
                 (got {styled_blue})",
            );
        });
    });
}

#[test]
fn mounted_arena_identity_equals_default() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            let base = mount_and_paint(0xB6_05, menu);
            let identity = mount_and_paint(0xB6_06, || {
                menu()
                    .style(openapp_style::Style::default())
                    .row_style(InkSurfaceStyle::new())
                    .selected_style(openapp_style::Style::default())
                    .separator_style(HairlineStyle::new())
            });
            assert_eq!(
                format!("{:?}", base.calls),
                format!("{:?}", identity.calls),
                "an all-unset override on every part must paint a byte-identical \
                 op stream through the MOUNTED arena path (the token default is \
                 the base) — pixel preservation for an un-styled menu",
            );
        });
    });
}
