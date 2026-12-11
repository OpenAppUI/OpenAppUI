//! ON-SCREEN PRESENTED-BUFFER READBACK — the visual / integration leg of the
//! partial-repaint "everything is black" bug.
//! ======================================================================
//!
//! # BANNER — READ BEFORE TOUCHING THIS FILE
//!
//! **Verdict at HEAD: this is a GATE-ONLY, GUI-GATED INTEGRATION witness.**
//! The live test is excluded from the dev loop by the nextest default-filter
//! and run by `scripts/staff_test.sh`'s on-screen leg, which first BUILDS
//! `widget-showcase --features openapp/devtools` (a cargo build is a gate step,
//! not a test — card w5-69; this file used to spawn that build itself). The
//! test only spawns the prebuilt binary, and it additionally short-circuits to
//! a clean no-op (with a printed SKIP banner) unless `OPENAPP_ONSCREEN_E2E=1`
//! is set. It is **NOT** a headless test, it is **NOT** part of the normal
//! `cargo test` green set, and it **DOES NOT** — and must not — claim to
//! reproduce the on-screen visual black in a headless agent. (The pure
//! parser / sampling unit tests at the bottom run everywhere.)
//!
//! When it CAN run (a developer on a real macOS GUI session exports
//! `OPENAPP_ONSCREEN_E2E=1`) it is a **RED-for-the-right-reason** witness of
//! the live bug: under partial-repaint at its v0.1 default (engaged; gate
//! `openapp_paint::partial_repaint_engaged()` at
//! `crates/openapp-paint/src/damage.rs:84-88`, `unwrap_or(true)`), the actual
//! PRESENTED framebuffer of `widget-showcase --features openapp/devtools`
//! shows an opaque BLACK backdrop + black text where the `=0` (force-full-
//! repaint) run shows the opaque theme background (`#F5F5F7`) + legible text.
//! It greens when the framework is fixed (the fresh / never-fully-cleared
//! Skia surface region is cleared so the presented buffer carries the theme
//! background everywhere, not the zero-init `0x000000`).
//!
//! ## Why this file is the UPGRADE of `seam_temporal_first_frame_matches_steady_state.rs`
//!
//! That sibling file is structurally INCAPABLE of catching this bug, for one
//! load-bearing reason: it reads `OPENAPP_DUMP_FRAME`, whose dump is written
//! from `surface.image_snapshot().encode(PNG)`
//! (`crates/openapp-paint/src/skia/painter.rs:760-779`) — i.e. the **PRE-
//! swizzle Skia surface**, and PNG **RETAINS the alpha channel**. A never-
//! cleared surface region is `(0,0,0,0)` premul transparent-black; in the PNG
//! sink it dumps as *transparent* and composites over the viewer's white page,
//! so the offscreen dump *looks correct*. The ON-SCREEN present takes a
//! different sink — `blit::surface_to_u32_slice`
//! (`crates/openapp-paint/src/skia/blit.rs:113-118`) computes
//! `(r<<16)|(g<<8)|b` and **DROPS alpha** — so the same `(0,0,0,0)` pixel
//! becomes the u32 `0x000000`, which softbuffer's no-alpha XRGB CALayer
//! present shows as OPAQUE BLACK. The two sinks share RGB and diverge ONLY in
//! that alpha; that single bit of difference is the entire gap between
//! "offscreen dump looks correct" and "live window is black".
//!
//! Therefore: **the temporal/visual seam can only catch this if it reads the
//! PRESENTED buffer (the post-swizzle `0x00RRGGBB` slice that actually reaches
//! softbuffer), NOT the alpha-retaining `image_snapshot` PNG.** This file is
//! that upgrade. The old file is left in place (still `#[ignore]`'d) as the
//! historical SA48 temporal-byte-equality harness; this file supersedes it for
//! the partial-repaint on-screen-black regression class.
//!
//! ## Reconciliation with the prior art (binding context)
//!
//!   * **architectural_debt Entry 19** ("partial-repaint default flipped on
//!     after a two-gate visual smoke confirmed parity with the disabled
//!     path"): that 2026-06-07 smoke ran the `todo` example via the
//!     **`OPENAPP_DUMP_FRAME` offscreen path** (and the in-process replacement
//!     `damage_default_path_no_flicker_inprocess.rs` reads pixels via
//!     `read_pixels`, the **alpha-RETAINING** canonical RGBA8 readback). BOTH
//!     of those sinks keep alpha, so a never-cleared transparent-black region
//!     reads as transparent, not as the opaque black that the on-screen
//!     present produces. **That is exactly the gap this file fills**: the
//!     Entry-19 smoke validated the OFFSCREEN / alpha-retaining path and never
//!     exercised the on-screen alpha-DROPPING present. Entry 19 itself names
//!     this open follow-up: "un-ignore / replace the release-binary temporal
//!     e2e ... it must read the PRESENTED buffer, not the OPENAPP_DUMP_FRAME
//!     pre-blit image_snapshot." This file is that replacement's contract.
//!
//!   * **Orchestrator ruling #24 / the C1 item** (partial-repaint + golden /
//!     frame-dump CAPTURE produced a transparent / black backdrop;
//!     `docs/build/phase4.15/SHIP_AUDIT.md:131` records "all dumps taken with
//!     `PARTIAL_REPAINT=0`; backdrops sample opaque `(245,245,247,255)`"):
//!     the live on-screen black is the **SAME root-cause family** as that
//!     capture issue — both are the never-fully-cleared transparent-black Skia
//!     surface region under partial-repaint default-ON. They differ only in
//!     the SINK: the CAPTURE sink (`image_snapshot` PNG / golden `read_pixels`)
//!     keeps alpha and shows the region as *transparent* (hence ruling #24's
//!     `=0` workaround for goldens); the on-screen present sink drops alpha and
//!     shows it as *opaque black*. One defect, two surfaces. (The headless
//!     mechanism witnesses that pin this — the alpha-drop divergence, the
//!     fresh-surface full-clear contract, and the cross-frame off-damage
//!     retention through the real `begin_frame_into`/`end_frame` — live in
//!     `crates/openapp-paint`'s test suite; this file is the remaining VISUAL
//!     leg those mechanism tests honestly cannot cover.)
//!
//! ## What this file asserts (when `OPENAPP_ONSCREEN_E2E=1`)
//!
//! It spawns `widget-showcase --features openapp/devtools` as a real release-
//! binary subprocess on a live GUI session, captures the **PRESENTED**
//! framebuffer (the post-`copy_from_slice` softbuffer slice, i.e. the exact
//! `&[u32]` that reached the CALayer), twice:
//!   1. under the DEFAULT env (partial-repaint engaged — `OPENAPP_DAMAGE_RECT_
//!      PARTIAL_REPAINT` UNSET), and
//!   2. under `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` (force whole-canvas clear
//!      every frame — the known-good reference).
//! It then asserts the DEFAULT presented backdrop is the **opaque theme
//! background** (sampled at off-widget corner/edge pixels), matching the `=0`
//! reference — i.e. it is NOT `0x000000` opaque black. At HEAD this is RED:
//! the default backdrop samples `0x000000` while the `=0` reference samples
//! the theme `#F5F5F7`. After the framework fix both sample the theme color
//! and the test greens.
//!
//! ## REQUIRED FRAMEWORK HOOK (does not exist yet — this is the integration gate)
//!
//! There is currently **NO** way to read back the presented softbuffer slice
//! from a subprocess. `OPENAPP_DUMP_FRAME` dumps the wrong sink (the alpha-
//! retaining `image_snapshot`, `painter.rs:760-779`). This file documents and
//! depends on a NEW production debug hook to be added by the FIX phase
//! (NOT by this test author — authoring the hook is a production edit and
//! out of scope here):
//!
//!   * A new env var `OPENAPP_DUMP_PRESENT=/path/to/present.bin` that, in
//!     `SkiaPainter::end_frame` immediately AFTER
//!     `blit::surface_to_u32_slice(surface, &mut self.swizzle_buf)` succeeds
//!     and BEFORE / alongside `present(&self.swizzle_buf)`
//!     (`crates/openapp-paint/src/skia/painter.rs:799-801`), writes the raw
//!     post-swizzle `self.swizzle_buf` (the EXACT presented `&[u32]`) to disk
//!     as `width:u32 le, height:u32 le, then width*height * u32 le` — the
//!     presented `0x00RRGGBB` values verbatim, alpha already dropped, NOT a
//!     PNG. This is the on-screen analogue of the existing `OPENAPP_DUMP_FRAME`
//!     hook, sampling the post-swizzle slice instead of the pre-swizzle
//!     surface.
//!
//! Until that hook lands, the `read_presented_buffer` helper below will not
//! find a dump file and the test will FAIL with a clear "hook missing —
//! integration gate not yet wired" diagnostic (only when `OPENAPP_ONSCREEN_E2E
//! =1`; otherwise it is a clean SKIP). This is deliberate: the witness must
//! not silently pass without the hook, and it must not be faked into a
//! headless green.
//!
//! ## HEADLESS FEASIBILITY (no-false-green disclosure — BINDING)
//!
//! `headless_feasible = false`. This leg is genuinely NOT headless-testable:
//!   * the production `present` closure captures a real `softbuffer::Buffer`,
//!     whose construction needs a winit window + platform handles (no GPU /
//!     window session in a headless agent);
//!   * whether softbuffer's macOS CoreGraphics back-buffer truly arrives
//!     zeroed (`age()==0`) and whether the CALayer presents `0x000000` as
//!     opaque black are properties of the live windowing stack, not of any
//!     in-process buffer model.
//! The mechanism that CAUSES this visual symptom IS pinned headlessly, in
//! sibling tests that honestly do not claim to reproduce the visual black:
//!   * the alpha-drop present divergence —
//!     `crates/openapp-paint/src/skia/blit.rs`
//!     (`transparent_surface_region_swizzles_to_opaque_black_present`);
//!   * the whole-buffer-write present contract / age-0 model —
//!     `crates/openapp-paint/tests/spec/spec_softbuffer_present_age_contract.rs`;
//!   * (and the fresh-surface full-clear + cross-frame off-damage retention
//!     contracts authored alongside this investigation).
//! THIS file is the part those cannot reach: the live presented framebuffer.
//! It stays gate-only and GUI-gated; running it is the staff_test on-screen
//! leg on a GUI session (`OPENAPP_ONSCREEN_E2E=1`), never faked.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

// ---------------------------------------------------------------------------
// GUI gate + tuning constants
// ---------------------------------------------------------------------------

/// Opt-in gate. Every test body short-circuits to a clean printed SKIP unless
/// this is set to `1`. The default-filter keeps the live test out of the dev
/// loop; the staff_test on-screen leg runs it only when a developer on a real
/// GUI session opts in.
const ONSCREEN_E2E_GATE_ENV: &str = "OPENAPP_ONSCREEN_E2E";

/// The (to-be-added) production debug hook env var: dumps the POST-swizzle
/// presented softbuffer slice (the exact `&[u32]` that reaches softbuffer),
/// NOT the alpha-retaining `image_snapshot` PNG that `OPENAPP_DUMP_FRAME`
/// writes. See the file banner "REQUIRED FRAMEWORK HOOK".
const DUMP_PRESENT_ENV: &str = "OPENAPP_DUMP_PRESENT";

/// The single source-of-truth partial-repaint env gate
/// (`openapp_paint::partial_repaint_engaged`, `damage.rs:84`): UNSET or any
/// value `!= "0"` => engaged (the v0.1 DEFAULT); `"0"` => force whole-canvas
/// clear every frame (the known-good reference path).
const PARTIAL_REPAINT_ENV: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

/// Wait long enough for the subprocess to build its window, lay out, and paint
/// several real frames (cold-cache headroom). Matches the sibling A1 harness's
/// 4.0s budget.
const E2E_WAIT: Duration = Duration::from_millis(4000);

/// The canonical light-theme background `#F5F5F7` as the presented
/// `0x00RRGGBB` u32 (alpha dropped at present). This is what an off-widget
/// backdrop pixel MUST read as on a correct render. (R=0xF5, G=0xF5, B=0xF7.)
const THEME_BG_PRESENTED_U32: u32 = (0xF5u32 << 16) | (0xF5u32 << 8) | 0xF7u32;

/// Opaque black at present — the BUG value a never-cleared region produces.
const OPAQUE_BLACK_PRESENTED_U32: u32 = 0x0000_0000;

/// Serialize subprocess spawns on the shared `target/.cargo-lock` (mirrors the
/// sibling A1 `A1_GATE` and the smoke ship-gate's `SMOKE_GATE`).
static E2E_GATE: Mutex<()> = Mutex::new(());

/// Returns `true` iff the developer has explicitly opted into the live GUI
/// integration run. Prints a one-line SKIP banner when not.
fn gui_e2e_opted_in(test_name: &str) -> bool {
    if std::env::var(ONSCREEN_E2E_GATE_ENV).as_deref() == Ok("1") {
        return true;
    }
    eprintln!(
        "[onscreen-present-e2e] SKIP {test_name}: this is a GUI-gated \
         integration witness (headless_feasible=false). It reads the LIVE \
         PRESENTED softbuffer framebuffer of a real window and CANNOT run in a \
         headless agent. To run it on a real macOS GUI session: \
         `{ONSCREEN_E2E_GATE_ENV}=1 scripts/staff_test.sh --workspace` (its \
         on-screen leg builds widget-showcase, then runs this test). \
         It additionally requires the `{DUMP_PRESENT_ENV}` production debug \
         hook (post-swizzle presented-slice dump) to be wired; see the file \
         banner 'REQUIRED FRAMEWORK HOOK'."
    );
    false
}

// ---------------------------------------------------------------------------
// Presented-buffer subprocess harness
// ---------------------------------------------------------------------------

/// A presented framebuffer read back from the `OPENAPP_DUMP_PRESENT` hook: the
/// post-swizzle `0x00RRGGBB` u32 slice that reached softbuffer verbatim.
struct PresentedFrame {
    width: u32,
    height: u32,
    /// Row-major `width * height` presented `0x00RRGGBB` values.
    pixels: Vec<u32>,
}

impl PresentedFrame {
    fn at(&self, x: u32, y: u32) -> u32 {
        assert!(
            x < self.width && y < self.height,
            "sample ({x},{y}) out of bounds ({}x{})",
            self.width,
            self.height
        );
        self.pixels[(y * self.width + x) as usize]
    }
}

/// The release binary of `example` the staff_test on-screen leg built into its
/// own target dir (`OPENAPP_ONSCREEN_TARGET_DIR`, w5-69). Never the shared
/// `target/release`: a gate never builds there, so anything found there is
/// someone else's (possibly stale) build.
fn locate_release_binary(example: &str) -> PathBuf {
    std::env::var_os("OPENAPP_ONSCREEN_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("release")
        .join(format!("{example}{}", std::env::consts::EXE_SUFFIX))
}

/// Parse a presented-buffer dump written by the `OPENAPP_DUMP_PRESENT` hook.
/// Format (binding contract with the hook): `width: u32 LE`, `height: u32 LE`,
/// then `width*height` × `u32 LE` of `0x00RRGGBB` presented values.
fn parse_present_dump(path: &Path) -> Result<PresentedFrame, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("read present dump {}: {e}", path.display()))?;
    if bytes.len() < 8 {
        return Err(format!(
            "present dump {} too short ({} bytes); expected at least the 8-byte \
             w/h header",
            path.display(),
            bytes.len()
        ));
    }
    let width = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let height = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let expected_px = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| format!("present dump {} dims overflow", path.display()))?;
    let expected_len = 8 + expected_px * 4;
    if bytes.len() != expected_len {
        return Err(format!(
            "present dump {} length {} != expected {} for {width}x{height}",
            path.display(),
            bytes.len(),
            expected_len
        ));
    }
    let mut pixels = Vec::with_capacity(expected_px);
    for chunk in bytes[8..].chunks_exact(4) {
        pixels.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(PresentedFrame {
        width,
        height,
        pixels,
    })
}

/// Spawn `widget-showcase --features openapp/devtools` as a real release
/// binary on a live GUI session, with the `OPENAPP_DUMP_PRESENT` hook pointed
/// at a temp file and `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` set per
/// `partial_repaint`. Wait `E2E_WAIT`, terminate, and read back the presented
/// framebuffer.
///
/// `partial_repaint`:
///   * `None`   => leave the env UNSET (the v0.1 DEFAULT — partial repaint
///                 engaged; the bug-exhibiting path).
///   * `Some(v)` => set `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=v` (`"0"` is the
///                 known-good force-full-repaint reference).
///
/// Returns `Err` (NOT a panic) when the dump file is absent / malformed so the
/// caller can attach the "hook missing — integration gate not yet wired"
/// diagnostic.
fn run_showcase_and_read_present(partial_repaint: Option<&str>) -> Result<PresentedFrame, String> {
    static NONCE: AtomicU32 = AtomicU32::new(0);
    let nonce = NONCE.fetch_add(1, Ordering::SeqCst);

    let dir = std::env::temp_dir().join("openapp_onscreen_present");
    let _ = std::fs::create_dir_all(&dir);
    let present_path = dir.join(format!("showcase_present_{nonce}.bin"));
    let log_path = dir.join(format!("showcase_present_{nonce}.log"));
    let _ = std::fs::remove_file(&present_path);

    // Card w5-69 — the binary is PREBUILT by the staff_test on-screen leg; a
    // test never runs a cargo build.
    let binary_path = locate_release_binary("widget-showcase");
    if !binary_path.exists() {
        return Err(format!(
            "{} is not built: the staff_test on-screen leg builds it into its own \
             target dir and passes it as OPENAPP_ONSCREEN_TARGET_DIR before running this \
             test",
            binary_path.display()
        ));
    }

    let log_file_app = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&log_path)
        .map_err(|e| format!("open log for append: {e}"))?;
    let log_file_app_clone = log_file_app
        .try_clone()
        .map_err(|e| format!("clone log (run): {e}"))?;

    let mut cmd = Command::new(&binary_path);
    cmd.env(DUMP_PRESENT_ENV, &present_path)
        // The devtools debug overlay (the outlines the user observed live) is
        // active in the `--features openapp/devtools` build; we deliberately
        // run the SAME chrome the user reproduced the bug with so the backdrop
        // sample is apples-to-apples.
        .stdout(log_file_app)
        .stderr(log_file_app_clone);
    match partial_repaint {
        Some(v) => {
            cmd.env(PARTIAL_REPAINT_ENV, v);
        }
        None => {
            // Explicitly REMOVE any inherited value so we exercise the true
            // default (engaged via `unwrap_or(true)`).
            cmd.env_remove(PARTIAL_REPAINT_ENV);
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", binary_path.display()))?;

    std::thread::sleep(E2E_WAIT);

    let _ = child.kill();
    let _ = child.wait();

    if !present_path.exists() {
        return Err(format!(
            "INTEGRATION GATE NOT WIRED: presented-buffer dump {} was never \
             written. The `{DUMP_PRESENT_ENV}` production debug hook (post-\
             swizzle `swizzle_buf` dump in `SkiaPainter::end_frame`, after \
             `surface_to_u32_slice`, painter.rs:799-801) does not yet exist. \
             This witness REQUIRES that hook to read the PRESENTED buffer — it \
             must NOT fall back to the alpha-retaining `OPENAPP_DUMP_FRAME` \
             image_snapshot (that is the exact sink whose alpha-retention \
             hides this bug). See the file banner 'REQUIRED FRAMEWORK HOOK'. \
             Subprocess log: {}",
            present_path.display(),
            log_path.display()
        ));
    }

    parse_present_dump(&present_path)
}

/// Sample a set of off-widget backdrop pixels: the four corners inset by a
/// small margin plus the mid-points of each edge. These are positions that, on
/// the showcase layout, fall on the background (not on an opaque button fill or
/// a debug-overlay outline) — so on a correct render they read the theme
/// background, and under the bug they read opaque black.
fn backdrop_sample_points(w: u32, h: u32) -> Vec<(u32, u32)> {
    let m = 8u32.min(w.saturating_sub(1)).min(h.saturating_sub(1));
    let (mx, my) = (w / 2, h / 2);
    vec![
        (m, m),
        (w.saturating_sub(1 + m), m),
        (m, h.saturating_sub(1 + m)),
        (w.saturating_sub(1 + m), h.saturating_sub(1 + m)),
        (mx, m),
        (mx, h.saturating_sub(1 + m)),
        (m, my),
        (w.saturating_sub(1 + m), my),
    ]
}

/// Count how many of `points` read EXACTLY `value` in `frame`.
fn count_pixels_equal(frame: &PresentedFrame, points: &[(u32, u32)], value: u32) -> usize {
    points
        .iter()
        .filter(|&&(x, y)| frame.at(x, y) == value)
        .count()
}

// ---------------------------------------------------------------------------
// The witness
// ---------------------------------------------------------------------------

/// **THE VISUAL / INTEGRATION LEG — RED at HEAD, greens on the framework fix.**
///
/// Spawns `widget-showcase --features openapp/devtools` twice — once at the
/// DEFAULT env (partial repaint engaged; the bug path) and once with
/// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` (force full repaint; the known-good
/// reference) — reads back the PRESENTED softbuffer slice each time, and
/// asserts:
///
///   1. the `=0` reference backdrop is the opaque theme background
///      (`#F5F5F7` → `0x00F5F5F7`) — sanity that the reference path is correct
///      and the sample points really land on the backdrop;
///   2. the DEFAULT backdrop equals the `=0` reference backdrop — i.e. the
///      live presented window is NOT black under the default. At HEAD this
///      FAILS: the default backdrop samples `0x000000` (opaque black) because
///      the never-fully-cleared Skia surface region swizzles to `0x000000` and
///      softbuffer presents it as opaque black, while the `=0` reference does
///      a whole-canvas clear and presents the theme background.
///
/// This is the on-screen analogue the offscreen `OPENAPP_DUMP_FRAME` temporal
/// seam could never catch (alpha-retaining sink). It cannot be satisfied
/// vacuously: assertion (1) anchors the sample points on a real backdrop, and
/// the anti-vacuity check below requires the reference frame to actually carry
/// the theme color at the sampled points.
// Gate-only (w5-69): excluded by the nextest default-filter, run by the
// staff_test on-screen leg on a GUI session. NEVER faked headless.
#[test]
fn onscreen_default_partial_repaint_backdrop_matches_full_repaint() {
    if !gui_e2e_opted_in("onscreen_default_partial_repaint_backdrop_matches_full_repaint") {
        return;
    }
    let _guard = E2E_GATE.lock().unwrap_or_else(|p| p.into_inner());

    // Reference: force full repaint every frame (known-good).
    let reference = run_showcase_and_read_present(Some("0"))
        .unwrap_or_else(|e| panic!("reference (=0) run failed: {e}"));

    // Default: partial repaint engaged (the v0.1 default; the bug path).
    let default = run_showcase_and_read_present(None)
        .unwrap_or_else(|e| panic!("default (engaged) run failed: {e}"));

    // Dimensions must agree to compare per-pixel.
    assert_eq!(
        (default.width, default.height),
        (reference.width, reference.height),
        "default presented frame dims {}x{} != reference {}x{}; a window-resize \
         race makes the per-pixel comparison meaningless",
        default.width,
        default.height,
        reference.width,
        reference.height,
    );

    let points = backdrop_sample_points(reference.width, reference.height);

    // (1) Reference sanity + anti-vacuity: the `=0` reference backdrop must
    // carry the opaque theme background at the sampled points. If the sample
    // points don't land on the backdrop (layout drift), this fails LOUDLY here
    // rather than letting (2) prove nothing.
    let ref_theme = count_pixels_equal(&reference, &points, THEME_BG_PRESENTED_U32);
    assert!(
        ref_theme >= points.len() / 2,
        "reference (=0) backdrop did NOT carry the opaque theme background \
         {THEME_BG_PRESENTED_U32:#010x} at the sampled backdrop points \
         ({ref_theme}/{} matched). Either the sample points drifted off the \
         backdrop (re-derive backdrop_sample_points for the current showcase \
         layout) or the reference path itself regressed. Reference samples: \
         {:?}",
        points.len(),
        points
            .iter()
            .map(|&(x, y)| format!("({x},{y})={:#010x}", reference.at(x, y)))
            .collect::<Vec<_>>(),
    );

    // (2) THE BUG ASSERTION. The DEFAULT (engaged) presented backdrop must
    // match the reference at every sampled backdrop point — i.e. it must NOT
    // be opaque black. RED at HEAD.
    let default_black = count_pixels_equal(&default, &points, OPAQUE_BLACK_PRESENTED_U32);
    let mut mismatches = Vec::new();
    for &(x, y) in &points {
        let d = default.at(x, y);
        let r = reference.at(x, y);
        if d != r {
            mismatches.push(format!("({x},{y}) default={d:#010x} reference={r:#010x}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "ON-SCREEN PARTIAL-REPAINT BLACK BUG REPRODUCED: under the DEFAULT \
         (partial repaint engaged) the live PRESENTED backdrop diverges from \
         the `=0` (full-repaint) reference at {} of {} sampled points; {} of \
         them are opaque black {OPAQUE_BLACK_PRESENTED_U32:#010x} (the never-\
         cleared Skia surface region swizzled to 0x000000 and presented as \
         opaque black on the no-alpha XRGB CALayer). The offscreen \
         OPENAPP_DUMP_FRAME path masks this because its image_snapshot PNG \
         RETAINS alpha and dumps the same region as transparent. Fix the \
         framework so the fresh / never-fully-cleared surface region is \
         cleared to the theme background BEFORE present. Mismatches: {:#?}",
        mismatches.len(),
        points.len(),
        default_black,
        mismatches,
    );
}

#[cfg(test)]
mod harness_self_tests {
    //! These DO run headlessly (they exercise the dump parser + sample-point
    //! geometry + classification helpers — pure CPU, no window). They do NOT
    //! and CANNOT reproduce the visual bug; they only protect the harness
    //! itself from silently rotting (e.g. a malformed-dump parse that returns
    //! a vacuous all-zero frame would make the live assertion meaningless).
    use super::*;

    /// Build a present-dump byte image from explicit pixels and confirm the
    /// parser round-trips dims + values exactly. Guards against an endianness
    /// / header-offset bug in `parse_present_dump` that would silently corrupt
    /// the live comparison.
    #[test]
    fn parse_present_dump_round_trips() {
        let w = 3u32;
        let h = 2u32;
        let px: Vec<u32> = vec![
            0x00F5_F5F7,
            0x0000_0000,
            0x0012_3456,
            0x00AB_CDEF,
            0x00FF_FFFF,
            0x0000_00FF,
        ];
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&w.to_le_bytes());
        bytes.extend_from_slice(&h.to_le_bytes());
        for &p in &px {
            bytes.extend_from_slice(&p.to_le_bytes());
        }
        let dir = std::env::temp_dir().join("openapp_onscreen_present_selftest");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("roundtrip.bin");
        std::fs::write(&path, &bytes).expect("write selftest dump");

        let frame = parse_present_dump(&path).expect("parse should succeed");
        assert_eq!((frame.width, frame.height), (w, h));
        assert_eq!(frame.pixels, px);
        assert_eq!(frame.at(0, 0), 0x00F5_F5F7);
        assert_eq!(frame.at(1, 0), 0x0000_0000);
        assert_eq!(frame.at(2, 1), 0x0000_00FF);
    }

    /// A truncated / header-only dump must be REJECTED (Err), never parsed
    /// into a vacuous frame. Pins that the "hook missing / malformed" path is
    /// an explicit failure, not a silent empty green.
    #[test]
    fn parse_present_dump_rejects_truncated() {
        let dir = std::env::temp_dir().join("openapp_onscreen_present_selftest");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("truncated.bin");
        // Claims 4x4 = 16 px (64 bytes payload) but provides only 4 bytes.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 4]);
        std::fs::write(&path, &bytes).expect("write truncated dump");
        assert!(parse_present_dump(&path).is_err());
    }

    /// The bug value and the theme value must be DISTINCT u32s, or assertion
    /// (2) in the live witness could not tell "black backdrop" from "theme
    /// backdrop". Trivial but load-bearing: a future edit that (wrongly) made
    /// the theme constant `0x000000` would silently defang the witness.
    #[test]
    fn bug_value_and_theme_value_are_distinct() {
        assert_ne!(
            THEME_BG_PRESENTED_U32, OPAQUE_BLACK_PRESENTED_U32,
            "the theme-background present value must differ from opaque black, \
             or the on-screen black-backdrop witness cannot distinguish them"
        );
        // And the theme constant must actually be #F5F5F7 with alpha dropped.
        assert_eq!(THEME_BG_PRESENTED_U32, 0x00F5_F5F7);
    }

    /// Sample points must be in-bounds and non-degenerate for a realistic
    /// window size. Guards the geometry helper against an off-by-one that
    /// would push a sample out of bounds (panic in `at`) on the live run.
    #[test]
    fn backdrop_sample_points_in_bounds() {
        for &(w, h) in &[(1u32, 1u32), (16, 16), (800, 600), (1440, 900)] {
            let pts = backdrop_sample_points(w, h);
            assert!(!pts.is_empty(), "no sample points for {w}x{h}");
            for &(x, y) in &pts {
                assert!(x < w && y < h, "sample ({x},{y}) out of bounds for {w}x{h}");
            }
        }
    }
}
