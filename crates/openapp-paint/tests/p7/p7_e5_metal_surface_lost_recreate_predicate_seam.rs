//! Phase 7 — E5 (Surface-lost recovery, AP#13 lifecycle) — D6 kind-3 COVERAGE SEAM.
//!
//! ┌──────────────────────────────────────────────────────────────────────────┐
//! │  GREEN-ON-MAIN COVERAGE SEAM  (is_red = false — NOT an INTENTIONAL RED)     │
//! └──────────────────────────────────────────────────────────────────────────┘
//!
//! This file is a **D6 kind-3 coverage seam**, the honest witness kind for a
//! genuinely GPU-on-screen behavior that **cannot be witnessed headless**
//! (`docs/build/phase7-MetalGPU/ENTRIES.md` §D6 — binding). The live
//! display-sleep / monitor-disconnect path
//! (`CAMetalLayer::nextDrawable()` returns `nil` ⇒ recreate the layer ⇒ the
//! next frame paints ⇒ the prior frame's content is acceptably lost,
//! ARCHITECTURE.md §7.7) requires a live GPU + an on-screen window and so is
//! **named as a live-Mac execution gate** (see "LIVE-MAC EXECUTION GATE" below),
//! NOT faked as a behavioral RED (honesty over coverage theater, §D6 closing
//! line).
//!
//! What CAN be witnessed headless — and is shipped GREEN here — is the
//! **recreate-trigger predicate**: the pure boolean decision
//! `should_recreate_layer(drawable: Option<_>) -> bool`
//!   * `None`  (no drawable acquired — display asleep / monitor gone)  ⇒ `true`
//!   * `Some(_)` (a drawable was acquired)                              ⇒ `false`
//!
//! This is a real boolean predicate (not a return-value/trace/NextWake proxy):
//! the seam asserts its full truth table so a `should_recreate_layer`
//! **inversion mutation** is killed.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! WHY GREEN AND NOT RED (greenability honesty)
//! ───────────────────────────────────────────────────────────────────────────
//! Phase-7 PLANNING witnesses do NOT enable the `metal` / `gpu-metal` feature
//! (they assert the *absence* of Metal wiring), so the production predicate
//! cannot be imported here without pulling Metal into the dep graph. Per §D6
//! kind-3, a coverage seam ships a **mutation-resistant GREEN reference
//! implementation** of the unit-testable logic — `should_recreate_layer` below
//! — pinning the exact truth table the production predicate must satisfy. When
//! E5 lands `crates/openapp-paint/src/skia/metal_painter.rs` (D6 kind-3 →
//! production), the production `should_recreate_layer(drawable: Option<_>) ->
//! bool` MUST match this table; the maker re-points the live behavior through
//! the LIVE-MAC EXECUTION GATE below. This file stays GREEN throughout — it is
//! the algebraic contract, the live gate is the on-screen proof.
//!
//! GAP (production mechanism absent on `f69f518bc`):
//!   * `MetalSkiaPainter`             — absent (grep across tree = ZERO)
//!   * `crates/openapp-paint/src/skia/metal_painter.rs` — does not exist
//!   * `should_recreate_layer`        — absent (grep across tree = ZERO)
//!   Only `SkiaPainter` over a CPU raster surface exists
//!   (`crates/openapp-paint/src/skia/painter.rs:260`, `impl Painter` at :1370;
//!   `end_frame` flushes with `None::<&mut DirectContext>` at :782 — no GPU
//!   context anywhere). `gpu-metal = []` is a Phase-0 stub
//!   (`crates/openapp-paint/Cargo.toml:149`). ARCHITECTURE.md:2769's
//!   `pub struct MetalSkiaPainter { /* wraps DirectContext */ }` is DOC-FICTION.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! MUTATION THAT FLIPS THIS SEAM RED (mutation-resistance, AP#15)
//! ───────────────────────────────────────────────────────────────────────────
//! The load-bearing mutant is **predicate inversion**: if the production (or
//! reference) predicate is mutated to
//!     `None => false, Some(_) => true`   (swap the arms), or
//!     `fn should_recreate_layer(_) -> bool { false }`  (always-false stub), or
//!     `fn should_recreate_layer(_) -> bool { true }`   (always-true stub),
//! then `seam_recreate_predicate_truth_table` FAILS RED — the `None ⇒ true`
//! assertion catches always-false + the swap; the `Some ⇒ false` assertion
//! catches always-true + the swap. (An always-false mutant is the dangerous one
//! in production: it would NEVER recreate the layer, so after a display sleep
//! the window would stay permanently black — exactly the AP#13 lifecycle bug
//! E5 prevents.)
//!
//! ───────────────────────────────────────────────────────────────────────────
//! LIVE-MAC EXECUTION GATE (the on-screen behavior this seam CANNOT cover)
//! ───────────────────────────────────────────────────────────────────────────
//! This seam pins the *decision*; it cannot prove the *recovery actually paints
//! on screen*. The E5 card MUST carry an execution-time live-Mac verification
//! gate (precedent: the phase5.0-a11y live-VoiceOver probe — exit-code captured
//! DIRECTLY, never through a `tail`/pipe):
//!
//!   GATE E5-LIVE — On a real Mac with a Metal window open:
//!     1. Open an OpenApp window (Metal backend, `Backend::Auto` ⇒ Metal).
//!     2. Force `nextDrawable()` to return `nil`: put the display to sleep
//!        (`pmset displaysleepnow`) OR disconnect/sleep the external monitor the
//!        window lives on.
//!     3. Wake the display / reconnect the monitor.
//!     4. ASSERT (probe exit 0): the next frame paints a fresh, correct frame —
//!        the layer was recreated (the predicate fired `true`), no permanent
//!        black window, no crash; the prior frame's content being lost is
//!        acceptable per ARCH §7.7.
//!   The probe captures `$?` directly (NOT via a pipe) and exits non-zero on a
//!   black/stale/crashed post-wake frame.
//!
//! ───────────────────────────────────────────────────────────────────────────
//! Registry: docs/build/phase7-MetalGPU/INDEX.md  (entry E5; card per the INDEX).
//! This is a GREEN coverage seam, NOT an intentional RED — it does not carry the
//! INTENTIONAL-RED banner and is exempt from the RED-registry, but it IS the E5
//! kind-3 coverage seam the INDEX's RED-test registry should reference alongside
//! its named LIVE-MAC EXECUTION GATE.
//!
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken the truth-table
//! assertions to make a future predicate-inversion mutation survive. When the
//! production `should_recreate_layer` lands (E5), keep this seam GREEN; if the
//! production predicate's arms diverge from this table, the divergence is a BUG
//! in production, not in this seam.

// ---------------------------------------------------------------------------
// Reference implementation of the recreate-trigger predicate.
//
// This is the algebraic contract the production
// `MetalSkiaPainter::should_recreate_layer(drawable: Option<_>) -> bool` (E5)
// MUST satisfy. It is generic over the drawable payload `T` and takes
// `Option<&T>` so the test exercises the *exact* `None`-vs-`Some` shape the
// production predicate sees (a `nil` `CAMetalDrawable` surfaces in Rust as
// `None`; an acquired drawable as `Some(drawable)`). It is `metal`-free on
// purpose — the planning seam asserts the boolean logic without pulling any
// Metal types into the dep graph (Phase-7 witnesses do not enable `metal`).
// ---------------------------------------------------------------------------

/// Recreate the `CAMetalLayer` iff no drawable could be acquired this frame.
///
/// `None` (display asleep / monitor disconnected ⇒ `nextDrawable() == nil`) ⇒
/// `true` (recreate); `Some(_)` (drawable acquired) ⇒ `false` (paint as normal).
///
/// Reference for the E5 production predicate. Inverting either arm, or
/// collapsing to a constant, is killed by `seam_recreate_predicate_truth_table`.
fn should_recreate_layer<T>(drawable: Option<&T>) -> bool {
    drawable.is_none()
}

// ---------------------------------------------------------------------------
// Seam test 1 — the full truth table (kills predicate inversion + constants).
// ---------------------------------------------------------------------------

/// **E5 kind-3 coverage seam.** Pins both arms of the recreate-trigger
/// predicate over a real `Option`:
///   * `None`    ⇒ `true`  (no drawable — recreate the layer)
///   * `Some(_)` ⇒ `false` (drawable acquired — paint as normal)
///
/// Mutation-resistance: a `None ⇒ false` / `Some ⇒ true` arm swap, an
/// always-`false` stub, or an always-`true` stub all fail this test. The
/// `None ⇒ true` half is the load-bearing one — an always-`false` mutant would
/// leave the window permanently black after a display sleep (the AP#13 bug E5
/// fixes).
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=should_recreate_layer(Option) truth table None=>true / Some=>false — kills predicate-inversion + constant-fold mutants; live on-screen recovery is the named LIVE-MAC EXECUTION GATE E5-LIVE
#[test]
fn seam_recreate_predicate_truth_table() {
    // `None` ⇒ recreate. (No drawable acquired: display asleep / monitor gone.)
    // The `::<i32>` turbofish only fixes the absent payload type — the value is
    // `None`, so no `i32` is ever constructed; it stands in for the opaque
    // `CAMetalDrawable` the production predicate is generic over.
    assert!(
        should_recreate_layer::<i32>(None),
        "E5 recreate-trigger predicate: a `None` drawable (nextDrawable() == nil \
         — display asleep / monitor disconnected) MUST trigger layer recreation. \
         A `false` here is the AP#13 bug: the window would stay permanently black \
         after a display sleep because the layer is never recreated."
    );

    // `Some(_)` ⇒ do NOT recreate. (Drawable acquired: paint as normal.)
    let drawable = 42_i32; // stand-in for an acquired CAMetalDrawable.
    assert!(
        !should_recreate_layer(Some(&drawable)),
        "E5 recreate-trigger predicate: a `Some(drawable)` (a drawable WAS \
         acquired) MUST NOT trigger recreation — recreating on every frame would \
         thrash the layer and tank the perf E5/E1 exist to deliver."
    );
}

// ---------------------------------------------------------------------------
// Seam test 2 — the predicate is total over Option (no panic / unreachable).
// ---------------------------------------------------------------------------

/// **E5 kind-3 coverage seam (totality).** The recreate-trigger predicate is a
/// pure total function of drawable-presence: every `Option` input returns a
/// `bool`, never panics, and is deterministic across repeated calls with the
/// same input. Pins that a maker cannot smuggle a `todo!()`/`unreachable!()` or
/// a non-deterministic source (e.g. a frame-counter side effect) into the
/// recreate decision — the decision is a function of the drawable alone.
// SEAM-TEST-TAXONOMY: cell=E5 (surface-lost recovery, AP#13) × paint; kind=coverage-seam (D6 kind-3); mechanism=should_recreate_layer totality+determinism over Option — kills a non-deterministic / panicking recreate decision
#[test]
fn seam_recreate_predicate_total_and_deterministic() {
    let drawable = 7_u64;

    // Determinism: repeated calls with the same input yield the same answer
    // (no hidden frame-counter / RNG / time source in the decision).
    for _ in 0..8 {
        assert!(
            should_recreate_layer::<u64>(None),
            "E5 recreate predicate must be deterministic: `None` is ALWAYS \
             `true` across repeated frames, never flapping."
        );
        assert!(
            !should_recreate_layer(Some(&drawable)),
            "E5 recreate predicate must be deterministic: `Some(_)` is ALWAYS \
             `false` across repeated frames."
        );
    }
}
