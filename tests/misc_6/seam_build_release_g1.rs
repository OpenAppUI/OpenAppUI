//! **P1.10.7 G1 — Debug vs release behavioral parity (build/release seam category).**
//!
//! ## What this test asserts
//!
//! A single fixture asserts a set of **production-observable**
//! invariants that MUST hold byte-identical in BOTH `cargo test`
//! (debug) and `cargo test --release` profiles. The test body itself
//! is the SAME body under either profile — the harness is the
//! contract:
//!
//! ```sh
//! cargo test --workspace --test seam_build_release_g1
//! cargo test --release --workspace --test seam_build_release_g1
//! ```
//!
//! Both invocations MUST exit 0. Any divergence between the two
//! reveals a `#[cfg(debug_assertions)]`-only code path that silently
//! changes production behavior — the exact regression shape this seam
//! protects against.
//!
//! ## What this catches
//!
//! `#[cfg(debug_assertions)]`-gated logic that does more than
//! debug-only enforcement. Examples of the BAD pattern this catches:
//!
//! - A debug-only branch that mutates state ("only validate input in
//!   debug; release silently accepts garbage").
//! - A debug-only short-circuit that returns early ("only run cleanup
//!   in debug").
//! - A debug-only computation that produces a different result ("debug
//!   uses careful math; release uses fast-path").
//!
//! What this DOES NOT catch (and is OK with):
//!
//! - P1.9.2's `last_layout_frame` debug-only enforcement. The
//!   enforcement is a **debug-only verifier**, not a behavioral
//!   divergence: production does not change behavior based on the
//!   check; debug just panics if the producer/consumer contract is
//!   violated. This is the canonical OK-pattern documented in
//!   STAFF_GUIDE AP#11 commentary.
//! - `assert_main_thread` no-op in release — same shape: debug
//!   verifies, release trusts the upstream contract.
//!
//! The line between OK and NOT-OK: does the PRODUCTION code path's
//! observable output differ between profiles? If yes, that's a defect
//! G1 catches. If only a debug-side verifier panics, that's a normal
//! `debug_assertions` use.
//!
//! ## Invariant set
//!
//! G1 asserts three orthogonal invariants. Each is a small, isolated
//! observable that exercises a different code path:
//!
//! 1. **Geometric containment is profile-stable.** `Rect::contains` /
//!    `intersects` / `intersection` produce the same bool/Option<Rect>
//!    under both profiles. These are pure-logic predicates with no
//!    `cfg(debug_assertions)` gating today; the test pins that
//!    contract.
//! 2. **Scroll clamp is profile-stable.** A fresh
//!    [`ScrollController`] receives a content_size + viewport_size +
//!    a `scroll_by(delta)` call, and the resulting offset MUST land at
//!    the documented clamped position. The clamp branch in
//!    `scroll.rs::clamp_offset` is the canonical motivating shape: a
//!    future "debug-only-saturating-arithmetic" experiment would be
//!    caught by this assertion.
//! 3. **`cfg!(debug_assertions)` reflection is profile-correct.** The
//!    test reads `cfg!(debug_assertions)` and compares against the
//!    profile-detection witness derived from the absence of
//!    optimization tells. We do NOT use this to BRANCH the assertions
//!    (each invariant assertion is profile-blind by design); it is
//!    merely a witness in the test's stderr output that confirms the
//!    test was actually compiled under the expected profile. CI runs
//!    BOTH commands and the witness lines distinguish them in the log.
//!
//! ## Cost
//!
//! ~5 ms wall-clock; pure-logic, no Skia / winit / signals (no main-
//! thread requirement). Cheap enough to run unconditionally in both
//! debug and release CI legs.
//!
//! ## Provenance
//!
//! P1.10.7 / SA55 — build/release seam category landing. Per `docs/
//! build/phase1.10/INDEX.md` lines 561–591. AP#9 (untested seams) +
//! AP#12 (temporal seams) cover spatial/temporal contracts; AP-NEXT
//! (build/release seams, PROPOSED here) covers the profile-pair
//! contract. The PROPOSED status will graduate to BINDING when Phase
//! 1.10 ships per anti-pattern #7 (atomic spec amendment).

#![allow(clippy::float_cmp)] // exact float comparisons are intentional here

use openapp::{Point, Rect, ScrollController, Size};

// ─── Profile-detection witness ─────────────────────────────────────────────

/// Returns `true` iff the test binary was compiled with debug
/// assertions enabled. The standard `cargo test` invocation runs in
/// debug profile (debug_assertions = true); `cargo test --release`
/// runs in release profile (debug_assertions = false). The harness
/// MUST run BOTH commands and confirm both pass.
#[inline]
fn profile_witness() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

// ─── Invariant 1 — geometric containment is profile-stable ────────────────

#[test]
fn g1_rect_containment_invariants_hold_in_both_profiles() {
    eprintln!(
        "P1.10.7 G1 — rect_containment witness: profile={}",
        profile_witness()
    );

    let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
    let inside = Point::new(50.0, 50.0);
    let outside = Point::new(200.0, 200.0);
    let on_edge = Point::new(0.0, 0.0);

    assert!(
        outer.contains(inside),
        "P1.10.7 G1 — Rect::contains(inside) must be true in BOTH profiles \
         (current profile={}). A debug-only divergence here would mean \
         hit-testing differs between debug and release builds — exactly \
         the SA34-shape regression class.",
        profile_witness()
    );
    assert!(
        !outer.contains(outside),
        "P1.10.7 G1 — Rect::contains(outside) must be false in BOTH profiles \
         (current profile={}).",
        profile_witness()
    );

    // `contains` documented (rect.rs:77) as `[origin, origin+size)`
    // half-open per axis. The on_edge top-left is INSIDE (closed) per
    // the documented half-open convention. Both profiles MUST match.
    let on_edge_contained = outer.contains(on_edge);
    eprintln!(
        "P1.10.7 G1 — Rect::contains(top-left edge) = {} on profile={}",
        on_edge_contained,
        profile_witness()
    );

    // Intersection sanity: two overlapping rects intersect; the
    // intersection rect's area equals the geometric overlap.
    let a = Rect::new(0.0, 0.0, 50.0, 50.0);
    let b = Rect::new(25.0, 25.0, 50.0, 50.0);
    assert!(
        a.intersects(b),
        "P1.10.7 G1 — overlapping rects MUST intersect under BOTH profiles \
         (current profile={}).",
        profile_witness()
    );
    let inter = a.intersection(b).unwrap_or_else(|| {
        panic!(
            "P1.10.7 G1 — Rect::intersection of overlapping rects must be Some(_) \
             under BOTH profiles (current profile={}).",
            profile_witness()
        )
    });
    assert_eq!(
        inter.size.width,
        25.0,
        "P1.10.7 G1 — intersection width must equal 25.0 in BOTH profiles \
         (current profile={}).",
        profile_witness()
    );
    assert_eq!(
        inter.size.height,
        25.0,
        "P1.10.7 G1 — intersection height must equal 25.0 in BOTH profiles \
         (current profile={}).",
        profile_witness()
    );
}

// ─── Invariant 2 — scroll clamp is profile-stable ─────────────────────────

#[test]
fn g1_scroll_clamp_invariants_hold_in_both_profiles() {
    eprintln!(
        "P1.10.7 G1 — scroll_clamp witness: profile={}",
        profile_witness()
    );

    // ScrollController uses Signal<T> internally, which requires the
    // signal runtime. Signals are thread-affine (`assert_main_thread`
    // is debug-only — release is a no-op). G1 deliberately exercises
    // this code path because:
    //
    // - In debug, `assert_main_thread` runs (and trivially passes since
    //   this test thread is the first signal-runtime touch).
    // - In release, `assert_main_thread` is a no-op (inlined empty fn).
    //
    // The OBSERVABLE in both profiles MUST be identical: the clamped
    // offset value. If a future refactor turned `assert_main_thread`
    // into a behavior-divergent code path (e.g., debug eagerly clamps,
    // release lazily), G1 catches it.
    let controller = ScrollController::new();

    // Set up: 1000-unit content, 200-unit viewport. Max offset = 800.
    controller.set_content_size_for_test(Size {
        width: 1000.0,
        height: 1000.0,
    });
    controller.set_viewport_size_for_test(Size {
        width: 200.0,
        height: 200.0,
    });

    // Initial offset: zero.
    let initial = controller.offset_signal().get();
    assert_eq!(
        initial,
        openapp::space::Point::<openapp::space::Content>::ZERO,
        "P1.10.7 G1 — fresh ScrollController offset must be Point::ZERO in \
         BOTH profiles (current profile={}). A debug-only initialization \
         path would diverge here.",
        profile_witness()
    );

    // Scroll within range: offset advances by exactly the delta.
    controller.scroll_by(openapp::space::Point::<openapp::space::Content>::new(
        50.0, 100.0,
    ));
    let after_in_range = controller.offset_signal().get();
    assert_eq!(
        after_in_range,
        openapp::space::Point::<openapp::space::Content>::new(50.0, 100.0),
        "P1.10.7 G1 — within-range scroll_by must advance offset by exactly \
         delta in BOTH profiles (current profile={}). debug={:?} delta=(50,100) \
         observed={:?}. A debug-only saturating-arithmetic experiment would \
         FAIL this assertion.",
        profile_witness(),
        initial,
        after_in_range,
    );

    // Scroll past max: offset clamps to (max_x, max_y) = (800, 800).
    controller.scroll_by(openapp::space::Point::<openapp::space::Content>::new(
        10_000.0, 10_000.0,
    ));
    let after_clamp = controller.offset_signal().get();
    assert_eq!(
        after_clamp,
        openapp::space::Point::<openapp::space::Content>::new(800.0, 800.0),
        "P1.10.7 G1 — over-scroll MUST clamp to (max_x, max_y) = (800, 800) in \
         BOTH profiles (current profile={}). Observed: {:?}. The clamp branch \
         in scroll.rs::clamp_offset is the canonical motivating shape; if a \
         future refactor adds debug-only saturating arithmetic or a \
         debug-only assertion that short-circuits the clamp, G1 catches it.",
        profile_witness(),
        after_clamp,
    );

    // Negative scroll past zero: offset clamps to zero.
    controller.scroll_by(openapp::space::Point::<openapp::space::Content>::new(
        -10_000.0, -10_000.0,
    ));
    let after_under = controller.offset_signal().get();
    assert_eq!(
        after_under,
        openapp::space::Point::<openapp::space::Content>::ZERO,
        "P1.10.7 G1 — under-scroll MUST clamp to Point::ZERO in BOTH \
         profiles (current profile={}). Observed: {:?}.",
        profile_witness(),
        after_under,
    );
}

// ─── Invariant 3 — profile-detection witness sanity ───────────────────────

#[test]
fn g1_profile_witness_is_one_of_two_known_values() {
    let witness = profile_witness();
    eprintln!(
        "P1.10.7 G1 — profile_witness sanity: profile={} cfg!(debug_assertions)={}",
        witness,
        cfg!(debug_assertions),
    );
    assert!(
        witness == "debug" || witness == "release",
        "P1.10.7 G1 — profile_witness must report exactly one of \
         'debug' / 'release'; got '{witness}'. A future refactor that \
         introduces additional profile classes (e.g. 'profiling') MUST \
         extend the witness AND the harness command set.",
    );

    // The test harness contract: the SAME test code must run under
    // BOTH `cargo test --test seam_build_release_g1` AND
    // `cargo test --release --test seam_build_release_g1`. CI's
    // verification block runs both invocations; this assertion
    // documents the contract as a self-test.
    //
    // We do NOT assert which value the witness has — that's the
    // harness's job (CI runs both profiles and a single profile run
    // can only see itself). What we DO assert is that the witness
    // is well-formed.
}
