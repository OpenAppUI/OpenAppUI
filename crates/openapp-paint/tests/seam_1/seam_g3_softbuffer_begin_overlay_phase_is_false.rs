//! G3 — softbuffer NEVER ENGAGES the overlay phase: both D1 seam methods
//! (`begin_overlay_phase()` trigger and `overlay_phase_engaged()` query) answer
//! `false` on the softbuffer `SkiaPainter`.
//!
//! **w5-139 (option D) REVERSED the G3 decision for arm (A).** A window's raster
//! painter (softbuffer and the headless harness) now gets the split the Metal
//! painter has: `begin_overlay_phase()` blits the store onto a per-window
//! composite destination, retargets, and answers `true`, so an overlay is never
//! composited over its own earlier pixels. Arm (A) pins that; arm (B) still pins
//! the side-effect-free query's `false` BEFORE the trigger. The glass does not
//! move: it reads `SkiaTarget::backdrop_blur_allowed`, which the raster backend
//! answers with the G4 test knob only (seam_3 `seam_g3_glass_on_non_split_target_is_opaque_frost`).
//! The history below is phase 7.2's.
//!
//! ════════════════════════════════════════════════════════════════════
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase7.2-glass G3
//! ════════════════════════════════════════════════════════════════════
//!
//! **Status: RED-as-absent-API (compile-gate). `is_red = true` (D5).** This
//! file is a COMPILE ERROR today — NOT "green", NOT a "GREEN-on-arrival seam"
//! (the run-1 banner's `is_red = false` label was WRONG and is corrected here
//! per D5). It NAMES the spec'd-but-absent D1 seam methods in code
//! (`openapp_paint::__private::prepare_overlay_target`, `openapp_paint::__private::is_overlay_target`), so the
//! crate test build fails today: `E0782 expected a type, found a trait`
//! (calling the not-yet-existent method through `Painter::` path syntax) — the
//! symbol does not exist to resolve. The un-greenability IS the gate: the file
//! cannot compile (let alone pass) until the G1 seam adds BOTH methods to the
//! PUBLIC `Painter` trait (default `false`) and the softbuffer `SkiaTarget`
//! KEEPS both defaults. On arrival it compiles and greens. A file that does not
//! compile is NOT green (WORKFLOW_PLANNING_GUIDE § Coverage allowance; D5):
//! it is RED-as-absent-API. House precedent for a greenfield absent-API RED:
//! `tests/spec_red_p61_icon_resource_surface.rs`.
//!
//! ════════════════════════════════════════════════════════════════════
//! The D1 TWO-METHOD seam this witness pins
//! ════════════════════════════════════════════════════════════════════
//!
//! Ruling D1 makes the overlay-phase seam TWO methods on `Painter`:
//!   - **`begin_overlay_phase(&mut self) -> bool`** — the retargeting TRIGGER,
//!     called EXACTLY ONCE by `Runtime::paint` at the composite boundary. It
//!     performs any retarget and returns whether the split engaged. Default
//!     `false`.
//!   - **`overlay_phase_engaged(&self) -> bool`** — a SIDE-EFFECT-FREE query
//!     (default `false`) that any op (notably the Skia glass blanket
//!     `glass_rrect`) reads to know whether it is painting onto a fresh
//!     composite destination. It NEVER retargets.
//! Both mirror the shipped defaulted bool seam `target_retains_content()` at
//! `painter.rs:432`.
//!
//! On the SOFTBUFFER backend the split is a settled **fallback degrade, not a
//! parity build**: `SkiaPainter`/`SkiaTarget` KEEP both defaults `false`. This
//! witness pins BOTH answers:
//!   (A) `begin_overlay_phase()` returns `false` — softbuffer does NOT retarget
//!       (there is no post-blit target to retarget to; see the gap below); and
//!   (B) `overlay_phase_engaged()` returns `false` — read as a SIDE-EFFECT-FREE
//!       query, proving the glass op's decision input is "not engaged" so
//!       `glass_rrect` degrades to opaque frost (never translucency over the
//!       retaining `RasterSurface`).
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists (the G3 gap + the settled degrade decision)
//! ════════════════════════════════════════════════════════════════════
//!
//! Phase 7.2's two-phase paint splits the widget walk (into the persistence
//! store) from the overlay passes (onto a fresh composite destination) so glass
//! overlays backdrop-sample real content, not last frame's baked overlay pixels.
//! On the Metal backend the split is a parity build (the offscreen→drawable
//! composite gains an overlay phase). On the SOFTBUFFER backend it is a settled
//! fallback degrade: the softbuffer present path bakes overlays into the
//! persistent `RasterSurface` exactly like Metal's offscreen, and there is NO
//! post-blit target to retarget to — `SkiaPainter::end_frame`
//! (crates/openapp-paint/src/skia/painter.rs:787) reads back the RasterSurface
//! (`blit::surface_to_u32_slice` ~:859) and the `FnOnce` present closure
//! (~:888) consumes the type-erased softbuffer `Buffer` borrow calling
//! `Buffer::present()`; the borrow ENDS when the closure runs, so there is no
//! seam to paint onto the window buffer after present. Additionally the headless
//! raster seam has no two-target shape at all: `SkiaPainter::for_test` /
//! `__sa48_begin_frame_into_for_test` (`is_test_mode = true`) NO-OPS the
//! blit/present in `end_frame` (painter.rs:788) and readback reads the
//! persistence store directly — the very "post-blit window buffer" G3 would
//! retarget to does not exist headless. A store-purity BEHAVIORAL red on the
//! raster path is therefore infeasible until the harness grows a separate
//! composite destination (that behavioral proof lives on the Metal seam, D2/D3).
//!
//! The settled decision (G3 fallback): softbuffer's `begin_overlay_phase()`
//! returns the G1 default `false` (does NOT retarget) AND its
//! `overlay_phase_engaged()` returns the G1 default `false` (never engaged).
//! Overlays keep painting into the RasterSurface and today's
//! opaque-self-background contract (the FB3 class) holds ON THIS BACKEND ONLY.
//! Downstream, G4's `glass_rrect` reads `overlay_phase_engaged() == false`
//! (non-split target) and paints the OPAQUE FROST equivalent — a fully-opaque
//! cover derived from the tint — never a backdrop-blur `save_layer`
//! translucency that would feedback-loop against the retaining store. The
//! user-visible effect (via G6): on softbuffer the find bar renders an opaque
//! frost pill that fully covers prior pixels every painted frame (no ghost),
//! never a see-through backdrop.
//!
//! ════════════════════════════════════════════════════════════════════
//! Gap (re-derived on d0c29eb2a, NOT trusted from ENTRIES.md)
//! ════════════════════════════════════════════════════════════════════
//!
//! - NO `begin_overlay_phase` / `overlay_phase_engaged` on the `Painter` trait:
//!   crates/openapp-paint/src/painter.rs:40-435 (only the default
//!   `target_retains_content` -> true at :432). Tree-wide grep for
//!   `begin_overlay_phase` / `overlay_phase_engaged` = ZERO hits. G1 does not
//!   exist, so `openapp_paint::__private::prepare_overlay_target(&mut painter)` does not compile.
//! - Softbuffer bakes overlays into the store, no post-blit target:
//!   crates/openapp-paint/src/skia/painter.rs:787 `end_frame` (readback ~:859,
//!   present closure ~:888).
//! - `SkiaTarget::target_retains_content()` = true (painter.rs:2294) via the
//!   blanket `Painter` glue (painter.rs:2168) — partial repaint IS engaged on
//!   softbuffer, so overlays must self-background opaquely (identical to Metal).
//!   Confirms softbuffer must NOT retarget: both seam answers stay `false`.
//!
//! ════════════════════════════════════════════════════════════════════
//! What it pins (band-aid-immune)
//! ════════════════════════════════════════════════════════════════════
//!
//! A real `SkiaPainter` (softbuffer backend), built through its __test-support
//! begin-frame round trip — the SAME persistent-`WindowPainterState` handoff
//! production uses — returns `begin_overlay_phase() == false` AND
//! `overlay_phase_engaged() == false` when read through the PUBLIC `Painter`
//! trait surface (the exact `&mut dyn Painter` `Runtime::paint` reads). The
//! `overlay_phase_engaged()` read is deliberately taken through a SHARED `&`
//! borrow (a side-effect-free query, per D1) — it must not require `&mut`. This
//! pins the DEGRADE decision on public-trait ANSWERS, not private fields: it
//! proves softbuffer does NOT retarget to a composite destination and keeps
//! today's in-store overlay contract, driving G4's opaque-frost fallback.
//!
//! ════════════════════════════════════════════════════════════════════
//! Mutations that flip this RED post-arrival (coverage rigor / AP#18)
//! ════════════════════════════════════════════════════════════════════
//!
//! Once G1/G3 land, this file compiles + greens. To prove it is load-bearing:
//!   - Revert the G1 seam methods → the calls stop compiling → RE-RED (compile
//!     gate).
//!   - Override the softbuffer `SkiaTarget::begin_overlay_phase` to return
//!     `true` (retarget) → arm (A) RE-REDs — a softbuffer retarget would
//!     feedback-loop translucent glass against the retaining RasterSurface.
//!   - Override the softbuffer `SkiaTarget::overlay_phase_engaged` to return
//!     `true` → arm (B) RE-REDs — the glass op would then take the blur branch
//!     over the retaining store, the exact bug G3 forbids.
//! Each mutation re-REDs a specific arm — the seam gates the existence AND both
//! softbuffer answers.
//!
//! ════════════════════════════════════════════════════════════════════
//! Band-aid immunity
//! ════════════════════════════════════════════════════════════════════
//!
//! Drives the REAL production painter (built through its __test-support begin-frame
//! constructor — the same persistent-state round trip production uses) and calls
//! BOTH methods through the public `Painter` trait surface, NOT a private field
//! read. The query arm reads `overlay_phase_engaged()` through a SHARED borrow,
//! pinning D1's side-effect-free contract. Mirrors the sibling RC1 seam
//! `tests/p7_rc1_target_retains_content_per_backend.rs` in shape.
//!
//! ════════════════════════════════════════════════════════════════════
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken/invert its
//! assertions. It is an intentional AP#15 compile-gate witness tracking
//! phase7.2-glass G3 in executable form; RED-as-absent-API until the G1 seam
//! lands and greens automatically when softbuffer keeps BOTH `false` defaults.
//! Registry: docs/build/phase7.2-glass/INDEX.md (card p7-2-glass-03).
//! ════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

use openapp_paint::{Painter, SkiaPainter, WindowPainterState};

/// Representative window size — incidental; the boolean answers are the
/// load-bearing observable, independent of size. Matches the RC1 sibling.
const SIZE_PX: (u32, u32) = (256, 128);
const SCALE: f32 = 2.0;

/// **Arm (A) — the TRIGGER engages the composite (w5-139, option D).** A real
/// `SkiaPainter` built from a window's `WindowPainterState` (the begin-frame
/// round trip production uses) MUST answer `begin_overlay_phase() == true`
/// through the public `Painter` trait, and afterwards report
/// `overlay_phase_engaged() == true`: it retargets to its composite
/// destination, so the overlay passes never paint into the store.
#[test]
fn skia_window_painter_begin_overlay_phase_engages_the_composite() {
    let state = WindowPainterState::new();
    let mut painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, SCALE);
    // Read through the public trait — the same surface + `&mut` receiver the
    // runtime uses; NOT a private field.
    let engaged = openapp_paint::__private::prepare_overlay_target(&mut painter);
    assert!(
        engaged && openapp_paint::__private::is_overlay_target(&painter),
        "w5-139: a window's raster SkiaPainter MUST engage its composite \
         destination — begin_overlay_phase() == true and overlay_phase_engaged() \
         == true after it — so the overlay passes paint over a fresh copy of the \
         store and never into it (an overlay is never composited over its own \
         earlier pixels)."
    );
}

/// **G3 DEGRADE GATE (softbuffer) — arm (B): the QUERY answers false,
/// side-effect-free.** The `overlay_phase_engaged()` query (D1, read through a
/// SHARED `&` borrow — it must NOT require `&mut`) MUST report `false` on the
/// softbuffer painter: this is the decision input `glass_rrect` reads to degrade
/// to opaque frost instead of blurring over the retaining store.
///
/// Read through the public trait — the exact side-effect-free query surface any
/// op consults off its painter.
#[test]
fn skia_softbuffer_painter_overlay_phase_engaged_is_false() {
    let state = WindowPainterState::new();
    let painter = SkiaPainter::__sa48_begin_frame_into_for_test(state, SIZE_PX, SCALE);
    // Side-effect-free query: taken through a SHARED borrow, pinning D1's
    // `&self` contract (a `&mut self` query would fail to compile here).
    let painter_ref: &dyn Painter = &painter;
    let engaged = openapp_paint::__private::is_overlay_target(painter_ref);
    assert!(
        !engaged,
        "SkiaPainter (softbuffer) MUST report overlay_phase_engaged() == false \
         (the D1 side-effect-free query default). Softbuffer never engages the \
         overlay phase; the glass op reads this query and MUST see 'not \
         engaged' so `glass_rrect` degrades to the OPAQUE FROST cover rather \
         than a backdrop-blur save_layer that would feedback-loop translucency \
         against the retaining RasterSurface. If this reports true, the \
         softbuffer glass path regressed to translucency over its store — the \
         exact bug G3 forbids."
    );
}
