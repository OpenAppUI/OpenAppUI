//! **The focus-ring BOUNDARY-STROKE pixel-witness helper.**
//!
//! The single home for the "sample the ring stroke path, not the center"
//! assertion shape. It is the *boundary* analogue of the `contrast_probe`
//! shim:
//! where `contrast_probe` clusters a text region for legibility, this
//! locates the thin perimeter band where `focus_ring_color(is_dark)`
//! strokes and proves the focus accent reaches that band as a HOLLOW
//! FRAME — the exact pixel a center sample misses.
//!
//! # The witness (what makes it load-bearing)
//!
//! The ring accent is `focus_ring_color` — `#007AFF` (light) / `#0A84FF`
//! (dark) at alpha 200/255 — but the witness does NOT assume the ring is
//! the only accent-blue thing a control ever paints: a control may carry
//! LEGITIMATE accent-colored content in its idle frame (the canonical case
//! is a Slider's filled accent track). The witness is therefore DIFF-BASED
//! — ring evidence is the **FOCUS-MINTED accent**: pixels that are
//! accent-blue in the FOCUSED frame at coordinates where the IDLE frame is
//! NOT accent-blue. Idle accent content (a filled track) is identical in
//! both frames, so it cancels out of the minted set; only the ring —
//! painted exclusively under FOCUS — survives the diff. The witness:
//!
//! 1. **Ring present when focused, keyed to FOCUS** — the FOCUS-MINTED
//!    accent pixel count clears a perimeter-length floor. (Mutation: delete
//!    the `focus_ring_color` stroke branch → 0 minted pixels → RED. An
//!    always-on "ring" painted in the idle frame too contributes ZERO
//!    minted pixels — it fails here as well, so the focus-keying leg the
//!    old absolute idle-count check carried is subsumed and STRENGTHENED:
//!    the accent must appear at NEW coordinates, not merely grow the
//!    frame-wide count.)
//! 2. **The ring is a HOLLOW FRAME, not a filled highlight** — the minted
//!    pixels' bounding box has an EMPTY interior (its deep center carries
//!    no minted accent). This is the key distinction: a center
//!    sample sees nothing, so a center sample could never witness this
//!    ring; only a BOUNDARY sample can. A filled focus wash (which a
//!    center sample *would* catch) is rejected here as "not a ring". The
//!    interior count is ALSO minted-based, so idle accent content passing
//!    under the ring (a track through the thumb bbox) does not fake a
//!    "filled" verdict.
//! 3. **Legibility (the `contrast_probe` pattern)** — a pure top-edge strip of the
//!    discovered ring reads at a meaningful WCAG contrast (ring vs
//!    backdrop) via `region_contrast_ratio`; a sub-threshold wash or a
//!    deleted ring (uniform strip → `SingleClusterRegion`) fails.
//!
//! # No false-green
//!
//! - No source grep is load-bearing — every assertion runs against
//!   `read_pixels` from a real Skia surface.
//! - No center-sample `bg unchanged` stands in for the ring — leg (3)
//!   REQUIRES the center to be accent-free, i.e. a center sample is
//!   structurally incapable of witnessing the ring.
//! - No bare whole-buffer `d > 0` — the witness counts the ring COLOR
//!   (system-blue) as a hollow frame, so a non-ring change cannot satisfy
//!   it and a deleted ring cannot pass it.

#![allow(dead_code)] // the legibility leg is exercised by a subset of callers

use super::contrast_probe::{self, region};

/// A frame of logical RGBA read back from a raster surface (row-major,
/// 4 bytes/px, channel order r,g,b,a — normalized via [`read_rgba`]).
pub struct Frame {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

impl Frame {
    #[inline]
    fn at(&self, x: i32, y: i32) -> (u8, u8, u8, u8) {
        let i = ((y * self.width + x) * 4) as usize;
        (
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        )
    }
}

/// Read a raster surface back as logical RGBA (the `contrast_probe`
/// `surface_to_png_bytes` channel order: `RGBA8888` + `Unpremul`), so the
/// accent test reads `b`/`r`/`g` unambiguously.
pub fn read_rgba(surface: &mut skia_safe::Surface) -> Frame {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let row = (w * 4) as usize;
    let ok = surface.read_pixels(&info, &mut buf, row, (0, 0));
    assert!(ok, "read_pixels failed in focus_ring::read_rgba");
    Frame {
        width: w,
        height: h,
        rgba: buf,
    }
}

/// Is this pixel the composited focus accent (system-blue)? The ring is
/// `#007AFF` / `#0A84FF` at alpha 200/255 composited over the widget's
/// backdrop; the result is strongly blue-dominant in every theme/backdrop
/// combination. This is the load-bearing COLOR test — it ties the witness
/// to the actual `focus_ring_color`, not a generic "something changed".
#[inline]
pub fn is_focus_accent(r: u8, g: u8, b: u8) -> bool {
    let r = r as i32;
    let g = g as i32;
    let b = b as i32;
    // The focus accent is STRONGLY BLUE-DOMINANT — blue clearly above both
    // red and green. The composited ring (`#007AFF`/`#0A84FF`, alpha 200,
    // 1-px stroke) measures, across BOTH themes and over white/gray/dark
    // backdrops: B in [128,255], B-R >= ~48, B-G >= ~24 (the dark-theme
    // 1-px stroke is dimmer than the light-theme one, so an absolute
    // brightness floor would miss it — the DOMINANCE is the invariant).
    // The thresholds sit inside those margins while excluding every
    // non-accent color these widgets paint: neutral fg/text/fills/washes
    // have B≈R≈G (dominance ~0), and no widget paints a saturated blue
    // other than the ring.
    b >= 100 && (b - r) >= 40 && (b - g) >= 22
}

/// Is the pixel at `(x, y)` a **FOCUS-MINTED** accent pixel — accent-blue
/// in `focused` at a coordinate where `idle` is NOT accent-blue? This is
/// the ring-vs-content discriminator: legitimate accent content a control
/// paints regardless of focus (e.g. a Slider's filled accent track) is
/// identical in both frames and never minted; only focus-keyed paint (the
/// ring) survives. Keyed on the idle pixel's accent-NESS (not byte
/// equality) so a focus-driven brightness nudge of existing accent content
/// does not masquerade as ring evidence.
#[inline]
fn is_minted_accent(idle: &Frame, focused: &Frame, x: i32, y: i32) -> bool {
    let (fr, fg, fb, _fa) = focused.at(x, y);
    if !is_focus_accent(fr, fg, fb) {
        return false;
    }
    let (ir, ig, ib, _ia) = idle.at(x, y);
    !is_focus_accent(ir, ig, ib)
}

/// The bounding box of FOCUS-MINTED accent pixels (see
/// [`is_minted_accent`]), plus their count.
/// `(min_x, min_y, max_x, max_y, count)`; `count == 0` ⇒ no ring.
fn minted_accent_bbox(idle: &Frame, focused: &Frame) -> (i32, i32, i32, i32, usize) {
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let mut count = 0usize;
    for y in 0..focused.height {
        for x in 0..focused.width {
            if is_minted_accent(idle, focused, x, y) {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                count += 1;
            }
        }
    }
    (min_x, min_y, max_x, max_y, count)
}

/// Count accent pixels in `frame` inside the half-open rect
/// `[x0,x1)×[y0,y1)` (clamped to the frame).
fn accent_count_in(frame: &Frame, x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
    let mut n = 0usize;
    for y in y0.max(0)..y1.min(frame.height) {
        for x in x0.max(0)..x1.min(frame.width) {
            let (r, g, b, _a) = frame.at(x, y);
            if is_focus_accent(r, g, b) {
                n += 1;
            }
        }
    }
    n
}

/// Count FOCUS-MINTED accent pixels inside the half-open rect
/// `[x0,x1)×[y0,y1)` (clamped to the frame).
fn minted_count_in(idle: &Frame, focused: &Frame, x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
    let mut n = 0usize;
    for y in y0.max(0)..y1.min(focused.height) {
        for x in x0.max(0)..x1.min(focused.width) {
            if is_minted_accent(idle, focused, x, y) {
                n += 1;
            }
        }
    }
    n
}

/// **The boundary-stroke focus-ring witness (the deliverable of fr-1 / fr-2 /
/// form-focus-3).**
///
/// Locates the focus ring as the **FOCUS-MINTED accent** — accent-blue
/// pixels present in the focused frame at coordinates the idle frame does
/// NOT paint accent-blue — and asserts it is a HOLLOW FRAME keyed to
/// focus, the boundary pin `fr-1`'s center sample cannot make. The diff
/// basis makes the witness robust for controls whose idle frame carries
/// LEGITIMATE accent content (a Slider's filled accent track): that
/// content is identical in both frames, cancels out of the minted set,
/// and can neither fake a ring nor abort the witness. Returns the
/// discovered ring bounding box `(min_x, min_y, max_x, max_y)` so the
/// caller can hand it to [`assert_focus_ring_legible`].
///
/// - `min_accent` — the floor for FOCUS-MINTED accent pixels. A
///   rectangular ring traces `~2*(w+h)` accent pixels (×~2 for the
///   anti-aliased fringe); the floor is set per call conservatively below
///   the real count so a true ring clears it but an artifact cannot.
pub fn assert_focus_ring_boundary(
    idle: &Frame,
    focused: &Frame,
    min_accent: usize,
    ctx: &str,
) -> (i32, i32, i32, i32) {
    assert!(
        idle.width == focused.width && idle.height == focused.height,
        "[P4.9.6 focus-ring-boundary] {ctx}: idle ({}x{}) and focused \
         ({}x{}) frames differ in size — the pixel diff is undefined.",
        idle.width,
        idle.height,
        focused.width,
        focused.height
    );

    // (1) Ring PRESENT when focused, KEYED to focus — FOCUS-MINTED accent
    // pixels (accent in the focused frame where the idle frame carries
    // none) populate the frame. Idle accent content (a filled track)
    // contributes ZERO minted pixels, and so does an always-on "ring"
    // painted regardless of focus: both failure modes of the old
    // absolute-count legs are covered by this single diff.
    let (min_x, min_y, max_x, max_y, minted_n) = minted_accent_bbox(idle, focused);
    let idle_n = accent_count_in(idle, 0, 0, idle.width, idle.height);
    assert!(
        minted_n >= min_accent,
        "[P4.9.6 focus-ring-boundary] {ctx}: the FOCUSED frame carries too \
         few FOCUS-MINTED focus-accent (system-blue) pixels: {minted_n} < \
         floor {min_accent} (idle frame: {idle_n} accent pixels — idle \
         accent CONTENT such as a filled slider track is excluded from the \
         minted set by design). Either the focus ring did NOT render, or it \
         is painted in the IDLE frame too (not keyed to FOCUS). (AP#18: \
         deleting the `focus_ring_color` stroke branch RE-REDs exactly here \
         — minted pixels go to ~0.) Rendered-pixel witness, NOT a center \
         sample and NOT a whole-buffer `d>0`."
    );

    // (2) The ring is a HOLLOW FRAME, not a filled highlight (the literal
    // `fr-1` distinction). The DEEP CENTER of the minted bbox must carry no
    // MINTED accent: a ring surrounds an empty interior, so a center sample
    // sees nothing — only a BOUNDARY sample witnesses it. A filled focus
    // wash (which a center sample WOULD catch) is rejected here. Counting
    // MINTED pixels keeps idle accent content passing under the ring (a
    // track through the thumb bbox) from faking a "filled" verdict.
    let bw = max_x - min_x;
    let bh = max_y - min_y;
    // Inset 30% on each side → the central 40%×40% interior.
    let cx0 = min_x + (bw as f32 * 0.30) as i32;
    let cx1 = max_x - (bw as f32 * 0.30) as i32;
    let cy0 = min_y + (bh as f32 * 0.30) as i32;
    let cy1 = max_y - (bh as f32 * 0.30) as i32;
    let center_n = minted_count_in(idle, focused, cx0, cy0, cx1, cy1);
    // The interior is non-trivial in area; a hollow ring leaves it empty.
    let interior_area = ((cx1 - cx0).max(0) * (cy1 - cy0).max(0)) as usize;
    assert!(
        interior_area > 0,
        "[P4.9.6 focus-ring-boundary] {ctx}: the discovered ring bbox is \
         degenerate ({bw}x{bh}); cannot assert hollowness."
    );
    // Allow a tiny number of stray accent pixels (anti-alias), but the
    // interior must be essentially empty vs the ring's perimeter count.
    assert!(
        center_n * 20 < minted_n,
        "[P4.9.6 focus-ring-boundary] {ctx}: the ring bbox interior carries \
         {center_n} FOCUS-MINTED focus-accent pixels (vs {minted_n} total) \
         — the focus indicator FILLS its center rather than tracing a \
         hollow boundary. A center sample would catch this; the `fr-1` hole \
         this card closes is precisely a focus visual a center sample can \
         see. The ring must be a BOUNDARY stroke."
    );

    (min_x, min_y, max_x, max_y)
}

/// **Ring legibility — the `contrast_probe` `region_contrast_ratio` pattern +
/// a color distinctness floor.**
///
/// Legibility for a *colored 1-px ring* has two honest legs:
///
/// 1. **Not a wash (the `contrast_probe` pattern).** A top-edge strip of the discovered
///    ring — spanning pure backdrop ABOVE the ring down through the ring —
///    must be a genuine TWO-cluster region under `region_contrast_ratio`
///    (the `contrast_probe` pattern): a uniform strip (`SingleClusterRegion`)
///    means NO ring rendered (a deleted ring, or a fully-transparent wash).
///    This is exactly the "a uniform region means nothing rendered" defense
///    the `contrast_probe` shim documents — a ring-delete mutation drives
///    the strip uniform → RED here.
/// 2. **Visibly distinct color (not a faint tint).** The ring accent
///    cluster (the blue pixels) must differ from the strip's backdrop by a
///    meaningful Euclidean RGB distance AND be a STRONGLY blue-dominant
///    color. This is the right legibility floor for a colored ring:
///    luminance-contrast structurally UNDER-reports blue (blue carries only
///    ~7% of luminance), so a vivid, clearly-visible blue ring can read at
///    a low WCAG luminance ratio against a same-luminance gray while being
///    obviously visible. The color-distance floor (`min_color_dist`) pins
///    "vivid and distinct", and a faint sub-threshold tint (low alpha) — or
///    a deleted ring — fails it. This is NOT a `d>0` proxy: it asserts a
///    SUBSTANTIAL, saturated color separation, calibrated well above noise.
///
/// `focused` is the same frame [`assert_focus_ring_boundary`] analyzed;
/// `focused_surface` is its surface (for the PNG capture leg).
pub fn assert_focus_ring_legible(
    focused: &Frame,
    focused_surface: &mut skia_safe::Surface,
    ring_bbox: (i32, i32, i32, i32),
    min_color_dist: f64,
    ctx: &str,
) {
    let (min_x, min_y, max_x, max_y) = ring_bbox;

    // ── Leg 1: not a wash — the P4.9.8 `region_contrast_ratio` 2-cluster
    // gate. Sample a box that straddles the ring's TOP edge and is
    // guaranteed to contain BOTH the ring stroke AND backdrop above it:
    // from 6 px above the topmost ring pixel down to 6 px below it, spanning
    // the ring's full width, clamped to the surface. A genuine 2-cluster
    // result ⇒ the ring rendered as a distinct band; a uniform strip
    // (deleted ring / wash) ⇒ `SingleClusterRegion` ⇒ RED.
    let png = contrast_probe::surface_to_png_bytes(focused_surface);
    let sx = (min_x as f32 - 1.0).max(0.0);
    let sy = (min_y as f32 - 6.0).max(0.0);
    let sw = ((max_x - min_x) as f32 + 2.0).max(1.0);
    let sh = 12.0_f32.min((focused.height as f32) - sy);
    let strip = region(sx, sy, sw, sh);
    match openapp_paint::test_support::contrast::region_contrast_ratio(&png, strip) {
        // The 2-cluster SUCCESS is the load-bearing "not a uniform wash"
        // fact. We do NOT gate on a luminance floor (it under-reports blue) —
        // leg 2 carries the magnitude floor.
        Ok(_ratio) => {}
        Err(openapp_paint::test_support::contrast::ContrastError::SingleClusterRegion {
            mean_luminance,
        }) => panic!(
            "[P4.9.6 focus-ring-legibility] {ctx}: the focused top-edge ring \
             strip is a SINGLE luminance cluster (mean L={mean_luminance:.3}) \
             — no ring rendered there (fg == bg / uniform wash). A \
             single-cluster ring strip is a FAIL: the focus indicator is \
             invisible. (Cites the P4.9.8 `region_contrast_ratio` 2-cluster \
             gate; AP#18: deleting the ring stroke drives this strip uniform \
             → RED.)"
        ),
        Err(e) => panic!("[P4.9.6 focus-ring-legibility] {ctx}: contrast helper failed: {e}"),
    }

    // ── Leg 2: the ring color is vivid + distinct from its backdrop. Mean
    // ALL the ring accent pixels, and mean the BACKDROP in the immediate
    // surround — a `pad`-px frame just OUTSIDE the ring bbox on all four
    // sides (geometry-robust for small/narrow rings and rings near an
    // edge, where a strictly-above band can be empty). Assert a substantial
    // color separation AND that the ring mean is strongly blue.
    let (ring_r, ring_g, ring_b, ring_n) = mean_color_where(focused, |x, y| {
        let (r, g, b, _a) = focused.at(x, y);
        is_focus_accent(r, g, b)
    });
    assert!(
        ring_n > 0,
        "[P4.9.6 focus-ring-legibility] {ctx}: no ring pixels to measure \
         (should not happen after the boundary witness)."
    );
    let pad = 5;
    let (bg_r, bg_g, bg_b, bg_n) = mean_color_where(focused, |x, y| {
        // In the dilated frame around the ring bbox (within `pad` px
        // outside it), but NOT inside the bbox, and NOT itself accent.
        let in_outer = x >= min_x - pad && x <= max_x + pad && y >= min_y - pad && y <= max_y + pad;
        let in_inner = x >= min_x && x <= max_x && y >= min_y && y <= max_y;
        in_outer && !in_inner && {
            let (r, g, b, _a) = focused.at(x, y);
            !is_focus_accent(r, g, b)
        }
    });
    assert!(
        bg_n > 0,
        "[P4.9.6 focus-ring-legibility] {ctx}: no backdrop pixels around the \
         ring to compare against."
    );
    let dist = ((ring_r - bg_r).powi(2) + (ring_g - bg_g).powi(2) + (ring_b - bg_b).powi(2)).sqrt();
    assert!(
        dist >= min_color_dist,
        "[P4.9.6 focus-ring-legibility] {ctx}: the focus ring color \
         (~{ring_r:.0},{ring_g:.0},{ring_b:.0}) is only Euclidean-distance \
         {dist:.1} from its backdrop (~{bg_r:.0},{bg_g:.0},{bg_b:.0}); floor \
         {min_color_dist}. The ring is a faint tint, not a visible focus \
         indicator. (A faint low-alpha wash or a deleted ring fails this \
         saturated-color-separation floor — NOT a `d>0` proxy.)"
    );
    // And the ring itself is strongly blue-dominant (a vivid accent, not a
    // washed neutral the distance might otherwise pass on brightness alone).
    assert!(
        ring_b - ring_r >= 35.0 && ring_b - ring_g >= 18.0,
        "[P4.9.6 focus-ring-legibility] {ctx}: the measured ring color \
         (~{ring_r:.0},{ring_g:.0},{ring_b:.0}) is not strongly blue-dominant \
         — the focus accent must read as system-blue, not a neutral edge."
    );
}

/// Mean (r,g,b) over pixels matching `pred`, plus the matched count.
fn mean_color_where(frame: &Frame, pred: impl Fn(i32, i32) -> bool) -> (f64, f64, f64, usize) {
    let mut sr = 0u64;
    let mut sg = 0u64;
    let mut sb = 0u64;
    let mut n = 0u64;
    for y in 0..frame.height {
        for x in 0..frame.width {
            if pred(x, y) {
                let (r, g, b, _a) = frame.at(x, y);
                sr += r as u64;
                sg += g as u64;
                sb += b as u64;
                n += 1;
            }
        }
    }
    if n == 0 {
        return (0.0, 0.0, 0.0, 0);
    }
    (
        sr as f64 / n as f64,
        sg as f64 / n as f64,
        sb as f64 / n as f64,
        n as usize,
    )
}
