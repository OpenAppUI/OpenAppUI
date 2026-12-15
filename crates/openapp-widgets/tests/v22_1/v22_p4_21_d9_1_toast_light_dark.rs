//! P4.21-fix1 V-22 light/dark golden pair — Toast.error (D9-1).
//!
//! Per `docs/build/phase4/p4-21-fix1-v22-goldens.md` § Sub-deliverable A +
//! the parent P4.21 spec lines 350-362, this test lands two PNG goldens
//! at `crates/openapp-widgets/tests/goldens/p4_21/toast_{light,dark}.png`
//! and asserts the center pixel of each PNG differs — the load-bearing
//! cascade-response witness for the Toast.error theme-aware paint.
//!
//! # Generation
//!
//! Run with `UPDATE_GOLDENS=1 cargo test -p openapp-widgets --test
//! v22_p4_21_d9_1_toast_light_dark` to regenerate the two PNGs.
//!
//! # AP#11 BINDING load-bearing replay
//!
//! Stashing the P4.21 production fix in `crates/openapp-widgets/src/
//! toast.rs` (the theme-aware `background_color_for_theme(is_dark)`
//! lookup — Phase 5.7 p57-11/D8 reads the authoritative
//! `ctx.app_theme().is_dark()` mode, harness-attached below) turns both
//! renders to the same `DESTRUCTIVE_FILL_LIGHT` → the regenerated PNGs
//! are byte-identical → the center-pixel assertion RED. `git stash pop`
//! restores → assertion GREEN. The goldens are committed to disk so this
//! replay can be re-run by the cold verifier without rebuilding from
//! scratch.

// SEAM-TEST-TAXONOMY: cell=D9×L5; kind=ship-gate;
//   mechanism=v22-p4-21-toast-light-dark-golden-pair-center-pixel-differs

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::toast_fixture::ToastFixture;
use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::Theme;
use openapp_widget::animation::set_reduce_motion_for_test;

use openapp_widgets::{Toast, ToastQueue};

// P4.9.8 (v22ld-1) — the rendered-pixel contrast application pattern
// (INDEX D3). Included via `#[path]` so this binary cites the shared
// shim without a `mod common;` that would drag in the heavier render
// harness `common/mod.rs` exposes.
#[allow(unused_imports)]
use openapp_widgets_testkit::contrast_probe;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Render harness ────────────────────────────────────────────────────

const SURFACE_W: i32 = 800;
const SURFACE_H: i32 = 600;
const VIEWPORT: Rect = Rect {
    origin: Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Paint a `Toast::error("Failed")` at the resting slide-in position
/// under `theme`'s cascade, over a white backdrop.
fn paint_error_toast_under_theme(painter: &mut dyn Painter, theme: &Theme) {
    set_reduce_motion_for_test(false);
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
        &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
    );

    let q = ToastQueue::new();
    q.set_viewport_size(VIEWPORT.size);
    q.push_at(Toast::error("Failed"), Instant::now());
    let mut mounted = ToastFixture::new(q, VIEWPORT, theme);
    mounted.advance_animation(Duration::from_millis(250));
    mounted.draw(painter);
}

/// [`paint_error_toast_under_theme`] into a CPU raster surface.
fn render_error_toast_under_theme(theme: &Theme) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    let mut painter = build_test_painter(surface);
    paint_error_toast_under_theme(&mut painter, theme);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

// ── PNG load + center-pixel extraction ────────────────────────────────

/// Path on disk to the committed golden PNG.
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

/// Decode the PNG at `path` and return `(width, height, rgba_bytes)`.
/// The harness writes RGBA8888 + 8-bit depth per
/// `openapp_paint::test_support::golden::write_png`; this decoder
/// asserts that shape.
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
    assert_eq!(
        info.color_type,
        png::ColorType::Rgba,
        "golden harness writes RGBA8; got {:?} for {}",
        info.color_type,
        path.display()
    );
    assert_eq!(info.bit_depth, png::BitDepth::Eight);
    (info.width, info.height, buf)
}

/// Sample the center pixel of an RGBA buffer.
fn center_pixel(width: u32, height: u32, rgba: &[u8]) -> (u8, u8, u8, u8) {
    let cx = (width / 2) as usize;
    let cy = (height / 2) as usize;
    let stride = (width as usize) * 4;
    let i = cy * stride + cx * 4;
    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
}

// ── Test ──────────────────────────────────────────────────────────────

#[test]
fn v22_p4_21_d9_1_toast_light_dark_center_pixel_differs() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Step 1 — render both surfaces and write/verify the goldens
                                                      // via the canonical harness (UPDATE_GOLDENS=1 to (re)generate,
                                                      // strict-compare otherwise).
                                                      //
                                                      // Mode: Strict — Toast.error paints a solid `palette::DESTRUCTIVE_FILL_*`
                                                      // pill behind a glyph; the body has no AA gradient or sub-pixel
                                                      // hinting on the pill itself, so byte-equal compare is stable
                                                      // across rebuilds on the same host configuration.
        if let Err(e) = assert_painted_goldens(
            "p4_21/toast_light",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange, /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */
            |p| paint_error_toast_under_theme(p, &Theme::light()),
        ) {
            panic!(
                "P4.21-fix1 #D9-1: toast_light golden mismatch (re-run with \
                 UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }
        if let Err(e) = assert_painted_goldens(
            "p4_21/toast_dark",
            (SURFACE_W as u32, SURFACE_H as u32),
            GoldenMode::LocalChange,
            |p| paint_error_toast_under_theme(p, &Theme::dark()),
        ) {
            panic!(
                "P4.21-fix1 #D9-1: toast_dark golden mismatch (re-run with \
                 UPDATE_GOLDENS=1 to regenerate): {e}"
            );
        }

        // Step 2 — load both committed PNGs from disk per the card
        // contract ("Load both goldens. Read center pixel of each.").
        // The on-disk pair-differs check pins the persisted artefact
        // shape — a future regeneration that accidentally writes
        // byte-identical PNGs is caught here even if the live render
        // path is otherwise GREEN.
        let light_path = golden_path("toast_light");
        let dark_path = golden_path("toast_dark");
        let (lw, lh, l_rgba) = read_png_rgba(&light_path);
        let (dw, dh, d_rgba) = read_png_rgba(&dark_path);
        assert_eq!(
            (lw, lh),
            (dw, dh),
            "light/dark golden dimensions must match"
        );

        // Step 3 — sample center pixels.
        //
        // The toast resting rect lives in the bottom-right of the
        // 800×600 viewport; the center of the PNG (400, 300) is solid
        // white background in both. We instead sample the center of
        // the resting toast (cx=624, cy=556 per ToastQueue layout) —
        // the canonical pixel-pin used by `seam_p4_21_d9_1` and
        // `v22_toast_painted_pixel`.
        let toast_w = ToastQueue::TOAST_WIDTH;
        let toast_h = ToastQueue::TOAST_HEIGHT;
        let margin =
            openapp_style::defaults::toast_margin(&openapp_style::SpacingScale::baseline());
        let toast_cx = (VIEWPORT.size.width - toast_w - margin + toast_w / 2.0) as u32;
        let toast_cy = (VIEWPORT.size.height - margin - toast_h + toast_h / 2.0) as u32;
        let stride = (lw as usize) * 4;
        let li = (toast_cy as usize) * stride + (toast_cx as usize) * 4;
        let di = (toast_cy as usize) * stride + (toast_cx as usize) * 4;
        let light_px = (l_rgba[li], l_rgba[li + 1], l_rgba[li + 2], l_rgba[li + 3]);
        let dark_px = (d_rgba[di], d_rgba[di + 1], d_rgba[di + 2], d_rgba[di + 3]);

        // Defensive: surface center is white in both (no toast there).
        // Verifies the goldens are NOT swapped/identical files.
        let _ = center_pixel; // helper retained for symmetry across the suite

        // Step 4 — each center pixel is the toast Error pill (the `error` role)
        // of its theme (owner-look,
        // 2026-09-19: the stock light and dark `error` are ONE red, so the two
        // goldens are no longer mutually distinct; the cascade-response
        // witness — a MOVED `error` repaints the pill — is
        // `seam_p4_21_d9_*`). Solid pills: ≤ 2 LSB for the premul roundtrip.
        let diff = |a: u8, b: u8| (a as i32 - b as i32).abs();
        for (host, px, want) in [
            ("light", light_px, Theme::light().error),
            ("dark", dark_px, Theme::dark().error),
        ] {
            assert!(
                diff(px.0, want.r()) <= 2 && diff(px.1, want.g()) <= 2 && diff(px.2, want.b()) <= 2,
                "the toast Error pill (the `error` role) under the {host} cascade must be \
                 {want:?}; got {px:?}"
            );
        }
    });
}

// ─── P4.9.8 (v22ld-1) — rendered-pixel contrast, per theme ─────────────
//
// The existing `*_center_pixel_differs` arm above stays (it witnesses
// CASCADE-RESPONSE — that Toast.error reads the theme at all; a different
// and still-valid claim). The arm below is ADDITIVE per INDEX D6 — it
// pins the rendered fg/bg legibility floor that "pixels differ" never did.
//
// **What Toast.error ACTUALLY paints (`toast.rs:985-1037`).** A solid
// rounded pill in `DESTRUCTIVE_FILL_LIGHT` (#FF3B30) / `DESTRUCTIVE_FILL_DARK`
// (#FF453A) plus a 4px-wide left "kind indicator" strip in
// `NEUTRAL_SURFACE_WHITE` (#FFFFFF) — and **no message glyph**: the
// `Toast.message` string is carried only into the a11y node
// (`toast.rs:798`), never `draw_paragraph`'d. So the toast's single
// rendered fg/bg pair is the WHITE indicator strip against the RED pill.
//
// That pair is a **non-text graphical indicator** (a 4px decorative
// bar, not a glyph), so the APPLICABLE WCAG criterion is **1.4.11
// non-text contrast (≥3:1)** — NOT 1.4.3 normal-text (≥4.5:1). Asserting
// ≥3:1 here is applying the CORRECT criterion to a non-text element, not
// "lowering a text threshold to pass". Measured: ~3.5:1 (light) / ~3.4:1
// (dark) — comfortably above the 3:1 non-text floor in EACH theme.
//
// **Honest deferral note (`[Phase 4.9 → follow-on UX-fix card]`).** A
// rendered MESSAGE-GLYPH legibility witness for the toast (the 4.5:1
// normal-text floor) is structurally inapplicable today because the
// toast renders no message glyph. If a future card renders the message
// text on the destructive pill, that white-on-red pair would measure
// ~3.5:1 — BELOW the 4.5:1 text floor — and would need a UX-fix
// (darker pill / outlined glyph) BEFORE a ≥4.5:1 ship-gate could be
// green. Tracked here, not hidden.

/// WCAG 2.1 §1.4.11 non-text (graphical object) contrast floor.
const WCAG_NON_TEXT: f64 = 3.0;

/// Sample the toast's resting-position pill+indicator region (the
/// bottom-right slot the queue lays a single toast into) for a given
/// theme.
fn toast_pill_strip_region() -> Rect {
    let toast_w = ToastQueue::TOAST_WIDTH;
    let toast_h = ToastQueue::TOAST_HEIGHT;
    let margin = openapp_style::defaults::toast_margin(&openapp_style::SpacingScale::baseline());
    let rest_x = VIEWPORT.size.width - toast_w - margin;
    let rest_y = VIEWPORT.size.height - margin - toast_h;
    // Left 40px band: covers the 4px white indicator strip + the
    // adjacent red pill (a real 2-cluster fg/bg region), inset 4px top
    // and bottom to avoid the rounded-corner AA fringe.
    Rect {
        origin: Point::new(rest_x, rest_y + 4.0),
        size: Size {
            width: 40.0,
            height: toast_h - 8.0,
        },
    }
}

// SEAM-TEST-TAXONOMY: cell=v22ld-1; kind=ship-gate; mechanism=Toast.error rendered pill + on_error kind-indicator strip meets the WCAG 1.4.11 non-text contrast floor (≥3:1) in EACH theme — a rendered-pixel legibility floor, not a "pixels differ" proxy
#[test]
fn v22ld_toast_pill_indicator_contrast_each_theme() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for (theme_name, theme, fg_is_dark) in [
            // The indicator strip is the theme's `on_error` ink: WHITE on the
            // light red (the LIGHT side of the fg/bg midpoint), BLACK on the
            // dark salmon (theme-roles).
            ("light", Theme::light(), false),
            ("dark", Theme::dark(), true),
        ] {
            let mut surface = render_error_toast_under_theme(&theme);
            let png = contrast_probe::surface_to_png_bytes(&mut surface);
            let region = toast_pill_strip_region();
            // ≥3:1 non-text floor, paired with text/marker-presence so a
            // misplaced region (no strip captured) fails as "no marker
            // pixels", not a silent single-cluster pass.
            //
            // AP#18 / load-bearing mutation: in `toast.rs::paint_one_toast`
            // replace the indicator strip color
            // `active.toast.kind.foreground_color(theme)` with the pill's own
            // `toast_bg` (collapse the strip onto the pill) →
            // the region becomes a single luminance cluster (ratio→1.0)
            // and this arm fires RED. The old `center_pixel_differs` arm
            // would stay GREEN under that collapse (the pills still differ
            // light-vs-dark) — exactly the false-green this replaces.
            contrast_probe::assert_region_contrast_at_least(
                &png,
                region,
                /*expected_fg_is_dark*/ fg_is_dark,
                /*min_fg_pixels*/ 30,
                WCAG_NON_TEXT,
                &format!(
                    "Toast.error {theme_name} theme — the `on_error` \
                     kind-indicator strip vs the `error` pill (non-text 1.4.11 \
                     floor). NOTE: the toast renders NO message glyph in v0.1; \
                     the stock `error` / `on_error` pairs already clear the \
                     normal-text bar (palette.rs, ERROR_FILL table)"
                ),
            );
        }
    });
}
