//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.6 A1
//! (Dimension From-impls + re-exports; see
//! `docs/build/phase6.6/INDEX.md`, Stream A — sizing, card A1).
//!
//! # What this pins (the band-aid-immune observable)
//!
//! Stream A-sizing's ergonomic entry point is `Dimension`-from-a-bare-number:
//! a caller writes `.width(200.0)` / `.height(50)` and the builder accepts it
//! through `impl Into<Dimension>`, which is satisfied by the two `From`
//! conversions this card lands:
//!
//!   - `impl From<f32> for Dimension` — `200.0_f32 -> Dimension::Px(200.0)`
//!   - `impl From<i32> for Dimension` — `50_i32   -> Dimension::Px(50.0)`
//!
//! The observable is the REAL produced enum value, not a return-value proxy,
//! trace, or `NextWake`: the behavioral arm runs the genuine `Dimension::from`
//! conversion and asserts byte-equality against the spec'd `Dimension::Px(_)`
//! via the crate's existing value-`PartialEq` on `Dimension`. Bare numbers map
//! to **pixels** (the documented footgun cut — `Dimension::Percent` is the
//! explicit-fraction path), so `From<f32>`/`From<i32>` BOTH route to the `Px`
//! variant, never `Percent` or `Auto`.
//!
//! This file carries TWO arms — the standard "behavioral acceptance gate +
//! runnable-RED source-presence twin" pairing the WORKFLOW_PLANNING_GUIDE
//! prescribes for a NEW/greenfield public API:
//!
//!   1. `from_impls_present_in_source` (LIVE, runs today) — the AP#15
//!      source-presence twin. A behavioral test that references
//!      `Dimension::from(200.0_f32)` would NOT COMPILE at HEAD (the `From`
//!      impls are absent), which is an INVALID "RED" (a compile error, not a
//!      right-reason assertion failure). So the live gate reads the crate's
//!      OWN source text for `crates/openapp-style/src/dimension.rs` and
//!      asserts the FULL spec'd `impl From<f32> for Dimension { ... fn from`
//!      and `impl From<i32> for Dimension { ... fn from` signatures are
//!      present (comment-stripped). RED NOW because both are absent; greens
//!      the instant A1 lands the impls in that file.
//!
//!   2. `from_value_produces_px` (the BEHAVIORAL ACCEPTANCE GATE) — drives the
//!      real `Dimension::from` production path and asserts
//!      `Dimension::from(200.0_f32) == Dimension::Px(200.0)` and
//!      `Dimension::from(50_i32) == Dimension::Px(50.0)`. It CANNOT COMPILE
//!      until A1 lands the `From` impls, so it is gated `#[cfg(any())]`
//!      (always-false, so the whole FILE still compiles today and the
//!      source-presence twin can run RED). >>> A1's maker flips the ONE token
//!      `#[cfg(any())]` -> `#[cfg(test)]` as the final step of landing the
//!      impls; that turns this arm into the live behavioral acceptance gate.
//!      Do NOT delete the gated arm and do NOT leave it `#[cfg(any())]` after
//!      A1 — flipping it on is part of the card's definition-of-done.
//!
//! # Why it is RED today (the gap)
//!
//! `crates/openapp-style/src/dimension.rs` (variants `Px`/`Percent`/`Auto` at
//! :11) has ZERO `impl From<..> for Dimension` blocks (verified at HEAD: a
//! `grep -n "impl From" crates/openapp-style/src/dimension.rs` returns
//! nothing). The source-presence twin therefore fails its
//! `From<f32>`/`From<i32>` presence assertions.
//!
//! # How it greens (production mechanism)
//!
//! Card A1 adds to `crates/openapp-style/src/dimension.rs`:
//!     impl From<f32> for Dimension { fn from(v: f32) -> Self { Self::Px(v) } }
//!     impl From<i32> for Dimension { fn from(v: i32) -> Self { Self::Px(v as f32) } }
//! and re-exports `Dimension` through `openapp-widget` / the widgets prelude /
//! the umbrella `openapp` crate (INDEX Stream A, "Dimension ergonomics"). The
//! source-presence twin greens on the two impls landing in `dimension.rs`; the
//! behavioral gate greens once its `#[cfg(any())]` is flipped to `#[cfg(test)]`
//! AND the impls compile.
//!
//! # AP#18 revert-replay
//!
//! After A1 lands: deleting the `impl From<f32> for Dimension` block re-REDs
//! the source-presence `From<f32>` assertion AND fails compilation of the
//! behavioral `Dimension::from(200.0_f32)` line; deleting the `From<i32>`
//! block re-REDs the `From<i32>` assertion AND the `Dimension::from(50_i32)`
//! line. Each impl is independently load-bearing — both are absent pre-A1.
//!
//! # DO NOT delete / DO NOT #[ignore] this test
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point"): this is a committed, un-`#[ignore]`'d acceptance gate. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions.
//! The live source-presence twin flips GREEN ONLY when the real `From<f32>` +
//! `From<i32>` impls land in `dimension.rs`; the behavioral gate flips GREEN
//! ONLY when those impls land AND its `#[cfg(any())]` is flipped to
//! `#[cfg(test)]` by the A1 maker (see arm 2's note above).
//!
//! # Registry
//!
//! Tracked in `docs/build/phase6.6/INDEX.md` (Stream A — sizing, card A1).

// Heat 3 / U5-4: `strip_line_comment` (a per-line `//` cutter) is retired — the
// guard reads the one lexer's comment-blanked view (`openapp_test_source::walk`), so a doc
// example cannot false-green it.

/// Collapse all ASCII whitespace runs to a single space so the presence
/// assertions are insensitive to the exact formatting `dimension.rs` uses for
/// the impl headers.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// LIVE source-presence twin (runnable RED today).
///
/// Reads the crate's own `src/dimension.rs` and asserts the FULL spec'd
/// `impl From<f32> for Dimension` and `impl From<i32> for Dimension`
/// signatures (comment-stripped) are present. RED today because NEITHER impl
/// exists; greens when A1 lands them.
#[test]
fn from_impls_present_in_source() {
    // Resolve `src/dimension.rs` relative to THIS crate's manifest dir so the
    // guard reads the production source regardless of the cwd the test binary
    // is launched from.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/dimension.rs");
    let source =
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("could not read {path}: {e}"));

    // Blank comments (the one lexer) so a documented example inside a doc
    // comment cannot satisfy the presence check.
    let lexed = openapp_test_source::walk::lex(&source).expect("source-presence input must lex");
    let normalized = normalize_ws(lexed.without_comments());

    assert!(
        normalized.contains("impl From < f32 > for Dimension")
            || normalized.contains("impl From<f32> for Dimension"),
        "phase6.6 A1 GAP: `impl From<f32> for Dimension` is absent from \
         crates/openapp-style/src/dimension.rs. A bare-`f32` width/height \
         (`.width(200.0)`) must construct `Dimension::Px(200.0)` via this \
         `From` impl. RED until A1 lands it."
    );

    assert!(
        normalized.contains("impl From < i32 > for Dimension")
            || normalized.contains("impl From<i32> for Dimension"),
        "phase6.6 A1 GAP: `impl From<i32> for Dimension` is absent from \
         crates/openapp-style/src/dimension.rs. A bare-`i32` width/height \
         (`.height(50)`) must construct `Dimension::Px(50.0)` via this `From` \
         impl. RED until A1 lands it."
    );
}

/// BEHAVIORAL ACCEPTANCE GATE — gated OFF (`#[cfg(any())]`) until A1 lands the
/// `From` impls, at which point the A1 maker flips this ONE token to
/// `#[cfg(test)]` (see the file banner, arm 2). It drives the REAL
/// `Dimension::from` production path and asserts the produced enum value:
/// bare numbers map to `Px` (pixels), never `Percent`/`Auto`.
///
/// This arm CANNOT compile pre-A1 (no `From<f32>`/`From<i32>` impl exists);
/// the `#[cfg(any())]` gate keeps the FILE compiling so the live
/// source-presence twin above can run RED today.
#[cfg(test)]
#[test]
fn from_value_produces_px() {
    use openapp_style::Dimension;

    // `f32` bare value -> `Px`, value preserved exactly.
    assert_eq!(Dimension::from(200.0_f32), Dimension::Px(200.0));

    // `i32` bare value -> `Px`, widened to the stored `f32`.
    assert_eq!(Dimension::from(50_i32), Dimension::Px(50.0));

    // Band-aid-immunity: bare numbers are PIXELS, not fractions. A band-aid
    // that routed `From` to `Percent` (or left it `Auto`) would still pass the
    // `Px` equalities above only if it also produced `Px` — these negative
    // assertions pin the variant explicitly.
    assert_ne!(Dimension::from(200.0_f32), Dimension::Percent(200.0));
    assert_ne!(Dimension::from(50_i32), Dimension::Auto);
}
