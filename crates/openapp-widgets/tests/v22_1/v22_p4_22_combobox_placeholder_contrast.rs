//! **GREEN ship-gate — Combobox PLACEHOLDER contrast (WCAG AA, by the FORMULA).**
//!
//! # OWNER DECISION 2026-09-21 — the rendered floor is DROPPED for muted text
//!
//! The owner picked the lighter muted grey "M2" (`on_background_muted` light
//! #6E6E73, dark #98989D) for a clearer placeholder / body hierarchy, knowing
//! it clears the WCAG pair by the FORMULA (≥ 4.5 on the background and the
//! surface of every stock theme) but NOT this file's former in-house RENDERED
//! floor (the 14 px glyph band measured ≈ 3.3 light / ≈ 4.1 dark). Decision:
//! the rendered floor stays for the BADGE GLYPH only
//! (`v22ld_badge_label_legible_each_theme_red`); for muted text and
//! placeholders the contract is the formula. So the two contrast arms below
//! assert the formula for the ink the placeholder actually paints against the
//! surface it actually paints on — and still render the real paint path and
//! require the glyphs to be IN the band, so a placeholder that stops painting
//! stays RED. They are re-pointed, not deleted and not loosened silently; the
//! ink-identity arms (the placeholder ink IS the role) are unchanged, and
//! together with the formula they are the whole contract: the role reaches
//! the pixels, and the role is readable.
//!
//! What follows is the history of the rendered gate, kept as the record.
//!
//! combobox-contrast (placeholder leg) CLOSED — Phase 4.12 (P4.12.14). This
//! witness was the authored honest-RED for the real placeholder defect. Since
//! theme-roles the placeholder ink is the painting theme's
//! `on_background_muted` role (every editor's placeholder shares it); the stock
//! values were MEASURED against THIS floor (table next to
//! `palette::NEUTRAL_TEXT_MUTED_LIGHT` — an owner veto point). The floor is
//! unchanged (rendered ≥ 4.5 in BOTH themes), and a branded arm pins that the
//! ink IS the role. KEPT as the placeholder-AA ship-gate. (NOTE: the un-greenable in-place surface-vs-backdrop
//! assertion in `v22_p4_22_combobox_pseudo_states.rs` was NOT force-passed —
//! P4.12.14 re-targeted that witness to the field interior; this file is the
//! real placeholder-defect close.)
//!
//! # The defect this gates (historical — now fixed)
//!
//! `crates/openapp-widgets/src/combobox.rs:889` formerly hardcoded the empty-field
//! placeholder color as `Color::rgba(fg.r(), fg.g(), fg.b(), 128)` — i.e.
//! the cascade foreground (`fg = ctx.theme.color`, combobox.rs:848) at a
//! flat **alpha-128**. In the LIGHT theme `fg = NEUTRAL_TEXT_BLACK`
//! (`rgb(0,0,0)`) and the field surface is `ctx.app_theme().surface =
//! NEUTRAL_SURFACE_WHITE` (`rgb(255,255,255)`, painted at combobox.rs:860
//! via `fill_rrect(input_rect, 4.0, &ctx.app_theme().surface)`). Black-at-α128
//! composited over opaque white yields `rgb(127,127,127)`, whose WCAG
//! contrast against white is ≈4.0:1 — **below the 4.5:1 normal-text
//! floor**. (The DARK theme passes: white-at-α128 over `#2C2C2E` clears
//! ≈4.7:1 — so this witness asserts the LIGHT arm, the genuine defect.)
//!
//! # Why this is band-aid-immune (GREEN on genuine wiring)
//!
//! This is NOT a token differential and NOT a source grep. The arm
//! renders the Combobox through its **real `Combobox::paint` body** (the
//! `combobox.rs:886-902` placeholder branch → `LaidOutParagraph::
//! from_simple_string` → `draw_paragraph`), captures the composited
//! surface to PNG, samples the placeholder GLYPH band inside the field
//! interior, and asserts `region_contrast_ratio(&png, region) >= 4.5`.
//! The measured quantity is the **actual rendered placeholder pixel
//! contrast vs the surface** — the spec-mandated downstream effect of the
//! color choice. It greens ONLY because the production placeholder color at
//! combobox.rs:889 was raised (the per-theme palette token
//! `defaults::combobox_placeholder` (the ink pole at 77 %)) so the rendered
//! glyph/surface pair clears 4.5:1. A return-value, a
//! ComputedStyle token read, or a "pixels differ" proxy cannot satisfy
//! it: the assertion lives on the clustered fg/bg luminance means of real
//! composited pixels.
//!
//! Traced end-to-end (greenability): placeholder color read at
//! combobox.rs:886-893 → `LaidOutParagraph::from_simple_string` at :895 →
//! `draw_paragraph` at :896 → rendered glyph pixels in the field interior
//! → `region_contrast_ratio` over that band. Raising the alpha/token at
//! :889 moves exactly those glyph pixels darker, lifting the clustered
//! ratio through 4.5:1. The planned mechanism reaches this observable.
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After Phase 4.12 greens it, restore the placeholder color at
//! combobox.rs:889 to `Color::rgba(fg.r(), fg.g(), fg.b(), 128)` (the
//! alpha-128 literal). The LIGHT-theme placeholder collapses back to
//! `rgb(127,127,127)` ≈4.0:1 and this arm RE-REDs. That one-line revert
//! is the regression sentinel.
//!
//! # DO NOT delete or `#[ignore]` this file
//!
//! Per truth-bomb doctrine (AP#15 / AP#18) this is an un-ignored witness
//! driving the production path. It is the contracted proof that the combobox
//! placeholder clears WCAG AA in the light theme. Now that P4.12.14 has
//! greened it, it MUST stay un-ignored as the placeholder-AA regression
//! sentinel (the AP#18 revert above re-REDs it). Greening it by lowering the
//! threshold, sampling a non-glyph region, or stubbing the color would be a
//! doctrine violation.
//!
//! # Registry
//!
//! docs/build/phase4.12/INDEX.md (witness id: combobox-placeholder-contrast).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::Color;
use openapp_signals::{Signal, SignalScope};

use openapp_style::Theme;
use openapp_widgets::Combobox;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// WCAG 2.1 AA contrast floor for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

// Widget bounds inside the surface. The Combobox paints its input field
// chrome as `input_rect = { origin: bounds.origin, height: INPUT_HEIGHT }`
// (combobox.rs:852-857, INPUT_HEIGHT=28). The placeholder glyph baseline
// origin is `{ x: bounds.x + INPUT_HORIZ_PAD(8), y: bounds.y +
// (INPUT_HEIGHT-INPUT_FONT_SIZE)*0.5 }` (combobox.rs:898-901; font 14 →
// y-offset 7). So with bounds origin (10,10) the placeholder band lives at
// x≈18.., y≈17.. inside the white field surface.
const BOUNDS_X: f32 = 10.0;
const BOUNDS_Y: f32 = 10.0;
const BOUNDS_W: f32 = 200.0;
const BOUNDS_H: f32 = 80.0;

/// Encode a rendered Skia raster surface as RGBA8 PNG bytes for the
/// contrast helper (operates on PNG bytes, not raw RGBA). Mirrors the
/// canonical capture shim used across the P4.9/P4.22 contrast tests.
fn surface_to_png_bytes(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let width_i32 = surface.width();
    let height_i32 = surface.height();
    let width = width_i32 as u32;
    let height = height_i32 as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (width_i32, height_i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png write");
    }
    buf
}

/// Paint an empty Combobox carrying a placeholder, through its real paint
/// body, under an explicit painting theme (the `ctx.app_theme()` the
/// placeholder ink is read from), onto a magenta-cleared surface (a sentinel
/// that is neither the field surface nor the placeholder grey, so a misplaced
/// sample region cannot accidentally read a contrasting pair). Returns the PNG.
fn render_placeholder_png(app_theme: &Theme) -> Vec<u8> {
    // Card `w3-33` — the placeholder is the trigger's own `TextField`, a child
    // the combobox's own paint body does not draw: paint it MOUNTED.
    let mut surface = crate::v22_mounted_raster::mounted_surface(
        app_theme,
        (SURFACE_W, SURFACE_H),
        Point::new(BOUNDS_X, BOUNDS_Y),
        Size {
            width: BOUNDS_W,
            height: BOUNDS_H,
        },
        // Sentinel clear: bright magenta, neither the field surface nor the
        // placeholder grey, so a misplaced sample region cannot read a
        // contrasting pair.
        Color::rgba(0xFF, 0x00, 0xFF, 0xFF),
        || {
            let text: Signal<String> = Signal::new(String::new());
            let options: Signal<Vec<&'static str>> = Signal::new(vec!["Low", "Medium", "High"]);
            // Empty text + a placeholder → the field paints the placeholder.
            Box::new(
                Combobox::new(text)
                    .options(options)
                    .option_label(|s: &&'static str| (*s).to_string())
                    .placeholder("Type a priority…"),
            )
        },
    );
    surface_to_png_bytes(&mut surface)
}

/// The formula contract for one stock theme, over the real paint path: the
/// placeholder glyphs RENDER in the band (a single-cluster band is a FAIL —
/// the placeholder did not paint), and the ink the placeholder paints — the
/// painting theme's `on_background_muted` — clears WCAG AA by the formula
/// against the field surface it paints on. Returns the rendered ratio, for
/// the record only (see the OWNER DECISION in the file banner).
fn assert_placeholder_contract(mode: &str, theme: &Theme) -> f64 {
    let png = render_placeholder_png(theme);
    let rendered = match region_contrast_ratio(&png, GLYPH_BAND) {
        Ok(ratio) => ratio,
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
            "[combobox-placeholder-contrast] {mode}: sampled region is a SINGLE \
             luminance cluster (mean L={mean_luminance:.3}) — the placeholder \
             glyphs did NOT render in the band (region misplaced OR the \
             placeholder branch was not taken). A single-cluster region is a \
             FAIL, never a pass."
        ),
        Err(e) => panic!("[combobox-placeholder-contrast] {mode}: contrast helper failed: {e}"),
    };
    let formula = (theme.on_background_muted).contrast_against(theme.surface);
    assert!(
        formula >= WCAG_AA_NORMAL_TEXT,
        "[combobox-placeholder-contrast] {mode} — the placeholder ink \
         (`on_background_muted` {:?}) on the field surface ({:?}) must clear \
         WCAG AA by the formula (≥{WCAG_AA_NORMAL_TEXT}:1); got {formula:.2}:1 \
         (rendered glyph band {rendered:.2}:1, recorded, not asserted — the \
         owner dropped the rendered floor for muted text on 2026-09-21).",
        theme.on_background_muted,
        theme.surface
    );
    rendered
}

// SEAM-TEST-TAXONOMY: cell=combobox-placeholder-contrast; kind=ship-gate;
// mechanism=Combobox::paint renders the empty-field placeholder glyphs in the
// field band over ctx.app_theme().surface, and their ink (the painting theme's
// on_background_muted) clears WCAG AA against that surface BY THE FORMULA —
// owner decision 2026-09-21 (M2): the rendered floor is kept for the badge
// glyph only. A placeholder that stops painting (single-cluster band) → RED;
// a muted role below 4.5 on the surface → RED.
#[test]
fn combobox_placeholder_meets_wcag_aa_contrast_light() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let _rendered = assert_placeholder_contract("LIGHT", &Theme::light());
        });
    });
}

/// The glyph band the placeholder paints into: the field occupies y∈[10, 38]
/// (INPUT_HEIGHT=28 from origin.y=10) and the 14px glyphs sit at y≈17..; the
/// left run of "Type a priority…", clear of the chevron and the corner radius.
const GLYPH_BAND: Rect = Rect {
    origin: Point::new(18.0, 13.0),
    size: Size {
        width: 150.0,
        height: 22.0,
    },
};

// SEAM-TEST-TAXONOMY: cell=combobox-placeholder-contrast; kind=ship-gate;
// mechanism=the DARK (and the DevTools graphite, which inherits the dark muted
// ink) placeholder renders in the band and clears WCAG AA on its field surface
// BY THE FORMULA — owner decision 2026-09-21 (M2), see the light arm.
#[test]
fn combobox_placeholder_meets_wcag_aa_contrast_dark() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let _rendered = assert_placeholder_contract("DARK", &Theme::dark());
            let _rendered = assert_placeholder_contract("GRAPHITE", &Theme::devtools_graphite());
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=combobox-placeholder-contrast; kind=mechanism-witness;
// mechanism=the placeholder ink IS the painting theme's on_background_muted —
// a branded (green) muted role shows up as green glyph pixels, light + dark;
// a hardcoded / cascade-derived grey paints none → RED.
#[test]
fn combobox_placeholder_ink_is_the_muted_role() {
    let is_green = |px: &[u8]| {
        let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
        g > r + 60 && g > b + 60
    };
    for (mode, mut theme, brand) in [
        (
            "light",
            Theme::light(),
            openapp_paint::Color::rgb(0x00, 0x80, 0x00),
        ),
        (
            "dark",
            Theme::dark(),
            openapp_paint::Color::rgb(0x40, 0xFF, 0x40),
        ),
    ] {
        theme.on_background_muted = brand;
        let greens = on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let png = render_placeholder_png(&theme);
                let decoder = png::Decoder::new(std::io::Cursor::new(png));
                let mut reader = decoder.read_info().expect("png");
                let mut buf = vec![0u8; reader.output_buffer_size()];
                let info = reader.next_frame(&mut buf).expect("frame");
                let w = info.width as usize;
                let mut n = 0usize;
                for y in GLYPH_BAND.origin.y as usize
                    ..(GLYPH_BAND.origin.y + GLYPH_BAND.size.height) as usize
                {
                    for x in GLYPH_BAND.origin.x as usize
                        ..(GLYPH_BAND.origin.x + GLYPH_BAND.size.width) as usize
                    {
                        let o = (y * w + x) * 4;
                        if is_green(&buf[o..o + 4]) {
                            n += 1;
                        }
                    }
                }
                n
            })
        });
        assert!(
            greens >= 20,
            "{mode}: a branded `on_background_muted` {brand:?} must reach the \
             placeholder glyphs (the ink IS the role); found {greens} green \
             glyph pixels"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=placeholder-ink; kind=mechanism-witness;
// mechanism=EVERY placeholder painter (the shared `placeholder_support` list,
// kept complete against the source by behav_46's
// `every_placeholder_builder_has_a_case`) inks its placeholder with the
// painting theme's on_background_muted — theme-roles: all placeholders collapse
// onto the role, none kept. Mounted for real (WidgetApp + headless raster); the
// green a placeholder ADDS over the same widget without one must be the branded
// role, light + dark. A cascade-derived or alpha-dimmed ink adds none → RED.
#[test]
fn every_placeholder_inks_the_muted_role() {
    use openapp_widget::{Widget, WidgetApp};
    use openapp_widgets::{column, spacer_of};

    use crate::placeholder_support::{placeholder_cases, PlaceholderCase};

    fn greens(case: &PlaceholderCase, theme: &Theme, placeholder: &'static str) -> usize {
        let build = case.build;
        let app = WidgetApp::new(move || {
            let child: Box<dyn Widget> = build(placeholder, false);
            WidgetApp::root(
                column()
                    .child(spacer_of(24.0))
                    .child(openapp_widgets::row().child(spacer_of(24.0)).child(child)),
            )
        })
        .theme(Signal::new(theme.clone()));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 480.0,
                height: 320.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        (case.prepare)(&mut h);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.framebuffer_rgba()
            .chunks_exact(4)
            .filter(|px| {
                let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
                g > r + 60 && g > b + 60
            })
            .count()
    }

    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in placeholder_cases() {
            for (mode, mut theme, brand) in [
                ("light", Theme::light(), Color::rgb(0x00, 0x80, 0x00)),
                ("dark", Theme::dark(), Color::rgb(0x40, 0xFF, 0x40)),
            ] {
                theme.on_background_muted = brand;
                let with = greens(&case, &theme, "Search");
                let without = greens(&case, &theme, "");
                if with < without + 20 {
                    offenders.push(format!(
                        "{} ({mode}): the placeholder adds {} branded-muted pixels \
                         ({with} with, {without} without) — its ink is not \
                         `on_background_muted`",
                        case.name,
                        with.saturating_sub(without)
                    ));
                }
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} placeholder(s) do not ink the muted role:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
