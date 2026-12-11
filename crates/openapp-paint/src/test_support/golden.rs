//! Golden-image test harness — capture Skia raster output, diff against a
//! committed PNG, write a diff visualisation on mismatch.
//!
//! Per Q18, the foreign type `skia_safe::Surface` is allowed in this
//! module's public signatures because the entire module is gated
//! `#[cfg(any(feature = "__test-support", all(test, feature = "skia")))]`.
//! These items are internal affordances for test crates; they are not
//! part of the stable user-facing API.
//!
//! ## Pixel-diff tolerance
//!
//! [`GoldenMode::Strict`] compares every byte. [`GoldenMode::LocalChange`]
//! tolerates channel rounding without diluting local defects into the canvas:
//! normalized global MAE must be at most 0.01, and no 8-connected component
//! of pixels whose maximum RGBA delta exceeds 1 may contain 8 or more pixels.
//! The single policy below is calibrated on 193 repeated captures (116 stale
//! pairs detected at D=1/N=8). Windows calibration remains
//! an end-game cross-check. Tolerated byte drift is reported with fingerprints.
//!
//! ## Regeneration workflow
//!
//! Set `UPDATE_GOLDENS=1` (or `true`, `yes`) in the environment to
//! rewrite the committed PNG instead of asserting against it. CI never
//! sets this variable; the verifier audits `.github/workflows/` for
//! occurrences and rejects any that set it. When intentional visual
//! changes land in the renderer:
//!
//! ```text
//! UPDATE_GOLDENS=1 cargo test -p openapp-paint --features skia
//! # Review the diff in `git diff -- crates/openapp-paint/tests/goldens/`,
//! # commit the new golden alongside the source change.
//! ```
//!
//! ## Per-OS variants
//!
//! The bundled test fonts make text METRICS host-independent, but Skia hands a
//! typeface to the platform's own scaler (CoreText on macOS, FreeType on
//! Linux, DirectWrite on Windows), so the same glyphs rasterise a few levels
//! apart, well past this comparator's rounding floor. A text-bearing golden
//! therefore has one PNG per rasteriser: the base `{name}.png` (blessed on
//! macOS) and, where a host's render differs from it, `{name}.linux.png` /
//! `{name}.windows.png`. On those hosts the harness compares against the
//! variant when it exists and against the base otherwise; macOS always uses
//! the base. `UPDATE_GOLDENS=1` on Linux / Windows writes the variant only
//! when the base exists and the render does not already pass against it, so a
//! golden that renders the same everywhere keeps a single file, and a new
//! golden still gets its base.
//!
//! ## GPU twins
//!
//! macOS windows reach the screen through the GPU compositor (Skia Graphite),
//! whose anti-aliasing differs from the CPU raster by a few levels along most
//! edges. So on macOS builds with the compositor ([`GPU_GOLDENS`]), a golden
//! taken through [`assert_painted_goldens`] or the headless harness also
//! renders the same paint calls through the compositor and compares that with
//! `{name}.gpu.png`, under the same policy and the same `UPDATE_GOLDENS=1`
//! bless flow; `UPDATE_GOLDENS=gpu` blesses the twins alone. The CPU golden
//! stays the reference for PDF, print and headless output; the twin is the
//! reference for what a Mac user sees.
//!
//! ## Diff visualisation
//!
//! On mismatch the harness writes `{name}.actual.png` and `{name}.diff.png` to the same goldens
//! directory. Visualisation: per-pixel max-channel-delta rendered as
//! grayscale (`0` = no diff = black; `0xFF` = saturated diff = white).
//! `tests/goldens/.gitignore` excludes `*.diff.png` so the diff artefact
//! is never accidentally committed.
//!
//! ## File layout
//!
//! - `crates/openapp-paint/tests/goldens/{name}.png` — committed golden.
//! - `crates/openapp-paint/tests/goldens/{name}.diff.png` — written on
//!   mismatch; not committed.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Tolerance mode for golden-image comparison.
///
/// Strict is byte-exact; LocalChange uses the shared calibrated policy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GoldenMode {
    /// Byte-exact match. Zero tolerance.
    Strict,
    /// Shared global-error and connected-local-change policy; no per-test knobs.
    LocalChange,
    /// Structural Similarity Index Measure. Not implemented yet: the comparator
    /// returns [`GoldenError::Unimplemented`] so the API can
    /// be locked now without committing to an SSIM implementation.
    Ssim {
        /// Minimum SSIM score for a passing comparison (typical: `0.99`).
        threshold: f32,
    },
}

/// Errors raised by the golden-image harness.
#[derive(Debug)]
pub enum GoldenError {
    /// The golden file is missing AND `UPDATE_GOLDENS` was not set.
    /// To create the missing golden, re-run with `UPDATE_GOLDENS=1`.
    Missing {
        /// Filesystem path the harness expected the golden to live at.
        path: PathBuf,
    },
    /// The captured render did not match the committed golden under the
    /// requested [`GoldenMode`].
    Mismatch {
        /// The golden name passed to [`assert_golden_with`] / [`assert_golden`].
        name: String,
        /// Where the harness wrote the diff visualisation. Not committed.
        diff_path: PathBuf,
        /// Maximum per-channel absolute delta across every pixel.
        max_channel_delta: u8,
        /// Mean absolute error in 8-bit sRGB units (range `[0.0, 255.0]`).
        mean_abs_error: f32,
        /// Number of pixels with at least one non-zero channel delta.
        differing_pixels: u64,
        /// Largest 8-connected component above the shared channel-noise floor.
        largest_component_pixels: u64,
        /// Inclusive (min_x, min_y, max_x, max_y) of that component, or None.
        largest_component_bounds: Option<(u32, u32, u32, u32)>,
    },
    /// PNG encoding or decoding failed (or filesystem I/O failed while
    /// reading the golden, writing an updated golden, or writing the
    /// diff visualisation).
    Io(std::io::Error),
    /// Captured render and committed golden disagree on raster
    /// dimensions. Resize the surface or regenerate the golden.
    DimensionMismatch {
        /// Captured render `(width, height)` in pixels.
        actual: (u32, u32),
        /// Committed golden `(width, height)` in pixels.
        expected: (u32, u32),
    },
    /// The requested [`GoldenMode`] is not implemented yet
    /// (e.g. [`GoldenMode::Ssim`]).
    Unimplemented {
        /// The mode the caller requested.
        mode: GoldenMode,
    },
}

impl From<std::io::Error> for GoldenError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<png::EncodingError> for GoldenError {
    fn from(value: png::EncodingError) -> Self {
        Self::Io(std::io::Error::other(value))
    }
}

impl From<png::DecodingError> for GoldenError {
    fn from(value: png::DecodingError) -> Self {
        Self::Io(std::io::Error::other(value))
    }
}

impl std::fmt::Display for GoldenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing { path } => write!(
                f,
                "golden missing: {} — re-run with UPDATE_GOLDENS=1 to create it",
                path.display()
            ),
            Self::Mismatch {
                name,
                diff_path,
                max_channel_delta,
                mean_abs_error,
                differing_pixels,
                largest_component_pixels,
                largest_component_bounds,
            } => write!(
                f,
                "golden mismatch on {name:?}: max_channel_delta={max_channel_delta}, \
                 mean_abs_error={mean_abs_error:.3}, normalized_mae={:.6}, \
                 differing_pixels={differing_pixels}, largest_component_pixels={largest_component_pixels}, \
                 largest_component_bounds={largest_component_bounds:?}; diff visualisation written to {}",
                mean_abs_error / 255.0,
                diff_path.display()
            ),
            Self::Io(err) => write!(f, "golden harness I/O: {err}"),
            Self::DimensionMismatch { actual, expected } => write!(
                f,
                "golden dimension mismatch: render={}x{}, golden={}x{}",
                actual.0, actual.1, expected.0, expected.1
            ),
            Self::Unimplemented { mode } => {
                write!(f, "golden mode not yet implemented in Phase 0: {mode:?}")
            }
        }
    }
}

impl std::error::Error for GoldenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

/// Compare a Skia raster `Surface` against the committed golden PNG with
/// a caller-chosen tolerance [`GoldenMode`].
///
/// `name` is the filename stem under
/// `crates/openapp-paint/tests/goldens/{name}.png`. The harness derives
/// the path by walking up from `CARGO_MANIFEST_DIR`; downstream test
/// crates that vendor the harness must place their goldens in
/// `<crate-root>/tests/goldens/`.
///
/// Behaviour:
/// - If `UPDATE_GOLDENS` is set to a truthy value (`1`, `true`, `yes`):
///   write the captured surface to `{name}.png` and return `Ok(())`.
///   CI runs MUST NOT set this variable.
/// - Otherwise: load `{name}.png` (returning [`GoldenError::Missing`] if
///   absent), compare per `mode`, and on mismatch write
///   `{name}.diff.png` (per-pixel max-channel-delta visualisation, not
///   committed) and return [`GoldenError::Mismatch`].
///
/// # Foreign-type discipline
///
/// `&mut skia_safe::Surface` in the signature is the Q18 __test-support
/// exemption. The `test_support` module is gated
/// `#[cfg(any(feature = "__test-support", all(test, feature = "skia")))]`
/// so the leak is invisible to the user-facing public API.
pub fn assert_golden_with(
    name: &str,
    surface: &mut skia_safe::Surface,
    mode: GoldenMode,
) -> Result<(), GoldenError> {
    let (width, height, rgba) = surface_to_rgba(surface)?;
    assert_golden_rgba(name, width, height, &rgba, mode)
}

/// [`assert_golden_with`] over an already read-back RGBA8 buffer
/// (`width * height * 4` bytes, non-premultiplied as `Surface::read_pixels`
/// hands it out). The headless harness compares its framebuffer through
/// this, so a golden of a mounted scene and a golden of a detached widget
/// share one bless flow (`UPDATE_GOLDENS=1`), one directory
/// (`<CARGO_MANIFEST_DIR>/tests/goldens`) and one diff visualisation.
pub fn assert_golden_rgba(
    name: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
    mode: GoldenMode,
) -> Result<(), GoldenError> {
    assert_golden_rgba_at(
        &goldens_dir(),
        name,
        width,
        height,
        rgba,
        mode,
        GoldenUpdate::from_env(),
    )
}

/// Explicit reference root and update intent, including isolated roundtrip fixtures.
/// Compare performs the same local-change/strict/SSIM checks as every adapter.
pub fn assert_golden_rgba_at(
    root: &Path,
    name: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
    mode: GoldenMode,
    update: GoldenUpdate,
) -> Result<(), GoldenError> {
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return Err(GoldenError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid RGBA dimensions",
        )));
    }
    let base_path = root.join(format!("{name}.png"));
    let variant_path = host_variant_suffix().map(|os| root.join(format!("{name}.{os}.png")));

    if update == GoldenUpdate::Bless {
        return match &variant_path {
            // A host with its own rasteriser: keep the base (another host's
            // bless) and write this host's variant only where it differs.
            Some(variant) if base_path.exists() => {
                if matches_golden(&base_path, width, height, rgba, mode)? {
                    if variant.exists() {
                        fs::remove_file(variant)?;
                    }
                    Ok(())
                } else {
                    write_png(variant, width, height, rgba)
                }
            }
            _ => write_png(&base_path, width, height, rgba),
        };
    }

    let golden_path = match variant_path {
        Some(variant) if variant.exists() => variant,
        _ => base_path,
    };

    if !golden_path.exists() {
        return Err(GoldenError::Missing { path: golden_path });
    }

    let (golden_w, golden_h, golden_rgba) = read_png(&golden_path)?;
    if (golden_w, golden_h) != (width, height) {
        return Err(GoldenError::DimensionMismatch {
            actual: (width, height),
            expected: (golden_w, golden_h),
        });
    }

    if rgba.len() != golden_rgba.len() {
        return Err(GoldenError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "golden harness: RGBA length does not match the raster dimensions",
        )));
    }
    let stats = pixel_stats(width, height, rgba, &golden_rgba);
    let pass = passes(&stats, mode)?;

    if pass {
        report_tolerated_drift(name, &stats, rgba, &golden_rgba);
        return Ok(());
    }

    let diff_path = root.join(format!("{name}.diff.png"));
    // Preserve the actual render for review before anyone changes a baseline.
    write_png(
        &root.join(format!("{name}.actual.png")),
        width,
        height,
        rgba,
    )?;
    let diff_rgba = build_diff_visualisation(width, height, rgba, &golden_rgba);
    write_png(&diff_path, width, height, &diff_rgba)?;

    Err(GoldenError::Mismatch {
        name: name.to_string(),
        diff_path,
        max_channel_delta: stats.max_channel_delta,
        mean_abs_error: stats.mean_abs_error,
        differing_pixels: stats.differing_pixels,
        largest_component_pixels: stats.largest_component_pixels,
        largest_component_bounds: stats.largest_component_bounds,
    })
}

/// The golden-variant suffix of this host's glyph rasteriser, or `None` on
/// macOS, whose render is the base golden (see "Per-OS variants").
fn host_variant_suffix() -> Option<&'static str> {
    if cfg!(target_os = "linux") {
        Some("linux")
    } else if cfg!(windows) {
        Some("windows")
    } else {
        None
    }
}

/// Whether `rgba` passes against the golden at `path` under `mode` (same size
/// and within the policy). Used by the bless flow to skip a redundant variant.
fn matches_golden(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    mode: GoldenMode,
) -> Result<bool, GoldenError> {
    let (golden_w, golden_h, golden_rgba) = read_png(path)?;
    if (golden_w, golden_h) != (width, height) || golden_rgba.len() != rgba.len() {
        return Ok(false);
    }
    passes(&pixel_stats(width, height, rgba, &golden_rgba), mode)
}

/// Convenience over [`assert_golden_with`] using [`GoldenMode::Strict`]
/// (the default).
///
/// Behaviour: see [`assert_golden_with`].
pub fn assert_golden(name: &str, surface: &mut skia_safe::Surface) -> Result<(), GoldenError> {
    assert_golden_with(name, surface, GoldenMode::Strict)
}

/// Whether this build checks the GPU golden set: macOS builds with the GPU
/// compositor, whose frames reach Mac users through Skia Graphite.
pub const GPU_GOLDENS: bool = cfg!(all(
    feature = "__wgpu-core",
    feature = "__test-support",
    target_os = "macos"
));

/// The golden name of `name`'s GPU twin, `{name}.gpu` (file `{name}.gpu.png`).
pub fn gpu_golden_name(name: &str) -> String {
    format!("{name}.gpu")
}

/// Compare a frame rendered by the GPU compositor against `{name}.gpu.png`,
/// the GPU twin of the CPU golden `{name}.png`. Same policy, bless flow and
/// diff artefacts as [`assert_golden_rgba`]; the twin exists because the
/// compositor rasterizes with the GPU's anti-aliasing, which the CPU golden
/// does not cover.
pub fn assert_gpu_golden_rgba(
    name: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
    mode: GoldenMode,
) -> Result<(), GoldenError> {
    assert_golden_rgba_at(
        &goldens_dir(),
        &gpu_golden_name(name),
        width,
        height,
        rgba,
        mode,
        GoldenUpdate::gpu_from_env(),
    )
}

/// Paint a detached scene once per renderer and compare each render with its
/// golden: the CPU raster against `{name}.png` and, where [`GPU_GOLDENS`]
/// holds, the GPU compositor's render of the same paint calls against
/// `{name}.gpu.png`. Both start from a transparent `width`×`height` canvas at
/// scale 1. Both comparisons run; the CPU error is reported first.
pub fn assert_painted_goldens(
    name: &str,
    (width, height): (u32, u32),
    mode: GoldenMode,
    mut paint: impl FnMut(&mut dyn crate::Painter),
) -> Result<(), GoldenError> {
    let info = skia_safe::ImageInfo::new_n32_premul((width as i32, height as i32), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).ok_or_else(|| {
        GoldenError::Io(std::io::Error::other(
            "golden harness: raster surface allocation failed",
        ))
    })?;
    let mut painter = super::build_test_painter(surface);
    paint(&mut painter);
    let mut surface = super::drain_test_painter(painter).ok_or_else(|| {
        GoldenError::Io(std::io::Error::other(
            "golden harness: test painter did not hand back its surface",
        ))
    })?;
    let cpu = assert_golden_with(name, &mut surface, mode);
    let gpu = gpu_paint_golden(name, (width, height), mode, &mut paint);
    cpu.and(gpu)
}

#[cfg(all(
    feature = "__wgpu-core",
    feature = "__test-support",
    target_os = "macos"
))]
fn gpu_paint_golden(
    name: &str,
    (width, height): (u32, u32),
    mode: GoldenMode,
    paint: &mut dyn FnMut(&mut dyn crate::Painter),
) -> Result<(), GoldenError> {
    use crate::__private::compositor::{render_scene_for_test, SceneRecorder};
    let gpu_err = |e: String| GoldenError::Io(std::io::Error::other(e));
    let mut recorder = SceneRecorder::new((width, height), 1.0).map_err(gpu_err)?;
    paint(&mut recorder);
    let scene = recorder.finish().map_err(gpu_err)?;
    let rgba = render_scene_for_test(&scene, crate::Color::rgba(0, 0, 0, 0))
        .map_err(|e| gpu_err(format!("{e:?}")))?;
    assert_gpu_golden_rgba(name, width, height, &rgba, mode)
}

#[cfg(not(all(
    feature = "__wgpu-core",
    feature = "__test-support",
    target_os = "macos"
)))]
fn gpu_paint_golden(
    _name: &str,
    _size: (u32, u32),
    _mode: GoldenMode,
    _paint: &mut dyn FnMut(&mut dyn crate::Painter),
) -> Result<(), GoldenError> {
    Ok(())
}

/// **Surface-to-surface entry point.** Compare two `skia_safe::Surface`s
/// directly without a committed PNG baseline, using the same
/// global and local statistics as [`assert_golden_with`].
///
/// Use case: A1's first-frame-vs-frame-N seam test (and any future
/// runtime-cross-runtime visual comparison) where both surfaces are
/// captured at runtime and there is no committed golden — the
/// invariant being asserted is "these two runtime captures match,"
/// not "this runtime capture matches a baseline."
///
/// # Foreign-type discipline
///
/// `&mut skia_safe::Surface` in the signature is the Q18 test-
/// support exemption (same justification as
/// [`assert_golden_with`]). Returns [`Ok`] on pass; on dimension
/// mismatch returns [`GoldenError::DimensionMismatch`]; on
/// LocalChange / Strict failure returns [`GoldenError::Mismatch`]
/// with `name` set to a synthesized identifier (the caller cannot
/// commit a "baseline" because there isn't one — the diff PNG path
/// in the error still uses the goldens dir for diagnostic write,
/// matching the `assert_golden_with` shape).
///
/// # Foreign-type discipline
///
/// Reuses the existing `surface_to_rgba` + `pixel_stats` private
/// helpers. The signature is identical to `assert_golden_with` minus
/// the `name: &str` baseline-key parameter; in its place a synthetic
/// "two-surface comparison" identifier is used inside the diff
/// PNG's filename (rendered as `compare_surfaces.diff.png` in the
/// goldens dir, NOT committed).
pub fn compare_surfaces(
    actual: &mut skia_safe::Surface,
    expected: &mut skia_safe::Surface,
    mode: GoldenMode,
) -> Result<(), GoldenError> {
    let (a_w, a_h, a_rgba) = surface_to_rgba(actual)?;
    let (e_w, e_h, e_rgba) = surface_to_rgba(expected)?;

    if (a_w, a_h) != (e_w, e_h) {
        return Err(GoldenError::DimensionMismatch {
            actual: (a_w, a_h),
            expected: (e_w, e_h),
        });
    }

    let stats = pixel_stats(a_w, a_h, &a_rgba, &e_rgba);
    let pass = passes(&stats, mode)?;

    if pass {
        report_tolerated_drift("compare_surfaces", &stats, &a_rgba, &e_rgba);
        return Ok(());
    }

    let diff_path = goldens_dir().join("compare_surfaces.diff.png");
    let diff_rgba = build_diff_visualisation(a_w, a_h, &a_rgba, &e_rgba);
    let _ = write_png(&diff_path, a_w, a_h, &diff_rgba);

    Err(GoldenError::Mismatch {
        name: "compare_surfaces".to_string(),
        diff_path,
        max_channel_delta: stats.max_channel_delta,
        mean_abs_error: stats.mean_abs_error,
        differing_pixels: stats.differing_pixels,
        largest_component_pixels: stats.largest_component_pixels,
        largest_component_bounds: stats.largest_component_bounds,
    })
}

// ─── Internals ─────────────────────────────────────────────────────────────

// Shared policy; calibration provenance is recorded at the module header.
const LOCAL_MAX_NORMALIZED_MAE: f32 = 0.01;
const LOCAL_CHANNEL_NOISE: u8 = 1;
const LOCAL_MIN_COMPONENT_PIXELS: u64 = 8;

/// Aggregate statistics for a single golden comparison. Internal type;
/// the public-facing summary is exposed through [`GoldenError::Mismatch`].
struct PixelStats {
    max_channel_delta: u8,
    mean_abs_error: f32,
    differing_pixels: u64,
    largest_component_pixels: u64,
    largest_component_bounds: Option<(u32, u32, u32, u32)>,
}

fn passes(stats: &PixelStats, mode: GoldenMode) -> Result<bool, GoldenError> {
    match mode {
        GoldenMode::Strict => Ok(stats.max_channel_delta == 0),
        GoldenMode::LocalChange => Ok(stats.mean_abs_error / 255.0 <= LOCAL_MAX_NORMALIZED_MAE
            && stats.largest_component_pixels < LOCAL_MIN_COMPONENT_PIXELS),
        GoldenMode::Ssim { .. } => Err(GoldenError::Unimplemented { mode }),
    }
}

fn report_tolerated_drift(name: &str, stats: &PixelStats, actual: &[u8], expected: &[u8]) {
    if stats.differing_pixels == 0 {
        return;
    }
    // Deterministic FNV-1a byte fingerprints identify diagnostic drift; they
    // are not used to decide equality or the tolerance verdict.
    let fingerprint = |bytes: &[u8]| {
        bytes.iter().fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        })
    };
    eprintln!("golden tolerated hash drift on {name:?}: rgba_fnv64 actual={:016x} expected={:016x}, differing_pixels={}, normalized_mae={:.6}, peak_delta={}, largest_component={}",
        fingerprint(actual), fingerprint(expected), stats.differing_pixels,
        stats.mean_abs_error / 255.0, stats.max_channel_delta, stats.largest_component_pixels);
}

fn pixel_stats(width: u32, height: u32, actual: &[u8], expected: &[u8]) -> PixelStats {
    debug_assert_eq!(actual.len(), expected.len());
    let width = width as usize;
    let height = height as usize;
    debug_assert_eq!(actual.len(), width * height * 4);
    let mut marked = vec![false; width * height];
    let mut max_delta = 0u8;
    let mut sum_delta = 0u64;
    let mut differing_pixels = 0u64;
    for (index, (a_pix, e_pix)) in actual
        .chunks_exact(4)
        .zip(expected.chunks_exact(4))
        .enumerate()
    {
        let mut pixel_delta = 0;
        for (&a, &e) in a_pix.iter().zip(e_pix.iter()) {
            let delta = a.abs_diff(e);
            pixel_delta = pixel_delta.max(delta);
            sum_delta += u64::from(delta);
        }
        max_delta = max_delta.max(pixel_delta);
        differing_pixels += u64::from(pixel_delta != 0);
        marked[index] = pixel_delta > LOCAL_CHANNEL_NOISE;
    }
    // Whole-image eight-connectivity: no tile seam, row wrapping or recursion.
    // Each marked pixel is queued once; memory is bounded by the pixel mask
    // and the largest component's work queue. Ties retain the first component.
    let mut queue = Vec::new();
    let mut largest_component_pixels = 0;
    let mut largest_component_bounds = None;
    for start in 0..marked.len() {
        if !marked[start] {
            continue;
        }
        marked[start] = false;
        queue.clear();
        queue.push(start);
        let (mut min_x, mut max_x) = (start % width, start % width);
        let (mut min_y, mut max_y) = (start / width, start / width);
        let mut cursor = 0;
        while cursor < queue.len() {
            let index = queue[cursor];
            cursor += 1;
            let (x, y) = (index % width, index / width);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            for near_y in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for near_x in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = near_y * width + near_x;
                    if marked[next] {
                        marked[next] = false;
                        queue.push(next);
                    }
                }
            }
        }
        let count = queue.len() as u64;
        if count > largest_component_pixels {
            largest_component_pixels = count;
            largest_component_bounds =
                Some((min_x as u32, min_y as u32, max_x as u32, max_y as u32));
        }
    }
    PixelStats {
        max_channel_delta: max_delta,
        mean_abs_error: sum_delta as f32 / actual.len().max(1) as f32,
        differing_pixels,
        largest_component_pixels,
        largest_component_bounds,
    }
}

/// Build a per-pixel max-channel-delta grayscale visualisation. Output
/// is RGBA8 with `R = G = B = max(|Δr|, |Δg|, |Δb|, |Δa|)` and `A = 0xFF`.
/// `0` (no difference) renders black; `0xFF` (saturated difference)
/// renders white. Encodes as RGBA so the same `write_png` path serves
/// both goldens and diffs.
fn build_diff_visualisation(width: u32, height: u32, actual: &[u8], expected: &[u8]) -> Vec<u8> {
    let pixel_count = (width as usize) * (height as usize);
    debug_assert_eq!(actual.len(), pixel_count * 4);
    debug_assert_eq!(expected.len(), pixel_count * 4);
    let mut diff = Vec::with_capacity(pixel_count * 4);
    for (a_pix, e_pix) in actual.chunks_exact(4).zip(expected.chunks_exact(4)) {
        let mut max = 0u8;
        for (&a, &e) in a_pix.iter().zip(e_pix.iter()) {
            let d = a.abs_diff(e);
            if d > max {
                max = d;
            }
        }
        diff.extend_from_slice(&[max, max, max, 0xFF]);
    }
    diff
}

/// Read a Skia raster `Surface` into a canonical RGBA8 buffer. Mirrors
/// the [`crate::skia::blit`] approach so the captured bytes are
/// platform-independent (macOS arm64 ships kN32 = RGBA, others ship
/// kN32 = BGRA; `Surface::read_pixels` with an explicit
/// `ColorType::RGBA8888` destination canonicalises the layout).
fn surface_to_rgba(surface: &mut skia_safe::Surface) -> Result<(u32, u32, Vec<u8>), GoldenError> {
    let width_i32 = surface.width();
    let height_i32 = surface.height();
    if width_i32 <= 0 || height_i32 <= 0 {
        return Err(GoldenError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "golden harness: surface has non-positive dimensions",
        )));
    }
    let width = width_i32 as u32;
    let height = height_i32 as u32;
    let row_bytes = (width as usize) * 4;
    let mut rgba = vec![0u8; (height as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (width_i32, height_i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let read_ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    if !read_ok {
        return Err(GoldenError::Io(std::io::Error::other(
            "golden harness: Surface::read_pixels failed",
        )));
    }
    Ok((width, height, rgba))
}

/// Encode one RGBA observation using the same encoder as golden references.
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), GoldenError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::create(path)?;
    let buf_writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(buf_writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}

/// Decode RGBA through the same path used by golden comparisons.
pub fn read_png(path: &Path) -> Result<(u32, u32, Vec<u8>), GoldenError> {
    let file = fs::File::open(path)?;
    let buf_reader = std::io::BufReader::new(file);
    let decoder = png::Decoder::new(buf_reader);
    let mut reader = decoder.read_info()?;
    let info = reader.info().clone();
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf)?;
    buf.truncate(frame.buffer_size());
    let pixels = match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgba, png::BitDepth::Eight) => buf,
        (png::ColorType::Rgb, png::BitDepth::Eight) => {
            // Pad to RGBA with opaque alpha so the comparator always
            // works on 4-channel data.
            let mut rgba = Vec::with_capacity(buf.len() / 3 * 4);
            for chunk in buf.chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 0xFF]);
            }
            rgba
        }
        other => {
            return Err(GoldenError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "golden harness: unsupported PNG color/depth combination: \
                     {:?} / {:?}; expected RGBA8 or RGB8",
                    other.0, other.1
                ),
            )));
        }
    };
    Ok((info.width, info.height, pixels))
}

/// Resolve the `tests/goldens/` directory relative to `CARGO_MANIFEST_DIR`.
///
/// `CARGO_MANIFEST_DIR` is set both for `cargo test` (in-crate) and for
/// downstream test crates that consume the `__test-support` feature.
fn goldens_dir() -> PathBuf {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    manifest_dir.join("tests").join("goldens")
}

/// Reads `UPDATE_GOLDENS` and returns `true` for any of `1`, `true`,
/// `yes`, `on` (case-insensitive). Anything else (including unset)
/// returns `false`. The verifier confirms `UPDATE_GOLDENS` is unset in
/// every CI workflow.
/// Explicit update intent, independent of comparison policy (`GoldenMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoldenUpdate {
    /// Compare and never overwrite a reference.
    Compare,
    /// Write the explicitly selected reference.
    Bless,
}
impl GoldenUpdate {
    /// The one UPDATE_GOLDENS reader; retains the established truth table.
    pub fn from_env() -> Self {
        if env::var("UPDATE_GOLDENS").is_ok_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        }) {
            Self::Bless
        } else {
            Self::Compare
        }
    }
    /// The bless intent for GPU twins: every `UPDATE_GOLDENS` value that
    /// blesses CPU goldens, plus `gpu`, which blesses the twins alone.
    pub fn gpu_from_env() -> Self {
        if env::var("UPDATE_GOLDENS").is_ok_and(|value| value.trim().eq_ignore_ascii_case("gpu")) {
            Self::Bless
        } else {
            Self::from_env()
        }
    }
    /// Require an unset policy for capture-only workflows (even `0` is refused).
    pub fn require_unset() {
        match env::var_os("UPDATE_GOLDENS") {
            None => {}
            Some(_) => panic!("capture must never bless"),
        }
    }
}

// ─── Tests ─────────────────────────────────────────────────────────────────

/// Write a detached raster observation, with no comparison or update policy.
pub fn write_surface_png(surface: &mut skia_safe::Surface, path: &Path) -> Result<(), GoldenError> {
    let (w, h, rgba) = surface_to_rgba(surface)?;
    write_png(path, w, h, &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Paint, Painter, SkiaPainter};
    type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

    #[test]
    fn only_macos_uses_the_base_golden_directly() {
        let expected = if cfg!(target_os = "linux") {
            Some("linux")
        } else if cfg!(windows) {
            Some("windows")
        } else {
            None
        };
        assert_eq!(host_variant_suffix(), expected);
    }

    #[test]
    fn pixel_stats_zero_for_identical_buffers() {
        let a = vec![10u8, 20, 30, 40, 50, 60, 70, 80];
        let stats = pixel_stats(2, 1, &a, &a);
        assert_eq!(stats.max_channel_delta, 0);
        assert_eq!(stats.mean_abs_error, 0.0);
        assert_eq!(stats.differing_pixels, 0);
        assert_eq!(stats.largest_component_pixels, 0);
        assert_eq!(stats.largest_component_bounds, None);
    }

    #[test]
    fn pixel_stats_picks_max_channel_delta() {
        // Two pixels: identical, then differing by (5, 0, 0, 0).
        let a = vec![0u8, 0, 0, 0, 100, 100, 100, 100];
        let b = vec![0u8, 0, 0, 0, 105, 100, 100, 100];
        let stats = pixel_stats(2, 1, &a, &b);
        assert_eq!(stats.max_channel_delta, 5);
        assert_eq!(stats.differing_pixels, 1);
    }

    #[test]
    fn build_diff_visualisation_is_grayscale_max_channel() {
        let actual = vec![10u8, 20, 30, 40];
        let expected = vec![15u8, 22, 31, 40];
        let diff = build_diff_visualisation(1, 1, &actual, &expected);
        // max(|10-15|, |20-22|, |30-31|, |40-40|) = 5
        assert_eq!(diff, vec![5, 5, 5, 0xFF]);
    }

    /// Render the canonical 64×64 self-test pattern
    /// through `SkiaPainter` (white fill, then a centred 32×32 red
    /// square) and assert the rasterised pixels byte-match the
    /// committed golden at
    /// `crates/openapp-paint/tests/goldens/golden_harness_self_test.png`.
    ///
    /// This test is intentionally a `#[cfg(test)]` unit test inside
    /// `test_support::golden::tests` rather than an integration test in
    /// `tests/golden_harness.rs`. Rationale: integration tests link
    /// against the lib build that does NOT have `cfg(test)` set, so
    /// `SkiaPainter::for_test` (which is gated `cfg(any(test, feature
    /// = "__test-support"))` per Q18) is not visible to integration
    /// tests run via `cargo test --features skia` (without
    /// `__test-support`). Keeping the test in the lib's `cfg(test)` build
    /// satisfies both `cargo test --features skia` and the
    /// "render through SkiaPainter, NOT raw Skia" rule for this
    /// test.
    ///
    /// The render path exercised:
    ///   - `SkiaPainter::for_test` (Q18 __test-support seam)
    ///   - `Painter::fill_rect` × 2
    ///   - `Surface::read_pixels` → canonical RGBA8 (the softbuffer blit format)
    ///   - `png::Encoder` round-trip (committed PNG was generated via
    ///     `UPDATE_GOLDENS=1`)
    ///   - `pixel_stats` byte-exact compare in [`GoldenMode::Strict`]
    #[test]
    fn golden_harness_passes_for_known_input() {
        // Mutex-protect because some tests in this module set
        // `UPDATE_GOLDENS` (none currently do; defensive against future
        // additions). The mutex is process-local so cross-process runs
        // (cargo's test parallelism is intra-process) are not gated.
        let _guard = serial_lock();

        let info = skia_safe::ImageInfo::new_n32_premul((64, 64), None);
        let surface = skia_safe::surfaces::raster(&info, None, None)
            .expect("64x64 raster surface allocation");

        let mut painter = SkiaPainter::for_test(surface);
        painter.fill_rect(
            Rect::new(0.0, 0.0, 64.0, 64.0),
            &Paint::Solid(Color::rgba(255, 255, 255, 255)),
        );
        painter.fill_rect(
            Rect::new(16.0, 16.0, 32.0, 32.0),
            &Paint::Solid(Color::rgba(255, 0, 0, 255)),
        );
        let mut surface = painter
            .into_test_surface()
            .expect("test-mode painter must return its surface");

        // Strict mode is the Phase-0 default per PLAN.md §8.1 #1.
        // Two fill_rects on a clear surface produce reproducible bytes
        // across hosts (no AA, no font hinting, no gradient).
        let result =
            assert_golden_with("golden_harness_self_test", &mut surface, GoldenMode::Strict);
        if let Err(e) = result {
            panic!("self-test golden mismatch: {e}");
        }
    }

    /// Process-wide mutex guarding tests that touch `UPDATE_GOLDENS`.
    /// The current tests don't mutate the env var, but the lock
    /// is in place so future additions don't race the golden compare.
    fn serial_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
        LOCK.get_or_init(|| std::sync::Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }
}
