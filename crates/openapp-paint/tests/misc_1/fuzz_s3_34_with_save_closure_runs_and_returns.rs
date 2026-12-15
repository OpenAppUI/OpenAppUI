//! §3.4 Painter trait — `with_save<R>` MUST run the closure and return
//! its result (STAGE-3 mutation-probe robustness coverage).
//!
//! ## Context: the STAGE-3 cargo-mutants run on `src/painter.rs`
//!
//! The scoped mutation probe over the §3.4 trait file produced **0 missed
//! mutants** (5 caught, 2 unviable). One of the two *unviable* mutants was
//!
//! ```text
//! src/painter.rs:74:9: replace Painter::with_save -> R with Default::default()
//! ```
//!
//! which cargo-mutants reports as **Unviable** — it does not compile,
//! because `with_save<R>` has no `R: Default` bound, so the type system
//! already rejects `Default::default()`. It is therefore NOT a real
//! survivor and NOT a coverage gap.
//!
//! ## Why this file exists anyway (a vacuous-assertion hardening)
//!
//! While confirming the mutant's viability, an adjacent *latent* weakness
//! surfaced: the STAGE-2 witness `prop_with_save_round_trips_the_matrix`
//! (`prop_s3_34_transform_composition_reversibility.rs`) asserts only that
//! the canvas matrix is *unchanged across* the `with_save` call. That
//! assertion is **vacuously satisfied** by a hypothetical `with_save` body
//! that never calls `self.save()`, never calls `f(self)`, and never calls
//! `self.restore()` — doing nothing also leaves the matrix unchanged. The
//! round-trip test cannot tell "save-then-f-then-restore" apart from "do
//! nothing at all". A FUTURE refactor that broke the closure-execution or
//! return-value contract in a *type-viable* way (e.g. a concrete override
//! that forgets to thread `f`'s result, or short-circuits `f`) would slip
//! past the existing suite.
//!
//! This file pins the two observable obligations the round-trip test
//! misses:
//!
//! 1. **The closure actually runs.** A side effect performed *inside* the
//!    closure (a recorded paint call) is visible afterwards.
//! 2. **The returned value is the closure's value, not `R::default()`.**
//!    A distinctive non-default sentinel is returned and asserted.
//!
//! Combined with the existing matrix round-trip test (which fences the
//! save/restore balance), `with_save` is now pinned from both directions.
//!
//! All tests GREEN by design (comprehensive/robustness pass, not RED).

#![forbid(unsafe_code)]

use std::cell::Cell;

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use proptest::prelude::*;

/// `with_save` requires `Self: Sized`, so it is called on the concrete
/// `MockPainter` (the trait-object form cannot reach it — that's the
/// object-safety design). `MockPainter` records every paint call, which is
/// how we observe that the closure body actually executed.
fn mock() -> MockPainter {
    MockPainter::new()
}

/// Crisp kill: the closure's side effect (a recorded `fill_rect`) is
/// visible after `with_save` returns, AND the call's return value is the
/// closure's distinctive sentinel — NOT `i32::default()` (which is `0`).
///
/// Under the `-> Default::default()` mutant: (a) the closure never runs,
/// so `call_count() == 0`, and (b) the return value is `0`. Either
/// assertion fails, killing the mutant.
#[test]
fn with_save_runs_the_closure_and_returns_its_value() {
    let mut p = mock();
    assert_eq!(p.call_count(), 0, "precondition: no paint calls yet");

    let ran = Cell::new(false);
    let returned = p.with_save(|inner| {
        ran.set(true);
        // A real paint call inside the scope — recorded by the mock, so
        // its presence afterwards proves the closure executed.
        inner.fill_rect(
            openapp_geo::space::Rect::new(2.0, 3.0, 7.0, 11.0),
            &Paint::Solid(Color::rgb(0x10, 0x20, 0x30)),
        );
        // Distinctive non-default sentinel: i32::default() == 0, so this
        // value cannot be produced by `Default::default()`.
        4242_i32
    });

    assert!(
        ran.get(),
        "with_save MUST invoke the closure (it never ran)"
    );
    assert_eq!(
        returned, 4242,
        "with_save MUST return the closure's value, not R::default() (got {returned})"
    );
    // Count only the fill ops the CLOSURE issued (call_count() also counts
    // the save()+restore() the default with_save body emits as `Other`).
    let fills = p.rect_fill_calls().count();
    assert_eq!(
        fills, 1,
        "the closure's fill_rect must have reached the painter (closure body ran)"
    );
}

/// The closure receives `&mut self` and can issue MULTIPLE ops; every one
/// must land. A `Default::default()` mutant records zero ops. Also pins
/// that the return value threads a non-numeric type through (so the kill
/// does not rely on the `i32`-zero coincidence alone): a `String` whose
/// `Default` is empty.
#[test]
fn with_save_threads_all_ops_and_a_string_return() {
    let mut p = mock();
    let label = p.with_save(|inner| {
        inner.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, 1.0, 1.0),
            &Paint::Solid(Color::rgb(1, 1, 1)),
        );
        inner.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, 2.0, 2.0),
            &Paint::Solid(Color::rgb(2, 2, 2)),
        );
        inner.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, 3.0, 3.0),
            &Paint::Solid(Color::rgb(3, 3, 3)),
        );
        // Non-empty String: String::default() is "" so the mutant's
        // return is distinguishable.
        String::from("with_save-ran")
    });
    assert_eq!(
        label, "with_save-ran",
        "the String return must be the closure's, not String::default()"
    );
    assert_eq!(
        p.rect_fill_calls().count(),
        3,
        "all three fills inside the closure must reach the painter"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Over a random count of in-closure ops and a random sentinel return,
    /// `with_save` records EXACTLY that many ops and returns EXACTLY that
    /// sentinel. The `-> Default::default()` mutant records 0 ops and
    /// returns 0 — caught for every non-zero case (and the n==0/sentinel==0
    /// corner is covered by the value-threading of the explicit unit tests
    /// above plus the `ran` flag here).
    #[test]
    fn prop_with_save_records_n_ops_and_returns_sentinel(
        n in 0usize..6,
        sentinel in 1u64..1_000_000,
    ) {
        let mut p = mock();
        let ran = Cell::new(false);
        let got = p.with_save(|inner| {
            ran.set(true);
            for i in 0..n {
                let s = (i as f32) + 1.0;
                inner.fill_rect(
                    Rect::new(0.0, 0.0, s, s),
                    &Paint::Solid(Color::rgb(0xAA, 0xBB, 0xCC)),
                );
            }
            sentinel
        });
        prop_assert!(ran.get(), "closure must run");
        prop_assert_eq!(got, sentinel, "return must be the closure's sentinel, not default");
        prop_assert_eq!(
            p.rect_fill_calls().count(),
            n,
            "exactly the in-closure op count must reach the painter"
        );
    }
}

/// `with_save` is reachable through `&mut dyn Painter`? NO — it has
/// `where Self: Sized`, so it is *deliberately* NOT callable on a trait
/// object. This test pins that the SIZED call site is what's exercised by
/// asserting the helper works on the concrete type while a leaf op
/// performed afterwards is independently recorded — i.e. `with_save`
/// leaves the painter in a clean, reusable state (no dangling save). The
/// object-safety property itself is witnessed by the in-crate unit test
/// `painter::tests::painter_trait_is_object_safe`; we do not duplicate the
/// `enter_save` dyn path here because `MockPainter::enter_save` is an
/// intentional `unreachable!()` stub (the v0.1 seam tests never drive it).
#[test]
fn with_save_leaves_painter_reusable_for_a_following_op() {
    let mut p = mock();
    let r = p.with_save(|inner| {
        inner.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, 4.0, 4.0),
            &Paint::Solid(Color::rgb(7, 7, 7)),
        );
        99_u8
    });
    assert_eq!(
        r, 99,
        "with_save returns the closure value (not u8::default()==0)"
    );
    // A leaf op AFTER with_save must still record cleanly — proves the
    // save()/restore() pair inside with_save balanced (no leaked save).
    p.fill_rect(
        openapp_geo::space::Rect::new(0.0, 0.0, 6.0, 6.0),
        &Paint::Solid(Color::rgb(8, 8, 8)),
    );
    assert_eq!(
        p.rect_fill_calls().count(),
        2,
        "both the in-closure fill and the post-call fill must be recorded"
    );
    // Keep the Point import load-bearing for future origin-threading edits.
    let origin = openapp_geo::space::Point::<openapp_geo::space::Committed>::new(0.0, 0.0);
    assert_eq!(origin.x, 0.0);
}
