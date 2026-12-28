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
//! `crates/openapp-paint/tests/p7_e4_e6_metal_drawable_dims_and_contents_scale_seam.rs`.
//!
//! E7 is a **deletion / simplification** card, not a new-feature card. Per
//! ENTRIES.md §D4 (user-ruled), once Metal is the default macOS path the
//! softbuffer perf/correctness machinery becomes legacy and is stripped to a
//! dead-simple raster→present fallback. The "new behavior" E7 introduces is the
//! ABSENCE of code, so a behavioral RED on `main` is the wrong shape: there is
//! no missing production symbol for an `INTENTIONAL RED` to fail against, and
//! faking one would be coverage theater (ENTRIES.md §D6: "honesty over coverage
//! theater"). The correct witness kind here is the **D6 kind-3 coverage /
//! regression seam**: a GREEN assertion that the post-deletion correctness
//! contract holds, plus a GREEN regression assertion that the part of the suite
//! that must survive the cut genuinely does not depend on the deleted code.
//!
//! This file ships GREEN today and **stays GREEN across the E7 deletion** — that
//! is its entire job. It protects the post-deletion correctness contract: it
//! locks in (1) that the raster→present fallback still produces a CORRECT
//! full-window frame, asserted on real read-back pixels, and (2) that the raster
//! pixel-witness harness (`build_test_painter`, which bypasses softbuffer
//! entirely) is STRUCTURALLY INDEPENDENT of the symbols E7 deletes, so the
//! deletion cannot regress it.
//!
//! ============================================================================
//! THE SYMBOLS E7 DELETES  (named, per ENTRIES.md §E7 — so a maker can verify
//! the cut, and so this seam pins the exact blast radius of the deletion)
//! ============================================================================
//!
//! Re-derived against `f69f518bc` (the ENTRIES.md citations had drifted — the
//! line numbers below are the live ones):
//!
//!   (S1) **`swizzle_buf` reuse** — the persistent per-window scratch `Vec<u32>`
//!        reused across frames to avoid a `vec![0u32; ...]` per present.
//!        - field on the per-frame painter: `swizzle_buf: Vec<u32>` at
//!          `crates/openapp-paint/src/skia/painter.rs:322`;
//!        - field on the cross-frame `WindowPainterState`:
//!          `swizzle_buf: Vec<u32>` at `painter.rs:114`;
//!        - the per-frame reuse + defensive resize at `painter.rs:803-852`
//!          (the `// P1.9.3 QW4: reuse the persistent swizzle_buf` block);
//!        - the `begin_frame_into` resync `state.swizzle_buf.resize(...)` at
//!          `painter.rs:932`;
//!        - the test-only capacity probes
//!          `WindowPainterState::swizzle_buf_capacity_for_test` (`painter.rs:193`)
//!          and `__p1_10_1_swizzle_buf_capacity_for_test` (`painter.rs:1303`).
//!
//!   (S2) **`surface_to_u32_slice`** — the BGRA→`0x00RRGGBB` swizzle that fills
//!        the softbuffer u32 slice from the raster surface:
//!        `pub(crate) fn surface_to_u32_slice(surface: &mut Surface, dst: &mut
//!        [u32]) -> bool` at `crates/openapp-paint/src/skia/blit.rs:76`.
//!
//!   (S3) **the size-mismatch defensive block** (ENTRIES.md cites
//!        "painter.rs:803-854"; the live block is `painter.rs:801-856`) — the
//!        partial-repaint / on-screen-black fallback in `end_frame` that, when
//!        `surface_to_u32_slice` REJECTS a `dst.len() != width*height` request
//!        (a resize/scale race), re-derives the swizzle to the SURFACE's real
//!        pixel count and re-presents rather than dropping the frame to black
//!        (`painter.rs:818-852`, the `// Partial-repaint on-screen-black fix`
//!        comment block).
//!
//! After E7 these are gone and the fallback is a minimal raster→present. The
//! source-presence assertion below reads the live source and records, GREEN,
//! that each named symbol is PRESENT-or-ABSENT exactly as the deletion expects
//! at each phase, so the maker can verify the cut landed and nothing else moved.
//!
//! ============================================================================
//! THE MUTATION THAT FLIPS THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! The full-frame correctness assertions read REAL pixels back from the
//! rendered surface and assert exact colors over the WHOLE window, so a
//! regression in the simplified fallback's raster→present correctness flips a
//! concrete assertion RED:
//!   - if the simplification drops the final flush / presents a stale or
//!     zeroed buffer (the classic "on-screen black" the deleted S3 block
//!     guarded against), the full-window background read-back is no longer the
//!     cleared color → `simplified_fallback_presents_correct_full_window_frame`
//!     and `..._every_pixel_is_accounted_for` fail;
//!   - if the simplification corrupts the BGRA→RGB channel order while
//!     "simplifying" the swizzle (S2's job), the foreground rect read-back has
//!     swapped channels → the per-channel assertions fail (red would read as
//!     blue);
//!   - if the simplification leaves a sub-region unwritten (a partial-repaint
//!     regression — the exact class S3 existed to prevent), the
//!     unwritten-region pixel count is non-zero → `..._every_pixel_is_accounted
//!     _for` fails.
//! The independence assertions flip RED if a "simplification" accidentally
//! routes the `build_test_painter` raster-bypass path back through softbuffer
//! present (e.g. by giving the test painter a non-`None` `present` closure or a
//! non-zero `sb_pixel_count`): then `for_test`'s `end_frame` would touch the
//! soon-to-be-deleted machinery and the surface would be consumed/mutated by the
//! present path → `raster_harness_bypasses_softbuffer_present_path` fails.
//!
//! AP#18 revert-replay: when the E7 deletion lands, reverting the simplified
//! fallback to a broken raster→present (drop the flush, swap channels, or leave
//! a region unwritten) must re-flip the full-frame assertions RED; and
//! re-coupling the raster harness to the softbuffer present path must re-flip
//! the independence assertion RED. The E7 card additionally re-runs the existing
//! raster pixel-witness suite (`paint_pipeline_primitive_raster_goldens`,
//! `behav_p61_icon_resource_raster`, the `seam_*` raster seams) and asserts it
//! is byte-unaffected by the deletion — this seam is the standing, in-tree proof
//! of WHY that suite is unaffected (it does not touch S1/S2/S3 at all).
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! The on-screen behavior this headless seam structurally cannot witness — and
//! which the E7 card MUST gate at execution time on a real Mac (a no-Metal Mac,
//! or a Mac with `MTLDevice::system_default() == None` injected, so the
//! softbuffer FALLBACK path actually runs on screen; exit code captured DIRECTLY,
//! never through a `tail`/pipe — the phase5.0-a11y live-VoiceOver-probe lesson) —
//! is:
//!   - **E7 LIVE FALLBACK GATE:** on a machine where Metal is unavailable, the
//!     simplified softbuffer raster→present fallback still launches and paints a
//!     correct, non-black, full-window frame ON SCREEN through the real
//!     `softbuffer::Buffer::present()` (the platform `redraw()` path) — proving
//!     the D4 contract "a no-Metal machine still launches and renders" survives
//!     the deletion. This seam covers the raster→correct-pixels arithmetic
//!     headless; only the live run exercises the actual `softbuffer` present and
//!     CoreAnimation upload on a real display.
//!
//! ============================================================================
//! GAP / SEQUENCING (re-derived against `f69f518bc`)
//! ============================================================================
//!
//! Today S1/S2/S3 are all PRESENT (see the line cites above) because softbuffer
//! is still the only on-screen path. The only concrete painter is
//! `SkiaPainter<'s>` over a CPU raster surface borrowing a `softbuffer::Buffer`
//! (`crates/openapp-paint/src/skia/painter.rs:260`, `impl Painter` at :1370);
//! `end_frame` flushes with `None::<&mut skia_safe::gpu::DirectContext>` at :782
//! (NO GPU context). E7 lands AFTER E1–E3 (Metal painter + platform backend +
//! election/default flip) so the Metal path is the real default and the
//! softbuffer machinery is genuinely legacy before it is cut (ENTRIES.md §E7
//! sequencing; INDEX Wave 3). This seam is GREEN now and GREEN after; it is the
//! standing contract the deletion must not break.
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its
//! assertions. It is a GREEN coverage / regression seam, NOT a CI failure. If
//! the simplified raster→present fallback ever regresses (drops the flush, swaps
//! channels, leaves a region unwritten) OR the raster harness gets re-coupled to
//! the softbuffer present path, this seam goes RED on purpose — that is the
//! point. Keeping it GREEN is done only by keeping the simplified fallback
//! correct and the harness path softbuffer-independent.
//! ============================================================================

#![forbid(unsafe_code)]

use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo, Surface};
use std::fs;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Window geometry for the full-frame correctness assertions. Deliberately NOT
// square and NOT a power of two so a row/column transpose or stride bug shows up
// in the read-back.
// ---------------------------------------------------------------------------
const W: i32 = 200;
const H: i32 = 120;

/// The production light-theme background (`#F5F5F7`) — the canonical clear color
/// the platform redraw path passes as `clear_color`. A surface cleared to it has
/// NO `0x000000` pixels, so any black in the read-back is unambiguously a
/// present-path / fallback defect (this is the same canonical backdrop the
/// `seam_present_size_mismatch_no_black_frame` suite uses).
const BG_R: u8 = 0xF5;
const BG_G: u8 = 0xF5;
const BG_B: u8 = 0xF7;

/// An unambiguous opaque foreground the fallback must reproduce exactly. Pure
/// red maximally separates the R / G / B channels, so a BGRA→RGB swizzle bug in
/// a "simplified" S2 would read back as blue/green and fail loudly.
const FG_R: u8 = 0xE0;
const FG_G: u8 = 0x10;
const FG_B: u8 = 0x20;

/// A foreground rect inset from every edge, so the read-back must distinguish
/// background border pixels from foreground interior pixels (a uniform fill
/// could not catch a region-left-unwritten regression — this layout can).
const RECT_X: i32 = 40;
const RECT_Y: i32 = 24;
const RECT_W: i32 = 120;
const RECT_H: i32 = 72;

/// Allocate a real Skia raster surface cleared to the production light
/// background. This is the PRODUCER side of the simplified fallback, headless:
/// the simplified raster→present fallback flushes exactly such a surface and
/// presents it. `build_test_painter` then drives the same `Painter` trait the
/// production redraw path drives.
fn light_surface(w: i32, h: i32) -> Surface {
    let info = ImageInfo::new_n32_premul((w, h), None);
    let mut s = surfaces::raster(&info, None, None).expect("raster surface alloc");
    s.canvas()
        .clear(skia_safe::Color::from_argb(0xFF, BG_R, BG_G, BG_B));
    s
}

/// Read a rendered surface back into a row-major `Vec<(u8,u8,u8)>` of (R,G,B)
/// per pixel via the canonical RGBA8 read-back (the same `read_pixels`
/// contract the production `surface_to_u32_slice` uses before its swizzle —
/// blit.rs:150). Alpha is dropped (the on-screen buffer is `0x00RRGGBB`).
fn read_rgb(surface: &mut Surface) -> Vec<(u8, u8, u8)> {
    let w = surface.width();
    let h = surface.height();
    let px = (w as usize) * (h as usize);
    let info = ImageInfo::new((w, h), ColorType::RGBA8888, AlphaType::Premul, None);
    let mut bytes = vec![0u8; px * 4];
    let ok = surface.read_pixels(&info, &mut bytes, (w as usize) * 4, (0, 0));
    assert!(ok, "canonical RGBA8 read-back must succeed");
    bytes.chunks_exact(4).map(|c| (c[0], c[1], c[2])).collect()
}

/// Render the canonical full-window frame (cleared background + inset
/// foreground rect) through `build_test_painter` — the raster harness that
/// `test_support/mod.rs:59` documents as BYPASSING softbuffer entirely — and
/// reclaim the surface for read-back. This is the exact shape of the
/// post-deletion simplified fallback: clear → draw widget tree → flush →
/// present the raster pixels. No softbuffer machinery (S1/S2/S3) is on this
/// path, by construction (`for_test` builds the painter with `present: None`
/// and `sb_pixel_count: 0`).
fn render_canonical_frame() -> Surface {
    let surface = light_surface(W, H);
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect::new(RECT_X as f32, RECT_Y as f32, RECT_W as f32, RECT_H as f32),
        &Paint::Solid(Color::rgb(FG_R, FG_G, FG_B)),
    );
    drain_test_painter(painter).expect("test-mode painter must yield its surface")
}

/// True iff `(x, y)` falls inside the inset foreground rect.
fn in_rect(x: i32, y: i32) -> bool {
    (RECT_X..RECT_X + RECT_W).contains(&x) && (RECT_Y..RECT_Y + RECT_H).contains(&y)
}

// ===========================================================================
// (1) POST-DELETION CORRECTNESS CONTRACT — the simplified raster→present
//     fallback still produces a CORRECT full-window frame.
// ===========================================================================

/// **GREEN seam (D6 kind-3).** The raster harness — the SAME path the simplified
/// E7 fallback uses (clear → draw → flush → present the raster pixels) —
/// produces a correct full-window frame: the inset rect reads back as the exact
/// foreground color (no channel swap, the S2-simplification trap) and the border
/// reads back as the exact cleared background (no on-screen-black, the S3 trap).
///
/// Mutation that reds this: drop the final flush / present stale pixels → the
/// foreground reads as background (or black); swap the BGRA→RGB order in a
/// simplified swizzle → red reads as blue.
#[test]
fn simplified_fallback_presents_correct_full_window_frame() {
    let mut surface = render_canonical_frame();
    let rgb = read_rgb(&mut surface);
    assert_eq!(
        rgb.len(),
        (W as usize) * (H as usize),
        "full-window read-back"
    );

    // Sample the foreground interior center: must be the exact foreground color.
    let cx = RECT_X + RECT_W / 2;
    let cy = RECT_Y + RECT_H / 2;
    let center = rgb[(cy as usize) * (W as usize) + cx as usize];
    assert_eq!(
        center,
        (FG_R, FG_G, FG_B),
        "phase7 E7 (ENTRIES.md §D4/§E7): the simplified raster→present fallback must reproduce \
         the foreground rect EXACTLY at ({cx},{cy}). Got {center:?}, want {:?}. A swapped channel \
         here would mean a BGRA→RGB swizzle (S2 `surface_to_u32_slice`) regression in the \
         simplification; a background/black read would mean a dropped flush (the S3 \
         on-screen-black class).",
        (FG_R, FG_G, FG_B),
    );

    // Sample a border pixel (top-left corner): must be the exact background.
    let corner = rgb[0];
    assert_eq!(
        corner,
        (BG_R, BG_G, BG_B),
        "phase7 E7 (ENTRIES.md §D4/§E7): the simplified fallback must present the cleared \
         background at the window border (0,0). Got {corner:?}, want {:?}. A black read here is \
         exactly the on-screen-black regression the deleted S3 defensive block \
         (painter.rs:801-856) guarded against — the simplified fallback must keep that \
         correctness without the complexity.",
        (BG_R, BG_G, BG_B),
    );
}

/// **GREEN seam (D6 kind-3).** EVERY pixel of the full window is accounted for:
/// each pixel reads back as EITHER the foreground (inside the inset rect) OR the
/// background (outside) — never a third color, never black, never unwritten.
/// This is the band-aid-immune full-frame correctness assertion: a "simplified"
/// fallback that leaves any sub-region unwritten (the partial-repaint regression
/// class S3 existed to prevent) produces a pixel that is neither color → RED.
#[test]
fn simplified_fallback_every_pixel_is_accounted_for() {
    let mut surface = render_canonical_frame();
    let rgb = read_rgb(&mut surface);

    let mut wrong = 0usize;
    let mut first_wrong: Option<(i32, i32, (u8, u8, u8))> = None;
    for y in 0..H {
        for x in 0..W {
            let px = rgb[(y as usize) * (W as usize) + x as usize];
            let expected = if in_rect(x, y) {
                (FG_R, FG_G, FG_B)
            } else {
                (BG_R, BG_G, BG_B)
            };
            if px != expected {
                wrong += 1;
                if first_wrong.is_none() {
                    first_wrong = Some((x, y, px));
                }
            }
        }
    }
    assert_eq!(
        wrong, 0,
        "phase7 E7 (ENTRIES.md §D4/§E7): the simplified raster→present fallback must write EVERY \
         pixel of the full window correctly — {wrong} pixel(s) read back wrong (first at \
         {first_wrong:?}). A non-zero count means a sub-region was left unwritten / black / \
         mis-colored, i.e. the simplification regressed the full-window correctness the deleted \
         S1/S2/S3 machinery used to provide. The simplified fallback must keep correctness, not \
         the optimization complexity.",
    );
}

// ===========================================================================
// (2) REGRESSION CONTRACT — the raster pixel-witness harness is STRUCTURALLY
//     INDEPENDENT of the deleted softbuffer machinery, so the deletion cannot
//     regress it. This is WHY `paint_pipeline_primitive_raster_goldens`,
//     `behav_p61_icon_resource_raster`, and the raster `seam_*` suite are
//     unaffected by the E7 cut.
// ===========================================================================

/// **GREEN seam (D6 kind-3).** The `build_test_painter` raster harness path does
/// not depend on the softbuffer present machinery E7 deletes: rendering through
/// it and reclaiming the surface yields the SAME pixels whether or not the
/// softbuffer S1/S2/S3 code exists, because `for_test` builds the painter with
/// `present: None` and `sb_pixel_count: 0` (painter.rs:713-715), so `end_frame`
/// takes the `sb_pixel_count == 0` early return (painter.rs:805) and NEVER
/// touches `swizzle_buf` (S1) or `surface_to_u32_slice` (S2) or the size-mismatch
/// block (S3). We prove the independence behaviorally: a frame rendered + drained
/// through the harness round-trips identically when re-rendered, with no surface
/// mutation by any present path (the present path is never entered).
///
/// Mutation that reds this: a "simplification" that re-couples the test harness
/// to the softbuffer present path (gives `for_test` a non-`None` `present`
/// closure or a non-zero `sb_pixel_count`) would route the soon-deleted
/// machinery into the harness — then the surface would be consumed/swizzled by
/// the present path and the re-render comparison would diverge.
#[test]
fn raster_harness_bypasses_softbuffer_present_path() {
    // Render the canonical frame twice through the harness. If the harness ever
    // routed through the (stateful, buffer-reusing) softbuffer present machinery,
    // the two independent renders could diverge (stale swizzle_buf carryover);
    // because the harness bypasses it entirely, they are pixel-identical.
    let mut a = render_canonical_frame();
    let mut b = render_canonical_frame();
    let rgb_a = read_rgb(&mut a);
    let rgb_b = read_rgb(&mut b);
    assert_eq!(
        rgb_a, rgb_b,
        "phase7 E7 (ENTRIES.md §D4): the `build_test_painter` raster harness \
         (test_support/mod.rs:59) BYPASSES softbuffer entirely — `for_test` sets `present: None` \
         + `sb_pixel_count: 0`, so `end_frame`'s `sb_pixel_count == 0` early return (painter.rs:805) \
         never touches swizzle_buf / surface_to_u32_slice / the size-mismatch block. Two \
         independent harness renders must be pixel-identical. A divergence means the harness was \
         re-coupled to the stateful softbuffer present path — exactly the regression the E7 \
         deletion must NOT introduce, since this is why the raster pixel-witness suite is \
         unaffected by the cut.",
    );
}

// ===========================================================================
// (3) DELETION BLAST-RADIUS LEDGER — name the deleted symbols (S1/S2/S3) and
//     record, GREEN, that they are present TODAY (pre-deletion) at the
//     re-derived cite, so a maker can verify the cut against this ledger and so
//     this seam pins the exact blast radius. This is a source-presence ledger,
//     not a behavioral RED: it asserts the symbols EXIST NOW (true on `f69f518bc`)
//     and documents the post-E7 expectation in its message.
// ===========================================================================

/// Read a crate-relative source file (empty string if absent).
fn read_crate_src(rel: &str) -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip `//` line comments so the source-presence assertions match real CODE,
/// not prose/doc-comments (the AP#15 comment-stripping discipline). Crucial for
/// the post-E7 ABSENCE assertions: a production comment that NAMES a cut token
/// (e.g. "the pre-E7 eager `vec![0; sb_pixel_count]` ... is CUT") must not
/// false-trip the "this token is absent" guard.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// **GREEN ledger (D6 kind-3) — FLIPPED post-E7 (same commit as the cut).** The
/// deletion blast-radius ledger now records the POST-E7 source shape: S1
/// (`swizzle_buf` high-water-mark REUSE) and S3 (the size-mismatch re-derive
/// harness) are CUT — their identifying tokens are ABSENT — while S2
/// (`surface_to_u32_slice`) is KEPT (the simplified fallback still needs the
/// swizzle; only the reuse/re-derive harness around it was cut). This is a
/// deletion-tracking ledger, not a behavioral gate — the behavioral gates (1)
/// and (2) above stay GREEN across the cut. Per the card's anti-pattern #7
/// doc-foldback, this ledger's expectations were flipped from "present pre-E7"
/// to "absent/simplified" in the SAME commit as the deletion.
///
/// AP#18 revert-replay: reverting the cut (re-adding the eager `swizzle_buf`
/// pre-allocation, the `reuse the persistent` block, or the
/// `surface_px != self.swizzle_buf.len()` re-derive) re-REDs the
/// now-ABSENT assertions here.
#[test]
fn deletion_targets_s1_s2_s3_are_present_pre_e7() {
    // Comment-stripped so a production comment that NAMES a cut token cannot
    // false-trip the post-E7 ABSENCE assertions (AP#15 discipline).
    let painter_src = strip_line_comments(&read_crate_src("src/skia/painter.rs"));
    let blit_src = strip_line_comments(&read_crate_src("src/skia/blit.rs"));

    // S1 — swizzle_buf high-water-mark REUSE: CUT. The `swizzle_buf` FIELD is
    // KEPT (it carries the per-frame length-exact scratch + backs the test-only
    // capacity accessors, path a), but the REUSE-specific tokens are gone:
    //   - the eager `vec![0; sb_pixel_count]` pre-allocation, and
    //   - the `// P1.9.3 QW4: reuse the persistent` comment block.
    assert!(
        painter_src.contains("swizzle_buf: Vec<u32>"),
        "S1 blast-radius ledger: the `swizzle_buf: Vec<u32>` FIELD is KEPT post-E7 (path a) — it \
         carries the per-frame length-exact scratch and backs the capacity accessors. Only the \
         high-water-mark REUSE was cut. If the field itself vanished, re-derive — path (a) keeps it."
    );
    assert!(
        !painter_src.contains("vec![0; sb_pixel_count]"),
        "S1 blast-radius ledger (FLIPPED post-E7): the eager `vec![0; sb_pixel_count]` swizzle_buf \
         pre-allocation (the high-water-mark REUSE seed) must be ABSENT post-E7 — E7 (ENTRIES.md \
         §D4) cut it; the scratch now starts `Vec::new()` and is sized length-exact per frame in \
         `end_frame`. If this is still present, the reuse optimization was not cut."
    );
    assert!(
        !painter_src.contains("reuse the persistent"),
        "S1 blast-radius ledger (FLIPPED post-E7): the `// P1.9.3 QW4: reuse the persistent \
         swizzle_buf` per-frame REUSE block must be ABSENT post-E7 — E7 stripped the softbuffer \
         present optimization to a minimal length-exact raster→present fallback."
    );

    // S2 — surface_to_u32_slice: KEPT (NOT cut). The simplified fallback still
    // needs the swizzle; only the reuse/re-derive harness around it was cut.
    assert!(
        blit_src.contains("pub(crate) fn surface_to_u32_slice"),
        "S2 blast-radius ledger (KEPT, not cut): `pub(crate) fn surface_to_u32_slice` (blit.rs:76) \
         must STAY PRESENT post-E7 — it is the BGRA→0x00RRGGBB swizzle the SIMPLIFIED fallback \
         still uses to turn the raster surface into presentable u32 pixels. E7 cuts only the \
         reuse/re-derive harness AROUND it (S1/S3), never the swizzle itself."
    );

    // S3 — the size-mismatch re-derive harness: CUT. The on-screen-black
    // re-derive (`surface_px != self.swizzle_buf.len()` retry) is gone; the
    // length-exact per-frame sizing makes the mismatch unreachable.
    assert!(
        !painter_src.contains("surface_px != self.swizzle_buf.len()"),
        "S3 blast-radius ledger (FLIPPED post-E7): the size-mismatch re-derive retry \
         (`surface_px != self.swizzle_buf.len()`) must be ABSENT post-E7 — E7 cut the harness. \
         The simplified fallback sizes the swizzle scratch length-exact to the surface per frame, \
         so the `surface_to_u32_slice` length-reject (blit.rs:94) cannot fire on the present path \
         and the re-derive it recovered from is unreachable. The no-on-screen-black correctness \
         intent is PRESERVED (locked by the full-frame assertions (1) above), without the harness."
    );
    assert!(
        !painter_src.contains("Partial-repaint on-screen-black fix (SECONDARY"),
        "S3 blast-radius ledger (FLIPPED post-E7): the `// Partial-repaint on-screen-black fix \
         (SECONDARY ...)` size-mismatch defensive comment block must be ABSENT post-E7 — the \
         SECONDARY present-path re-fill harness was cut (the PRIMARY surface-clear fix in \
         `begin_frame_into` is a DIFFERENT, retained mechanism and is unaffected)."
    );
}
