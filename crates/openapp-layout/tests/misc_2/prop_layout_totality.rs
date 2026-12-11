//! AIRTIGHT campaign — FIX-6 PROPERTY + FUZZ SUITE (the headline win).
//!
//! `openapp-layout` shipped with ZERO proptest. This file is the high-iteration
//! adversarial fuzz suite that exercises the FIX-1..5 root fixes
//! (`crates/openapp-layout/src/{layout_ctx.rs,measure.rs,taffy_integration.rs,error.rs}`)
//! across millions of randomized inputs. Each property pins a REAL observable —
//! a returned `Size` / `Rect` coordinate (`.is_finite()` / `>= 0.0`), an exact
//! `taffy::*` enum value, an exact `Display` substring, a `catch_unwind` `Ok`
//! totality verdict — never a bool/return-value proxy (AP#15).
//!
//! WITNESS DOCTRINE (worklist FIX-6 fuzz_plan 1-9):
//!   * These properties are TEST-ONLY (no `src` change). They are the
//!     adversarial complement to the deterministic `harden_*` witnesses: the
//!     deterministic ones pin the named trigger values (`usize::MAX`, `65536`,
//!     depth-200k) and were RED-at-HEAD before FIX-1..5; THIS suite proves the
//!     SAME totality / finiteness contracts hold across the whole randomized
//!     input space, so a future regression that slips past the point witnesses
//!     (e.g. a new cast, a dropped clamp, a re-introduced `flex_shrink` blanket)
//!     is caught by a counterexample here. If ANY property fails it is a real
//!     bug FIX-1..5 missed — the property must NOT be weakened (worklist note).
//!   * AP#18 revert-replay: reverting any of the FIX-1..5 fixes re-REDs the
//!     matching property — e.g. reverting the grid cast clamp makes prop (1)
//!     panic on a near-`u16::MAX` span (catch_unwind `Err`); reverting the
//!     `available_from_max` `>= 0.0` guard makes prop (3)/(4) surface a
//!     negative width to the callback; reverting the FIX-5 logical-justify
//!     mapping makes prop (7) fail the `FlexStart`/`FlexEnd` equality.
//!
//! Coverage of the 9 fuzz_plan items:
//!   (1) GRID `child_at_span` over random `usize` quadruples × random
//!       `GridTrack` vectors (Px/Fr/Auto/MinMax, f32 extremes, BOUNDED nesting)
//!       × random gap → NO PANIC + finite parent `Size` + finite child rects.
//!   (2) flex `compute`/`compute_with_child_rects` over adversarial
//!       `BoxConstraints` (NaN/±Inf/-0.0/MAX/subnormal/max<min) + gap +
//!       `Vec<(BoxConstraints, flex_grow)>` → no panic, every parent/child
//!       `Rect` field finite & `>= 0`.
//!   (3) `measure_text` × adversarial f32 constraints × a callback returning an
//!       arbitrary f32 `Size` (NaN/±Inf/neg/MAX) → result always finite,
//!       non-negative, no panic.
//!   (4) recording-callback: every width the §6.2 seam hands the callback is
//!       `>= 0.0` and finite (never negative / NaN).
//!   (5) `leaf_style_from_constraints` boundary (driven through the public
//!       `child_flex_grow` builder): `flex_grow > 0.0` → grows; non-positive /
//!       NaN flex_grow → no growth; produced layout finite.
//!   (6) gap / padding extremes → finite, non-negative child origins.
//!   (7) `to_taffy_flex_direction` exhaustive 6-case product → exact variant
//!       (RowReverse iff Row && Rtl); driven through the public builder seam.
//!   (8) `LayoutError` `Display` with adversarial `String` payloads → no panic,
//!       payload appears literally.
//!   (9) BOUNDED-depth nested `MinMax` generator → no stack overflow, finite.
//!
//! Heat 3 / U5-1 c: arms (1), (2), (5), (6), (7) and (9) — and the
//! `+Inf`-min pin — drove the `FlexBuilder` / `GridBuilder` detached solve,
//! deleted with `Renderable::layout`; (3), (4) and (8) stay.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE
//! cargo test -p openapp-layout --test prop_layout_totality
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_layout::{measure_text, LayoutError};
use proptest::prelude::*;

// ─────────────────────────────────────────────────────────────────────
// Shared finite-assertion helpers (observables, not proxies)
// ─────────────────────────────────────────────────────────────────────

/// A laid-out `Size` must be finite and non-negative — the totality +
/// finiteness contract every infallible compute path upholds.
fn assert_size_finite_nonneg(s: Size, ctx: &str) {
    assert!(
        s.width.is_finite() && s.width >= 0.0,
        "{ctx}: size.width = {} (must be finite & >= 0)",
        s.width
    );
    assert!(
        s.height.is_finite() && s.height >= 0.0,
        "{ctx}: size.height = {} (must be finite & >= 0)",
        s.height
    );
}

// ─────────────────────────────────────────────────────────────────────
// f32 adversarial strategies
// ─────────────────────────────────────────────────────────────────────

/// Adversarial f32 generator: a mix of the named extremes (NaN / ±Inf /
/// ±0.0 / f32::MAX / subnormal) and a wide finite sweep. Used for every
/// constraint / gap / dimension field.
fn adv_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(f32::NAN),
        Just(f32::INFINITY),
        Just(f32::NEG_INFINITY),
        Just(0.0_f32),
        Just(-0.0_f32),
        Just(f32::MAX),
        Just(-f32::MAX),
        Just(f32::MIN_POSITIVE),
        Just(-f32::MIN_POSITIVE),
        (-1.0e9_f32..1.0e9_f32),
        any::<f32>(),
    ]
}

/// Adversarial `BoxConstraints`: each of the 4 fields is an `adv_f32`, so
/// `min`/`max` can be NaN/Inf/negative AND `max < min` is reachable.
fn adv_constraints() -> impl Strategy<Value = BoxConstraints> {
    (adv_f32(), adv_f32(), adv_f32(), adv_f32()).prop_map(|(min_w, min_h, max_w, max_h)| {
        BoxConstraints {
            min: Size {
                width: min_w,
                height: min_h,
            },
            max: Size {
                width: max_w,
                height: max_h,
            },
        }
    })
}

// ═════════════════════════════════════════════════════════════════════
// (3) measure_text finiteness under an adversarial callback (FIX-4)
// ═════════════════════════════════════════════════════════════════════

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    /// fuzz_plan (3): `measure_text` × adversarial f32-quad constraints × a
    /// callback returning an ARBITRARY f32 `Size` (NaN/±Inf/neg/MAX), with the
    /// returned width either echoing or ignoring the input width.
    ///
    /// OBSERVABLE: the result is ALWAYS finite & non-negative & the call never
    /// panics. FIX-4(2)'s output `finitize` + the infallible-path fallback
    /// finitizer are what hold this even when the untrusted callback returns
    /// `+Inf` / `NaN`. Reverting the output finitize leaks a non-finite Size.
    #[test]
    fn prop3_measure_text_always_finite(
        constraints in adv_constraints(),
        ret_w in adv_f32(),
        ret_h in adv_f32(),
        echo_input_width in any::<bool>(),
    ) {
        let outcome = std::panic::catch_unwind(move || {
            let cb: openapp_layout::TextMeasure = Box::new(move |input: openapp_widget::MeasureInput| { let w = input.width; let size = { {
                let width = if echo_input_width {
                    w.unwrap_or(ret_w)
                } else {
                    ret_w
                };
                Size { width, height: ret_h }
            } }; openapp_widget::Measured::new(size) });
            measure_text(constraints, cb)
        });
        let size = outcome.map_err(|_| ()).expect(
            "measure_text MUST NOT panic for any constraint / callback return \
             (FIX-4 width-input sanitize + output finitize)",
        );
        assert_size_finite_nonneg(size, "prop3 measure_text");
    }
}

// ═════════════════════════════════════════════════════════════════════
// (4) recording-callback: width handed to the callback is never neg / NaN
// ═════════════════════════════════════════════════════════════════════

proptest! {
    #![proptest_config(ProptestConfig { cases: 2048, ..ProptestConfig::default() })]

    /// fuzz_plan (4): a recording callback captures EVERY width the §6.2 measure
    /// seam hands it. The `TextMeasure` input contract is `Some(w) => w.is_finite()
    /// && w >= 0.0` — FIX-4(1)'s boundary guard + `available_from_max`'s `>= 0.0`
    /// routing enforce it.
    ///
    /// OBSERVABLE: every captured width is finite & `>= 0.0` (a `None` is
    /// always allowed — that is the max-content query). Reverting the
    /// `available_from_max` `>= 0.0` guard surfaces a `Definite(neg)` and the
    /// captured width goes negative → counterexample.
    #[test]
    fn prop4_callback_widths_never_negative_or_nan(
        constraints in adv_constraints(),
        ret_w in adv_f32(),
        ret_h in adv_f32(),
    ) {
        use std::cell::RefCell;
        use std::rc::Rc;

        let captured: Rc<RefCell<Vec<Option<f32>>>> = Rc::new(RefCell::new(Vec::new()));
        let cap2 = Rc::clone(&captured);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let cb: openapp_layout::TextMeasure = Box::new(move |input: openapp_widget::MeasureInput| { let w = input.width; let size = { {
                cap2.borrow_mut().push(w);
                Size { width: ret_w, height: ret_h }
            } }; openapp_widget::Measured::new(size) });
            measure_text(constraints, cb)
        }));
        // The drive itself must not panic.
        let _ = outcome.map_err(|_| ()).expect("measure_text drive must not panic");
        let widths = captured.borrow();
        for (i, w) in widths.iter().enumerate() {
            if let Some(w) = w {
                prop_assert!(
                    w.is_finite() && *w >= 0.0,
                    "callback width #{i} = {w} (TextMeasure contract: Some(w) => finite & >= 0)"
                );
            }
        }
    }
}

// ═════════════════════════════════════════════════════════════════════
// (8) LayoutError Display with adversarial payloads (error.rs)
// ═════════════════════════════════════════════════════════════════════

proptest! {
    #![proptest_config(ProptestConfig { cases: 4096, ..ProptestConfig::default() })]

    /// fuzz_plan (8): `LayoutError`'s hand-written `Display` over adversarial
    /// `String` payloads (empty / very long / newlines / unicode combining /
    /// format-spec-looking `{}` / `{{` / `{e:?}` / `{0}`).
    ///
    /// OBSERVABLE: `Display` NEVER panics AND the payload appears LITERALLY in
    /// the output (the `write!(f, "...: {msg}")` form must not consume / re-parse
    /// a format spec embedded in the payload). The exact per-variant prefix is
    /// also pinned. A regression to `write!(f, msg)` (payload AS the format
    /// string) would panic on a `{}` payload → counterexample.
    #[test]
    fn prop8_layout_error_display_literal_payload(
        payload in prop_oneof![
            Just(String::new()),
            Just("{}".to_string()),
            Just("{{".to_string()),
            Just("}}".to_string()),
            Just("{e:?}".to_string()),
            Just("{0}".to_string()),
            Just("\n\t\r".to_string()),
            Just("e\u{0301}\u{0327}".to_string()),  // combining marks
            Just("a".repeat(4096)),
            ".*",
        ],
        variant in 0usize..4,
    ) {
        let err = match variant {
            0 => LayoutError::Taffy(payload.clone()),
            1 => LayoutError::UnknownChild(payload.clone()),
            2 => LayoutError::LayoutEngine { message: payload.clone() },
            _ => LayoutError::ConstraintViolation(payload.clone()),
        };
        // Display must not panic for any payload.
        let rendered = std::panic::catch_unwind(|| format!("{err}"))
            .map_err(|_| ())
            .expect("LayoutError Display must not panic for any payload");
        // The payload appears LITERALLY (no format-spec consumption).
        prop_assert!(
            rendered.contains(&payload),
            "Display dropped/mangled the payload {payload:?} -> {rendered:?}"
        );
        // The documented per-variant prefix is present.
        let expected_prefix = match variant {
            0 => "taffy layout failed: ",
            1 => "unknown child widget: ",
            2 => "layout engine failed: ",
            _ => "layout constraint violated: ",
        };
        prop_assert!(
            rendered.starts_with(expected_prefix),
            "Display prefix wrong for variant {variant}: {rendered:?}"
        );
    }
}
