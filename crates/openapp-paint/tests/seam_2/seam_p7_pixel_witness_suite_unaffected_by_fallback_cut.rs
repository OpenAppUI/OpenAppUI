//! Phase 7 — Metal GPU backend — **E7** (softbuffer fallback simplification —
//! user-ruled **D4** "cut old code"). **D6-kind-3 COVERAGE / REGRESSION SEAM
//! (`is_red = false`).**
//!
//! ============================================================================
//! WHY THIS IS A GREEN COVERAGE / REGRESSION SEAM, NOT AN `INTENTIONAL RED`
//! ============================================================================
//!
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md` (Phase-7 Metal GPU backend).
//! Binding witness-kind rules: `docs/build/phase7-MetalGPU/ENTRIES.md` §D6 +
//! §D4 + §E7. House GREEN-seam precedent in this crate:
//! `crates/openapp-paint/tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`;
//! the sibling E7 full-frame correctness seam
//! `crates/openapp-paint/tests/p7_e7_simplified_softbuffer_fallback_full_frame.rs`.
//!
//! E7 is a **deletion / simplification** card (user-ruled D4: softbuffer is
//! DEMOTED to a dead-simple raster→present fallback, NOT deleted). The "new
//! behavior" E7 introduces is the ABSENCE of code, so a behavioral RED on `main`
//! is the wrong shape: there is no missing production symbol for an
//! `INTENTIONAL RED` to fail against, and faking one would be coverage theater
//! (ENTRIES.md §D6: "honesty over coverage theater"). The correct witness kind
//! here is the **D6 kind-3 coverage / regression seam**.
//!
//! ### This file's scope (distinct from the sibling full-frame seam)
//!
//! The sibling `p7_e7_simplified_softbuffer_fallback_full_frame.rs` pins the
//! WHOLE-WINDOW correctness contract + the deletion blast-radius ledger. THIS
//! file pins the single sharpest, most band-aid-immune regression observable the
//! E7 card must hold across the cut, stated as one focused assertion:
//!
//!   **The pixel-witness harness path — `build_test_painter(surface)` →
//!   `fill_rect` → `drain_test_painter` read-back — produces a BYTE-EXACT center
//!   pixel, and that path NEVER touches softbuffer / `swizzle_buf` /
//!   `surface_to_u32_slice` / the present closures E7 deletes.**
//!
//! Its survival across the E7 deletion IS the proof that the entire raster
//! pixel-witness suite (`paint_pipeline_primitive_raster_goldens`,
//! `behav_p61_icon_resource_raster`, every `seam_*` raster seam) is structurally
//! independent of the deleted fallback machinery — because they all build their
//! painter the same way (`test_support/mod.rs:48-60` →
//! `SkiaPainter::for_test`), and `for_test` is `present: None` +
//! `sb_pixel_count: 0` + `is_test_mode: true` (re-derived below), so `end_frame`
//! returns at the `is_test_mode` guard (`painter.rs:744-748`) BEFORE it can
//! reach swizzle_buf / surface_to_u32_slice / the size-mismatch present block.
//!
//! ============================================================================
//! THE SYMBOLS E7 DELETES — WHICH THIS HARNESS PATH PROVABLY DOES NOT TOUCH
//! ============================================================================
//!
//! Re-derived by SYMBOL against `f69f518bc` (the ENTRIES.md citations had
//! drifted; the lines below are the live ones, NOT trusting the entry):
//!
//!   (S1) **`swizzle_buf` reuse** — the persistent per-window scratch `Vec<u32>`
//!        reused across frames to avoid a `vec![0u32; ...]` per present:
//!        - `swizzle_buf: Vec<u32>` field on the per-frame painter
//!          `SkiaPainter` at `crates/openapp-paint/src/skia/painter.rs:114`
//!          (the doc-cited :114 is the `WindowPainterState` field; the
//!          `SkiaPainter` field is allocated at :518 and resized/reused in
//!          `end_frame` at :803-852);
//!        - the cross-frame `WindowPainterState.swizzle_buf` field;
//!        - test accessors `swizzle_buf_capacity_for_test` (`painter.rs:193`)
//!          + `__p1_10_1_swizzle_buf_capacity_for_test` (`painter.rs:1303`).
//!
//!   (S2) **`surface_to_u32_slice`** — the BGRA→`0x00RRGGBB` swizzle that fills
//!        the softbuffer u32 slice from the raster surface:
//!        `pub(crate) fn surface_to_u32_slice(...) -> bool` at
//!        `crates/openapp-paint/src/skia/blit.rs:76`; production callers
//!        `painter.rs:841,850`.
//!
//!   (S3) **the two `present: PresentFn` closures + the on-screen-black /
//!        partial-repaint defensive RE-FILL branch** (ENTRIES.md cites
//!        "~488-513 / ~800-854"; the live sites are the `with_cache_config`
//!        present closure `painter.rs:489-513`, the `begin_frame_into` present
//!        closure `painter.rs:1019-1051`, and the `end_frame` size-mismatch
//!        re-derive `painter.rs:801-856`). E7 collapses these to ONE minimal
//!        length-exact full-buffer copy+present.
//!
//! The pixel-witness harness reaches NONE of S1/S2/S3: `for_test` sets
//! `present: None` (`painter.rs:713`) + `sb_pixel_count: 0` (`painter.rs:715`)
//! + `is_test_mode: true` (`painter.rs:716`), and `end_frame`'s very first
//! statement returns on `is_test_mode` (`painter.rs:744-748`). So the deletion
//! of S1/S2/S3 cannot change a single byte this harness reads back — which is
//! exactly E7's stated invariant.
//!
//! ============================================================================
//! THE MUTATION THAT FLIPS THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! This is the catch the prompt's "Mutation catch" names: **if a maker, while
//! simplifying the fallback, accidentally routes `for_test` through the
//! (soon-to-be-collapsed) softbuffer present path** — e.g. gives the test
//! painter a non-`None` `present` closure, a non-zero `sb_pixel_count`, or drops
//! the `is_test_mode` early return in `end_frame` — then driving the harness +
//! draining it would no longer round-trip a clean, byte-exact surface:
//!   - `harness_center_pixel_is_byte_exact` — the center read-back would diverge
//!     from the exact fill color if the present path consumed/swizzled the
//!     surface (a BGRA→RGB channel swap reads red back as blue), or it would
//!     read black if the collapsed present zeroed/stale-presented the buffer;
//!   - `harness_round_trips_identically_twice` — two independent harness renders
//!     would diverge if the harness picked up the STATEFUL `swizzle_buf`
//!     carryover (S1) the re-coupling would introduce;
//!   - `for_test_is_softbuffer_independent_in_source` — the source-presence
//!     guard would RED if `for_test` no longer constructs with `present: None` +
//!     `sb_pixel_count: 0`, or if `end_frame` lost its `is_test_mode` early
//!     return.
//!
//! AP#18 revert-replay: once E7 lands the minimal fallback, reverting it to
//! re-route the test harness through the present path (or breaking the
//! `is_test_mode` early return) must re-flip these assertions RED. Conversely,
//! the correctness of the COLLAPSED fallback for the on-screen softbuffer path
//! is locked by the sibling `..._full_frame` seam + the live-Mac gate below;
//! this file's job is the narrower, sharper "harness is untouched" proof.
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! This headless seam witnesses the raster→correct-pixels arithmetic on the
//! BYPASS path. It structurally CANNOT witness the on-screen softbuffer present
//! the simplified fallback actually drives. The E7 card MUST gate that at
//! execution time on a real Mac where Metal is unavailable (a no-Metal Mac, or
//! `MTLDevice::system_default() == None` injected, so the simplified softbuffer
//! FALLBACK runs on screen; exit code captured DIRECTLY, never through a
//! `tail`/pipe — the phase5.0-a11y live-VoiceOver-probe lesson):
//!   - **E7 LIVE FALLBACK GATE:** on a Metal-unavailable machine the simplified
//!     softbuffer raster→present fallback still launches and paints a correct,
//!     non-black, full-window frame ON SCREEN through the real
//!     `softbuffer::Buffer::present()` + CoreAnimation upload (the platform
//!     `redraw()` path, `crates/openapp-platform/src/app.rs:1044-1053`). Only
//!     the live run exercises the actual softbuffer present; this seam covers
//!     only the harness-bypass arithmetic.
//!
//! ============================================================================
//! GAP / SEQUENCING (re-derived against `f69f518bc`)
//! ============================================================================
//!
//! Today S1/S2/S3 are all PRESENT (see the cites above) because softbuffer is
//! still the only on-screen path. The pixel-witness harness raster bypass at
//! `crates/openapp-paint/src/test_support/mod.rs:48-60` (`build_test_painter` →
//! `SkiaPainter::for_test`) is CONFIRMED softbuffer-free already, so the
//! deletion cannot affect it — E7's claimed invariant holds NOW and after.
//! E7 lands AFTER E1–E3 (Metal painter + platform backend + election/default
//! flip) so Metal is the real default and the softbuffer machinery is genuinely
//! the fallback before it is cut (ENTRIES.md §E7 sequencing — Design Q answered
//! AFTER; INDEX Wave 3). This seam is GREEN now and GREEN after; that is its job.
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage / regression seam, NOT a CI failure. It
//! goes RED on purpose only if the pixel-witness harness is re-coupled to the
//! softbuffer present path the E7 cut collapses, or if the harness's
//! byte-exact raster round-trip regresses — both of which are exactly the E7
//! mistakes it exists to catch. Keep it GREEN by keeping `for_test`
//! softbuffer-independent and the raster round-trip byte-exact.
//! ============================================================================

#![forbid(unsafe_code)]

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo, Surface};
use std::fs;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Geometry — deliberately NOT square and NOT a power of two, so a row/column
// transpose or stride bug in the read-back would shift the sampled center.
// ---------------------------------------------------------------------------
const W: i32 = 96;
const H: i32 = 64;

/// The clear background — a distinctive OPAQUE color whose channels are NOT a
/// premul boundary case, so it survives the n32-premul → canonical-RGBA8
/// read-back BYTE-EXACT (alpha is 0xFF, so premul leaves the channels
/// untouched). Any black in the read-back is unambiguously a present-path
/// regression; any channel swap shows up as a transposed triple.
const BG: (u8, u8, u8) = (0x12, 0x34, 0x56);

/// The foreground fill — a different distinctive OPAQUE color. Maximally
/// distinct from `BG` per channel so a BGRA→RGB swizzle bug (the S2 trap) reads
/// back as a wrong, loudly-different triple at the center. Opaque → byte-exact.
const FG: (u8, u8, u8) = (0xDE, 0xAD, 0xBE);

/// Allocate a real Skia n32-premul raster surface cleared to `BG`. This is the
/// SAME surface kind `test_support::build_test_painter` is documented to drive
/// (`test_support/mod.rs:48-60`), and the SAME kind the simplified E7 fallback
/// flushes before presenting.
fn surface_cleared_to(bg: (u8, u8, u8)) -> Surface {
    let info = ImageInfo::new_n32_premul((W, H), None);
    let mut s = surfaces::raster(&info, None, None).expect("raster surface alloc");
    s.canvas()
        .clear(skia_safe::Color::from_argb(0xFF, bg.0, bg.1, bg.2));
    s
}

/// Canonical RGBA8 read-back (the exact `read_pixels` contract the production
/// `surface_to_u32_slice` uses as its INPUT before its swizzle — blit.rs). This
/// is platform-independent regardless of the surface's native N32 byte order.
/// Returns one `(R, G, B)` per pixel, row-major; alpha dropped (the on-screen
/// buffer is `0x00RRGGBB`).
fn read_rgb(surface: &mut Surface) -> Vec<(u8, u8, u8)> {
    let w = surface.width();
    let h = surface.height();
    let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut bytes = vec![0u8; (w as usize) * (h as usize) * 4];
    let ok = surface.read_pixels(&info, &mut bytes, (w as usize) * 4, (0, 0));
    assert!(ok, "canonical RGBA8 read-back must succeed");
    bytes.chunks_exact(4).map(|c| (c[0], c[1], c[2])).collect()
}

/// THE pixel-witness harness path, verbatim, as `test_support/mod.rs:48-60`
/// documents it: `build_test_painter(surface)` → drive a `Painter` method →
/// `drain_test_painter` to reclaim the surface for read-back. A full-surface
/// `fill_rect` makes the center pixel the foreground color. This path touches
/// NONE of the softbuffer machinery E7 deletes (S1/S2/S3) by construction.
fn render_via_harness() -> Surface {
    let surface = surface_cleared_to(BG);
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, W as f32, H as f32),
        &Paint::Solid(Color::rgb(FG.0, FG.1, FG.2)),
    );
    drain_test_painter(painter).expect("test-mode painter must yield its surface for read-back")
}

// ===========================================================================
// (1) THE OBSERVABLE — byte-exact center pixel through the harness raster
//     bypass. This is the band-aid-immune assertion E7 must hold across the
//     deletion: real read-back bytes, exact equality, no proxy.
// ===========================================================================

/// **GREEN seam (D6 kind-3).** Drive `build_test_painter` → `fill_rect` →
/// `drain_test_painter` (the raster bypass, `test_support/mod.rs:48-60`) and
/// assert the CENTER pixel is BYTE-EXACT the fill color. Because the fill color
/// is opaque, the n32-premul → canonical-RGBA8 read-back is exact, so this is a
/// strict `assert_eq` on real pixels — not a tolerance, not a proxy.
///
/// This GREENs at HEAD (the harness already bypasses softbuffer) and STAYS GREEN
/// after E7 — its survival across the deletion IS the proof that the pixel
/// witness path is structurally independent of the deleted fallback machinery.
///
/// Mutation that reds it (the prompt's named catch): a maker who routes
/// `for_test` through the soon-collapsed swizzle/present path would consume or
/// channel-swap the surface, and the center read-back would diverge from `FG`.
#[test]
fn harness_center_pixel_is_byte_exact() {
    let mut surface = render_via_harness();
    let rgb = read_rgb(&mut surface);
    assert_eq!(
        rgb.len(),
        (W as usize) * (H as usize),
        "full-window read-back length"
    );

    let cx = W / 2;
    let cy = H / 2;
    let center = rgb[(cy as usize) * (W as usize) + cx as usize];
    assert_eq!(
        center, FG,
        "phase7 E7 (ENTRIES.md §D4/§E7): the pixel-witness harness raster bypass \
         (test_support/mod.rs:48-60 → SkiaPainter::for_test) must read the center pixel ({cx},{cy}) \
         back BYTE-EXACT as the fill color {FG:?}; got {center:?}. This path sets `present: None` + \
         `sb_pixel_count: 0` + `is_test_mode: true` (painter.rs:713-716) so `end_frame` returns at \
         its `is_test_mode` guard (painter.rs:744-748) and never touches swizzle_buf (S1) / \
         surface_to_u32_slice (S2) / the present closures (S3) E7 deletes. A divergence here means \
         a maker re-coupled the harness to the softbuffer present path being collapsed — exactly \
         the E7 mistake this seam catches. A swapped triple (e.g. {:?}) would mean a BGRA→RGB \
         swizzle leaked in; a black/background read would mean a dropped flush / zeroed present.",
        (FG.2, FG.1, FG.0),
    );
}

/// **GREEN seam (D6 kind-3).** The harness round-trips IDENTICALLY across two
/// independent renders. The deleted S1 `swizzle_buf` is a STATEFUL per-window
/// scratch reused across frames; if a "simplification" re-coupled the harness to
/// that stateful present path, two independent renders could diverge via stale
/// carryover. Because the harness bypasses it entirely, the two renders are
/// pixel-identical — the standing behavioral proof of independence from S1.
#[test]
fn harness_round_trips_identically_twice() {
    let mut a = render_via_harness();
    let mut b = render_via_harness();
    let rgb_a = read_rgb(&mut a);
    let rgb_b = read_rgb(&mut b);
    assert_eq!(
        rgb_a, rgb_b,
        "phase7 E7 (ENTRIES.md §D4): two independent `build_test_painter` harness renders must be \
         pixel-identical. The harness bypasses the STATEFUL softbuffer present machinery E7 \
         deletes (the per-window `swizzle_buf` scratch reused across frames), so there is no \
         cross-render carryover. A divergence means the harness was re-coupled to that stateful \
         present path — the regression the E7 cut must NOT introduce, and the reason the raster \
         pixel-witness suite is unaffected by the deletion."
    );
}

// ===========================================================================
// (2) STRUCTURAL-INDEPENDENCE LEDGER — source-presence proof, GREEN today and
//     across E7, that the harness constructor is softbuffer-independent BY
//     CONSTRUCTION. This is WHY the deletion of S1/S2/S3 cannot reach the
//     harness. It pins the exact construction contract a maker must preserve.
// ===========================================================================

/// Read a crate-relative source file (empty string if absent).
fn read_crate_src(rel: &str) -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip `//` line comments so the source-presence assertions match real code,
/// not prose/doc-comments (the AP#15 comment-stripping discipline).
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// **GREEN ledger (D6 kind-3).** The harness constructor `SkiaPainter::for_test`
/// builds the painter softbuffer-INDEPENDENT (`present: None`, `sb_pixel_count:
/// 0`, `is_test_mode: true`) and `end_frame` short-circuits on `is_test_mode`
/// BEFORE the softbuffer machinery. These three facts are WHY the E7 deletion of
/// S1/S2/S3 cannot touch the pixel-witness suite. GREEN today; the maker must
/// keep these invariants across the cut (they are the contract that makes the
/// harness independent). It RED-flips if a "simplification" drops the
/// `is_test_mode` early return or hands the test painter a real present
/// closure / non-zero `sb_pixel_count`.
#[test]
fn for_test_is_softbuffer_independent_in_source() {
    let painter_src = strip_line_comments(&read_crate_src("src/skia/painter.rs"));

    // The harness constructor exists and is softbuffer-independent.
    assert!(
        painter_src.contains("fn for_test(") || painter_src.contains("fn for_test "),
        "structural ledger: `SkiaPainter::for_test` (painter.rs:692) — the constructor \
         `build_test_painter` (test_support/mod.rs:59) routes through — must be PRESENT. It is \
         the raster bypass the pixel-witness suite uses; E7 must not change it."
    );
    assert!(
        painter_src.contains("present: None"),
        "structural ledger: `for_test_with_cache_config` must build the painter with \
         `present: None` (painter.rs:713). With no present closure, `end_frame` cannot reach the \
         softbuffer present path (S3) E7 collapses — this is WHY the harness is independent of the \
         cut. If a maker hands the test painter a real present closure while 'simplifying', this \
         flips RED."
    );
    assert!(
        painter_src.contains("sb_pixel_count: 0"),
        "structural ledger: `for_test_with_cache_config` must build the painter with \
         `sb_pixel_count: 0` (painter.rs:715). `end_frame`'s `sb_pixel_count == 0` early return \
         (painter.rs:805) is the second guard keeping the harness off the swizzle_buf (S1) / \
         surface_to_u32_slice (S2) path E7 deletes."
    );

    // `end_frame` returns on `is_test_mode` BEFORE any softbuffer work — the
    // primary structural reason the deletion cannot reach the harness.
    let ef = painter_src
        .find("fn end_frame(")
        .expect("structural ledger: `end_frame` must exist in painter.rs");
    let ef_window = &painter_src[ef..(ef + 600).min(painter_src.len())];
    assert!(
        ef_window.contains("is_test_mode") && ef_window.contains("return"),
        "structural ledger: `end_frame` (painter.rs:743) must short-circuit `return` on \
         `self.is_test_mode` (painter.rs:744-748) BEFORE touching swizzle_buf / \
         surface_to_u32_slice / the present closures E7 deletes. This early return is the primary \
         structural reason the E7 cut cannot regress the pixel-witness harness. If a maker drops \
         it while collapsing the fallback, this flips RED — the harness would then run the \
         soon-deleted present path."
    );
}
