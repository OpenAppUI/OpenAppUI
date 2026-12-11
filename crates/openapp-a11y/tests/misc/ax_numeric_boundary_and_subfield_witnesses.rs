//! **P4.9.3 / ax-num-5 — numeric setter boundary + sub-field witnesses.**
//!
//! Additive translator-unit witnesses over the numeric setter block in
//! [`openapp_a11y::ax_node_to_accesskit`] (`lib.rs:454-467`). The block is
//! four independent `if let Some(_)` arms, one per [`openapp_a11y::AxNumeric`]
//! sub-field, each forwarding the carried `f64` *verbatim* onto the matching
//! accesskit setter (`set_numeric_value` / `set_min_numeric_value` /
//! `set_max_numeric_value` / `set_numeric_value_step`). The existing
//! `ax_translation_checked_numeric_live.rs` pins the happy-path (all four
//! present) + two presence/absence cases; THIS file pins the *boundary*
//! behaviour those don't reach: a `Some` carrier whose sub-fields are all
//! `None`, non-finite pass-through (±∞, NaN), and an inverted (min > max)
//! range that the translator forwards without validation.
//!
//! Every assertion reads a real `accesskit::Node` numeric getter
//! (`numeric_value()` / `min_numeric_value()` / `max_numeric_value()` /
//! `numeric_value_step()`) — never a source grep, never an `AxNumeric`
//! `PartialEq` (NaN != NaN would make `==` lie for the non-finite cases;
//! we assert via `is_infinite()` / `is_sign_negative()` / `is_nan()`
//! predicates on the unwrapped getter result instead). TEST DOCTRINE (3).
//!
//! # What this file pins (the load-bearing arms)
//!
//! - **B-bound-1 — all-None carrier ≢ no-carrier.** `numeric ==
//!   Some(AxNumeric { value: None, min: None, max: None, step: None })`
//!   emits NOTHING: each inner `if let Some(_)` is false, so all four
//!   getters stay `None`. This is a *distinct shape* from `numeric ==
//!   None` (which short-circuits the outer `if let Some(n)`) yet produces
//!   the same observable node — the witness proves the inner gates, not
//!   the outer one, are doing the suppression.
//! - **B-bound-2 — non-finite verbatim pass-through.** `value:
//!   Some(NEG_INFINITY)`, `max: Some(INFINITY)`, `step: Some(NAN)` survive
//!   the translator unmodified (no clamp, no finite-check, no `0.0`
//!   substitution); `min: Some(-10.0)` confirms a finite negative also
//!   forwards verbatim.
//! - **B-bound-3 — inverted range forwarded.** `min: Some(1.0), max:
//!   Some(0.0)` round-trips as `min_numeric_value() == Some(1.0)` &&
//!   `max_numeric_value() == Some(0.0)`: the translator is a pure
//!   forwarder and does NOT reorder / validate / drop an inverted range.
//!
//! # AP#15 RED-on-disk / AP#18 revert-replay (load-bearing MUTATION ARMS)
//!
//! These land GREEN against the CURRENT (correct) translator — they are
//! additive witnesses over existing-correct code (zero production logic
//! changes in this pass). The lib.rs reverts that turn them RED:
//!
//! - **all-None carrier** (`some_carrier_all_none_subfields_emits_nothing`):
//!   change `lib.rs:455` `if let Some(v) = n.value { ak.set_numeric_value(v); }`
//!   to `let v = n.value.unwrap_or(0.0); ak.set_numeric_value(v);` — the
//!   all-None carrier would then emit `numeric_value() == Some(0.0)` → RED.
//! - **NEG_INFINITY pass-through** (`numeric_value_neg_infinity_passes_through`):
//!   clamping the setter to `ak.set_numeric_value(v.max(0.0))` rewrites
//!   `-∞` to `0.0` → `is_sign_negative()` fails → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use accesskit::Role;
use common::neutral_node;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::{AxNumeric, AxRole, AxState};

/// Hand-build a Slider node carrying exactly the given numeric range,
/// everything else neutral. Starts from the shared oracle's
/// [`common::neutral_node`] so the role/name/value baseline matches every
/// other witness file, then overlays the numeric carrier under test.
fn slider_with_numeric(numeric: AxNumeric) -> openapp_a11y::AccessibilityNode {
    let mut node = neutral_node(AxRole::Slider);
    node.state = AxState::default().with_numeric(Some(numeric));
    node
}

// ── B-bound-1 — all-None carrier emits nothing (≢ no-carrier) ──

// SEAM-TEST-TAXONOMY: cell=ax-num-5×boundary; kind=ship-gate; mechanism=ax_node_to_accesskit with numeric == Some(AxNumeric { all None }) — a Some carrier whose four sub-fields are all None hits the outer `if let Some(n)` (true) but EACH inner `if let Some(_)` is false, so set_numeric_value/min/max/step are never called and all four getters stay None (distinct carrier-shape from numeric == None, same observable node); load-bearing mutation = `lib.rs:455` `let v = n.value.unwrap_or(0.0); ak.set_numeric_value(v)` makes numeric_value() == Some(0.0) → RED
#[test]
fn some_carrier_all_none_subfields_emits_nothing() {
    let node = slider_with_numeric(AxNumeric::default());
    let n = ax_node_to_accesskit(&node);

    // The carrier is present (outer `if let Some(n)` is TRUE) but every
    // inner sub-field gate is false → no numeric property is emitted. This
    // is the inner-gate witness: a Some carrier with empty sub-fields is
    // observably identical to no carrier at all.
    assert_eq!(
        n.numeric_value(),
        None,
        "ax-num-5 boundary: a Some(AxNumeric) carrier with value == None \
         must NOT emit a numeric value — the inner `if let Some(v)` gate \
         suppresses it. `unwrap_or(0.0)` (lib.rs:455) re-REDs this with \
         Some(0.0)."
    );
    assert_eq!(
        n.min_numeric_value(),
        None,
        "ax-num-5 boundary: min == None must not emit a min property even \
         when the carrier is present."
    );
    assert_eq!(
        n.max_numeric_value(),
        None,
        "ax-num-5 boundary: max == None must not emit a max property even \
         when the carrier is present."
    );
    assert_eq!(
        n.numeric_value_step(),
        None,
        "ax-num-5 boundary: step == None must not emit a step property even \
         when the carrier is present."
    );

    // The role still maps (the carrier shape does not disturb the role arm).
    assert_eq!(n.role(), Role::Slider);
}

// ── B-bound-2 — non-finite / extreme pass-through (verbatim, no clamp) ──

// SEAM-TEST-TAXONOMY: cell=ax-num-5×boundary; kind=ship-gate; mechanism=ax_node_to_accesskit forwards value: Some(f64::NEG_INFINITY) VERBATIM onto set_numeric_value (no clamp/finite-check/0.0-substitution); asserted via is_infinite() && is_sign_negative() on the unwrapped getter, NEVER AxNumeric PartialEq (NaN!=NaN would poison ==); load-bearing mutation = clamping the setter to set_numeric_value(v.max(0.0)) rewrites -∞→0.0 → is_sign_negative() fails → RED
#[test]
fn numeric_value_neg_infinity_passes_through() {
    let node = slider_with_numeric(
        AxNumeric::default()
            .with_value(Some(f64::NEG_INFINITY))
            .with_min(Some(-10.0)),
    );
    let n = ax_node_to_accesskit(&node);

    let v = n
        .numeric_value()
        .expect("ax-num-5 boundary: value: Some(NEG_INFINITY) must be emitted (Some)");
    assert!(
        v.is_infinite() && v.is_sign_negative(),
        "ax-num-5 boundary: f64::NEG_INFINITY must pass through the \
         translator VERBATIM — got {v}. A clamp like set_numeric_value(v.max(0.0)) \
         (rewriting -∞ to 0.0) re-REDs this."
    );

    // The finite negative min coexists, forwarded verbatim (a plain `==`
    // is safe here because -10.0 is finite).
    assert_eq!(
        n.min_numeric_value(),
        Some(-10.0),
        "ax-num-5 boundary: a finite negative min (-10.0) forwards verbatim."
    );
    // The absent sub-fields stay absent.
    assert_eq!(n.max_numeric_value(), None);
    assert_eq!(n.numeric_value_step(), None);
}

// SEAM-TEST-TAXONOMY: cell=ax-num-5×boundary; kind=diagnostic; mechanism=ax_node_to_accesskit forwards max: Some(f64::INFINITY) VERBATIM onto set_max_numeric_value; asserted via is_infinite() && is_sign_positive() on the unwrapped getter (NOT PartialEq); reverting the max arm (lib.rs:461-463) or a finite-clamp on it re-REDs this
#[test]
fn max_numeric_value_pos_infinity_passes_through() {
    let node = slider_with_numeric(AxNumeric::default().with_max(Some(f64::INFINITY)));
    let n = ax_node_to_accesskit(&node);

    let m = n
        .max_numeric_value()
        .expect("ax-num-5 boundary: max: Some(INFINITY) must be emitted (Some)");
    assert!(
        m.is_infinite() && m.is_sign_positive(),
        "ax-num-5 boundary: f64::INFINITY must pass through the max arm \
         VERBATIM — got {m}. Reverting the max arm or finite-clamping it \
         re-REDs this."
    );
    // Only the max arm fired.
    assert_eq!(n.numeric_value(), None);
    assert_eq!(n.min_numeric_value(), None);
    assert_eq!(n.numeric_value_step(), None);
}

// SEAM-TEST-TAXONOMY: cell=ax-num-5×boundary; kind=diagnostic; mechanism=ax_node_to_accesskit forwards step: Some(f64::NAN) VERBATIM onto set_numeric_value_step; asserted via numeric_value_step().unwrap().is_nan() — MUST use is_nan() NOT == because NaN != NaN makes any equality (incl. AxNumeric PartialEq) false; reverting the step arm (lib.rs:464-466) drops it → unwrap() panics → RED
#[test]
fn numeric_value_step_nan_passes_through() {
    let node = slider_with_numeric(AxNumeric::default().with_step(Some(f64::NAN)));
    let n = ax_node_to_accesskit(&node);

    let s = n
        .numeric_value_step()
        .expect("ax-num-5 boundary: step: Some(NAN) must be emitted (Some)");
    assert!(
        s.is_nan(),
        "ax-num-5 boundary: f64::NAN must pass through the step arm \
         VERBATIM — asserted via is_nan() (NaN != NaN makes any equality, \
         including AxNumeric PartialEq, false). Reverting the step arm \
         (lib.rs:464-466) drops the property and unwrap() panics → RED."
    );
    // Only the step arm fired.
    assert_eq!(n.numeric_value(), None);
    assert_eq!(n.min_numeric_value(), None);
    assert_eq!(n.max_numeric_value(), None);
}

// ── B-bound-3 — inverted range forwarded verbatim (no validation) ──

// SEAM-TEST-TAXONOMY: cell=ax-num-5×boundary; kind=ship-gate; mechanism=ax_node_to_accesskit forwards an INVERTED range (min: Some(1.0), max: Some(0.0)) verbatim — the translator is a pure forwarder and does NOT reorder/validate/drop when min > max; min_numeric_value() == Some(1.0) && max_numeric_value() == Some(0.0); any validation/swap that "corrects" the order re-REDs this
#[test]
fn inverted_range_forwards_verbatim() {
    let node = slider_with_numeric(AxNumeric::default().with_min(Some(1.0)).with_max(Some(0.0)));
    let n = ax_node_to_accesskit(&node);

    assert_eq!(
        n.min_numeric_value(),
        Some(1.0),
        "ax-num-5 boundary: min (1.0) forwards verbatim even when min > max \
         — the translator does NOT validate the range."
    );
    assert_eq!(
        n.max_numeric_value(),
        Some(0.0),
        "ax-num-5 boundary: max (0.0) forwards verbatim even when min > max \
         — a swap/clamp that 'corrects' the inverted order re-REDs this."
    );
    // value/step absent (per-field optional).
    assert_eq!(n.numeric_value(), None);
    assert_eq!(n.numeric_value_step(), None);
}
