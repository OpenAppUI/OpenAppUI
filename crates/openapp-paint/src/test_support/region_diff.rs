//! ROI tolerance-band golden image regression harness.
//!
//! # Background
//!
//! An alternative to the brittle full-image MAE comparator (per
//! [`crate::test_support::golden::GoldenMode::LocalChange`]) with named-
//! region color-mean + std-tolerance assertions. Each `.regions.toml`
//! companion file declares N rectangles + per-region expected mean RGB
//! plus tolerance band. A failing region paints a red-stroke overlay on
//! a `.diff.png` written next to the captured frame.
//!
//! # Why named-region tolerance bands
//!
//! - **Sub-pixel-rounding drift absorption.** Solid-color regions
//!   (buttons, surfaces) get tight tolerance (Δmean < 3); text-rich
//!   regions get loose tolerance (Δmean < 12, Δstd < 8) — drift
//!   absorbed locally without weakening the contract elsewhere.
//!
//! - **High-signal failure semantics.** A regression that touches one
//!   button's backdrop trips ONLY that button's region; the rest of
//!   the goldens pass. The maker sees exactly where the change
//!   occurred.
//!
//! - **Cross-CI-runner stability.** Mac M-series vs x86_64 differ on
//!   font rendering by ~5-10 pixels per glyph; the per-region tolerance
//!   absorbs this without losing the per-region-mean contract.
//!
//! # Schema — `.regions.toml`
//!
//! ```toml
//! # Per-app .regions.toml companion file (lives next to the golden PNG).
//! #
//! # Each [[region]] block declares one named rectangle + per-region
//! # tolerance. The harness asserts:
//! #
//! #   |actual_mean - expected_mean| <= mean_tolerance  (per-channel)
//! #   actual_std <= std_tolerance                       (per-channel)
//! #
//! # Both per-channel; failure on ANY channel of ANY region fails.
//!
//! version = 1                    # Schema version pin (v1 only in B1).
//!
//! [[region]]
//! name = "add_button_base"       # Semantic name; embedded in panic messages.
//! x = 720                        # Top-left x (pixels).
//! y = 460                        # Top-left y (pixels).
//! width = 96                     # Region width (pixels).
//! height = 32                    # Region height (pixels).
//! expected_r = 0                 # Expected per-channel mean (0-255).
//! expected_g = 122
//! expected_b = 255
//! expected_a = 255               # Optional; defaults to 255.
//! mean_tolerance = 3.0           # |Δmean| <= 3.0 per channel.
//! std_tolerance = 2.0            # σ <= 2.0 per channel (solid-color region).
//!
//! [[region]]
//! name = "header_title_text"
//! x = 32
//! y = 24
//! width = 280
//! height = 28
//! expected_r = 0
//! expected_g = 0
//! expected_b = 0
//! mean_tolerance = 12.0          # Text-rich; absorbs font-render drift.
//! std_tolerance = 64.0           # Glyph anti-aliasing produces high std.
//! ```
//!
//! # Public API
//!
//! ```ignore
//! use openapp_paint::test_support::region_diff::assert_regions_match;
//! use std::path::Path;
//!
//! assert_regions_match(
//!     Path::new("/tmp/captured_frame.png"),
//!     Path::new("tests/goldens/demo_apps/todo_baseline.png"),
//!     Path::new("tests/goldens/demo_apps/todo_baseline.regions.toml"),
//! ).expect("regions match");
//! ```
//!
//! On failure the harness writes `<captured_stem>.diff.png` next to
//! the captured frame (e.g., `/tmp/captured_frame.diff.png`) with
//! 4-rect red-stroke borders around the failed regions; the returned
//! [`Diff`] struct embeds expected-mean + actual-mean + Δmean + Δstd
//! values per failed region (via its [`std::fmt::Display`] impl).
//!
//! # Determinism contract
//!
//! Mean / std computations use `f64` accumulators converted to `f32`
//! for the public surface; cross-platform FP-rounding drift is well
//! below the per-region tolerance bands. The harness produces bit-
//! identical `.diff.png` output for identical inputs.
//!
//! # Determinism — region clamping
//!
//! Regions extending past the captured-frame bounds are clamped to
//! the actual frame dimensions before the mean / std pass. A region
//! whose declared rectangle is entirely outside the frame produces a
//! zero-stat record (mean = (0,0,0,0), std = (0,0,0,0)) and passes
//! ANY tolerance band — documented as deliberate (the "soft" overflow
//! behavior).
//!
//! # v1 schema constraints
//!
//! - `mean_tolerance` / `std_tolerance` apply uniformly to all four
//!   RGBA channels. Per-channel-mask v2 schema deferred.
//! - `expected_a` defaults to `255` (most regions are full-opaque).
//! - Empty regions (`width = 0` or `height = 0`) are skipped with a
//!   zero-stat record.
//!
//! # Wiring witness
//!
//! The failing-region overlay consumes `DIAGNOSTIC_RED` as the stroke
//! ink color. Reverting that constant breaks the
//! `fail_path_writes_diff_png_overlay` self-test's red-stroke check.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::Color;

/// The failing-region overlay's stroke ink — pure red `#FF0000FF`, the
/// canonical "this is wrong, look here" signal, chosen for legibility
/// against arbitrary captured-frame content. Test-diff tooling, not a
/// palette colour.
// PALETTE-EXEMPT: region-diff overlay ink, test tooling only.
const DIAGNOSTIC_RED: Color = Color::rgb(0xFF, 0x00, 0x00);

// ─── Schema types ──────────────────────────────────────────────────────

/// Top-level `.regions.toml` schema. One `[[region]]` block per
/// named rectangle.
///
/// `version` is optional and defaults to `1`. The harness rejects any
/// non-`1` version with an explicit panic so a future v2 schema bump
/// cannot silently consume a v1 fixture and produce false-positives.
#[derive(Debug, Deserialize)]
pub struct RegionsFile {
    /// Schema version pin. Optional; defaults to `1`. B1 supports
    /// `version = 1` only.
    #[serde(default = "default_version")]
    pub version: u32,
    /// All declared regions; ≥1 required (the harness asserts).
    pub region: Vec<RegionSpec>,
}

fn default_version() -> u32 {
    1
}

/// One region in the `.regions.toml` file.
///
/// `expected_a` defaults to `255` (full opacity) when omitted. The four
/// `expected_*` fields encode the design-intent per-channel mean; the
/// per-region tolerance bands declare how much the captured frame may
/// drift from that intent. See module-level rustdoc for the semantic
/// model.
#[derive(Debug, Deserialize, Clone)]
pub struct RegionSpec {
    /// Semantic name; embedded in panic messages so the maker sees
    /// which region failed without cross-referencing coordinates.
    pub name: String,
    /// Top-left x coordinate (pixels). Clamped to frame width.
    pub x: u32,
    /// Top-left y coordinate (pixels). Clamped to frame height.
    pub y: u32,
    /// Region width (pixels). Clamped so `x + width <= frame_width`.
    pub width: u32,
    /// Region height (pixels). Clamped so `y + height <= frame_height`.
    pub height: u32,
    /// Expected per-channel red mean (0–255).
    pub expected_r: u8,
    /// Expected per-channel green mean (0–255).
    pub expected_g: u8,
    /// Expected per-channel blue mean (0–255).
    pub expected_b: u8,
    /// Expected per-channel alpha mean (0–255); defaults to `255`.
    #[serde(default = "default_alpha")]
    pub expected_a: u8,
    /// `|Δmean| <= mean_tolerance` per channel — uniform across RGBA.
    pub mean_tolerance: f32,
    /// `σ <= std_tolerance` per channel — uniform across RGBA. Solid-
    /// color regions tighten this to ~2.0; text-rich regions loosen
    /// to ~32–64 (absorbs glyph anti-aliasing std).
    pub std_tolerance: f32,
}

fn default_alpha() -> u8 {
    255
}

// ─── Diff result types ─────────────────────────────────────────────────

/// Per-channel RGBA statistic in `f32` units (0–255 range). Used for
/// both the mean and the std fields on [`RegionDiff`]. Channels are
/// reported in `(r, g, b, a)` order.
pub type ChannelStat = (f32, f32, f32, f32);

/// Per-region diff outcome — captured by [`assert_regions_match`] on
/// every region (not just failures) so the harness can produce both
/// the failed-region overlay + the failure message in one pass.
#[derive(Debug, Clone)]
pub struct RegionDiff {
    /// The region declaration from the `.regions.toml` file.
    pub spec: RegionSpec,
    /// Actual measured per-channel mean (0–255 floats; rgba order).
    pub actual_mean: ChannelStat,
    /// Actual measured per-channel std (0–255 floats; rgba order).
    pub actual_std: ChannelStat,
    /// True iff the region's measured stats fall within tolerance.
    pub passed: bool,
}

/// Top-level harness failure. Returned from [`assert_regions_match`]
/// when one or more regions fail their tolerance band. The
/// [`std::fmt::Display`] impl produces a maker-readable diagnostic
/// (consumed automatically by `.expect()` / `.unwrap()` in `#[test]`
/// bodies).
#[derive(Debug)]
pub struct Diff {
    /// Path to the captured frame PNG (the `actual` input).
    pub captured: PathBuf,
    /// Path to the golden PNG (the cross-check witness — dimensions
    /// only; per-region values come from the TOML).
    pub golden: PathBuf,
    /// Path to the `.regions.toml` file the harness parsed.
    pub regions_toml: PathBuf,
    /// Per-region records for every region that failed its band.
    pub failed: Vec<RegionDiff>,
    /// Filesystem path to the written `.diff.png` overlay.
    pub diff_png_path: PathBuf,
}

impl std::fmt::Display for Diff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "region_diff: {} failed region(s)", self.failed.len())?;
        writeln!(f, "  captured: {}", self.captured.display())?;
        writeln!(f, "  golden:   {}", self.golden.display())?;
        writeln!(f, "  regions:  {}", self.regions_toml.display())?;
        writeln!(f, "  diff PNG: {}", self.diff_png_path.display())?;
        for d in &self.failed {
            let (ar, ag, ab, aa) = d.actual_mean;
            let (sr, sg, sb, sa) = d.actual_std;
            writeln!(
                f,
                "  - {}: expected_mean=({}, {}, {}, {}) actual_mean=({ar:.1}, {ag:.1}, {ab:.1}, {aa:.1}) \
                        actual_std=({sr:.1}, {sg:.1}, {sb:.1}, {sa:.1}) \
                        mean_tol={} std_tol={}",
                d.spec.name,
                d.spec.expected_r,
                d.spec.expected_g,
                d.spec.expected_b,
                d.spec.expected_a,
                d.spec.mean_tolerance,
                d.spec.std_tolerance,
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for Diff {}

// ─── Dimension tolerance helper ─────────────────────────────────────────

/// Default tolerance band (fraction, NOT percent) for the captured-vs-
/// golden dimension check applied inside [`assert_regions_match`].
///
/// 2.5% absorbs the known per-frame dimension drift sources documented
/// during P4 theme-cascade stabilization:
///
/// - **Chrome height variance from theme cascade.** Light vs dark
///   palette changes the menu-bar baseline ascent by 1-2 px which
///   feeds back into total window height through the chrome layout
///   contribution.
/// - **Menu-bar height drift.** macOS reports different menu-bar
///   heights between displays with different scale factors / Retina
///   density; cargo-test workers don't see the same primary display
///   the golden was captured against, so the chrome contribution
///   shifts by up to ~8 px (≈0.5% of a typical 1600+ px capture).
/// - **HiDPI rounding.** Logical→physical conversion at non-integral
///   scale factors (e.g., 1.5×) rounds frame edges to the nearest
///   physical pixel; a 1600 px logical capture comes back as either
///   2400 or 2401 physical px depending on the rounding boundary.
///
/// The tolerance is INTENTIONALLY loose enough to keep the smoke
/// harness GREEN under those benign drift sources, but tight enough
/// to still fail a real regression (a missing widget, a layout
/// collapse, an axis swap; all of which produce ≥10% deltas).
pub const DIMENSION_TOLERANCE_PCT: f32 = 0.025;

/// Return the per-channel (width-or-height) delta as a fraction of the
/// golden dimension. Used for both the boolean band check + the
/// error-message diagnostic.
///
/// `golden_dim` is floored to `1.0` to avoid divide-by-zero for
/// degenerate (empty) goldens.
#[inline]
fn dimension_delta_pct(captured_dim: u32, golden_dim: u32) -> f32 {
    let c = captured_dim as f32;
    let g = (golden_dim as f32).max(1.0);
    (c - g).abs() / g
}

/// Return true if `captured` is within `tolerance_pct` (a fraction in
/// `[0.0, 1.0]`, NOT a percent) of `golden` in BOTH width AND height.
///
/// # Examples
///
/// ```ignore
/// # use openapp_paint::test_support::region_diff::dimensions_within_tolerance;
/// // 2400×1650 vs 2400×1642 — Δh = 8/1642 ≈ 0.49% — within 2.5%.
/// assert!(dimensions_within_tolerance((2400, 1650), (2400, 1642), 0.025));
/// // 2400×1700 vs 2400×1642 — Δh = 58/1642 ≈ 3.53% — outside 2.5%.
/// assert!(!dimensions_within_tolerance((2400, 1700), (2400, 1642), 0.025));
/// ```
pub fn dimensions_within_tolerance(
    captured: (u32, u32),
    golden: (u32, u32),
    tolerance_pct: f32,
) -> bool {
    let dw = dimension_delta_pct(captured.0, golden.0);
    let dh = dimension_delta_pct(captured.1, golden.1);
    dw <= tolerance_pct && dh <= tolerance_pct
}

// ─── Public API ─────────────────────────────────────────────────────────

/// Assert that every region declared in `regions_toml_path` of the
/// captured frame at `captured_frame_path` matches the corresponding
/// region of `golden_png_path` within the declared tolerance bands.
///
/// On failure writes `<captured_stem>.diff.png` (next to the captured
/// frame) with 4-rectangle red-stroke borders around the failed
/// regions; returns `Err(Box<Diff>)` with the per-region diagnosis (boxed: the
/// record carries four paths + a vector and trips clippy's `result_large_err` on
/// Windows).
///
/// **Note on the `golden_png_path` argument.** The harness reads BOTH
/// the captured frame AND the golden PNG. The contract is "captured
/// matches the GOLDEN dimensions + the per-region tolerance bands
/// declared in the `.regions.toml`". The `expected_r/g/b/a` fields in
/// the TOML are the AUTHORITATIVE source of truth — they encode design-
/// intent; the golden PNG is the cross-check witness (its dimensions
/// must match the captured frame; per-region values come from TOML).
///
/// # Panics
///
/// - If the TOML file cannot be read or parsed (with explicit message
///   citing the file path).
/// - If the schema `version != 1` (B1 supports v1 only).
/// - If the regions vector is empty (≥1 region required).
/// - If captured and golden PNGs have mismatched dimensions outside
///   the ±2.5% tolerance band (see [`DIMENSION_TOLERANCE_PCT`] +
///   [`dimensions_within_tolerance`]).
///
/// # Determinism
///
/// Per-region stats are computed in `f64` and reported in `f32`; cross-
/// platform FP rounding is absorbed by the per-region tolerance bands.
/// The `.diff.png` overlay is bit-identical for identical inputs.
pub fn assert_regions_match(
    captured_frame_path: &Path,
    golden_png_path: &Path,
    regions_toml_path: &Path,
) -> Result<(), Box<Diff>> {
    // 1. Parse the .regions.toml.
    let toml_text = fs::read_to_string(regions_toml_path).unwrap_or_else(|e| {
        panic!(
            "region_diff: cannot read {}: {e}",
            regions_toml_path.display()
        )
    });
    let regions_file: RegionsFile = toml::from_str(&toml_text).unwrap_or_else(|e| {
        panic!(
            "region_diff: invalid TOML at {}: {e}",
            regions_toml_path.display()
        )
    });
    assert_eq!(
        regions_file.version, 1,
        "region_diff: unsupported .regions.toml version {}; harness supports v1 only",
        regions_file.version
    );
    assert!(
        !regions_file.region.is_empty(),
        "region_diff: .regions.toml at {} declared zero regions; >=1 required",
        regions_toml_path.display()
    );

    // 2. Load captured + golden PNGs into canonical RGBA8 byte buffers.
    let captured_pixels = load_png_rgba(captured_frame_path);
    let golden_pixels = load_png_rgba(golden_png_path);
    assert!(
        dimensions_within_tolerance(
            captured_pixels.dims,
            golden_pixels.dims,
            DIMENSION_TOLERANCE_PCT,
        ),
        "region_diff: captured ({}x{}) outside ±{:.1}% dimension tolerance of golden ({}x{}); \
         Δw = {:.2}%, Δh = {:.2}%",
        captured_pixels.dims.0,
        captured_pixels.dims.1,
        DIMENSION_TOLERANCE_PCT * 100.0,
        golden_pixels.dims.0,
        golden_pixels.dims.1,
        dimension_delta_pct(captured_pixels.dims.0, golden_pixels.dims.0) * 100.0,
        dimension_delta_pct(captured_pixels.dims.1, golden_pixels.dims.1) * 100.0,
    );

    // 3. Per-region: compute actual mean + std on the CAPTURED frame.
    //    Compare against the TOML `expected_*` + tolerance bands.
    let mut diffs = Vec::with_capacity(regions_file.region.len());
    for spec in &regions_file.region {
        let (mean, std) = compute_region_stats(&captured_pixels, spec);
        let passed = within_tolerance(&mean, &std, spec);
        diffs.push(RegionDiff {
            spec: spec.clone(),
            actual_mean: mean,
            actual_std: std,
            passed,
        });
    }

    let failed: Vec<RegionDiff> = diffs.iter().filter(|d| !d.passed).cloned().collect();
    if failed.is_empty() {
        return Ok(());
    }

    // 4. Write the failing-region overlay .diff.png.
    let diff_png_path = diff_png_path_for(captured_frame_path);
    write_overlay(&captured_pixels, &failed, &diff_png_path);

    Err(Box::new(Diff {
        captured: captured_frame_path.to_path_buf(),
        golden: golden_png_path.to_path_buf(),
        regions_toml: regions_toml_path.to_path_buf(),
        failed,
        diff_png_path,
    }))
}

// ─── Internal helpers ───────────────────────────────────────────────────

/// Canonical RGBA8 pixel buffer + dimensions. Internal type — the
/// public `Diff` carries paths, not pixel buffers.
struct PngPixels {
    bytes: Vec<u8>,
    dims: (u32, u32),
}

fn load_png_rgba(path: &Path) -> PngPixels {
    let file = fs::File::open(path)
        .unwrap_or_else(|e| panic!("region_diff: cannot open {}: {e}", path.display()));
    let reader = std::io::BufReader::new(file);
    let decoder = png::Decoder::new(reader);
    let mut reader = decoder
        .read_info()
        .unwrap_or_else(|e| panic!("region_diff: invalid PNG header at {}: {e}", path.display()));
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut buf)
        .unwrap_or_else(|e| panic!("region_diff: PNG decode failed at {}: {e}", path.display()));
    buf.truncate(frame.buffer_size());
    // Canonicalize to RGBA8. Mirrors `golden::read_png`.
    let pixels = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => buf,
        (png::ColorType::Rgb, png::BitDepth::Eight) => {
            let mut rgba = Vec::with_capacity(buf.len() / 3 * 4);
            for chunk in buf.chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 0xFF]);
            }
            rgba
        }
        other => panic!(
            "region_diff: unsupported PNG color/depth combination at {}: {:?} / {:?}; expected RGBA8 or RGB8",
            path.display(),
            other.0,
            other.1
        ),
    };
    PngPixels {
        bytes: pixels,
        dims: (info.width, info.height),
    }
}

/// Compute per-region per-channel mean + std on a single pass over the
/// region's pixels. Clamps the region rectangle to the frame bounds
/// (regions extending past the frame contribute only their overlap).
/// Returns `((0,0,0,0), (0,0,0,0))` for empty / out-of-bounds regions.
fn compute_region_stats(pixels: &PngPixels, spec: &RegionSpec) -> (ChannelStat, ChannelStat) {
    let (w, h) = pixels.dims;
    let x0 = spec.x.min(w);
    let y0 = spec.y.min(h);
    let x1 = spec.x.saturating_add(spec.width).min(w);
    let y1 = spec.y.saturating_add(spec.height).min(h);
    if x1 <= x0 || y1 <= y0 {
        return ((0.0, 0.0, 0.0, 0.0), (0.0, 0.0, 0.0, 0.0));
    }
    let n = ((x1 - x0) as f64) * ((y1 - y0) as f64);
    let row_bytes = (w as usize) * 4;
    let (mut sr, mut sg, mut sb, mut sa) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for yy in y0..y1 {
        for xx in x0..x1 {
            let idx = (yy as usize) * row_bytes + (xx as usize) * 4;
            sr += pixels.bytes[idx] as f64;
            sg += pixels.bytes[idx + 1] as f64;
            sb += pixels.bytes[idx + 2] as f64;
            sa += pixels.bytes[idx + 3] as f64;
        }
    }
    let mr = sr / n;
    let mg = sg / n;
    let mb = sb / n;
    let ma = sa / n;
    // Second pass — per-channel population std.
    let (mut vr, mut vg, mut vb, mut va) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for yy in y0..y1 {
        for xx in x0..x1 {
            let idx = (yy as usize) * row_bytes + (xx as usize) * 4;
            let dr = pixels.bytes[idx] as f64 - mr;
            let dg = pixels.bytes[idx + 1] as f64 - mg;
            let db = pixels.bytes[idx + 2] as f64 - mb;
            let da = pixels.bytes[idx + 3] as f64 - ma;
            vr += dr * dr;
            vg += dg * dg;
            vb += db * db;
            va += da * da;
        }
    }
    let stdr = (vr / n).sqrt();
    let stdg = (vg / n).sqrt();
    let stdb = (vb / n).sqrt();
    let stda = (va / n).sqrt();
    (
        (mr as f32, mg as f32, mb as f32, ma as f32),
        (stdr as f32, stdg as f32, stdb as f32, stda as f32),
    )
}

fn within_tolerance(mean: &ChannelStat, std: &ChannelStat, spec: &RegionSpec) -> bool {
    let dr = (mean.0 - spec.expected_r as f32).abs();
    let dg = (mean.1 - spec.expected_g as f32).abs();
    let db = (mean.2 - spec.expected_b as f32).abs();
    let da = (mean.3 - spec.expected_a as f32).abs();
    let tol = spec.mean_tolerance;
    let st = spec.std_tolerance;
    dr <= tol
        && dg <= tol
        && db <= tol
        && da <= tol
        && std.0 <= st
        && std.1 <= st
        && std.2 <= st
        && std.3 <= st
}

/// Derive the `.diff.png` filename from the captured-frame path.
/// `/tmp/captured.png` -> `/tmp/captured.diff.png`.
/// `/tmp/captured.foo`  -> `/tmp/captured.diff.png`.
fn diff_png_path_for(captured: &Path) -> PathBuf {
    let mut p = captured.to_path_buf();
    let stem = p.file_stem().map(|s| s.to_os_string()).unwrap_or_default();
    let mut new_name = stem;
    new_name.push(".diff.png");
    p.set_file_name(new_name);
    p
}

/// Write the failing-region overlay PNG.
///
/// Composition: copy the captured frame's pixels into a working buffer
/// (so the overlay sits on top of the original content), then paint
/// 4 thin filled rectangles per failed region forming a 2-pixel-wide
/// red-stroke border around the region.
///
/// **Stroke width API resolution path (Pitfall 5C).** The `Painter`
/// trait's `stroke_rect` hard-codes a 1-pixel butt-miter stroke; widening
/// the trait surface is out-of-scope for B1. The overlay paints 4 filled
/// rectangles (top edge, bottom edge, left edge, right edge), each 2
/// pixels thick, directly in the canonical RGBA8 byte buffer. This
/// is the simplest workaround and keeps
/// the overlay implementation self-contained inside this module.
fn write_overlay(captured: &PngPixels, failed: &[RegionDiff], diff_png_path: &Path) {
    let (w, h) = captured.dims;
    // Clone the captured frame into the working buffer so the overlay
    // sits on top of the original content (per Pitfall 4 in the spec).
    let mut buf = captured.bytes.clone();
    let stroke_width: u32 = 2;
    let red = DIAGNOSTIC_RED;
    let red_rgba = [red.r(), red.g(), red.b(), red.a()];
    for d in failed {
        let x0 = d.spec.x.min(w);
        let y0 = d.spec.y.min(h);
        let x1 = d.spec.x.saturating_add(d.spec.width).min(w);
        let y1 = d.spec.y.saturating_add(d.spec.height).min(h);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        // Top edge: rows [y0, y0+sw), columns [x0, x1).
        let top_end = (y0 + stroke_width).min(y1);
        fill_band(&mut buf, w, x0, y0, x1, top_end, &red_rgba);
        // Bottom edge: rows [y1-sw, y1).
        let bot_start = y1.saturating_sub(stroke_width).max(y0);
        fill_band(&mut buf, w, x0, bot_start, x1, y1, &red_rgba);
        // Left edge: columns [x0, x0+sw), rows [y0, y1).
        let left_end = (x0 + stroke_width).min(x1);
        fill_band(&mut buf, w, x0, y0, left_end, y1, &red_rgba);
        // Right edge: columns [x1-sw, x1).
        let right_start = x1.saturating_sub(stroke_width).max(x0);
        fill_band(&mut buf, w, right_start, y0, x1, y1, &red_rgba);
    }
    // Encode + write the overlay PNG.
    if let Some(parent) = diff_png_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = fs::File::create(diff_png_path).unwrap_or_else(|e| {
        panic!(
            "region_diff: cannot create diff PNG at {}: {e}",
            diff_png_path.display()
        )
    });
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap_or_else(|e| {
        panic!(
            "region_diff: PNG header write failed at {}: {e}",
            diff_png_path.display()
        )
    });
    writer.write_image_data(&buf).unwrap_or_else(|e| {
        panic!(
            "region_diff: PNG image write failed at {}: {e}",
            diff_png_path.display()
        )
    });
}

/// Fill a half-open rectangle `[x0, x1) × [y0, y1)` of the RGBA8 buffer
/// with the given pixel value.
fn fill_band(buf: &mut [u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32, rgba: &[u8; 4]) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let row_bytes = (w as usize) * 4;
    for yy in y0..y1 {
        for xx in x0..x1 {
            let idx = (yy as usize) * row_bytes + (xx as usize) * 4;
            buf[idx] = rgba[0];
            buf[idx + 1] = rgba[1];
            buf[idx + 2] = rgba[2];
            buf[idx + 3] = rgba[3];
        }
    }
}

// ─── #[cfg(test)] self-tests ────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Write an RGBA8 PNG at `path`. Used by self-test fixture setup.
    fn write_test_png(path: &Path, w: u32, h: u32, rgba: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let file = fs::File::create(path).unwrap();
        let writer = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(writer, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
    }

    /// Build a 200×150 RGBA8 buffer with two solid-color regions:
    /// (0,0)..(100,150) is blue (#0066FF), (100,0)..(200,150) is red
    /// (#FF3300). Used by the clean-match and overlay-witness tests.
    fn build_clean_fixture() -> (u32, u32, Vec<u8>) {
        let w: u32 = 200;
        let h: u32 = 150;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let row_bytes = (w as usize) * 4;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let idx = y * row_bytes + x * 4;
                if x < 100 {
                    // Blue region.
                    buf[idx] = 0x00;
                    buf[idx + 1] = 0x66;
                    buf[idx + 2] = 0xFF;
                    buf[idx + 3] = 0xFF;
                } else {
                    // Red region.
                    buf[idx] = 0xFF;
                    buf[idx + 1] = 0x33;
                    buf[idx + 2] = 0x00;
                    buf[idx + 3] = 0xFF;
                }
            }
        }
        (w, h, buf)
    }

    /// Build a fixture identical to `build_clean_fixture` but with the
    /// blue region extended to fill the ENTIRE frame — the red region
    /// region (TOML expects red at x=110..190) now samples pure blue,
    /// trip the mean tolerance for the red region.
    fn build_shifted_fixture() -> (u32, u32, Vec<u8>) {
        let w: u32 = 200;
        let h: u32 = 150;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let row_bytes = (w as usize) * 4;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let idx = y * row_bytes + x * 4;
                // Whole frame painted blue — the red region at
                // x=110..190 (per the test's TOML) samples blue
                // instead, tripping the mean band on R + B channels.
                buf[idx] = 0x00;
                buf[idx + 1] = 0x66;
                buf[idx + 2] = 0xFF;
                buf[idx + 3] = 0xFF;
            }
        }
        (w, h, buf)
    }

    /// Build a 200×150 fixture with one solid-color region and one
    /// high-noise region. Region A = (0,0)..(100,150) solid grey
    /// (#808080); region B = (100,0)..(200,150) checkerboard of
    /// black/white producing mean ≈ 127 but std ≈ 127 (max possible).
    fn build_noisy_fixture() -> (u32, u32, Vec<u8>) {
        let w: u32 = 200;
        let h: u32 = 150;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let row_bytes = (w as usize) * 4;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let idx = y * row_bytes + x * 4;
                if x < 100 {
                    buf[idx] = 0x80;
                    buf[idx + 1] = 0x80;
                    buf[idx + 2] = 0x80;
                    buf[idx + 3] = 0xFF;
                } else {
                    let bit = (x + y) % 2;
                    let v = if bit == 0 { 0x00 } else { 0xFF };
                    buf[idx] = v;
                    buf[idx + 1] = v;
                    buf[idx + 2] = v;
                    buf[idx + 3] = 0xFF;
                }
            }
        }
        (w, h, buf)
    }

    /// Per-test temp directory under `target/region_diff_test/<name>/`
    /// (re-created clean per test invocation so artifacts don't leak
    /// between runs).
    fn test_dir(name: &str) -> PathBuf {
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        let dir = manifest_dir
            .join("target")
            .join("region_diff_test")
            .join(name);
        // Best-effort clean to keep test artifacts isolated.
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-clean-assertion-path
    #[test]
    fn clean_match_returns_ok() {
        // Witness: when the captured frame matches the TOML expected
        // values within tolerance, `assert_regions_match` returns Ok.
        let dir = test_dir("clean_match_returns_ok");
        let (w, h, buf) = build_clean_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &buf);
        write_test_png(&golden, w, h, &buf);
        let toml_text = r#"
version = 1

[[region]]
name = "blue_region"
x = 10
y = 10
width = 80
height = 130
expected_r = 0
expected_g = 102
expected_b = 255
expected_a = 255
mean_tolerance = 1.0
std_tolerance = 1.0

[[region]]
name = "red_region"
x = 110
y = 10
width = 80
height = 130
expected_r = 255
expected_g = 51
expected_b = 0
expected_a = 255
mean_tolerance = 1.0
std_tolerance = 1.0
"#;
        fs::write(&toml, toml_text).unwrap();
        let r = assert_regions_match(&captured, &golden, &toml);
        assert!(
            r.is_ok(),
            "expected Ok; got {:?}",
            r.err().map(|e| e.to_string())
        );
        // Witness: no `.diff.png` should have been written on the
        // clean path.
        assert!(
            !dir.join("captured.diff.png").exists(),
            "clean-match path must not emit a .diff.png"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-mean-tolerance-trip-on-shifted-pixels
    #[test]
    fn shifted_pixels_fail_with_failed_region_in_diff() {
        // Witness: a region whose actual mean drifts outside the
        // declared `mean_tolerance` fails AND surfaces in the Diff's
        // `failed` vector with the matching region name.
        let dir = test_dir("shifted_pixels_fail_with_failed_region_in_diff");
        let (w, h, clean) = build_clean_fixture();
        let (_, _, shifted) = build_shifted_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &shifted);
        write_test_png(&golden, w, h, &clean);
        // The red-region sample at (110, 10)..(190, 140) on the
        // shifted fixture is entirely blue (the shift extended blue
        // to x=110); expected red mean is (255, 51, 0) but actual
        // mean will be (0, 102, 255) — far outside any tight band.
        let toml_text = r#"
version = 1

[[region]]
name = "red_region"
x = 110
y = 10
width = 80
height = 130
expected_r = 255
expected_g = 51
expected_b = 0
expected_a = 255
mean_tolerance = 3.0
std_tolerance = 2.0
"#;
        fs::write(&toml, toml_text).unwrap();
        let err = assert_regions_match(&captured, &golden, &toml).unwrap_err();
        assert_eq!(err.failed.len(), 1, "expected exactly one failed region");
        assert_eq!(err.failed[0].spec.name, "red_region");
        // The Display impl embeds the region name for the maker.
        let msg = format!("{err}");
        assert!(
            msg.contains("red_region"),
            "Display must embed region name; got: {msg}"
        );
        assert!(msg.contains("expected_mean=(255, 51, 0, 255)"));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-std-tolerance-trip-on-noisy-region
    #[test]
    fn noisy_region_fails_when_std_tolerance_too_tight() {
        // Witness: a region whose mean falls inside `mean_tolerance`
        // but whose std exceeds `std_tolerance` fails.
        let dir = test_dir("noisy_region_fails_when_std_tolerance_too_tight");
        let (w, h, buf) = build_noisy_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &buf);
        write_test_png(&golden, w, h, &buf);
        // The checkerboard region has mean ≈ 127.5 per channel;
        // std ≈ 127.5 (the maximum 2-state alternation). We
        // declare a tight std_tolerance = 2.0 so the region trips
        // ONLY on std, not mean.
        let toml_text = r#"
version = 1

[[region]]
name = "noisy"
x = 110
y = 10
width = 80
height = 130
expected_r = 128
expected_g = 128
expected_b = 128
expected_a = 255
mean_tolerance = 5.0
std_tolerance = 2.0
"#;
        fs::write(&toml, toml_text).unwrap();
        let err = assert_regions_match(&captured, &golden, &toml).unwrap_err();
        assert_eq!(err.failed.len(), 1);
        assert_eq!(err.failed[0].spec.name, "noisy");
        // The std on the checkerboard MUST exceed the 2.0 tolerance.
        let (sr, _, _, _) = err.failed[0].actual_std;
        assert!(sr > 2.0, "expected std > 2.0; got {sr}");
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-diff-png-overlay-stroke-on-fail
    #[test]
    fn fail_path_writes_diff_png_overlay() {
        // Witness: on failure, the harness writes a `.diff.png` next
        // to the captured frame. The overlay copies the captured frame
        // as the background (pixels outside the failed region are
        // unchanged from the captured frame) AND paints DIAGNOSTIC_RED
        // strokes around the failed region.
        let dir = test_dir("fail_path_writes_diff_png_overlay");
        let (w, h, clean) = build_clean_fixture();
        let (_, _, shifted) = build_shifted_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &shifted);
        write_test_png(&golden, w, h, &clean);
        let toml_text = r#"
version = 1

[[region]]
name = "red_region"
x = 110
y = 10
width = 80
height = 130
expected_r = 255
expected_g = 51
expected_b = 0
expected_a = 255
mean_tolerance = 3.0
std_tolerance = 2.0
"#;
        fs::write(&toml, toml_text).unwrap();
        let err = assert_regions_match(&captured, &golden, &toml).unwrap_err();
        let diff_path = &err.diff_png_path;
        assert!(diff_path.exists(), "diff.png must exist post-failure");
        assert_eq!(diff_path.file_name().unwrap(), "captured.diff.png");
        // Read back the diff PNG; assert that:
        // (a) at least one pixel inside the stroke border carries the
        //     DIAGNOSTIC_RED color (witnesses the stroke was painted);
        // (b) at least one pixel OUTSIDE the failed region matches the
        //     original captured-frame content (witnesses the base-paint
        //     step worked — Pitfall 4).
        let diff_pixels = load_png_rgba(diff_path);
        let red = super::DIAGNOSTIC_RED;
        let red_rgba = [red.r(), red.g(), red.b(), red.a()];
        // Stroke top-edge of failed region: y = 10, x in [110, 190);
        // first pixel painted at (110, 10).
        let row_bytes = (w as usize) * 4;
        let idx = (10_usize) * row_bytes + (110_usize) * 4;
        assert_eq!(
            &diff_pixels.bytes[idx..idx + 4],
            &red_rgba,
            "stroke pixel at (110, 10) must be DIAGNOSTIC_RED"
        );
        // Sample a pixel deep inside the blue region (not part of any
        // failed region) — it must match the original captured-frame
        // content (the base-paint step).
        let idx_blue = (75_usize) * row_bytes + (50_usize) * 4;
        assert_eq!(
            &diff_pixels.bytes[idx_blue..idx_blue + 4],
            &[0x00, 0x66, 0xFF, 0xFF],
            "non-failed-region pixels must preserve the captured content"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-toml-parse-malformed-rejects
    #[test]
    #[should_panic(expected = "invalid TOML")]
    fn malformed_toml_rejects_with_clear_error() {
        // Witness: a malformed .regions.toml panics with a clear
        // "invalid TOML" message citing the file path. (The panic
        // shape matches the spec §"Public API / Panics" — a
        // .expect()/.unwrap() in a test body wraps it.)
        let dir = test_dir("malformed_toml_rejects_with_clear_error");
        let (w, h, buf) = build_clean_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &buf);
        write_test_png(&golden, w, h, &buf);
        // Intentionally malformed TOML — a bareword without an
        // assignment + missing `[[region]]` table header.
        fs::write(&toml, "this is not valid toml @@@ {{{").unwrap();
        let _ = assert_regions_match(&captured, &golden, &toml);
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-multi-region-partial-fail-isolates
    #[test]
    fn multi_region_with_one_fail_isolates_only_failed_region() {
        // Witness: in a 2-region declaration where one region matches
        // and the other doesn't, ONLY the failing region surfaces in
        // `failed` (the passing region is omitted).
        let dir = test_dir("multi_region_with_one_fail_isolates");
        let (w, h, clean) = build_clean_fixture();
        let (_, _, shifted) = build_shifted_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &shifted);
        write_test_png(&golden, w, h, &clean);
        let toml_text = r#"
version = 1

# Blue region — still inside the shifted-blue area; passes.
[[region]]
name = "blue_region"
x = 10
y = 10
width = 80
height = 130
expected_r = 0
expected_g = 102
expected_b = 255
expected_a = 255
mean_tolerance = 1.0
std_tolerance = 1.0

# Red region — the shift wiped this out; fails.
[[region]]
name = "red_region"
x = 110
y = 10
width = 80
height = 130
expected_r = 255
expected_g = 51
expected_b = 0
expected_a = 255
mean_tolerance = 3.0
std_tolerance = 2.0
"#;
        fs::write(&toml, toml_text).unwrap();
        let err = assert_regions_match(&captured, &golden, &toml).unwrap_err();
        assert_eq!(
            err.failed.len(),
            1,
            "expected exactly one failed region; got {} ({:?})",
            err.failed.len(),
            err.failed.iter().map(|d| &d.spec.name).collect::<Vec<_>>()
        );
        assert_eq!(err.failed[0].spec.name, "red_region");
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-out-of-bounds-region-clamps-safely
    #[test]
    fn region_extending_past_frame_clamps_no_panic() {
        // Witness: a region whose declared rectangle extends past the
        // frame bounds clamps to the actual frame; no panic, mean
        // computed over the clamped sub-rect.
        let dir = test_dir("region_extending_past_frame_clamps");
        let (w, h, buf) = build_clean_fixture();
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &buf);
        write_test_png(&golden, w, h, &buf);
        // Declare a region at (150, 100) with width 500 + height 500
        // — extends well past the 200x150 frame. Clamped to
        // [150,200) x [100,150) = 50x50 of red.
        let toml_text = r#"
version = 1

[[region]]
name = "oob_red"
x = 150
y = 100
width = 500
height = 500
expected_r = 255
expected_g = 51
expected_b = 0
expected_a = 255
mean_tolerance = 1.0
std_tolerance = 1.0
"#;
        fs::write(&toml, toml_text).unwrap();
        // No panic; assertion passes because the clamped sub-rect is
        // pure red.
        let r = assert_regions_match(&captured, &golden, &toml);
        assert!(
            r.is_ok(),
            "clamped region should pass; got {:?}",
            r.err().map(|e| e.to_string())
        );
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=region_diff-dim-mismatch-asserts-explicit
    #[test]
    #[should_panic(expected = "captured")]
    fn captured_vs_golden_dim_mismatch_asserts_with_explicit_message() {
        // Witness: dimension mismatch between captured and golden
        // panics with an explicit captured-vs-golden message.
        let dir = test_dir("captured_vs_golden_dim_mismatch");
        let (w, h, buf) = build_clean_fixture();
        // Golden at half height — different dimensions.
        let small = vec![0u8; (w * (h / 2) * 4) as usize];
        let captured = dir.join("captured.png");
        let golden = dir.join("golden.png");
        let toml = dir.join("regions.toml");
        write_test_png(&captured, w, h, &buf);
        write_test_png(&golden, w, h / 2, &small);
        let toml_text = r#"
version = 1

[[region]]
name = "x"
x = 0
y = 0
width = 10
height = 10
expected_r = 0
expected_g = 0
expected_b = 0
mean_tolerance = 999.0
std_tolerance = 999.0
"#;
        fs::write(&toml, toml_text).unwrap();
        let _ = assert_regions_match(&captured, &golden, &toml);
    }

    // ─── dimensions_within_tolerance band tests ─────────────────────────
    //
    // Per P4-baseline-fix bundle: the captured-vs-golden dimension
    // assertion was loosened from exact-equal to ±2.5% (default
    // `DIMENSION_TOLERANCE_PCT`). The four boundary tests below pin
    // the helper's contract so a future regression that tightens or
    // loosens the band is caught at unit-test time, not via a flaky
    // smoke failure.

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=value-pin; mechanism=region_diff-dimensions_within_tolerance-boundary
    #[test]
    fn dimensions_within_tolerance_observed_smoke_delta_passes() {
        // 2400×1650 captured vs 2400×1642 golden — Δh = 8/1642
        // ≈ 0.487% — well within 2.5%. This is the exact delta the
        // P4-baseline `smoke_text_playground` failure was hitting
        // before the tolerance landed.
        assert!(dimensions_within_tolerance(
            (2400, 1650),
            (2400, 1642),
            DIMENSION_TOLERANCE_PCT
        ));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=value-pin; mechanism=region_diff-dimensions_within_tolerance-boundary
    #[test]
    fn dimensions_within_tolerance_large_height_delta_fails() {
        // 2400×1700 vs 2400×1642 — Δh = 58/1642 ≈ 3.53% — outside
        // the 2.5% band. Witness that the band still catches real
        // regressions (a 58-px height drift is well beyond benign
        // chrome / menu-bar / HiDPI rounding sources).
        assert!(!dimensions_within_tolerance(
            (2400, 1700),
            (2400, 1642),
            DIMENSION_TOLERANCE_PCT
        ));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=value-pin; mechanism=region_diff-dimensions_within_tolerance-boundary
    #[test]
    fn dimensions_within_tolerance_just_inside_band_passes() {
        // 2400×1683 vs 2400×1642 — Δh = 41/1642 ≈ 2.497% — JUST
        // inside the 2.5% band. Pins the inclusive-upper-bound
        // semantics of the comparison (`<= tolerance_pct`).
        assert!(dimensions_within_tolerance(
            (2400, 1683),
            (2400, 1642),
            DIMENSION_TOLERANCE_PCT
        ));
    }

    // SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=value-pin; mechanism=region_diff-dimensions_within_tolerance-boundary
    #[test]
    fn dimensions_within_tolerance_just_outside_band_fails() {
        // 2400×1684 vs 2400×1642 — Δh = 42/1642 ≈ 2.558% — JUST
        // outside the 2.5% band. Pins that the very next integer
        // step beyond the inclusive bound trips the gate.
        assert!(!dimensions_within_tolerance(
            (2400, 1684),
            (2400, 1642),
            DIMENSION_TOLERANCE_PCT
        ));
    }
}
