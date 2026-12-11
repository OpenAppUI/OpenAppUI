//! **P4.9.8 (fix4-1) — broad themed-widget RENDERED-PIXEL text contrast
//! (rendered pixels, not ComputedStyle tokens).**
//!
//! The existing fix4 WCAG tests
//! (`seam_p4_theme_fix4_findbar_meets_wcag_aa.rs:54-87`,
//! `..._menubar...`) compute `wcag_contrast_ratio(fg, bg)` on
//! **`ComputedStyle::from_theme(...)` tokens** — `fg = root.color` vs
//! `bg = root.surface`. That is a palette differential the cold verifier
//! already disproved as a paint-body witness: it stays GREEN when a
//! widget's paint body is reverted, because it never calls `*::paint`
//! (the antidote probe at
//! `seam_p4_2_0c_findbar_paint_body_samples_dark_theme.rs:8-19`
//! documents exactly this). Rendered-pixel contrast existed for FindBar
//! / MenuBar / Scrollbar only.
//!
//! This file adds **rendered-pixel** fg/bg contrast for the broad set
//! that genuinely paints its own theme-sourced TEXT glyph:
//! **Button** (label-on-fill), **TextField** (typed text on the field
//! surface), **command-palette** (row text on the themed surface). Each
//! arm renders the widget through its **real paint body** (the test
//! painter — `build_test_painter` / `drain_test_painter`), captures the
//! surface to PNG, samples the text sub-region, and asserts
//! `region_contrast_ratio >= 4.5` in **each** theme.
//!
//! # The decisive token-vs-pixel split (fix4-1's reason to exist)
//!
//! For each widget the AP#18 mutation reverts the widget's paint-body
//! theme read (the per-paint `is_dark_cascade` palette swap / the
//! `ctx.theme.color` read) to a pre-fix4 literal. Under dark mode the
//! rendered text/fill pair inverts and the PIXEL arm here fires RED —
//! **WHILE the existing fix4 TOKEN test stays GREEN** (it reads
//! `ComputedStyle::from_theme` tokens, not pixels). That GREEN-vs-RED
//! split is the proof these arms are load-bearing where the token tests
//! are not. The per-widget mutation target is named on each arm.
//!
//! # Scope honesty (Dialog / FormDialog / Sidebar)
//!
//! The card's fix4-1 region note also lists Dialog / FormDialog /
//! Sidebar, but those widgets paint **no own-text glyph**: Sidebar::paint
//! fills only its background + an optional resize handle (`sidebar.rs:864`),
//! and Dialog / FormDialog paint a `theme.surface` card whose body TEXT
//! is supplied by **child content widgets** (the dialog itself draws no
//! paragraph). Their fg/bg text pair lives in child content, outside the
//! single-widget render scope this card samples — so a rendered-pixel
//! text-contrast arm for them would have no own-glyph to measure (it
//! would sample fill-vs-fill, a false-green this card exists to retire).
//! Their themed-fill cascade is already witnessed at the token level
//! (the fix4 token tests) and at the golden level (P4.9.1/P4.9.2); a
//! rendered-pixel CHILD-content contrast arm is a composed-tree concern,
//! tracked `[Phase 4.9 → follow-on UX-fix card]` rather than faked here.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::{text_field, Button, ButtonVariant, CommandPalette};

// P4.9.8 (fix4-1) — the shared rendered-pixel contrast application
// pattern (INDEX D3).
#[allow(unused_imports)]
use openapp_widgets_testkit::contrast_probe;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Render harness ────────────────────────────────────────────────────

/// Build a white-cleared raster surface of the given size and a test
/// painter over it (the painter owns the surface; drain it after
/// painting to read the composited pixels back).
fn new_painter(w: i32, h: i32) -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: w as f32,
                height: h as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    painter
}

/// Paint `widget` at `bounds` under `theme`'s cascade and return the
/// captured PNG bytes. A fresh `WidgetArena` carries no pseudo-state
/// bits, so the widget paints its base (non-hover/active) palette.
fn render_widget_png<R: openapp_widget::Widget>(
    widget: &R,
    surface_w: i32,
    surface_h: i32,
    bounds: Rect,
    theme: &Theme,
) -> Vec<u8> {
    let mut painter = new_painter(surface_w, surface_h);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        // Both theme channels from ONE theme, as in a mounted window.
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            theme,
            1.0,
            widget_id,
            &arena,
        );
        let _geometry_owner = prepared_body_fixture::paint(
            widget,
            &mut ctx,
            bounds,
            openapp_geo::Size {
                width: surface_w as f32,
                height: surface_h as f32,
            },
        );
    }
    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    contrast_probe::surface_to_png_bytes(&mut surface)
}

// ── Button — label-on-fill ─────────────────────────────────────────────

const BTN_W: i32 = 160;
const BTN_H: i32 = 44;

// SEAM-TEST-TAXONOMY: cell=fix4-1; kind=ship-gate; mechanism=Button::paint renders its variant-palette label (computed.color) over its variant fill (computed.background) at ≥4.5:1 in EACH theme — rendered-pixel, not ComputedStyle-token; the is_dark_cascade palette-swap revert RE-REDs this while the fix4 token test stays GREEN
#[test]
fn fix4_button_rendered_text_contrast_each_theme() {
    on_main(|| {
        // The SECONDARY variant is the clean WCAG-AA ship-gate pair:
        // BLACK label on light-grey `#EFEFF0` (light, ≈17:1) / WHITE label
        // on dark-grey `#3A3A3C` (dark, ≈11:1) — comfortable headroom in
        // EACH theme. (The Primary variant's white-on-system-blue
        // `#007AFF` renders ≈4.0:1 — a genuine sub-AA pair, tracked in the
        // same follow-on UX-fix class as the badge; NOT used as a green
        // ship-gate here.)
        for (theme_name, theme, fg_is_dark) in [
            ("light", Theme::light(), true), // black label on light-grey fill
            ("dark", Theme::dark(), false),  // white label on dark-grey fill
        ] {
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(4.0, 4.0),
                size: Size {
                    width: (BTN_W - 8) as f32,
                    height: (BTN_H - 8) as f32,
                },
            };
            // Render inside a fresh SignalScope (reset the global prefs
            // cache first) — the Button paint body reads the GLOBAL
            // `AccessibilityPreferences::signal()`; without this the
            // arm flakes under parallel test execution (stale cached slot).
            let scope = SignalScope::new();
            let png = scope.run(|| {
                {
                    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                    openapp_test_worker::reset_registry::declare(
                        registry,
                        openapp_style::__test_resets(),
                    )
                    .expect("register reset owners");
                    registry
                        .reset_selected(&["openapp_style::accessibility"])
                        .expect("reset after fixture teardown")
                };
                let btn = Button::new("Save").variant(ButtonVariant::Secondary);
                render_widget_png(&btn, BTN_W, BTN_H, bounds, &theme)
            });

            // Button label origin = bounds.origin + computed.padding
            // (button.rs:1325-1328). Sample the "Save" glyph band inside
            // the rounded-rect fill (avoid the 6px corner radius at the
            // extreme left).
            let region = contrast_probe::region(
                bounds.origin.x + 10.0,
                bounds.origin.y + 6.0,
                70.0,
                bounds.size.height - 12.0,
            );

            contrast_probe::assert_region_legible(
                &png,
                region,
                fg_is_dark,
                /*min_fg_pixels*/ 14,
                &format!(
                    "Button(Secondary) {theme_name} theme — label \
                     (computed.color) on the variant fill \
                     (computed.background). NOTE: Button's fg AND bg both \
                     come from the per-variant ButtonTheme palette, so a \
                     palette-swap revert moves BOTH together (stays legible) \
                     — the load-bearing mutation is the GLYPH-ON-FILL \
                     COLLAPSE. AP#18 (VERIFIED): in button.rs:1319 set `let \
                     color = computed.background's solid color` → the label \
                     paints onto its own fill → 0 fg-side pixels → RED, while \
                     the fix4 TOKEN test (from_theme tokens) stays GREEN."
                ),
            );
        }
    });
}

// ── TextField — typed text on field surface ────────────────────────────

const TF_W: i32 = 240;
const TF_H: i32 = 36;

// SEAM-TEST-TAXONOMY: cell=fix4-1; kind=ship-gate; mechanism=TextField::paint renders typed text (computed.color) over the field surface (computed.background) at ≥4.5:1 in EACH theme — rendered-pixel, not token; the TextFieldTheme::dark() per-paint swap revert RE-REDs this while the fix4 token test stays GREEN
#[test]
fn fix4_text_field_rendered_text_contrast_each_theme() {
    on_main(|| {
        for (theme_name, theme, fg_is_dark) in [
            // light: BLACK text on white field surface → fg is the DARK side.
            ("light", Theme::light(), true),
            // dark: WHITE text on dark field surface → fg is the LIGHT side.
            ("dark", Theme::dark(), false),
        ] {
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(4.0, 4.0),
                size: Size {
                    width: (TF_W - 8) as f32,
                    height: (TF_H - 8) as f32,
                },
            };
            // A TextField carrying typed text (non-empty → uses
            // computed.color, NOT the hardcoded placeholder grey).
            let scope = SignalScope::new();
            let png = scope.run(|| {
                {
                    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                    openapp_test_worker::reset_registry::declare(
                        registry,
                        openapp_style::__test_resets(),
                    )
                    .expect("register reset owners");
                    registry
                        .reset_selected(&["openapp_style::accessibility"])
                        .expect("reset after fixture teardown")
                };
                // Seed the field's model with typed text so the paint body
                // takes the `computed.color` branch (non-empty), NOT the
                // hardcoded placeholder grey.
                let tf = text_field(openapp_text::GapBuffer::from("Filename")).build();
                render_widget_png(&tf, TF_W, TF_H, bounds, &theme)
            });

            // Text origin = bounds.origin + TextField::PADDING
            // (text_field.rs:1151-1154). Sample the typed-text band.
            let region = contrast_probe::region(
                bounds.origin.x + 8.0,
                bounds.origin.y + 4.0,
                120.0,
                bounds.size.height - 8.0,
            );

            contrast_probe::assert_region_legible(
                &png,
                region,
                fg_is_dark,
                /*min_fg_pixels*/ 14,
                &format!(
                    "TextField {theme_name} theme — typed text (computed.color) \
                     on the field surface (computed.background). NOTE: \
                     TextField's fg AND bg both come from the TextFieldTheme \
                     palette, so the load-bearing mutation is the \
                     GLYPH-ON-FILL COLLAPSE. AP#18 (VERIFIED): in \
                     text_field.rs:1142 set `display_color = \
                     computed.background's solid color` → typed text paints \
                     onto its own field fill → 0 fg-side pixels → RED, while \
                     the fix4 TOKEN test (from_theme tokens) stays GREEN."
                ),
            );
        }
    });
}

// ── CommandPalette — row text on themed surface ────────────────────────

const CP_W: i32 = 420;
const CP_H: i32 = 200;

const CP_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: CP_W as f32,
        height: CP_H as f32,
    },
};

#[derive(Clone)]
struct FixCmd {
    label: String,
}
impl std::fmt::Display for FixCmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// The themes the selected-row probe renders under: the stock pair, and
/// brand primaries whose selection pair `ThemeSpec` DERIVES — it aims at the
/// nominal target whose rendered label clears 4.5:1 (card `w3-03`, calibrated
/// per host and ink polarity), so a derived pair must pass this pixel
/// probe too. `fg_is_dark` follows the
/// resolved `on_selection`.
fn selection_themes() -> Vec<(String, Theme, bool)> {
    let white = openapp_paint::Color::rgb(0xFF, 0xFF, 0xFF);
    let black = openapp_paint::Color::rgb(0x00, 0x00, 0x00);
    let brands = [
        (
            "brand dark violet",
            openapp_style::ThemeSpec::dark()
                .with_primary(openapp_paint::Color::rgb(0x7B, 0x3F, 0xE4))
                .with_on_primary(white),
        ),
        (
            "brand light green",
            openapp_style::ThemeSpec::light()
                .with_primary(openapp_paint::Color::rgb(0x1E, 0x9E, 0x4A))
                .with_on_primary(white),
        ),
        (
            "brand dark amber",
            openapp_style::ThemeSpec::dark()
                .with_primary(openapp_paint::Color::rgb(0x8A, 0x6A, 0x00))
                .with_on_primary(black),
        ),
    ];
    let mut out = vec![
        ("light".to_string(), Theme::light()),
        ("dark".to_string(), Theme::dark()),
    ];
    out.extend(
        brands
            .into_iter()
            .map(|(n, spec)| (n.to_string(), spec.resolve())),
    );
    out.into_iter()
        .map(|(n, t)| {
            let dark_ink = (t.on_selection).luminance() < 0.5;
            (n, t, dark_ink)
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=fix4-1; kind=ship-gate; mechanism=CommandPalette::paint renders the selected-row label (the `on_selection` ink) over the `selection` fill at ≥4.5:1 rendered in EACH theme — stock and brand-DERIVED (card w3-03) — rendered-pixel, not token
#[test]
fn fix4_command_palette_rendered_text_contrast_each_theme() {
    on_main(|| {
        for (theme_name, theme, fg_is_dark) in selection_themes() {
            let scope = SignalScope::new();
            let png = scope.run(|| {
                {
                    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                    openapp_test_worker::reset_registry::declare(
                        registry,
                        openapp_style::__test_resets(),
                    )
                    .expect("register reset owners");
                    registry
                        .reset_selected(&["openapp_style::accessibility"])
                        .expect("reset after fixture teardown")
                };
                let items: Signal<Vec<FixCmd>> = Signal::new(vec![
                    FixCmd {
                        label: String::from("Open File"),
                    },
                    FixCmd {
                        label: String::from("Save All"),
                    },
                ]);
                let visible: Signal<bool> = Signal::new(true);
                let palette = CommandPalette::new(visible).items(items);
                let body = palette.body();

                let mut painter = new_painter(CP_W, CP_H);
                let arena = WidgetArena::new();
                let widget_id = WidgetId::from_raw(NonZeroU64::new(7777).unwrap());
                {
                    // Both theme channels from ONE theme.
                    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                        &mut painter as &mut dyn Painter,
                        &theme,
                        1.0,
                        widget_id,
                        &arena,
                    );
                    body.paint(&mut ctx, CP_BOUNDS);
                }
                let mut surface =
                    drain_test_painter(painter).expect("test-mode painter yields surface");
                contrast_probe::surface_to_png_bytes(&mut surface)
            });

            // First result row (selected by default). Layout per
            // command_palette.rs: y0 = PALETTE_VERT_PAD(8) +
            // SEARCH_ROW_HEIGHT(36) + SEARCH_RESULTS_GAP(4) = 48; row
            // height — was 28; card `w3-24`: the stock Body row (the Body
            // row type × the density); x inset to PALETTE_HORIZ_PAD(12).
            let region = contrast_probe::region(
                12.0,
                48.0,
                200.0,
                openapp_widgets_testkit::stock_body_row(),
            );

            contrast_probe::assert_region_legible(
                &png,
                region,
                fg_is_dark,
                /*min_fg_pixels*/ 20,
                &format!(
                    "CommandPalette {theme_name} theme — selected-row label \
                     (`on_selection`) over the `selection` fill (card w3-03: the \
                     highlighted row is the selection pair; a brand's pair is \
                     DERIVED at `contrast::selection_pair_nominal_target(ink)`, \
                     the nominal ratio whose antialiased label renders at 4.5:1)"
                ),
            );
        }
    });
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;

#[test]
fn selected_row_brand_hues_clear_the_rendered_floor_on_both_theme_bases() {
    on_main(|| {
        let mut themes = Vec::new();
        for dark in [false, true] {
            for primary in [
                Color::rgb(220, 35, 35),
                Color::rgb(25, 170, 55),
                Color::rgb(30, 90, 230),
                Color::rgb(230, 150, 30),
                Color::rgb(150, 45, 205),
                Color::rgb(130, 130, 130),
            ] {
                for ink in [Color::rgb(0, 0, 0), Color::rgb(255, 255, 255)] {
                    let spec = if dark {
                        openapp_style::ThemeSpec::dark()
                    } else {
                        openapp_style::ThemeSpec::light()
                    };
                    let theme = spec.with_primary(primary).with_on_primary(ink).resolve();
                    themes.push((
                        format!("dark={dark}, primary={primary:?}, ink={ink:?}"),
                        theme,
                        ink.luminance() < 0.5, // The arithmetic lives on Color (w7-09).,
                    ));
                }
            }
        }
        assert_eq!(themes.len(), 24);
        assert_selection_themes(themes);
    });
}

fn assert_selection_themes(themes: Vec<(String, Theme, bool)>) {
    for (theme_name, theme, fg_is_dark) in themes {
        let scope = SignalScope::new();
        let png = scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let items: Signal<Vec<FixCmd>> = Signal::new(vec![
                FixCmd {
                    label: String::from("Open File"),
                },
                FixCmd {
                    label: String::from("Save All"),
                },
            ]);
            let visible: Signal<bool> = Signal::new(true);
            let palette = CommandPalette::new(visible).items(items);
            let body = palette.body();

            let mut painter = new_painter(CP_W, CP_H);
            let arena = WidgetArena::new();
            let widget_id = WidgetId::from_raw(NonZeroU64::new(7777).unwrap());
            {
                // Both theme channels from ONE theme.
                let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                    &mut painter as &mut dyn Painter,
                    &theme,
                    1.0,
                    widget_id,
                    &arena,
                );
                body.paint(&mut ctx, CP_BOUNDS);
            }
            let mut surface =
                drain_test_painter(painter).expect("test-mode painter yields surface");
            contrast_probe::surface_to_png_bytes(&mut surface)
        });

        // First result row (selected by default). Layout per
        // command_palette.rs: y0 = PALETTE_VERT_PAD(8) +
        // SEARCH_ROW_HEIGHT(36) + SEARCH_RESULTS_GAP(4) = 48; row
        // height — was 28; card `w3-24`: the stock Body row (the Body
        // row type × the density); x inset to PALETTE_HORIZ_PAD(12).
        let region =
            contrast_probe::region(12.0, 48.0, 200.0, openapp_widgets_testkit::stock_body_row());

        contrast_probe::assert_region_legible(
            &png,
            region,
            fg_is_dark,
            /*min_fg_pixels*/ 20,
            &format!(
                "CommandPalette {theme_name} theme — selected-row label \
                     (`on_selection`) over the `selection` fill (card w3-03: the \
                     highlighted row is the selection pair; a brand's pair is \
                     DERIVED at `contrast::selection_pair_nominal_target(ink)`, \
                     the nominal ratio whose antialiased label renders at 4.5:1)"
            ),
        );
    }
}

// Render the common selection derivation over twelve hue sectors and six
// saturation/value rows on both theme bases, under both ink polarities.
// These declared brand inputs exercise the same shared worst-host pair targets
// on every host. Historical Windows calibration is evidence for those targets,
// not a separate platform implementation or a replacement for this pixel probe.
#[test]
fn selected_row_hue_saturation_value_sweep_clears_rendered_floor() {
    on_main(|| {
        let hues = [
            [255u16, 0, 0],
            [255, 128, 0],
            [255, 255, 0],
            [128, 255, 0],
            [0, 255, 0],
            [0, 255, 128],
            [0, 255, 255],
            [0, 128, 255],
            [0, 0, 255],
            [128, 0, 255],
            [255, 0, 255],
            [255, 0, 128],
        ];
        let rows = [
            (0u16, 255u16),
            (64, 255),
            (128, 255),
            (0, 192),
            (48, 192),
            (96, 192),
        ];
        let mut themes = Vec::new();
        for dark in [false, true] {
            for (hue, channels) in hues.into_iter().enumerate() {
                for (row, (low, high)) in rows.into_iter().enumerate() {
                    let [r, g, b] =
                        channels.map(|channel| (low + (channel * (high - low) + 127) / 255) as u8);
                    let primary = Color::rgb(r, g, b);
                    for ink in [Color::rgb(0, 0, 0), Color::rgb(255, 255, 255)] {
                        let spec = if dark {
                            openapp_style::ThemeSpec::dark()
                        } else {
                            openapp_style::ThemeSpec::light()
                        };
                        let theme = spec.with_primary(primary).with_on_primary(ink).resolve();
                        themes.push((
                            format!("sweep dark={dark} hue={hue} row={row} ink={ink:?}"),
                            theme,
                            ink.luminance() < 0.5,
                        ));
                    }
                }
            }
        }
        assert_eq!(themes.len(), 288);
        assert_selection_themes(themes);
    });
}
