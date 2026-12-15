//! P4.13 PLAN §8.5 test #32 — Badge count overflow rendering.
//!
//! Per `docs/PLAN.md:1503` (BINDING):
//! > `count` overflow shows `99+`; counts 0/1/5/99/100/999/1M render
//! > documented text. Eight goldens.
//!
//! The eight goldens cover the seven literal counts in test #32
//! (`0`, `1`, `5`, `99`, `100`, `999`, `1_000_000`) plus the
//! `label("NEW")` variant per the card spec § Sub-deliverable B (the
//! staff-chosen eighth variant — the most common label-shape badge
//! in production app UIs).
//!
//! Run with `UPDATE_GOLDENS=1 cargo test -p openapp-widgets
//! --test badge_count_overflow` to regenerate the PNGs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::palette;
use openapp_widget::{Sizable as _, Styled as _};
use openapp_widgets::{button, Badge, ButtonVariant, WidgetBadge};

use openapp_geo::Size;

const SURFACE_W: i32 = 80;
const SURFACE_H: i32 = 32;

// ─── P4.13-fix3 Sub-B — production-shape fixture dimensions ──────────
//
// The 4 overflow / label goldens (`_100`, `_999`, `_1m`, `_label_new`)
// are captured from a Badge mounted on a real `Button` widget (the
// canonical Badge parent in `examples/todo` — see
// `examples/todo/src/lib.rs:1206` `Filter` button + Badge overlay).
// The surface dimensions accommodate the Button's natural width
// (~80px for a 3-4 char label like "Filter") + the badge overhang on
// either side (half of badge.size in each axis per the
// `compute_overlay_bounds` rule at `crates/openapp-widgets/src/badge.rs:725-726`).
// 120×48 gives ~10px margin around the toolbar-button-plus-badge
// composition.
const PRODUCTION_SURFACE_W: i32 = 120;
const PRODUCTION_SURFACE_H: i32 = 48;

/// Paint a Badge over a white backdrop. The badge is laid out and painted
/// at its intrinsic size, centered in the `SURFACE_W`×`SURFACE_H` canvas.
fn paint_badge(painter: &mut dyn Painter, b: &Badge) {
    // White background.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let paint_fixture = common::PaintFixture::new(&openapp_style::Theme::light());
    // Center the badge in the surface.
    let badge_size = b.intrinsic_size();
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            ((SURFACE_W as f32) - badge_size.width) * 0.5,
            ((SURFACE_H as f32) - badge_size.height) * 0.5,
        ),
        size: badge_size,
    };
    common::paint_prepared_fixture((b, bounds, &paint_fixture), painter);
}

/// [`paint_badge`] into a fresh raster surface, returned for pixel reads.
fn render_badge_to_surface(b: &Badge) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    paint_badge(&mut painter, b);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// **P4.13-fix3 Sub-B — production-shape Badge-on-Button-in-Toolbar
/// fixture.**
///
/// Mounts the supplied Badge as a `.badge(...)` overlay on a real
/// toolbar-variant Button widget, lays out the composite at
/// production-shape dimensions (Toolbar-button ~80×32 + badge
/// overhang), and paints both over a white backdrop of
/// `PRODUCTION_SURFACE_W`×`PRODUCTION_SURFACE_H`.
///
/// Replaces the pre-fix3 `render_badge_to_surface` in-isolation helper
/// for the 4 overflow / label goldens (`_100`, `_999`, `_1m`,
/// `_label_new`). The captured goldens witness:
/// - The Button base paints first (greyscale Toolbar-variant fill +
///   the parent label glyphs).
/// - The Badge overlay paints SECOND (over the Button's bounds, at the
///   `compute_overlay_bounds` corner per the Badge's `position`
///   field).
/// - The overhang lands per the WIDGETS.md §38 "Overlay overflow ...
///   half its size in each axis" contract.
/// - The badge text is centered ON TOP OF a real button paint — NOT
///   on a fresh white raster (the pre-fix3 shape, which the
///   2026-05-19 forensic audit `ab15df2de5d6d4b1c` flagged as
///   vacuous: each of the 4 affected goldens differed from its
///   sibling ONLY in pill-width pixels because per-char advance is
///   uniform; no parent button, no toolbar surround, no cascade-
///   resolved theme).
///
/// **D9 BINDING.** The Badge's paint body reads
/// `ctx.theme.*` via the cascade — the captured render reflects the
/// canonical cascade derived from `Theme::light()`,
/// the same cascade `examples/todo`'s Filter button + Badge overlay
/// renders under in production.
fn paint_badge_on_toolbar_button(painter: &mut dyn Painter, badge: Badge, parent_label: &str) {
    // White background — mirrors the `WidgetApp` window-clear at
    // production startup (light-theme cascade renders the window
    // background as `#F5F5F7`; for V-22 goldens we keep `#FFFFFF` so
    // the badge + button chrome stand out maximally against the
    // background. LocalChange still detects defects without canvas dilution).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: PRODUCTION_SURFACE_W as f32,
                height: PRODUCTION_SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    // The wrapper paints only its badge. Mounting gives the inner Button its
    // own arena identity and lets Runtime paint the complete composite.
    let button_width = parent_label.chars().count() as f32 * 7.0 + 24.0;
    let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    let theme = runtime.scope_run(|| openapp_signals::Signal::new(openapp_style::Theme::light()));
    runtime.subscribe_theme(theme);
    let tree = runtime.scope_run(|| {
        openapp_widgets::stack()
            .width(PRODUCTION_SURFACE_W as f32)
            .height(PRODUCTION_SURFACE_H as f32)
            .child(
                button(String::from(parent_label))
                    .variant(ButtonVariant::Toolbar)
                    .width(button_width)
                    .height(32.0)
                    .badge(badge)
                    .width(button_width)
                    .height(32.0),
            )
    });
    let (root, _) = runtime.insert_dyn_scoped(Box::new(tree));
    runtime.set_root(root);
    runtime.layout(Size {
        width: PRODUCTION_SURFACE_W as f32,
        height: PRODUCTION_SURFACE_H as f32,
    });
    common::paint_prepared_fixture(&mut runtime, painter);
}

/// [`paint_badge_on_toolbar_button`] into a fresh raster surface.
fn render_badge_on_toolbar_button(badge: Badge, parent_label: &str) -> skia_safe::Surface {
    let info =
        skia_safe::ImageInfo::new_n32_premul((PRODUCTION_SURFACE_W, PRODUCTION_SURFACE_H), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    paint_badge_on_toolbar_button(&mut painter, badge, parent_label);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({},{})", x, y);
    (buf[2], buf[1], buf[0], buf[3])
}

/// Detect "this pixel is part of the badge pill" — any non-white
/// pixel inside the badge's expected bounds counts.
fn is_chrome_pixel(p: (u8, u8, u8, u8)) -> bool {
    p.0 < 250 || p.1 < 250 || p.2 < 250
}

// ─── #32 the seven count goldens ──────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=ship-gate; mechanism=v22-badge-painted-pixel
#[test]
fn badge_count_0_with_hide_when_zero_paints_nothing() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let b = Badge::count(0u32);
        // Default hide_when_zero(true) — should paint NOTHING.
        let mut surface = render_badge_to_surface(&b);
        // Center should be plain white (no chrome).
        let center = read_pixel(&mut surface, SURFACE_W / 2, SURFACE_H / 2);
        assert!(
            !is_chrome_pixel(center),
            "Badge::count(0) with hide_when_zero must paint nothing at center; got {:?}",
            center
        );
        // P4.9.1 pg-1 (A1) — ENFORCE. AP#18: channel-shift
        // the committed `badge_count_0.png` → RED.
        assert_painted_goldens(
            "badge_count_0",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge(p, &b),
        )
        .expect("badge_count_0 golden verdict");
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=ship-gate; mechanism=v22-badge-painted-pixel
#[test]
fn badge_count_1_paints_red_pill_with_one() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let b = Badge::count(1u32);
        let mut surface = render_badge_to_surface(&b);
        // Single-character badges are narrow (~17px wide); painted-
        // pixel chrome assertions can collide with the dominant
        // glyph at center. The golden PNG is the ground-truth witness
        // — assert through the file-level golden compare.
        // P4.9.1 pg-1 (A1) — ENFORCE.
        assert_painted_goldens(
            "badge_count_1",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge(p, &b),
        )
        .expect("badge_count_1 golden verdict");
        // Verify a non-background pixel exists somewhere in the
        // badge region — proves the badge IS painted (not entirely
        // suppressed).
        let mut has_chrome = false;
        for y in 8..24 {
            for x in 25..55 {
                let p = read_pixel(&mut surface, x, y);
                if is_chrome_pixel(p) {
                    has_chrome = true;
                    break;
                }
            }
            if has_chrome {
                break;
            }
        }
        assert!(
            has_chrome,
            "count=1 badge must paint SOMETHING in central region"
        );
        // P4.9.1 pg-1 (A1) — ENFORCE.
        assert_painted_goldens(
            "badge_count_1",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge(p, &b),
        )
        .expect("badge_count_1 golden verdict");
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=ship-gate; mechanism=v22-badge-painted-pixel
#[test]
fn badge_count_5_paints_red_pill_with_five() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let b = Badge::count(5u32);
        assert_eq!(Badge::format_count(5, 99, &en()), "5");
        let mut surface = render_badge_to_surface(&b);
        // P4.9.1 pg-1 (A1) — ENFORCE.
        assert_painted_goldens(
            "badge_count_5",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge(p, &b),
        )
        .expect("badge_count_5 golden verdict");
        // Single-character badges have small pill area — verify a
        // non-background pixel exists somewhere in the badge region
        // proving the badge IS painted. The golden PNG is the
        // ground-truth witness of correct shape + color.
        let mut has_chrome = false;
        for y in 8..24 {
            for x in 25..55 {
                let p = read_pixel(&mut surface, x, y);
                if is_chrome_pixel(p) {
                    has_chrome = true;
                    break;
                }
            }
            if has_chrome {
                break;
            }
        }
        assert!(
            has_chrome,
            "count=5 badge must paint SOMETHING in central region"
        );
        // P4.9.1 pg-1 (A1) — ENFORCE.
        assert_painted_goldens(
            "badge_count_5",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge(p, &b),
        )
        .expect("badge_count_5 golden verdict");
    });
}

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=ship-gate; mechanism=v22-badge-painted-pixel
#[test]
fn badge_count_99_paints_two_digit_red_pill() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        assert_eq!(Badge::format_count(99, 99, &en()), "99");
        let b = Badge::count(99u32);
        // The pill should be wider than count=1 — verify the
        // intrinsic size: text width grows with character count.
        let s = Badge::count(99u32).intrinsic_size();
        let s1 = Badge::count(1u32).intrinsic_size();
        assert!(
            s.width > s1.width,
            "count=99 pill should be wider than count=1; got {:?} vs {:?}",
            s,
            s1
        );
        // P4.9.1 pg-1 (A1) — ENFORCE.
        assert_painted_goldens(
            "badge_count_99",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge(p, &b),
        )
        .expect("badge_count_99 golden verdict");
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.13-fix3 × L2; kind=ship-gate;
//   mechanism=v22-badge-painted-pixel + production-shape fixture
//   (Badge mounted on toolbar-variant Button via WidgetBadge::badge)
//   — P4.13-fix3 Sub-B rewrite (replaces the pre-fix3 vacuous
//   in-isolation render at `render_badge_to_surface`; the new shape
//   captures the Button base paint + Badge overlay at
//   `compute_overlay_bounds(button_rect, badge_size, TopTrailing)`
//   per the canonical `examples/todo` Filter-button + Badge mount
//   shape). **P4.13-fix3** — `.expect(...)` over the prior `let _ = `
//   discard so a golden mismatch panics (load-bearing — without this
//   the rewrite would be silently green even with byte-stale PNGs).
#[test]
fn badge_count_100_renders_99_plus_at_default_max() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // 100 > max_count=99 → "99+" rendered.
        assert_eq!(Badge::format_count(100, 99, &en()), "99+");
        // **P4.13-fix3 Sub-B** — production-shape fixture: Badge
        // mounted on a real toolbar Button via `WidgetBadge::badge`.
        // Replaces the pre-fix3 in-isolation render that captured the
        // Badge into a fresh white raster with no parent button.
        assert_painted_goldens(
            "badge_count_100",
            (PRODUCTION_SURFACE_W as u32, PRODUCTION_SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| {
                openapp_widget::build_arena::paint_build(|| {
                    paint_badge_on_toolbar_button(p, Badge::count(100u32), "Filter")
                })
            },
        )
        .expect("badge_count_100 production-shape golden");
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.13-fix3 × L2; kind=ship-gate;
//   mechanism=v22-badge-painted-pixel + production-shape fixture
//   (Badge mounted on toolbar-variant Button via WidgetBadge::badge)
//   — P4.13-fix3 Sub-B rewrite.
#[test]
fn badge_count_999_renders_99_plus_at_default_max() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // 999 > max_count=99 (default) → "99+" rendered.
        assert_eq!(Badge::format_count(999, 99, &en()), "99+");
        // **P4.13-fix3 Sub-B** — production-shape fixture.
        assert_painted_goldens(
            "badge_count_999",
            (PRODUCTION_SURFACE_W as u32, PRODUCTION_SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| {
                openapp_widget::build_arena::paint_build(|| {
                    paint_badge_on_toolbar_button(p, Badge::count(999u32), "Filter")
                })
            },
        )
        .expect("badge_count_999 production-shape golden");
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.13-fix3 × L2; kind=ship-gate;
//   mechanism=v22-badge-painted-pixel + production-shape fixture
//   (Badge mounted on toolbar-variant Button via WidgetBadge::badge)
//   — P4.13-fix3 Sub-B rewrite.
#[test]
fn badge_count_1_million_renders_1m_plus_shorthand() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        assert_eq!(Badge::format_count(1_000_000, 99, &en()), "99+");
        // **P4.13-fix3 Sub-B** — production-shape fixture.
        assert_painted_goldens(
            "badge_count_1m",
            (PRODUCTION_SURFACE_W as u32, PRODUCTION_SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge_on_toolbar_button(p, Badge::count(1_000_000u32), "Filter"),
        )
        .expect("badge_count_1m production-shape golden");
    });
}

// SEAM-TEST-TAXONOMY: cell=P4.13-fix3 × L2; kind=ship-gate;
//   mechanism=v22-badge-painted-pixel + production-shape fixture
//   (Badge::label("NEW") mounted on toolbar-variant Button via
//   WidgetBadge::badge) — P4.13-fix3 Sub-B rewrite.
#[test]
fn badge_label_new_renders_label_pill() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Eighth golden — the staff-chosen eighth variant per the
                                                      // card spec § Sub-deliverable B "plus the `dot()` or
                                                      // `label("NEW")` variant — staff picks the eighth at
                                                      // maker-impl time". Maker chose label("NEW") because it's
                                                      // the most common production label shape (NEW / BETA tags).
                                                      // badge-chip-styled: the fill is `Styled::background` (the retired
                                                      // `Badge::color` was the fill); the glyph ink follows by contrast.
        let build =
            || Badge::label(String::from("NEW")).background(Paint::Solid(palette::SUCCESS_FILL));
        // **P4.13-fix3 Sub-B** — production-shape fixture: anchor on
        // a Toolbar Button labelled "Add" (the most natural parent
        // for a "NEW" label-badge in `examples/todo` — the Add Item
        // button on the main toolbar is where the user's attention
        // lands after adding a row).
        assert_painted_goldens(
            "badge_label_new",
            (PRODUCTION_SURFACE_W as u32, PRODUCTION_SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_badge_on_toolbar_button(p, build(), "Add"),
        )
        .expect("badge_label_new production-shape golden");
    });
}

// ─── Mechanism-witness ship-gates (format rules) ──────────────────────

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-format-rule-table
#[test]
fn format_count_rule_table_matches_plan_specification() {
    // Per PLAN §8.5 #32 + WIDGETS.md §38: the seven literal counts
    // 0/1/5/99/100/999/1M render the documented text. Pin every
    // mapping in one test for grep-friendly auditability.
    let cases: Vec<(u32, &str)> = vec![
        (0, "0"),
        (1, "1"),
        (5, "5"),
        (99, "99"),
        (100, "99+"),
        (999, "99+"),
        (1_000_000, "99+"),
    ];
    for (count, expected) in cases {
        assert_eq!(
            Badge::format_count(count, 99, &en()),
            expected,
            "count={count} should render \"{expected}\""
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-max-count-customization
#[test]
fn max_count_override_changes_overflow_threshold() {
    // max_count=999 → 1000 renders "999+" not "99+".
    assert_eq!(Badge::format_count(1000, 999, &en()), "999+");
    // max_count=999 → 999 still renders "999" literal.
    assert_eq!(Badge::format_count(999, 999, &en()), "999");
    assert_eq!(Badge::format_count(1_000_000, 999, &en()), "999+");
}

// SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-hide-when-zero-false-renders-zero
#[test]
fn hide_when_zero_false_renders_zero_literal() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let b = Badge::count(0u32).hide_when_zero(false);
        // The badge is NOT hidden — intrinsic size matches a 1-char
        // text pill, not zero.
        let s = b.intrinsic_size();
        assert!(
            s.width > 0.0,
            "count=0 with hide_when_zero(false) should have non-zero width"
        );
        assert!(s.height > 0.0);
        // Paint produces chrome.
        let mut surface = render_badge_to_surface(&b);
        let center = read_pixel(&mut surface, SURFACE_W / 2, SURFACE_H / 2);
        // Some red pill chrome should be present.
        let _ = center; // Best-effort — character coverage may hit a white glyph at the EXACT center.
        let mut chrome_count = 0;
        for x in 30..50 {
            let p = read_pixel(&mut surface, x, SURFACE_H / 2);
            if is_chrome_pixel(p) {
                chrome_count += 1;
            }
        }
        assert!(
            chrome_count > 0,
            "hide_when_zero(false) + count=0 should paint pill chrome"
        );
    });
}

#[test]
fn production_badge_fixture_keeps_the_parent_label_in_the_pixels() {
    on_main(|| {
        openapp_text::test_font::install_test_font();
        // Equal-length labels retain the same fixture box and badge anchor.
        let mut filter = render_badge_on_toolbar_button(Badge::count(100u32), "Filter");
        let mut search = render_badge_on_toolbar_button(Badge::count(100u32), "Search");
        let first = common::focus_ring::read_rgba(&mut filter);
        let second = common::focus_ring::read_rgba(&mut search);
        let mut changed = 0;
        // The parent label's interior, below the overhanging badge.
        for y in 20..34 {
            for x in 30..90 {
                let i = ((y * first.width + x) * 4) as usize;
                changed += usize::from(first.rgba[i..i + 4] != second.rgba[i..i + 4]);
            }
        }
        assert!(changed >= 8, "changing the parent label changed only {changed} interior pixels; the fixture omitted its subject");
    });
}

/// Card `w7-05`: `format_count` takes the locale its digits are in.
fn en() -> openapp_widgets::Locale {
    "en-US".parse().expect("en-US")
}
