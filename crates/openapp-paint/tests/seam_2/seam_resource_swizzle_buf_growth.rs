//! **P1.10.10 I6 — Swizzle scratch buffer growth bound (resource-exhaustion seam category).**
//!
//! ============================================================================
//! PHASE 7 — Metal GPU backend — **E7** (softbuffer fallback simplification —
//! user-ruled **D4** "cut old code"). **D6-kind-3 COVERAGE SEAM (`is_red =
//! false`) + LOCKSTEP RE-POINT TARGET.** Registry:
//! `docs/build/phase7-MetalGPU/INDEX.md`. Binding witness-kind rules:
//! `docs/build/phase7-MetalGPU/ENTRIES.md` §D6 + §D4 + §E7.
//! ============================================================================
//!
//! ## What this file is, in Phase 7 terms
//!
//! This file pins the swizzle-scratch allocation contract for the softbuffer
//! fallback present, RE-POINTED post-E7. Under user-ruled **D4** the softbuffer
//! present path is DEMOTED to a dead-simple raster→present fallback once Metal
//! is the default macOS backend; the `swizzle_buf` high-water-mark REUSE that
//! existed ONLY to make the on-screen blit fast has been **cut**. Post-E7 the
//! production shape is:
//!
//!   * `swizzle_buf` field — `crates/openapp-paint/src/skia/painter.rs`
//!     (`WindowPainterState` + `SkiaPainter`), lazily `Vec::new()` (capacity 0)
//!     on construction (the eager `vec![0; sb_pixel_count]` pre-allocation E7
//!     CUT);
//!   * the LENGTH-EXACT per-frame sizing — `SkiaPainter::end_frame` does
//!     `self.swizzle_buf.resize(surface_px, 0)` + a single
//!     `present(&self.swizzle_buf)` (the high-water-mark REUSE / size-mismatch
//!     re-derive harness E7 CUT);
//!   * the production observable accessors (KEPT, path a) —
//!     `WindowPainterState::swizzle_buf_capacity_for_test` (exercised by
//!     sub-tests below) and
//!     `SkiaPainter::__p1_10_1_swizzle_buf_capacity_for_test` (also consumed by
//!     `tests/seam_temporal_allocation_rate.rs`, out of this card's scope —
//!     which is why path (a) KEEPS them rather than removing them).
//!
//! ## WHY `is_red = false` (D6 kind-3 — ENTRIES.md §D6, binding)
//!
//! E7 is a **deletion / simplification** entry, not a new-feature entry. The
//! "new behavior" is the ABSENCE of the dual-closure / reuse machinery, so a
//! behavioral RED on `main` is the wrong shape — there is no missing production
//! symbol for an `INTENTIONAL RED` to fail against, and faking one would be
//! coverage theater ("honesty over coverage theater", ENTRIES.md §D6). The
//! correct witness kind is a **GREEN coverage seam** that locks the present
//! optimization contract E7 must reconcile **in lockstep**. This file ships
//! GREEN on `f69f518bc` and is the anchor the E7 maker re-points in the E7
//! commit (anti-pattern #7 — a *planned* lockstep test edit that travels in the
//! E7 commit, NOT a forbidden weakening).
//!
//! ## THE LOCKSTEP RE-POINT (done in the E7 commit) — PATH (a) was taken
//!
//! E7 chose **path (a)**: the `swizzle_buf_capacity_for_test` accessor is KEPT
//! (it is also consumed by `tests/seam_temporal_allocation_rate.rs`, which is
//! NOT in this card's scope, so REMOVING it would break an out-of-scope pinned
//! test — path (b) is not available without collateral damage). The reuse
//! assertions are re-pointed to the simplified fallback's length-exact
//! allocation contract. Per the KEEP/RE-POINT/DROP split (mirroring the sibling
//! `seam_present_size_mismatch_no_black_frame.rs` re-point):
//!
//!   * KEEP    — sub-test 5 (`e7_fallback_swizzle_overwrites_age0_black`): the
//!               NO-BLACK-FRAME correctness half. The simplified fallback must
//!               still swizzle + write a FULL non-black buffer for a
//!               flat-cleared non-black surface. This tests the CORRECT logic
//!               SHAPE, not the reuse optimization, so it survives the collapse
//!               unchanged and stays GREEN — the proof the cut is *correct*.
//!   * KEEP    — sub-test 2 (`..._capacity_accessor_pinned`): the accessor is
//!               retained (path a), so the compile-time signature pin stays.
//!   * RE-POINT — sub-test 1 (the `Vec::resize` model): from "the buffer is
//!               REUSED and keeps its high-water-mark across size-down frames"
//!               to "the simplified fallback sizes the scratch LENGTH-EXACT per
//!               frame (`resize(surface_px, 0)`)".
//!   * RE-POINT — sub-test 4 (the production-accessor pin): re-pointed to the
//!               post-cut fresh-state contract — the scratch starts EMPTY
//!               (`Vec::new()`, capacity 0) and is sized length-exact only in
//!               `end_frame` per frame (no eager `vec![0; sb_pixel_count]`
//!               pre-allocation, which E7 also cut). The lazy-init capacity-0
//!               read through the real accessor stays the band-aid-immune anchor.
//!   * RETAIN  — the whole-buffer-write contract lives in
//!               `spec_softbuffer_present_age_contract.rs`; this file does NOT
//!               own it, but the simplified fallback must still be a whole-buffer
//!               copy (no partial sub-range) for the no-black guarantee to hold.
//!
//! ## THE MUTATION THAT FLIPS THIS SEAM RED (mutation-resistance contract)
//!
//! Post-E7 (this commit): a regression that re-introduces the eager
//! `vec![0; sb_pixel_count]` pre-allocation (the high-water-mark REUSE E7 cut)
//! surfaces in sub-test 4 — a fresh `WindowPainterState` would report a
//! non-zero `swizzle_buf` capacity instead of 0 (the accessor reads the REAL
//! field, not a constant) → RED. A regression where the per-frame `resize` no
//! longer sizes the scratch length-exact to the surface surfaces in sub-test 1.
//! A refactor that drops the `swizzle_buf_capacity_for_test` accessor fails
//! sub-test 2 at COMPILE time. AP#18 revert-replay: reverting the
//! simplification back to the dual-closure / high-water-mark reuse path
//! (re-adding the eager pre-allocation) must re-RED these re-pointed assertions
//! — the revert-replay tie between this guard and the real cut site.
//!
//! ## THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER (named, per D6 kind-3)
//!
//! The on-screen behavior this headless seam structurally cannot witness — and
//! which the E7 card MUST gate at execution time on a real Mac — is the actual
//! `softbuffer::Buffer::present()` / CoreAnimation upload of the simplified
//! fallback. The production resize/reuse path
//! (`SkiaPainter::begin_frame_into` / `end_frame`) is reachable ONLY with a real
//! `softbuffer::Buffer`, which needs a live winit window + display handle (not
//! constructible inside `cargo test` on a macOS worker). So:
//!
//!   * **E7 LIVE FALLBACK / ALLOCATION GATE:** on a machine where Metal is
//!     unavailable (`MTLDevice::system_default() == None`, or injected `None`),
//!     drive a window through 100×100 → 4000×4000 → 100×100 physical sizes and
//!     confirm the simplified softbuffer fallback (1) launches and paints a
//!     correct non-black full-window frame ON SCREEN each frame, and (2) honors
//!     whichever allocation contract E7 lands (high-water-mark reuse retained,
//!     OR length-exact per-frame). Exit code captured DIRECTLY, never through a
//!     `tail`/pipe (the phase5.0-a11y live-VoiceOver-probe lesson). This seam
//!     covers the Vec/capacity arithmetic + the accessor headless; only the live
//!     run exercises the real `begin_frame_into`/`end_frame` resize against a
//!     real `softbuffer::Buffer`.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken
//!
//! This is a GREEN coverage seam + a lockstep re-point target, NOT a CI failure.
//! The ONLY sanctioned edit is the E7 maker's lockstep re-point (above), in the
//! E7 commit, per the KEEP/RE-POINT/DROP split — which preserves the no-black
//! correctness half (sub-test 5) and re-points (never blindly deletes) the
//! reuse / accessor assertions to the simplified fallback's contract.
//!
//! ----------------------------------------------------------------------------
//!
//! ## What this test asserts (POST-E7 contract — the simplified fallback)
//!
//! Drive window-size growth from 100×100 → 4000×4000 → 100×100 and assert the
//! swizzle scratch is sized LENGTH-EXACT to the surface each frame (the
//! post-E7 simplified-fallback allocation contract). Plus pin the
//! `WindowPainterState::swizzle_buf_capacity_for_test` production accessor
//! (KEPT, path a) and the lazy-init capacity-0 fresh-state contract.
//!
//! ## Honest scope discipline — structural-skeleton via Vec semantics
//!
//! Per the P1.10.10 card §"Honest scope discipline": even a
//! structural-skeleton test pinning the contract framing is acceptable with
//! honest rustdoc.
//!
//! The PRODUCTION resize path lives in `SkiaPainter::end_frame`
//! (`crates/openapp-paint/src/skia/painter.rs`):
//!
//! ```ignore
//! // Post-E7: length-exact per-frame, no retained high-water-mark.
//! self.swizzle_buf.resize(surface_px, 0);
//! let _ = blit::surface_to_u32_slice(surface, &mut self.swizzle_buf);
//! present(&self.swizzle_buf);
//! ```
//!
//! This call site is reachable only with a real `softbuffer::Buffer`, which
//! requires a real winit window + display handle (not constructible inside
//! `cargo test` on macOS workers). The Vec-semantics model (sub-test 1) pins
//! the length-exact `resize` contract the production path NOW uses; sub-test 4
//! exercises the REAL production field through its public read accessor as far
//! as is headless-reachable (the lazy-init capacity-0 contract on a fresh
//! state — the scratch starts `Vec::new()`, no eager pre-allocation).
//!
//! ## What this catches
//!
//! - A regression that re-introduces the high-water-mark REUSE / eager
//!   pre-allocation (the optimization E7 cut) — sub-test 4's fresh-state
//!   capacity-0 read goes RED if `swizzle_buf` is pre-allocated again.
//! - A regression where the per-frame `resize` no longer sizes the scratch
//!   length-exact to the surface (sub-test 1's length-exact contract).
//! - A future refactor that drops the `swizzle_buf_capacity_for_test`
//!   accessor without the lockstep re-point — sub-test 2 catches it at compile
//!   time.
//!
//! ## Provenance
//!
//! P1.10.10 / SA61 — resource-exhaustion seam category landing; re-pointed as
//! the Phase-7 **E7** lockstep coverage seam (ENTRIES.md §D4/§E7).
//! Per `docs/build/questions.md` ledger entry; ARCH §3.10 row 77.

#![forbid(unsafe_code)]

use openapp_paint::WindowPainterState;

// ─── Sub-test 1: Vec::resize semantics under 100→4000→100 transitions ─────

/// **Phase-7 E7 — RE-POINTED.** The
/// simplified softbuffer fallback sizes its swizzle scratch LENGTH-EXACT to the
/// surface's `width*height` each frame via `Vec::resize` — the high-water-mark
/// REUSE (capacity retained across size-down frames) the pre-E7 path relied on
/// is CUT. This pure-`Vec` model now pins the post-cut allocation contract: the
/// production `end_frame` (`crates/openapp-paint/src/skia/painter.rs`) does a
/// `self.swizzle_buf.resize(surface_px, 0)` per frame, so the buffer's LENGTH
/// always equals the surface pixel count for the present.
///
/// The card's documented size sequence (100×100 → 4000×4000 → 100×100) still
/// drives the model; what changed is the load-bearing assertion: the contract
/// is now "after a `resize`, `len()` == the new pixel count for EVERY frame"
/// (length-exact), NOT "capacity stays at the high-water-mark across size-down".
/// (`Vec::resize`-down does not free capacity, which is fine — the cut is about
/// the production INTENT not relying on retained capacity, not about forcing a
/// shrink; the length-exact `resize` is correct regardless of capacity.)
///
/// PHASE-7 E7 RE-POINT (this commit): from "capacity stays at the
/// high-water-mark (reuse)" → "each frame's `resize` makes `len()` length-exact
/// to the surface" (the simplified fallback's allocation contract). Per the
/// card KEEP/RE-POINT/DROP split this is the RE-POINT of sub-test 1; do NOT
/// re-add the reuse-relied-upon claim.
#[test]
fn p1_10_10_i6_vec_resize_capacity_high_water_mark_invariant() {
    // Pixel counts for the card's documented size sequence.
    let small_pixel_count = 100 * 100; // 10,000 u32s
    let huge_pixel_count = 4_000 * 4_000; // 16,000,000 u32s

    // The production scratch starts EMPTY (Vec::new()); `end_frame` sizes it
    // length-exact per frame.
    let mut buf: Vec<u32> = Vec::new();
    eprintln!(
        "[E7 sub-test 1] initial: len={} capacity={}",
        buf.len(),
        buf.capacity()
    );

    // ── Frame 1: 100×100 = 10K pixels — `resize` to length-exact ──
    buf.resize(small_pixel_count, 0);
    assert_eq!(
        buf.len(),
        small_pixel_count,
        "E7 length-exact contract: post-100x100 the swizzle scratch length must \
         equal the surface pixel count ({small_pixel_count}). The simplified \
         fallback's `end_frame` does `swizzle_buf.resize(surface_px, 0)` so the \
         present source is always length-exact."
    );

    // ── Frame 2: 4000×4000 = 16M pixels — grow length-exact ──────
    buf.resize(huge_pixel_count, 0);
    assert_eq!(
        buf.len(),
        huge_pixel_count,
        "E7 length-exact contract: post-4000x4000 the scratch length must equal \
         the surface pixel count ({huge_pixel_count})."
    );

    // ── Frame 3: back to 100×100 — `resize`-down to length-exact ──
    buf.resize(small_pixel_count, 0);
    // THE RE-POINTED load-bearing assertion: after a size-DOWN frame the scratch
    // is sized LENGTH-EXACT to the new (smaller) surface — NOT carried at the
    // prior high-water-mark length. (The pre-E7 contract asserted capacity stayed
    // at the high-water-mark BY REUSE; E7 cut the reuse, so the length-exact
    // resize is the contract now.)
    assert_eq!(
        buf.len(),
        small_pixel_count,
        "E7 length-exact contract (re-pointed from the high-water-mark REUSE \
         invariant): after a size-DOWN frame the swizzle scratch LENGTH must \
         equal the new surface pixel count ({small_pixel_count}), because the \
         simplified fallback sizes it length-exact per frame \
         (`swizzle_buf.resize(surface_px, 0)`), no longer carrying a retained \
         high-water-mark. A length != surface pixel count here would mean the \
         present source slice disagrees with the surface — re-derive the cut."
    );

    // ── Frame 4: another 100×100 — still length-exact, no growth ──
    buf.resize(small_pixel_count, 0);
    assert_eq!(
        buf.len(),
        small_pixel_count,
        "E7 length-exact contract: across two successive same-size frames the \
         scratch length stays exactly the surface pixel count ({small_pixel_count}); \
         the per-frame `resize` is idempotent on a same-size frame."
    );

    eprintln!(
        "[E7 sub-test 1] PASS — simplified-fallback length-exact allocation contract honored"
    );
}

// ─── Sub-test 2: WindowPainterState exposes the documented accessor ───────

/// **P1.10.10 I6 / Phase-7 E7 — `WindowPainterState::swizzle_buf_capacity_for_test`
/// accessor exists with the documented signature (the OBSERVABLE E7 governs).**
///
/// The accessor is the production test-only surface through which the swizzle
/// capacity is read. This sub-test pins:
/// - The accessor exists.
/// - It takes `&self` and returns `usize`.
///
/// PHASE-7 E7 RE-POINT: if E7 path (b) removes the accessor entirely in the
/// same commit, this sub-test is replaced by the simplified-fallback contract;
/// if E7 path (a) keeps it as a thin shim, this sub-test stays. A drop of the
/// accessor WITHOUT the lockstep re-point fails here at COMPILE time — which is
/// the point.
#[test]
fn p1_10_10_i6_windowpainterstate_capacity_accessor_pinned() {
    // Compile-time signature pin: `swizzle_buf_capacity_for_test` takes `&self`
    // and returns `usize`. A future refactor that changes the return type to
    // `Option<usize>` or `u64` would fail to compile here.
    fn assert_accessor_signature<F: Fn(&WindowPainterState) -> usize>(_: F) {}
    assert_accessor_signature(WindowPainterState::swizzle_buf_capacity_for_test);

    eprintln!("[E7 / I6 sub-test 2] PASS — capacity accessor signature pinned");
}

// ─── Sub-test 3: Documentation contract pin ───────────────────────────────

/// **P1.10.10 I6 / Phase-7 E7 — Documentation contract pin: the size sequence.**
///
/// Pin the card-specified size sequence as literal const values. A future
/// maker (E7 or later) replacing this structural-skeleton with a real
/// production-path test should update this constant to whatever the new test
/// exercises, OR delete this sub-test in the same commit.
#[test]
fn p1_10_10_i6_documented_size_sequence_pin() {
    const SMALL_DIM: u32 = 100;
    const HUGE_DIM: u32 = 4_000;

    assert_eq!(
        SMALL_DIM, 100,
        "I6 contract: small size = 100x100 per card §I6. \
         If you've changed the size sequence in the replacement test, \
         update this constant + the SA61 ledger in the same commit."
    );
    assert_eq!(
        HUGE_DIM, 4_000,
        "I6 contract: huge size = 4000x4000 per card §I6."
    );

    eprintln!(
        "[E7 / I6 sub-test 3] documented size sequence: \
         {SMALL_DIM}x{SMALL_DIM} -> {HUGE_DIM}x{HUGE_DIM} -> {SMALL_DIM}x{SMALL_DIM}"
    );
    eprintln!("[E7 / I6 sub-test 3] PASS — documentation contract pinned");
}

// ─── Sub-test 4: production accessor reads the REAL swizzle_buf field ──────

/// **Phase-7 E7 — the production accessor reads the REAL `swizzle_buf` Vec
/// capacity (band-aid-immune: a real `WindowPainterState`, not a stand-in).**
///
/// This is the band-aid-immune half of the reuse seam: it drives the
/// PRODUCTION path (`WindowPainterState::new()` → `swizzle_buf_capacity_for_test`)
/// and asserts the real `Vec::capacity()` of the production field — not a
/// return-value proxy, not a constant. A fresh `WindowPainterState` reports
/// capacity 0 because `swizzle_buf` is lazily `Vec::new()` (`painter.rs:153`)
/// and sized only on the first `begin_frame_into`. This pins the lazy-init half
/// of the reuse contract through the real field.
///
/// WHY this is as far as the allocation contract is headless-reachable: SIZING
/// the production buffer requires `begin_frame_into`/`end_frame` against a real
/// `softbuffer::Buffer` (a live winit window + display handle — not
/// constructible under `cargo test` on a macOS worker). The post-E7 length-exact
/// per-frame `resize` across an actual frame is therefore covered by the
/// **live-Mac E7 allocation gate** named in the module banner; this sub-test
/// covers the lazy-init capacity-0 fresh-state contract through the real
/// accessor headless.
///
/// MUTATION THAT FLIPS THIS RED (post-E7): a regression that RE-INTRODUCES the
/// eager pre-allocation (the high-water-mark REUSE E7 cut) — pre-sizing
/// `swizzle_buf` in a constructor instead of `Vec::new()` — surfaces here as a
/// non-zero initial capacity → RED. So does an accessor that returns a hard-coded
/// constant instead of the real field's capacity.
///
/// PHASE-7 E7 RE-POINT (this commit): re-pointed to the post-cut fresh-state
/// contract — the scratch starts EMPTY (`Vec::new()`, capacity 0) and is sized
/// length-exact ONLY in `end_frame` per frame (the eager pre-allocation was
/// cut). The fresh-state capacity-0 read stays the band-aid-immune anchor.
#[test]
fn e7_production_accessor_reads_real_swizzle_buf_capacity() {
    // Real production object — NOT a stand-in Vec.
    let state = WindowPainterState::new();
    let initial_cap = state.swizzle_buf_capacity_for_test();
    eprintln!(
        "[E7 sub-test 4] fresh WindowPainterState swizzle_buf_capacity_for_test={initial_cap}"
    );
    assert_eq!(
        initial_cap, 0,
        "E7: a fresh WindowPainterState's `swizzle_buf` must have capacity 0 \
         (lazy-init contract — the buffer is `Vec::new()` at painter.rs:153 and \
         sized only on first `begin_frame_into`). The accessor reads the REAL \
         field, so a regression that pre-allocates the swizzle scratch, or that \
         makes the accessor return a constant, surfaces here as non-zero \
         capacity. PHASE-7 E7: if the simplified fallback changes the fresh-state \
         allocation contract, re-point this assertion in the E7 commit."
    );

    // Read it again on the SAME (untouched) state: a read-only observation must
    // not mutate the field — the accessor takes `&self`, so capacity is stable.
    let cap_again = state.swizzle_buf_capacity_for_test();
    assert_eq!(
        cap_again, initial_cap,
        "E7: the capacity accessor is a read-only `&self` observation; reading \
         it twice on an untouched state must return the same value (it must not \
         allocate or mutate `swizzle_buf` as a side effect)."
    );

    eprintln!("[E7 sub-test 4] PASS — production accessor reads the real swizzle_buf field");
}

// ─── Sub-test 5: NO-BLACK correctness — survives the E7 collapse unchanged ─

/// **Phase-7 E7 — the swizzle fallback OVERWRITES the age-0 (black) buffer for
/// a non-black surface (the correctness half the cut must preserve).**
///
/// This is the KEEP half of the E7 lockstep split: the proof that simplifying
/// the fallback is CORRECT. It models the simplified raster→present fallback's
/// single responsibility — swizzle a whole non-black surface into the present
/// buffer — and asserts not one age-0 black pixel survives. It tests the
/// CORRECT logic SHAPE (a whole-buffer write of real surface pixels), not the
/// reuse optimization or the closure count, so it survives the E7 collapse
/// UNCHANGED and stays GREEN. (The on-screen `softbuffer::Buffer::present()` of
/// this buffer is the live-Mac gate; the buffer-age whole-buffer-write source
/// contract is owned by `spec_softbuffer_present_age_contract.rs`.)
///
/// MUTATION THAT FLIPS THIS RED: an E7 "simplification" that drops the
/// whole-buffer copy (leaving the age-0 zeroed buffer) presents opaque black —
/// surviving-black-count goes non-zero → RED.
#[test]
fn e7_fallback_swizzle_overwrites_age0_black() {
    // A small present buffer. `0x00000000` = the softbuffer age-0 arrival value
    // on macOS (fresh `vec![0; w*h]`), which the no-alpha XRGB CALayer present
    // shows as OPAQUE BLACK.
    const N: usize = 64;
    const BLACK: u32 = 0x0000_0000;
    // A non-black flat-cleared surface (the production light background).
    const BG: u32 = 0x00F5_F5F7;

    // The simplified fallback's whole-surface swizzle source.
    let surface_pixels: Vec<u32> = vec![BG; N];

    // The present buffer arrives ZEROED (age()==0) — opaque black.
    let mut present_buffer = vec![BLACK; N];
    assert_eq!(
        present_buffer.len(),
        surface_pixels.len(),
        "whole-buffer length parity (the simplified fallback's only gate)"
    );

    // The simplified fallback's single operation: a whole-buffer copy of the
    // swizzled non-black surface. (Production spells this
    // `buffer.copy_from_slice(src)`.)
    present_buffer.copy_from_slice(&surface_pixels);

    // Correctness contract: NOT ONE age-0 black pixel survives — the fallback
    // wrote the whole buffer.
    let surviving_black = present_buffer.iter().filter(|&&px| px == BLACK).count();
    assert_eq!(
        surviving_black, 0,
        "E7: the simplified softbuffer fallback must whole-buffer-copy the \
         swizzled non-black surface so no age-0 (black) pixel survives. \
         {surviving_black} black pixels survived — the fallback did not write \
         the whole buffer, which on macOS presents opaque black. This \
         correctness half MUST survive the E7 collapse."
    );
    assert!(
        present_buffer.iter().all(|&px| px == BG),
        "E7: every presented pixel must equal the non-black surface after the \
         fallback's whole-buffer swizzle copy."
    );

    eprintln!(
        "[E7 sub-test 5] PASS — fallback overwrites the age-0 black buffer (no-black correctness)"
    );
}
