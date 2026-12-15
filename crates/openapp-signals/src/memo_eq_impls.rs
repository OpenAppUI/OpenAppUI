//! [`MemoEq`](openapp_geo::MemoEq) declarations for this crate's public value
//! types — what makes them usable as a [`derived`](fn@crate::derived) output.
//!
//! # Why this file exists in the crate that DEFINES `derived`
//!
//! `derived` memoizes on a **total** equality (reflexive, `NaN` included)
//! rather than `PartialEq`, because `NaN != NaN` permanently defeated the memo
//! (adversarial finding P1). Tightening the bound stranded every framework
//! value type that had not declared the tier (finding N2), and the sweep that
//! closed N2 read `openapp-signals` as the bound's *author* and therefore
//! skipped it.
//!
//! It is both author and consumer. [`SignalId`] is a first-class umbrella
//! export with a BINDING rationale — hot-reload
//! signal-scope preservation, `signal.id() == prior_id` — returned by the
//! public [`Signal::id`](crate::Signal::id); [`ScopeId`], [`FieldTag`] and
//! [`MintKind`] are the same class of ordinary
//! public value type. An app that writes `derived(|| sig.id())` needs them in
//! the tier, and an umbrella-only app **cannot** add
//! them itself: both the trait and the type are foreign to it, so the orphan
//! rule forbids the impl exactly as it does for `openapp_paint::Color`.
//!
//! # The routes
//!
//! * [`reflexive_eq!`](openapp_geo::reflexive_eq) — the type is [`Eq`], so `==`
//!   is already total. The macro will not accept a float-bearing type:
//!   `ReflexiveEq`'s supertrait is `Eq`.
//! * [`memo_eq_fields!`](openapp_geo::memo_eq_fields) — the type carries an
//!   `f32`/`f64`, so the compare goes **field-wise**. No type in this crate
//!   takes that route: the runtime's public value types are all identity
//!   newtypes and C-like enums.
//!
//! The candidate set is exactly this crate's `pub` types that are
//! `Clone + PartialEq` — `derived`'s bound is `T: Clone + MemoEq`, so a
//! non-`Clone` type can never be a `derived` output. That excludes the handle
//! and guard types (`Signal`, `ReadSignal`, `WeakSignal`, `SignalScope`,
//! `EffectHandle`, `SignalRuntime`, the `*Guard`s), which are not values, and
//! `LeakSiteRow`, which is `Clone` but not `PartialEq`.
//!
//! Adding a public value type to this crate? Add it here in the same change —
//! `openapp/tests/fix_n2p1_framework_types_flow_through_plain_derived.rs` is
//! the standing gate that this file exists at all.

use openapp_geo::reflexive_eq;

use crate::leak_sentinel::MintKind;
use crate::{FieldTag, ScopeId, SignalId};

// NOT declared: `leak_check::LeakSnapshot`. It is `pub`, `Clone` and
// `PartialEq`, but the whole `leak_check` module is
// `#[cfg(any(test, feature = "__test-support"))]` — it is the leak-assertion
// harness a test hands three cell counts to, never on the ship path and never
// a reactive value. Per the test-cfg class rule in `openapp_geo::memo_eq`
// ("What is out of scope"), such types are excluded from the tier's coverage
// claim; `derived_with_eq` is the hatch for the hypothetical consumer.
reflexive_eq!(SignalId,);

// Value types the umbrella does not export (`MintKind` is the leak sentinel's
// diagnostic vocabulary DevTools reads; `FieldTag` / `ScopeId` are runtime
// identities): their impls stay off the documented surface (rustdoc hides a
// `#[doc(hidden)]` impl), so no public API line names a type no app can name.
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for FieldTag {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for MintKind {}
#[doc(hidden)]
impl openapp_geo::ReflexiveEq for ScopeId {}
