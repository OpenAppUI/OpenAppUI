//! G94 framedump and check-gutter pixel contract, re-pointed for w4-05.
//!
//! The landed stroked tick is pinned independently: the checked frame must
//! equal the same real unchecked Menu plus the fixed two-segment path in its
//! resolved ink, stock size and center, with at most three ink pixels per row.
//! Nonempty gutter ink and the wide-over-tall silhouette remain independent
//! sanity checks. Light/dark fixtures and G94 dump names are unchanged.
//!
//! Removing/replacing/recoloring/moving the mark or restoring a text check
//! breaks exact reference pixels; changing unrelated chrome or label pixels
//! between checked and unchecked frames also fails.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform_services::MenuItem;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::WidgetArena;
use openapp_widgets::Menu;

use common::contrast_probe::surface_to_png_bytes;
use common::focus_ring::{read_rgba, Frame};

// ─── singleton main-thread worker (thread-affinity) ────────────────────

use openapp_widgets_testkit::on_main;

// ─── geometry (mirrors menu_widget.rs private constants) ───────────────

const MENU_W: f32 = 200.0;
/// The stock Small row (the Small row type × the density).
fn row_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
const INSET_Y: f32 = 4.0; // MENU_PANEL_INSET_Y
fn menu_h() -> f32 {
    INSET_Y * 2.0 + row_h()
}

/// Stock gutter relative to the actual row's inner-panel origin. The row
/// itself includes the existing panel border inset; this span excludes labels.
const GUTTER_X0: f32 = 12.0;
const GUTTER_X1: f32 = 26.0;

fn row_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH,
            INSET_Y + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH,
        ),
        size: Size {
            width: MENU_W - 2.0 * openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH,
            height: row_h(),
        },
    }
}

fn fixture_menu(checked: bool) -> Menu {
    Menu::new(vec![MenuItem::item(
        "Align Left",
        None,
        "u48.fixture.crates.openapp-widgets.tests.misc_8.framedump_g94_check_stroked_tick.rs:71",
        openapp_signals::Event::new(),
    )
    .checked(Signal::new(checked))])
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

fn render(fixture: openapp_widgets_testkit::PaintFixture, checked: bool) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((MENU_W as i32, menu_h() as i32), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: MENU_W,
                height: menu_h(),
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
            &fixture_menu(checked),
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: MENU_W,
                    height: menu_h(),
                },
            },
        );
    }
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Compose the approved asset over a real unchecked frame. The painter
/// constructor preserves the supplied surface; the reference changes only
/// the mark and is independent of Menu's check-gutter draw implementation.
fn canonical_reference(fixture: &openapp_widgets_testkit::PaintFixture) -> skia_safe::Surface {
    // Keep exact whole-frame parity using the two-segment tick contract,
    // independently of Menu paint.
    let mut painter = build_test_painter(render(fixture.clone(), false));
    let row = row_rect();
    let font = fixture.theme().type_scale.small;
    let ink = fixture.computed_style().ink(fixture.theme());
    let cx = row.origin.x + (GUTTER_X0 + GUTTER_X1) * 0.5;
    // An odd pitch puts the row centre on a half pixel; the tick snaps to the
    // whole pixel.
    let cy = (row.origin.y + row.size.height * 0.5).round();
    let w = font * 0.72;
    let h = font * 0.52;
    let tick = openapp_paint::PathBuilder::new()
        .move_to(openapp_geo::space::Point::new(cx - w * 0.5, cy - h * 0.16))
        .line_to(openapp_geo::space::Point::new(
            cx - w * 0.5 + w * 0.30,
            cy + h * 0.5,
        ))
        .line_to(openapp_geo::space::Point::new(cx + w * 0.5, cy - h * 0.5))
        .build();
    painter.stroke_path(
        &tick,
        &Paint::Solid(ink),
        &openapp_paint::Stroke::default()
            .with_width(1.1)
            .with_cap(openapp_paint::StrokeCap::Round)
            .with_join(openapp_paint::StrokeJoin::Round),
    );
    drain_test_painter(painter).expect("stroked reference surface")
}

fn px(f: &Frame, x: i32, y: i32) -> (u8, u8, u8) {
    let i = ((y * f.width + x) * 4) as usize;
    (f.rgba[i], f.rgba[i + 1], f.rgba[i + 2])
}

fn dump(surface: &mut skia_safe::Surface, name: &str) {
    let bytes = surface_to_png_bytes(surface);
    let dir = openapp_platform::headless::dump_dir("framedump_g94_check_stroked_tick");
    std::fs::create_dir_all(&dir).expect("create the dump dir");
    let path = dir.join(name);
    std::fs::write(&path, &bytes).expect("write framedump png");
    eprintln!("G94 framedump → {}", path.display());
}

/// Require actual canonical pixels and retain gutter visibility/silhouette
/// checks against the row's own background. The original 40-level visibility
/// discriminator is unchanged for both light and dark appearances.
fn run_scheme(theme: openapp_widgets_testkit::PaintFixture, name: &str) {
    let row = row_rect();
    let mut surface = render(theme.clone(), true);
    let f = read_rgba(&mut surface);
    dump(&mut surface, name);
    let mut reference_surface = canonical_reference(&theme);
    let expected = read_rgba(&mut reference_surface);
    dump(
        &mut reference_surface,
        &name.replace(".png", "_canonical.png"),
    );

    let (br, bg, bb) = px(
        &f,
        (row.origin.x + row.size.width * 0.72) as i32,
        (row.origin.y + row.size.height / 2.0) as i32,
    );
    let x0 = (row.origin.x + GUTTER_X0) as i32;
    let x1 = (row.origin.x + GUTTER_X1) as i32;
    let y0 = row.origin.y as i32;
    let y1 = (row.origin.y + row.size.height) as i32;

    let inked = |x: i32, y: i32| {
        let (r, g, b) = px(&f, x, y);
        r.abs_diff(br) > 40 || g.abs_diff(bg) > 40 || b.abs_diff(bb) > 40
    };

    let mut min_x = i32::MAX;
    let mut max_x = i32::MIN;
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    let mut widest_run = 0i32;
    for y in y0.max(0)..y1.min(f.height) {
        let mut run = 0i32;
        for x in x0.max(0)..x1.min(f.width) {
            if inked(x, y) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                run += 1;
                widest_run = widest_run.max(run);
            } else {
                run = 0;
            }
        }
    }

    assert!(
        min_x != i32::MAX,
        "[{name}] the checked row must ink a tick in the check gutter — none found"
    );
    let w = max_x - min_x + 1;
    let h = max_y - min_y + 1;
    assert!(
        widest_run <= 3,
        "[{name}] landed stroked tick must stay thin, got {widest_run}px"
    );

    // The independent reference pins path, cap, join and weight, including
    // the vertex scanline. A larger arbitrary cap would accept unrelated artwork;
    // exact reference pixels pin identity, ink, center and size instead.
    assert_eq!((f.width, f.height), (expected.width, expected.height));
    let differing: Vec<_> = f
        .rgba
        .chunks_exact(4)
        .zip(expected.rgba.chunks_exact(4))
        .enumerate()
        .filter_map(|(i, (actual, expected))| (actual != expected).then_some(i))
        .collect();
    assert!(
        differing.is_empty(),
        "[{name}] checked frame differs from unchecked + the landed stroked tick in {} pixels; \
         first={:?}, measured gutter bbox={w}x{h}, widest scanline={widest_run}",
        differing.len(),
        differing
            .first()
            .map(|i| (i % f.width as usize, i / f.width as usize))
    );
    assert!(
        w > h,
        "[{name}] a drawn tick is wide and shallow (the macOS / Docs standard); \
         this mark is {w}×{h} — not wider than tall (U+2713 shapes taller than \
         wide)."
    );
}

// SEAM-TEST-TAXONOMY: cell=G94×Menu; kind=ship-gate(pixel); mechanism=checked real-Skia frame equals unchecked + the landed stroked tick at the fixed stock center/size/resolved ink, with nonempty wide gutter ink in light/dark. AP#18: missing, shaped-text, wrong-ink or shifted artwork changes exact pixels -> RED.
#[test]
fn menu_check_is_a_thin_wide_stroked_tick_light_and_dark() {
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
            run_scheme(light_theme(), "g94_check_light.png");
            run_scheme(dark_theme(), "g94_check_dark.png");
        });
    });
}
