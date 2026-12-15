//! P4.22-fix1 — V-22 PNG goldens for Combobox pseudo-states.
//!
//! Per §3.15: Combobox is text-field-shape — all 4 states AP#15 BINDING.
//!
//! combobox-contrast re-target — Phase 4.12 (P4.12.14). The former P4.29 Sub-D
//! idle/light contrast assertion (x∈[20,200], y∈[30,70]) measured the grey
//! TEST-FIXTURE backdrop vs the widget's white surface (NO TEXT in the region,
//! ≈3.87:1) and was UN-GREENABLE in place. P4.12.14 re-targeted it (see the
//! inline `[P4.12.14] RE-TARGET` arm below) to a field-interior golden-drift
//! check; the genuine rendered-pixel contrast floors are now owned by the two
//! dedicated witnesses `v22_p4_22_combobox_placeholder_contrast.rs` (the real
//! placeholder defect, fixed) + `v22_p4_22_combobox_value_text_contrast.rs`
//! (GREEN control). The un-greenable surface-vs-backdrop assertion was NOT
//! force-passed.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget};
use openapp_widgets::Combobox;

// P4.29 Sub-D — WCAG AA threshold for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

/// P4.29 Sub-D — capture surface as PNG bytes for the contrast helper.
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

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 120;

fn paint_into<W>(
    painter: &mut dyn Painter,
    widget: &W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) where
    W: Widget + 'static,
{
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    };
    let fixture = openapp_widgets_testkit::PaintFixture::new(app_theme).pseudo_state(bit);
    openapp_widgets_testkit::paint_prepared_fixture((widget, bounds, &fixture), painter);
}

fn paint_to_surface<W>(
    widget: W,
    bit: openapp_widget::PseudoBits,
    app_theme: &Theme,
) -> skia_safe::Surface
where
    W: Widget + 'static,
{
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
    paint_into(&mut painter, &widget, bit, app_theme);
    drain_test_painter(painter).expect("surface")
}

fn read_buf(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let row = (w * 4) as usize;
    let ok = surface.read_pixels(&info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed");
    buf
}

const AP15_DELTA_FLOOR: usize = 500;

fn assert_ap15_differential(widget: &str, state: &str, theme: &str, idle: &[u8], engaged: &[u8]) {
    let d = idle
        .iter()
        .zip(engaged.iter())
        .filter(|(a, b)| a != b)
        .count();
    // P4.9.1 pg-2 (B2) — BOUNDED differential (replaces the weak `d > 0`).
    // The engaged-vs-idle differing-pixel count must clear a per-state floor
    // so a single-pixel anti-alias jitter no longer satisfies the witness.
    // Measured real per-state deltas are >=3276 px (focus-ring band) up to
    // >47k (whole-widget overlay); AP15_DELTA_FLOOR=500 sits ~6x above the
    // smallest real delta and ~50x above AA noise. AP#18: shrink the engaged
    // delta to ~1 px (near-identical engaged surface) -> RED where `d>0` was
    // GREEN.
    assert!(
        d >= AP15_DELTA_FLOOR,
        "{widget} / {state} / {theme}: AP#15 BINDING (P4.9.1 B2 bounded) — paint \
         body did NOT differentiate the engaged pseudo-state from idle by \
         the per-state floor: differing_pixels={d} < \
         AP15_DELTA_FLOOR={floor}. A `d>0`-passing one-pixel jitter is NOT \
         a witness that the pseudo-state reached the visual. Per P4.22 §3.15.",
        floor = AP15_DELTA_FLOOR,
    );
}

// SEAM-TEST-TAXONOMY: cell=D8×L4×pseudo-state; kind=golden-pixel; mechanism=arena.pseudo_state_bits(id); SEAM-WITNESS-REVERT-ENV=mutate-pseudo-bit-to-zero
#[test]
fn p4_22_v22_combobox_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            for theme_dark in [false, true] {
                let tname = if theme_dark { "dark" } else { "light" };
                // P5.7 p57-11: the resolved `Theme` for the HARNESS ATTACH
                // (feeds the converted chrome/ring/placeholder mode read).
                let app_theme = if theme_dark {
                    Theme::dark()
                } else {
                    Theme::light()
                };

                let text: Signal<String> = Signal::new(String::new());
                let options: Signal<Vec<&'static str>> = Signal::new(vec!["a", "b"]);
                let build = || {
                    Combobox::new(text.clone())
                        .options(options.clone())
                        .option_label(|s: &&'static str| (*s).to_string())
                };

                let mut idle_surface = paint_to_surface(build(), 0, &app_theme);
                let idle_buf = read_buf(&mut idle_surface);
                // P4.9.1 pg-1 (A1) — ENFORCE the verdict:
                // a committed-PNG drift / paint regression now panics.
                // AP#18 revert-replay: channel-shift the committed PNG → RED.
                let name = format!("p4_22/combobox/idle_{tname}");
                assert_painted_goldens(
                    &name,
                    (SURFACE_W as u32, SURFACE_H as u32),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, &build(), 0, &app_theme),
                )
                .unwrap_or_else(|e| panic!("{name}: {e}"));

                // P4.12.14 — RE-TARGET.
                // The original region (x∈[20,200], y∈[30,70]) straddled the
                // field interior (white, y∈[10,38]) and the 50%-grey TEST
                // FIXTURE backdrop (rgb 0x80, y>38). Its two clusters were
                // surface-vs-backdrop — a pure scaffolding artifact (≈3.87:1),
                // NOT text contrast: this build uses an EMPTY `text` Signal and
                // NEVER calls `.placeholder(...)` (build closure above), so the
                // `if !display_text.is_empty()` guard (combobox.rs:894) draws NO
                // glyph. No palette fix can clear 4.5:1 between a white field
                // surface and an arbitrary grey fixture backdrop. Re-target the
                // sample to the FIELD INTERIOR (input_rect = origin (10,10) ×
                // INPUT_HEIGHT=28 → y∈[10,38]; sample y∈[13,35], clear of the
                // 4px corner radius + the right-edge chevron) so the band
                // measures glyph-vs-surface. With no glyph the interior is a
                // single uniform cluster → the tolerant `SingleClusterRegion`
                // arm (a glyph-absent empty field rendering no text is correct,
                // not a defect). The rendered-pixel placeholder + value-text
                // contrast floors are now owned by the two dedicated witnesses
                // (v22_p4_22_combobox_placeholder_contrast.rs /
                // v22_p4_22_combobox_value_text_contrast.rs), which sample a
                // glyph band fully inside the field. Goldens + the 4-state
                // AP#15 differential block below are untouched.
                let region = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(18.0, 13.0),
                    size: Size {
                        width: 150.0,
                        height: 22.0,
                    },
                };
                let png = surface_to_png_bytes(&mut idle_surface);
                match region_contrast_ratio(&png, region) {
                    Err(ContrastError::SingleClusterRegion { .. }) => eprintln!(
                        "[P4.12.14] Combobox idle/{tname}: field interior uniform \
                         — empty Combobox value + no placeholder renders no text \
                         (expected). Rendered-pixel contrast is owned by the \
                         dedicated placeholder/value-text witnesses."
                    ),
                    Ok(ratio) => assert!(
                        ratio >= WCAG_AA_NORMAL_TEXT,
                        "[P4.12.14] Combobox idle/{tname}: any 2-cluster band \
                         INSIDE the field interior (e.g. an unexpected glyph) \
                         must still clear {WCAG_AA_NORMAL_TEXT}:1 (WCAG AA); got \
                         {ratio:.2}. (This build draws no glyph; a 2-cluster \
                         result here means the geometry changed.)"
                    ),
                    Err(e) => panic!("[P4.12.14] contrast helper failed: {e}"),
                }

                // Card `w3-33`: the trigger IS an editable text field, so its
                // box is the text family's (`defaults::text_field_slots`: no
                // pointer rungs) — a stamped HOVER / PRESSED bit leaves it
                // EXACTLY as idle (the NumberField shape). Their goldens are
                // gone with the trigger's retired hover / pressed wash.
                for (bit, state) in [(pseudo::HOVER, "hover"), (pseudo::PRESSED, "pressed")] {
                    let mut surf = paint_to_surface(build(), bit, &app_theme);
                    let eng_buf = read_buf(&mut surf);
                    assert!(
                        eng_buf == idle_buf,
                        "Combobox / {state} / {tname}: a stamped {state} bit changed the \
                         box — the text family's box has no pointer rung"
                    );
                }

                // The states the box paints, AP#15 BINDING per §3.9.
                for (bit, state) in [(pseudo::FOCUS, "focus"), (pseudo::DISABLED, "disabled")] {
                    let mut surf = paint_to_surface(build(), bit, &app_theme);
                    let eng_buf = read_buf(&mut surf);
                    assert_ap15_differential("Combobox", state, tname, &idle_buf, &eng_buf);
                    // P4.9.1 pg-1 (A1) — ENFORCE the verdict.
                    let name = format!("p4_22/combobox/{state}_{tname}");
                    assert_painted_goldens(
                        &name,
                        (SURFACE_W as u32, SURFACE_H as u32),
                        GoldenMode::LocalChange,
                        |p| paint_into(p, &build(), bit, &app_theme),
                    )
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                }
            }
        });
    });
}
