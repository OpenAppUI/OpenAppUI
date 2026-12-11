//! **Card G92 (GAPS G92) — LOOK framedump + trailing-band ink gate: a
//! side-opening command row paints the SAME trailing chevron a `Submenu` row
//! does, and a plain row paints none.**
//!
//! This is the pixel half of G92 and the framework-side mirror of the
//! consumer acceptance `menu_polish_shipgate.rs::the_table_row_shows_a_
//! submenu_indicator`, which measures trailing-band ink on the cascade row
//! against a real submenu row as the control. Here one detached `Menu`
//! stacks three rows —
//!
//!   row 0  `Submenu` "Page Size"            (the control — G66 chevron)
//!   row 1  side-opening `Command` "Table size"  (the subject — G92)
//!   row 2  plain `Command` "Image"          (the negative control)
//!
//! — rendered to a REAL Skia raster in BOTH the light and the dark cascade,
//! dumped as PNGs for human inspection (`OPENAPP_DUMP_DIR/framedump_g92_side_opening_chevron/g92_*.png`),
//! and gated: the side-opening row's trailing-band ink must match the
//! submenu row's (the arm cannot pass by the panel changing colour — the ink
//! is measured against the row's OWN empty middle as the background), while
//! the plain row's trailing band stays bare.
//!
//! # AP#18 revert
//!
//! Delete the side-opening `paint_submenu_chevron` calls in `menu_widget.rs`
//! → the side-opening row's trailing band drops to ~0 while the submenu
//! control keeps its chevron → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform_services::{register_action, ActionDef, MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_widget::WidgetArena;
use openapp_widgets::Menu;

use common::contrast_probe::surface_to_png_bytes;
use common::focus_ring::{read_rgba, Frame};

// ─── singleton main-thread worker (thread-affinity) ────────────────────

use openapp_widgets_testkit::on_main;

// ─── geometry (mirrors menu_widget.rs private constants) ───────────────

const MENU_W: f32 = 200.0;
const ROW_H: f32 = 24.0; // MENU_ITEM_ROW_HEIGHT (default font)
const INSET_Y: f32 = 4.0; // MENU_PANEL_INSET_Y
const N_ROWS: usize = 3;
const MENU_H: f32 = INSET_Y * 2.0 + ROW_H * N_ROWS as f32;

fn row_rect(idx: usize) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, INSET_Y + ROW_H * idx as f32),
        size: Size {
            width: MENU_W,
            height: ROW_H,
        },
    }
}

fn three_row_menu() -> Menu {
    Menu::new(vec![
        MenuItem::submenu(MenuDef::new(
            "Page Size",
            vec![MenuItem::item("Letter", None, "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_g92_side_opening_chevron.rs:81", openapp_signals::Event::new())],
        )),
        MenuItem::command("g92.table").side_opening(),
        MenuItem::command("g92.image"),
    ])
}

/// The fixture's cascade (its ink) and app theme (its `surface` role — the
/// menu panel fill and the canvas backdrop).
fn light_theme() -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&Theme::light()).inherited(|style| {
        *style = openapp_style::cascade_inherited(
            style,
            &openapp_style::Style::default().with_color(Color::rgb(0x20, 0x24, 0x2A)),
        );
    })
}
fn dark_theme() -> openapp_widgets_testkit::PaintFixture {
    let mut app = Theme::light();
    app.surface = Color::rgb(0x24, 0x26, 0x2B);
    openapp_widgets_testkit::PaintFixture::new(&app).inherited(|style| {
        *style = openapp_style::cascade_inherited(
            style,
            &openapp_style::Style::default().with_color(Color::rgb(0xEC, 0xEE, 0xF1)),
        );
    })
}

fn render(fixture: openapp_widgets_testkit::PaintFixture) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((MENU_W as i32, MENU_H as i32), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    let mut painter = build_test_painter(surface);
    // Opaque backdrop so alpha compositing is deterministic.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: MENU_W,
                height: MENU_H,
            },
        },
        &Paint::Solid(fixture.theme().surface),
    );
    let widget_id = WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, 0);
    {
        let mut ctx = fixture
            .clone()
            .scale_factor(1.0)
            .context(&mut painter, widget_id, &arena);
        openapp_widgets_testkit::paint_node(
            &mut ctx,
            &three_row_menu(),
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: MENU_W,
                    height: MENU_H,
                },
            },
        );
    }
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn px(f: &Frame, x: i32, y: i32) -> (u8, u8, u8) {
    let i = ((y * f.width + x) * 4) as usize;
    (f.rgba[i], f.rgba[i + 1], f.rgba[i + 2])
}

/// Trailing-band ink in `row` — pixels in the right-edge strip whose RGB
/// differs from the row's OWN empty middle (its resolved background,
/// sampled left of the trailing column) by more than `tol` on any channel.
/// Measuring against the per-row background is what makes the gate immune to
/// the panel changing colour (light vs dark): only the chevron reads as ink.
fn trailing_band_ink(f: &Frame, row: Rect, tol: u8) -> u32 {
    let (br, bg, bb) = px(
        f,
        (row.origin.x + row.size.width * 0.60) as i32,
        (row.origin.y + row.size.height / 2.0) as i32,
    );
    let x0 = (row.origin.x + row.size.width - 20.0) as i32;
    let x1 = (row.origin.x + row.size.width - 5.0) as i32;
    let y0 = (row.origin.y + 4.0) as i32;
    let y1 = (row.origin.y + row.size.height - 4.0) as i32;
    let mut n = 0u32;
    for y in y0.max(0)..y1.min(f.height) {
        for x in x0.max(0)..x1.min(f.width) {
            let (r, g, b) = px(f, x, y);
            if r.abs_diff(br) > tol || g.abs_diff(bg) > tol || b.abs_diff(bb) > tol {
                n += 1;
            }
        }
    }
    n
}

fn dump(surface: &mut skia_safe::Surface, name: &str) {
    let bytes = surface_to_png_bytes(surface);
    let dir = openapp_platform::headless::dump_dir("framedump_g92_side_opening_chevron");
    std::fs::create_dir_all(&dir).expect("create the dump dir");
    let path = dir.join(name);
    std::fs::write(&path, &bytes).expect("write framedump png");
    eprintln!("G92 framedump → {}", path.display());
}

fn run_scheme(theme: openapp_widgets_testkit::PaintFixture, name: &str) {
    let mut surface = render(theme);
    let f = read_rgba(&mut surface);
    dump(&mut surface, name);

    let submenu_ink = trailing_band_ink(&f, row_rect(0), 40);
    let side_ink = trailing_band_ink(&f, row_rect(1), 40);
    let plain_ink = trailing_band_ink(&f, row_rect(2), 40);

    assert!(
        submenu_ink > 8,
        "[{name}] the Submenu control row must paint its trailing chevron \
         ({submenu_ink} px of ink)"
    );
    assert!(
        side_ink > 8,
        "[{name}] the side-opening Command row must paint the SAME trailing \
         chevron a submenu row does — {side_ink} px of ink vs the Page Size \
         row's {submenu_ink}. (0 ⇒ the G92 side-opening paint arm never fired.)"
    );
    assert!(
        plain_ink < 4,
        "[{name}] a PLAIN command row must paint NO trailing indicator — got \
         {plain_ink} px of ink (submenu {submenu_ink}, side {side_ink})."
    );
}

// SEAM-TEST-TAXONOMY: cell=G92×Menu; kind=ship-gate(pixel); mechanism=trailing-band ink on a real Skia raster — a side-opening command row's trailing band matches the Submenu control's, a plain row's is bare, measured against each row's OWN background so a panel colour change cannot pass it. Light + dark. AP#18: delete the side-opening paint_submenu_chevron calls → side band ~0 → RED.
#[test]
fn side_opening_row_paints_the_submenu_chevron_light_and_dark() {
    on_main(|| {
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
            register_action(ActionDef::new("g92.image", "Image"));
            run_scheme(light_theme(), "g92_side_opening_light.png");
            run_scheme(dark_theme(), "g92_side_opening_dark.png");
        });
    });
}
