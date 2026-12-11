//! P4.21-fix1 V-22 light/dark golden pair — Combobox open dropdown
//! (REACT-2).
//!
//! Per `docs/build/phase4/p4-21-fix1-v22-goldens.md` § Sub-deliverable A
//! + the parent P4.21 spec lines 350-362, this test lands two PNG
//!   goldens at `crates/openapp-widgets/tests/goldens/p4_21/
//! combobox_{light,dark}.png` and asserts the center pixel of each
//!   differs.
//!
//! The Combobox dropdown body fills its backdrop with
//! `ctx.app_theme().surface` at `combobox.rs:275` — light cascade resolves
//! `NEUTRAL_SURFACE_WHITE` (#FFFFFF), dark resolves
//! `NEUTRAL_SURFACE_DARK` (#2C2C2E). The REACT-2 fix turned the
//! options / highlighted-index reads from `.peek()` → `.get()`; the
//! cascade-aware fill is the v0.1 published behavior the goldens pin.
//!
//! B#14: captures the actual allocated popup body through the receiving
//! runtime. References are updated only after explicit old/new review.

// SEAM-TEST-TAXONOMY: cell=D9×L5; kind=ship-gate;
//   mechanism=v22-p4-21-combobox-light-dark-golden-pair-center-pixel-differs

#![forbid(unsafe_code)]

use std::path::PathBuf;

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_golden_with, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widgets::Combobox;

// P4.9.8 (v22ld-1) — rendered-pixel contrast application pattern (D3).
#[allow(unused_imports)]
use openapp_widgets_testkit::contrast_probe;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Render harness ────────────────────────────────────────────────────

/// Capture the actual receiving popup body through the production runtime
/// walk, cropped to its native allocation; no detached body twin exists.
/// Each parallel test owns a capture subdirectory so dump validation never
/// reads another test's partially written evidence.
fn render_combobox_under_theme(theme: &Theme, evidence_case: &str) -> skia_safe::Surface {
    let options = Signal::new(vec![
        "alpha".to_owned(),
        "beta".to_owned(),
        "gamma".to_owned(),
    ]);
    let combo = Combobox::new(Signal::new(String::new()))
        .options(options)
        .option_label(|s: &String| s.clone());
    let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount_placed(
        combo,
        openapp_geo::Rect::new(20.0, 20.0, 200.0, 32.0),
        Size {
            width: 800.0,
            height: 600.0,
        },
        theme.clone(),
    );
    probe.harness_mut().press_key(openapp_platform::Key::Tab);
    probe
        .harness_mut()
        .press_key(openapp_platform::Key::ArrowDown);
    probe.frames(3);
    let bodies = probe
        .harness_mut()
        .find(openapp_platform::query::Query::type_name("ComboboxBody"));
    assert_eq!(bodies.len(), 1, "one actual receiving-runtime popup body");
    let body = bodies[0].owner;
    if let Some(out) = std::env::var_os("OPENAPP_REFERENCE_OUTPUT") {
        let mode = if theme.is_dark() { "dark" } else { "light" };
        openapp_widgets_testkit::dump::dump_with_traces(
            probe.harness_mut(),
            &std::path::PathBuf::from(out)
                .join("v22-combobox")
                .join(evidence_case)
                .join(format!("combobox-{mode}")),
            None,
        )
        .unwrap();
    }
    let bounds = probe
        .harness_mut()
        .widget_bounds(body)
        .expect("actual popup allocation");
    assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
    let info = skia_safe::ImageInfo::new_n32_premul(
        (
            bounds.size.width.ceil() as i32,
            bounds.size.height.ceil() as i32,
        ),
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    surface
        .canvas()
        .translate((-bounds.origin.x, -bounds.origin.y));
    let mut painter = build_test_painter(surface);
    let window = probe.harness_mut().window_id();
    let runtime = probe.harness_mut().app_mut().runtime_mut(window).unwrap();
    runtime.mark_root_paint_dirty_window_scoped();
    openapp_widgets_testkit::paint_prepared_fixture(runtime, &mut painter);
    let mut surface = drain_test_painter(painter).expect("actual popup surface");
    if let Some(out) = std::env::var_os("OPENAPP_COMBOBOX_LOOK") {
        let mode = if theme.is_dark() { "dark" } else { "light" };
        let file = std::path::PathBuf::from(out)
            .join("v22-combobox")
            .join(evidence_case)
            .join(format!("combobox_{mode}.new.png"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        openapp_paint::test_support::golden::write_surface_png(&mut surface, &file).unwrap();
        let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/goldens/p4_21")
            .join(format!("combobox_{mode}.png"));
        let (ow, oh, old_rgba) = openapp_paint::test_support::golden::read_png(&old).unwrap();
        let (nw, nh, new_rgba) = openapp_paint::test_support::golden::read_png(&file).unwrap();
        assert!(
            ow >= nw && oh >= nh,
            "actual allocation fits the old forced canvas"
        );
        let mut overlap = Vec::with_capacity((nw * nh * 4) as usize);
        for row in 0..nh as usize {
            let start = row * ow as usize * 4;
            overlap.extend_from_slice(&old_rgba[start..start + nw as usize * 4]);
        }
        openapp_widgets_testkit::sheet::compare(
            openapp_widgets_testkit::sheet::Image {
                name: "legacy common region",
                kind: openapp_widgets_testkit::sheet::ImageKind::Component,
                width: nw,
                height: nh,
                rgba: &overlap,
            },
            openapp_widgets_testkit::sheet::Image {
                name: "actual popup allocation",
                kind: openapp_widgets_testkit::sheet::ImageKind::Component,
                width: nw,
                height: nh,
                rgba: &new_rgba,
            },
            &file.with_extension("sheet.png"),
            4,
        )
        .unwrap();
    }
    surface
}

#[test]
fn combobox_actual_popup_reference_capture() {
    if !openapp_env::configured("OPENAPP_COMBOBOX_LOOK")
        && !openapp_env::configured("OPENAPP_REFERENCE_OUTPUT")
    {
        return;
    }
    on_main(|| {
        openapp_text::test_font::install_test_font();
        for theme in [Theme::light(), Theme::dark()] {
            let _ = render_combobox_under_theme(&theme, "reference-capture");
        }
    });
}

// ── PNG load + center-pixel extraction ────────────────────────────────

fn golden_path(name: &str) -> PathBuf {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set by cargo");
    crate::host_golden_path(
        PathBuf::from(manifest)
            .join("tests")
            .join("goldens")
            .join("p4_21")
            .join(format!("{name}.png")),
    )
}

fn read_png_rgba(path: &std::path::Path) -> (u32, u32, Vec<u8>) {
    let file =
        std::fs::File::open(path).unwrap_or_else(|e| panic!("open golden {}: {e}", path.display()));
    let buf_reader = std::io::BufReader::new(file);
    let decoder = png::Decoder::new(buf_reader);
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|e| panic!("read PNG header {}: {e}", path.display()));
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| panic!("decode PNG frame {}: {e}", path.display()));
    buf.truncate(frame.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    (info.width, info.height, buf)
}

fn center_pixel(width: u32, height: u32, rgba: &[u8]) -> (u8, u8, u8, u8) {
    let cx = (width / 2) as usize;
    let cy = (height / 2) as usize;
    let stride = (width as usize) * 4;
    let i = cy * stride + cx * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
}

// ── Test ──────────────────────────────────────────────────────────────

#[test]
fn v22_p4_21_react_2_combobox_light_dark_center_pixel_differs() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut light = render_combobox_under_theme(&Theme::light(), "center-pixel");
        if let Err(e) = assert_golden_with(
            "p4_21/combobox_light",
            &mut light,
            GoldenMode::LocalChange, /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */
        ) {
            panic!(
                "P4.21-fix1 #REACT-2: combobox_light golden mismatch \
                 (re-run with UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }
        let mut dark = render_combobox_under_theme(&Theme::dark(), "center-pixel");
        if let Err(e) =
            assert_golden_with("p4_21/combobox_dark", &mut dark, GoldenMode::LocalChange)
        {
            panic!(
                "P4.21-fix1 #REACT-2: combobox_dark golden mismatch \
                 (re-run with UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }

        let light_path = golden_path("combobox_light");
        let dark_path = golden_path("combobox_dark");
        let (lw, lh, l_rgba) = read_png_rgba(&light_path);
        let (dw, dh, d_rgba) = read_png_rgba(&dark_path);
        assert_eq!(
            (lw, lh),
            (dw, dh),
            "light/dark golden dimensions must match"
        );

        let light_px = center_pixel(lw, lh, &l_rgba);
        let dark_px = center_pixel(dw, dh, &d_rgba);

        // light surface fill = NEUTRAL_SURFACE_WHITE (#FFFFFF)
        // dark  surface fill = NEUTRAL_SURFACE_DARK  (#2C2C2E)
        let diff = |a: u8, b: u8| (a as i32 - b as i32).abs();
        let max_channel_diff = diff(light_px.0, dark_px.0)
            .max(diff(light_px.1, dark_px.1))
            .max(diff(light_px.2, dark_px.2));
        assert!(
            max_channel_diff >= 2,
            "P4.21-fix1 #REACT-2: combobox_light and combobox_dark \
             center pixels must differ (cascade-response witness via \
             `ctx.app_theme().surface` fill). Got light={light_px:?} \
             dark={dark_px:?} max_channel_diff={max_channel_diff}. \
             Stashing the P4.21 combobox-paint cascade fix turns this RED."
        );
    });
}

// ─── P4.9.8 (v22ld-1) — rendered-pixel contrast, per theme ─────────────
//
// The existing `*_center_pixel_differs` arm above stays (D6). The arm
// below is ADDITIVE: it pins the open-list option text's rendered fg/bg
// legibility against the dropdown surface.
//
// **What the open Combobox dropdown ACTUALLY paints
// (`combobox.rs:267-316`).** `fill_rrect(bounds, 6.0, &ctx.app_theme().surface)`
// for the dropdown backdrop; each option label is drawn at
// `fg = ctx.theme.color` (`combobox.rs:272`). So an option label is
// `theme.color` over `theme.surface` — black-on-white in light,
// white-on-dark-surface in dark.
//
// Measured: ~7.7:1 (light) / ~11.9:1 (dark) — clears 4.5:1 in EACH theme.
// GREEN ship-gate.
//
// AP#18 / load-bearing: revert `combobox.rs:272` `let fg = ctx.theme.color;`
// to a hardcoded literal equal to the surface → the dark-theme arm
// collapses below 4.5:1 / to a single cluster and fires RED. The
// `center_pixel_differs` SHA arm stays GREEN under that revert.

// SEAM-TEST-TAXONOMY: cell=v22ld-1; kind=ship-gate; mechanism=Combobox open-list option label rendered at ctx.theme.color over ctx.app_theme().surface meets WCAG AA (≥4.5:1) in EACH theme — rendered-pixel legibility, not a "pixels differ" proxy
#[test]
fn v22ld_combobox_option_text_contrast_each_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for (theme_name, theme, fg_is_dark) in [
            ("light", Theme::light(), true), // black text on white surface
            ("dark", Theme::dark(), false),  // white text on dark surface
        ] {
            let mut surface = render_combobox_under_theme(&theme, "text-contrast");
            let png = contrast_probe::surface_to_png_bytes(&mut surface);

            // First open-list row ("alpha"). Layout per
            // `combobox.rs:75,287`: rows start at bounds.y + 4, ROW_HEIGHT
            // 24, x inset 4. Sample the first row's label band.
            let region = contrast_probe::region(4.0, 4.0, 200.0, 24.0);

            contrast_probe::assert_region_legible(
                &png,
                region,
                /*expected_fg_is_dark*/ fg_is_dark,
                /*min_fg_pixels*/ 15,
                &format!(
                    "Combobox {theme_name} theme — open-list option label \
                     (ctx.theme.color) over ctx.app_theme().surface"
                ),
            );
        }
    });
}
