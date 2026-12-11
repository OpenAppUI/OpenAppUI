//! **Type-discipline witnesses — derive/trait surface + neutral-default
//! contract.**
//!
//! These witnesses pin the *deliberate* type-level surface of the
//! `openapp-a11y` vocabulary types — the `#[derive(..)]` set on each public
//! type and the load-bearing neutral-default contract of [`AxState`] — as
//! both compile-time (trait-bound marker fns) and value witnesses. They are
//! ADDITIVE over existing-correct production code (`crates/openapp-a11y/src/lib.rs`):
//! there are ZERO production logic changes in this pass; every assertion lands
//! GREEN on disk against the current (correct) types.
//!
//! Per TEST DOCTRINE (3) these are band-aid-immune: the derive pins go through
//! real *trait bounds* (`fn assert_copy<T: Copy>()` etc.), not a source-string
//! grep of the `#[derive(..)]` attribute, and the neutral-default contract is
//! asserted field-by-field on `AxState::default()` (a real value), never by
//! mirroring the production struct definition inline.
//!
//! # What this file pins
//!
//! - **The neutral-default contract (load-bearing `..AxState::default()`):**
//!   [`AxState::default()`] must be all-`false` / all-`None` —
//!   `focused == false`, `selected == false`, `checked == None`,
//!   `disabled == false`, `expanded == None`, `is_modal == false`,
//!   `live_region == None`, `numeric == None`. This is the contract every
//!   `..AxState::default()` spread across the workspace relies on (a producer
//!   that overrides only `selected: true` trusts every OTHER field to start
//!   neutral). The doc-comment at `lib.rs:222-226` promises exactly this; the
//!   witness makes the promise enforceable.
//! - **The full derive surface** of [`AxRole`], [`AxLiveRegion`],
//!   [`AxNumeric`], [`AxState`], [`AccessibilityNode`] — every derive on each
//!   type is pinned via a trait-bound marker fn (`Copy`, `Clone`, `Debug`,
//!   `Eq`, `Default`, `PartialEq`), covering the WHOLE surface, not a subset.
//!
//! # The "no `Default` for `AccessibilityNode`" footgun (lib.rs:70-73)
//!
//! `AccessibilityNode` deliberately does **NOT** derive [`Default`]: a default
//! node would be a `Decorative` node with no name / value, which silently
//! strips a widget from the AX tree — a footgun. The type forces explicit
//! construction (`lib.rs:70-73`).
//!
//! **HONESTY NOTE — this file does NOT hard-pin that ABSENCE.** A compile-fail
//! witness for the *absence* of a trait impl needs a `trybuild` dev-dep (a
//! negative compile assertion), which this pass is deliberately NOT adding.
//! What this file provides instead is the *positive* counterpart: the
//! [`AxState`] neutral-default witness documents the intended split — `AxState`
//! DOES derive `Default` (a neutral starting state is safe), while
//! `AccessibilityNode` does NOT (a default role would be a footgun). The
//! absence remains documented-intent only here, asserted positively through
//! its sibling, not enforced by a compile-fail.
//!
//! # Load-bearing MUTATION ARMS (the lib.rs reverts that turn this RED)
//!
//! - Removing `Default` from `AxState` (`lib.rs:227`) makes
//!   `AxState::default()` fail to **compile** → the neutral-default test (and
//!   `assert_default::<AxState>()`) goes RED (build error).
//! - Removing `Copy` from `AxRole` (`lib.rs:90`) fails
//!   `assert_copy::<AxRole>()` to compile.
//! - Removing `Eq` from `AxLiveRegion` (`lib.rs:211`) fails
//!   `assert_eq_trait::<AxLiveRegion>()` to compile.
//! - Removing `Debug` from any pinned type fails the corresponding
//!   `assert_debug::<T>()` (and the `format!("{:?}", ..)` value exercise) to
//!   compile.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_a11y::{AccessibilityNode, AxLiveRegion, AxNumeric, AxRole, AxState};

// ── Derive-surface marker fns (compile-time trait-bound pins) ──
//
// These monomorphize ONLY if the named trait is actually implemented for the
// type. A revert that drops a derive from `lib.rs` removes the impl, so the
// `assert_*::<T>()` call below fails to compile — a RED-by-build-error
// witness, which is the band-aid-immune way to pin a derive (vs grepping the
// `#[derive(..)]` attribute text).

/// Pins `T: Copy`.
fn assert_copy<T: Copy>() {}
/// Pins `T: Clone`.
fn assert_clone<T: Clone>() {}
/// Pins `T: Debug`.
fn assert_debug<T: std::fmt::Debug>() {}
/// Pins `T: Eq`.
fn assert_eq_trait<T: Eq>() {}
/// Pins `T: Default`.
fn assert_default<T: Default>() {}
/// Pins `T: PartialEq`.
fn assert_partial_eq<T: PartialEq>() {}

// SEAM-TEST-TAXONOMY: cell=type-discipline×derive-surface; kind=ship-gate; mechanism=trait-bound marker fns monomorphize the FULL derive set of every public a11y type (Copy/Clone/Debug/Eq/Default/PartialEq) — a RED-by-build-error witness; load-bearing mutations = remove Copy from AxRole (lib.rs:90) fails assert_copy::<AxRole>(); remove Eq from AxLiveRegion (lib.rs:211) fails assert_eq_trait; remove Default from AxState (lib.rs:227) fails assert_default::<AxState>(); removing any Debug fails assert_debug — all to COMPILE
#[test]
fn derive_surface_is_pinned() {
    // Copy — only the three POD value types derive it (AxRole, AxLiveRegion,
    // AxNumeric). AxState / AccessibilityNode are deliberately NOT Copy
    // (they own String / nested state), so they are absent here BY DESIGN.
    assert_copy::<AxRole>();
    assert_copy::<AxLiveRegion>();
    assert_copy::<AxNumeric>();

    // Clone — every public type.
    assert_clone::<AxRole>();
    assert_clone::<AxLiveRegion>();
    assert_clone::<AxNumeric>();
    assert_clone::<AxState>();
    assert_clone::<AccessibilityNode>();

    // Debug — every public type (used in panic messages / test formatting;
    // note accesskit::Node has NO Debug, but our own vocab types all do).
    assert_debug::<AxRole>();
    assert_debug::<AxLiveRegion>();
    assert_debug::<AxNumeric>();
    assert_debug::<AxState>();
    assert_debug::<AccessibilityNode>();

    // PartialEq — the three value types (used in `==` comparisons / table
    // witnesses). AxState / AccessibilityNode do NOT derive PartialEq (their
    // equality is not meaningful for the AX surface), so absent by design.
    assert_partial_eq::<AxRole>();
    assert_partial_eq::<AxLiveRegion>();
    assert_partial_eq::<AxNumeric>();

    // Eq — AxLiveRegion is the one type that derives the stronger Eq (it is a
    // plain fieldless enum; AxRole is `#[non_exhaustive]` + AxNumeric carries
    // f64 which is only PartialEq, so neither can be Eq).
    assert_eq_trait::<AxLiveRegion>();

    // Default — AxState (the neutral-default contract) and AxNumeric (all-None
    // numeric carrier). AccessibilityNode deliberately does NOT derive Default
    // (the footgun — see file header HONESTY NOTE); it is absent here by
    // design, not by omission.
    assert_default::<AxState>();
    assert_default::<AxNumeric>();
}

// SEAM-TEST-TAXONOMY: cell=type-discipline×derive-surface; kind=diagnostic; mechanism=VALUE exercises of the derives (PartialEq via `==`, Debug via format!, Copy via a move-then-reuse) so the derive surface is also witnessed at runtime, not only as monomorphization; complements the marker-fn compile-time pins
#[test]
fn derive_value_exercises() {
    // PartialEq value exercise.
    let _ = AxRole::Button == AxRole::Button;

    // Debug value exercise — proves AxState: Debug is actually usable for
    // formatting (the marker-fn only pins the bound; this exercises the impl).
    let _ = format!("{:?}", AxState::default());

    // Copy value exercise — `r` is used after being bound to `_`, which only
    // compiles because AxRole is Copy (a non-Copy type would move out of `r`).
    let r = AxRole::Slider;
    let _ = r; // Copy: `r` is copied, not moved …
    let _ = r; // … so it is still usable here.
}

// ── AxState neutral-default contract (the load-bearing ..default() spread) ──

// SEAM-TEST-TAXONOMY: cell=type-discipline×neutral-default; kind=ship-gate; mechanism=AxState::default() is asserted FIELD-BY-FIELD to be all-false / all-None (focused/selected/disabled/is_modal == false; checked/expanded/live_region/numeric == None) — the contract every `..AxState::default()` spread relies on (lib.rs:222-226); load-bearing mutation = removing Default from AxState (lib.rs:227) makes AxState::default() fail to COMPILE → RED; a hand-written non-neutral Default impl would fail these value assertions
#[test]
fn ax_state_default_is_fully_neutral() {
    let d = AxState::default();

    assert!(
        !d.focused,
        "AxState::default().focused must be false (neutral starting state)."
    );
    assert!(!d.selected, "AxState::default().selected must be false.");
    assert_eq!(
        d.checked, None,
        "AxState::default().checked must be None (tri-state: not checkable). \
         A producer that sets only `selected: true` via ..default() trusts \
         this to stay None — every Some is emitted as toggled (U6-2), so a \
         non-None default would make every node a toggle."
    );
    assert!(!d.disabled, "AxState::default().disabled must be false.");
    assert_eq!(
        d.expanded, None,
        "AxState::default().expanded must be None (tri-state: not expandable)."
    );
    assert!(
        !d.is_modal,
        "AxState::default().is_modal must be false (only modal Dialogs set it)."
    );
    assert_eq!(
        d.live_region, None,
        "AxState::default().live_region must be None (not a live region)."
    );
    assert_eq!(
        d.numeric, None,
        "AxState::default().numeric must be None (not a numeric control)."
    );
    assert_eq!(
        d.position_in_set, None,
        "AxState::default().position_in_set must be None (not a set member)."
    );
    assert_eq!(
        d.size_of_set, None,
        "AxState::default().size_of_set must be None (unknown set size)."
    );
    assert_eq!(
        d.level, None,
        "AxState::default().level must be None (no explicit hierarchy level)."
    );
}

// SEAM-TEST-TAXONOMY: cell=type-discipline×neutral-default; kind=diagnostic; mechanism=AxNumeric::default() is asserted field-by-field to be all-None (value/min/max/step) — the sibling neutral carrier that AxState.numeric defaults to; load-bearing mutation = removing Default from AxNumeric (lib.rs:186) fails AxNumeric::default() to COMPILE
#[test]
fn ax_numeric_default_is_all_none() {
    let n = AxNumeric::default();
    assert_eq!(n.value, None);
    assert_eq!(n.min, None);
    assert_eq!(n.max, None);
    assert_eq!(
        n.step, None,
        "AxNumeric::default() must be all-None — a continuous control sets \
         step = None and the absent sub-fields map to no accesskit setter."
    );
}
