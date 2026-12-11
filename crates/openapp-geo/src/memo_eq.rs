//! [`MemoEq`] — the **total** equality `openapp_signals::derived` memoizes on.
//!
//! # Why this lives in `openapp-geo`
//!
//! `MemoEq` is a *reactive* concept — it is the comparison
//! `openapp_signals::derived` uses to decide whether to notify downstream. It
//! is nevertheless declared **here**, at the bottom of the dependency graph,
//! for the same reason [`WidgetId`](crate::WidgetId) is (see `CRATES.md`
//! "Note on `openapp-geo`"): *every* crate that owns a public value type has
//! to be able to **name** the trait in order to declare its own types usable
//! as a `derived` output.
//!
//! Declaring it in `openapp-signals` put the framework's own value types out
//! of reach: `openapp-paint` (`Color`), `openapp-icons` (`OpenIcon`),
//! `openapp-model` and `openapp-net` have no `openapp-signals` edge, and
//! giving the Layer-5 render backend a dependency on the Layer-3 reactive
//! runtime would invert the very layering `CRATES.md` records as a past *fix*.
//! `openapp-geo` is zero-dependency, pure-`std`, and already beneath all of
//! them, so the trait is nameable everywhere at zero cost.
//!
//! (Two framework crates still cannot name the traits, and both are Layer-0
//! leaves *beside* this one rather than above it. `openapp-a11y` is a
//! deliberate zero-`openapp`-dependency vocabulary leaf, pinned by
//! `a11y_is_vocabulary_only_leaf_crate`, which forbids even an `openapp-geo`
//! edge; its `Ax*` types are AT vocabulary consumed widget-side. `openapp-trace`
//! is the crate every other crate depends on, and its zero-framework-dependency
//! posture is the architecture — an `openapp-geo` edge here would permanently
//! forbid the reverse, so `openapp-geo` could never emit a trace. Neither
//! crate's types are app-level reactive values, and `derived_with_eq` covers
//! the rare case.)
//!
//! `openapp-signals` re-exports both traits, so `openapp_signals::MemoEq`,
//! `openapp_signals::ReflexiveEq` and the umbrella `openapp::{MemoEq,
//! ReflexiveEq}` are the canonical user-facing paths and are unaffected.
//!
//! # Why `PartialEq` is the wrong bound for a memo
//!
//! `derived`'s whole value proposition is memoization: recompute, compare
//! against the previous output, and notify downstream **only** when the value
//! actually changed. That comparison used to be `*old == new_value` under a
//! `T: PartialEq` bound.
//!
//! `PartialEq` is the *partial* equivalence trait. It deliberately does NOT
//! promise **reflexivity** (`a == a`) — that promise is [`Eq`], and the
//! canonical reason `f32`/`f64` implement `PartialEq` but not `Eq` is that
//! `NaN != NaN`.
//!
//! The consequence was a real defect (adversarial finding **P1**): a `derived`
//! whose value went `NaN` reported "changed" on **every** recompute, forever.
//! Memoization was off — permanently — and every downstream effect / widget
//! re-ran on every no-op write to any upstream dep. That is unbounded spurious
//! work arriving at exactly the worst moment: a layout ratio divided by a zero
//! extent, an animation fraction over a zero duration, a scroll fraction over
//! an empty content box.
//!
//! # The fix: a total equality, chosen per type
//!
//! `derived` now bounds its output on `MemoEq`, whose contract is a genuine
//! equivalence relation — **reflexive**, symmetric, transitive. Reflexivity is
//! the load-bearing half: `v.memo_eq(&v)` must be `true` for every value `v`,
//! including `NaN`.
//!
//! Four ways a type gets `MemoEq`:
//!
//! 1. **It is [`Eq`]** — `impl ReflexiveEq for MyType {}`, a one-line marker
//!    with no methods (or [`reflexive_eq!`](crate::reflexive_eq!) for a batch). [`ReflexiveEq`]'s
//!    supertrait **is** `Eq`, so this route's totality rests on `Eq`'s
//!    *contract* — which the compiler does not check (`Eq` is an unchecked
//!    marker trait). What it does check is the derive: `#[derive(Eq)]` refuses
//!    a float field, so a float-bearing type cannot take this route **by
//!    accident**. A hand-written `impl Eq for MyType {}` beside an irreflexive
//!    `PartialEq` still compiles and re-opens P1 for that type; see
//!    [`ReflexiveEq`] for why that is a deliberate, greppable contract
//!    violation rather than something the tier can prevent. A blanket impl
//!    gives it `MemoEq` for free.
//! 2. **It is one of the float types** — `f32` / `f64` ship a hand-written
//!    `MemoEq` that adds exactly one equivalence to `==`: all `NaN`s are equal
//!    *for memo purposes*. Nothing else changes (`0.0 == -0.0` stays equal, as
//!    `PartialEq` has it).
//! 3. **It is a composite carrying a float** — containers (`Option`, `Result`,
//!    `Vec`, `VecDeque`, slices, arrays, `Rc`, tuples, `HashMap`, `BTreeMap`)
//!    forward element-wise, so `Option<f64>` and `(f32, String)` are total with
//!    no user work. (`Box<T>` is the one exception: it is `#[fundamental]`, so
//!    a forwarding impl would be a coherence conflict — it rides `ReflexiveEq`
//!    instead, which means `Box<f32>` has no `MemoEq`.) A struct or enum that
//!    carries a float writes a **field-wise** impl — use [`memo_eq_fields!`](crate::memo_eq_fields!)
//!    for a named-field struct, which makes a later field addition a *compile
//!    error* rather than a silently dropped comparison.
//! 4. **Its `PartialEq` is total, but it cannot be [`Eq`] for a foreign-type
//!    reason** — e.g. it wraps a third-party calendar type whose equality *is*
//!    reflexive but which never declared `Eq`. Such a type writes the impl by
//!    hand — `fn memo_eq(&self, other: &Self) -> bool { self == other }` —
//!    **with a comment stating why that `PartialEq` is reflexive**. This is the
//!    one route where not even the `#[derive(Eq)]` gate of route 1 applies,
//!    which is exactly why it is an explicit, reviewable impl carrying its own
//!    written rationale rather than a marker. It is NEVER the right
//!    route for a type that carries an `f32`/`f64`; use route 3.
//!
//! # Why not the "irreflexivity guard"
//!
//! The tempting one-line repair — "if `old != old` and `new != new`, call it
//! unchanged" — is **wrong** and was rejected outright. It over-suppresses:
//! `Ratio { w: NaN, h: 1.0 }` and `Ratio { w: NaN, h: 2.0 }` are both
//! self-unequal, so the guard would declare a *genuinely changed* value
//! unchanged and leave every subscriber silently stale. Trading spurious
//! wakeups for silent staleness trades a performance defect for a correctness
//! defect. `MemoEq` never suppresses a real change: a composite compares
//! field-wise, so a changed non-float field is always seen.
//!
//! # Where a crate declares its types, and what is out of scope
//!
//! Each crate that owns public value types declares them in its own
//! `src/memo_eq_impls.rs` (or in-module, where the fields are private — this
//! crate does exactly that, below). The candidate set is that crate's `pub`
//! types that are `Clone + PartialEq`: `derived`'s bound is
//! `T: Clone + MemoEq`, so a non-`Clone` type can never be a `derived` output
//! and a non-`PartialEq` one has no equality to lift.
//!
//! `openapp/tests/fix_n2p1_framework_types_flow_through_plain_derived.rs` is
//! the standing gate, and it does not check a hand-written list of crates: it
//! enumerates `crates/` **from disk** and requires a partition — every crate
//! either ships the file, or is listed there as an exclusion **with a written
//! reason**. That shape is a scar. The tier was repaired three times by
//! reading the one crate a finding named, and each pass shipped a gate that
//! read green while an unlisted crate's types sat outside `derived`:
//! `openapp-signals` (which authors the bound *and* owns `SignalId` /
//! `ScopeId` / `FieldTag` / `MintKind` — read as only the author), then
//! `openapp-devtools` (whose `DevToolsWindowId` / `DevToolsHotkey` /
//! `DevToolsInstallRefused` / `OpenError` are umbrella exports under the shipping
//! `devtools` feature), then `openapp-trace`. A list that only says what is
//! covered cannot say what is missing.
//!
//! **The test-only class is out of scope — as a rule, not case by case.** The
//! rule is stated by INTENT, not as a list of cfg names: a public
//! `Clone + PartialEq` type that exists **only behind a cfg or feature whose
//! purpose is test support** — so it is absent from any shipping build — is a
//! test-harness fixture, never on the ship path and never a reactive value.
//! Declaring one would make the tier's coverage claim ("every public value
//! type of this crate can be a `derived` output") true of a fixture, which is
//! not the claim. Naming the gates instead of the intent is how the rule
//! re-opens: `#[cfg(test)]`, `__test-support` and `__test-mock-os` are the
//! spellings that happened to exist when it was written, and
//! `openapp-trace`'s `testing` feature (which gates `TraceKind` /
//! `OwnedFieldValue`) already is not among them.
//!
//! The converse matters as much: a feature that ships to users is **in**
//! scope however "developer-facing" it sounds. `devtools` is the case that
//! proved it — `examples/counter --features devtools` is a real build, so
//! `openapp::DevToolsWindowId` is a real umbrella export and belongs in the
//! tier.
//!
//! Excluded types carry a written note at the exclusion site naming them —
//! `openapp_paint`'s `test_support::GoldenMode`, `openapp_platform`'s
//! `DialogKind` / `CapturedDialogConfig` / `ImeTraceEvent`, `openapp_signals`'
//! `leak_check::LeakSnapshot`, `openapp_trace`'s `TraceKind` /
//! `OwnedFieldValue`. The escape hatch below covers the hypothetical
//! consumer.
//!
//! # Escape hatch
//!
//! A type you cannot implement `MemoEq` for (a third-party type — the orphan
//! rule forbids the impl in *your* crate as much as in this one) reaches
//! `derived` through `openapp_signals::derived_with_eq`, which takes the
//! comparison as an argument and requires only `T: Clone`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::{BuildHasher, Hash};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::{BoxConstraints, Insets, Size};

/// Marker: this type's equality is a **total** equivalence — in particular it
/// is **reflexive** (`a == a` for every value, no exceptions).
///
/// Implementing it is a one-liner and carries no methods:
///
/// ```
/// use openapp_geo::ReflexiveEq;
///
/// #[derive(Clone, PartialEq, Eq)]
/// enum Mode { Idle, Busy }
/// impl ReflexiveEq for Mode {}
/// ```
///
/// It is what gives a type [`MemoEq`] (there is a blanket
/// `impl<T: ReflexiveEq> MemoEq for T`), which is what lets it flow through
/// `openapp_signals::derived`.
///
/// # The supertrait is `Eq` — what that does and does not buy
///
/// The one way to get this marker wrong is to put it on a type that
/// transitively contains an `f32`/`f64`: a `#[derive(PartialEq)]` over a float
/// field is irreflexive the moment that field is `NaN`, and claiming otherwise
/// re-opens finding P1 for that type.
///
/// The `Eq` supertrait raises the cost of that mistake; it does not make it
/// impossible. [`Eq`] is an **unchecked marker trait**: it carries no methods,
/// and the compiler verifies only that `PartialEq<Self>` is present — never
/// that `==` is actually reflexive. So the honest guarantee is *"the type
/// asserts `Eq`'s contract"*, not *"the type cannot be irreflexive"*:
///
/// * **Accident is ruled out.** `#[derive(Eq)]` requires every field to be
///   `Eq`, and no float is, so a float-bearing type that *derives* its way
///   toward this marker gets a compile error naming the missing `Eq` bound.
///   That is the route a user actually takes, and it is closed.
/// * **Deliberate contract-breaking is not.** A hand-written
///   `impl Eq for MyFloatStruct {}` beside an irreflexive `PartialEq`
///   compiles, satisfies the supertrait, and silently re-opens the P1 memo
///   defeat for that type. Nothing in this crate can detect it. What the tier
///   buys is that the violation must be **written down**: one greppable
///   `impl Eq` line, reviewable on its own, and by construction a false claim
///   about a documented `std` contract.
///
/// A float-bearing type belongs on the field-wise [`MemoEq`] route (see
/// [`memo_eq_fields!`](crate::memo_eq_fields!)) instead.
///
/// The reason this is a separate marker rather than a blanket `impl<T: Eq>
/// MemoEq for T` is coherence: a blanket over the foreign `Eq` trait makes the
/// hand-written `f32`/`f64` impls of [`MemoEq`] a conflicting-implementation
/// error (E0119), because the compiler must assume `impl Eq for f32` could
/// appear upstream. Every `Eq` type in the framework is declared here or in
/// its own crate, so the marker is invisible to users of framework types; an
/// application pays one line per own type, and the
/// `#[diagnostic::on_unimplemented]` note on [`MemoEq`] spells that line out.
///
/// User-implementable: no required items; every item has a default.
pub trait ReflexiveEq: Eq {}

/// The equality `openapp_signals::derived` memoizes on: a **total**
/// equivalence relation over `T`.
///
/// # Contract
///
/// * **Reflexive** — `a.memo_eq(&a)` is `true` for every value, `NaN`
///   included. This is the half `PartialEq` does not promise and the half the
///   memo depends on.
/// * **Symmetric / transitive** — as for any equivalence.
/// * **Agrees with `PartialEq` wherever `PartialEq` is reflexive.** The float
///   impls add exactly one pair to `==` (`NaN ≡ NaN`) and remove none.
///
/// # Getting it
///
/// Most types never implement `MemoEq` directly:
///
/// * an [`Eq`] type writes `impl ReflexiveEq for MyType {}` (or joins a
///   [`reflexive_eq!`](crate::reflexive_eq!) batch) and gets `MemoEq` from the blanket impl;
/// * `f32` / `f64` have hand-written impls here;
/// * containers (`Option`, `Result`, `Vec`, `VecDeque`, slices, arrays, `Rc`,
///   tuples, `HashMap`, `BTreeMap`) forward to their elements.
///
/// # Hand-writing it for a float-bearing struct
///
/// Reach for [`memo_eq_fields!`](crate::memo_eq_fields!), which compares **field-wise** and pins the
/// field list against drift:
///
/// ```
/// use openapp_geo::{memo_eq_fields, MemoEq};
///
/// #[derive(Clone, PartialEq)]
/// struct Ratio { w: f32, label: String }
///
/// memo_eq_fields!(Ratio { w, label });
///
/// let a = Ratio { w: f32::NAN, label: "a".into() };
/// let b = Ratio { w: f32::NAN, label: "b".into() };
/// assert!(a.memo_eq(&a));    // reflexive, NaN and all
/// assert!(!a.memo_eq(&b));   // the CHANGED sibling field is still seen
/// ```
///
/// Field-wise is the *only* correct shape: it keeps a changed non-float field
/// visible even when a float field is `NaN` on both sides. A whole-value
/// `self == other` shortcut would re-open finding P1; the rejected
/// "both-sides-are-self-unequal ⇒ unchanged" shortcut would silently suppress
/// a real change.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be the output of a `derived` — it has no `MemoEq` impl",
    label = "needs `MemoEq`",
    note = "`derived` memoizes on a TOTAL equality (reflexive — `a == a` even for NaN), which `PartialEq` does not promise.",
    note = "If `{Self}` is `Eq` (no `f32`/`f64` anywhere in it), add: `impl openapp_signals::ReflexiveEq for {Self} {{}}`",
    note = "If `{Self}` contains an `f32`/`f64`, write a field-wise impl: `openapp_signals::memo_eq_fields!({Self} {{ field_a, field_b }});`",
    note = "If `{Self}` is a third-party type you cannot implement either trait for, use `openapp_signals::derived_with_eq(cmp, f)`."
)]
/// User-implementable: required `memo_eq`; every other item has a default.
pub trait MemoEq {
    /// `true` when the two values are equal **for memoization purposes**.
    ///
    /// Returning `true` suppresses the downstream notification, so an impl
    /// that returns `true` for values that genuinely differ leaves every
    /// subscriber silently stale. **For an uncertain PAIR, return `false`:** a
    /// spurious notification is a performance cost, a suppressed one is a bug.
    ///
    /// **That advice does not extend to the reflexive case, and an
    /// always-`false` impl is NOT a legal way to opt out of memoization.**
    /// `a.memo_eq(&a)` must be `true` — it is the Contract section's first
    /// clause, it is the half `PartialEq` declines to promise, and it is the
    /// half the memo actually depends on. An impl that answers `false` for a
    /// value against ITSELF re-notifies every subscriber on every no-op write
    /// to any upstream dep, forever: finding P1 exactly. `openapp_signals`
    /// CHECKS this in debug builds on the [`crate::MemoEq`] route and panics
    /// naming the type, so the mistake is loud rather than a permanent silent
    /// slowdown.
    ///
    /// For a type with no comparable state, compare by IDENTITY (a handle key,
    /// an id, a version counter) — reflexive, and just as conservative about
    /// distinct values. For a genuinely uncomparable third-party type, use
    /// `openapp_signals::derived_with_eq`, the documented opt-in hatch whose
    /// obligation is on the caller.
    fn memo_eq(&self, other: &Self) -> bool;
}

/// Every [`Eq`] type that declares itself [`ReflexiveEq`] gets `MemoEq` from
/// `==`.
impl<T: ReflexiveEq + ?Sized> MemoEq for T {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self == other
    }
}

/// Declare one or more [`Eq`] types [`ReflexiveEq`] — i.e. usable as a
/// `derived` output, memoized on `==`.
///
/// ```
/// use openapp_geo::reflexive_eq;
///
/// #[derive(PartialEq, Eq)] struct Tag(u32);
/// #[derive(PartialEq, Eq)] enum Mode { On, Off }
///
/// reflexive_eq!(Tag, Mode);
/// ```
///
/// Generic types need the bound spelled out, so write those by hand:
/// `impl<T: ReflexiveEq> ReflexiveEq for MyBox<T> {}`.
///
/// A float-bearing type that derives its equality is not `Eq`, so passing it
/// here is a compile error — use [`memo_eq_fields!`](crate::memo_eq_fields!) for those. The gate is on
/// the `Eq` **bound**, not on irreflexivity itself: `Eq` is an unchecked
/// marker, so a hand-written `impl Eq` over an irreflexive `PartialEq` would
/// satisfy this macro and re-open finding P1 for that type. See
/// [`ReflexiveEq`] for the full statement of what the supertrait guarantees.
#[macro_export]
macro_rules! reflexive_eq {
    ($($t:ty),* $(,)?) => { $(impl $crate::ReflexiveEq for $t {})* };
}

/// Implement [`MemoEq`] **field-wise** for a named-field struct — the correct
/// shape for a struct that carries an `f32`/`f64`.
///
/// ```
/// use openapp_geo::{memo_eq_fields, MemoEq};
///
/// #[derive(PartialEq)]
/// struct Span { start: f32, end: f32, label: &'static str }
///
/// memo_eq_fields!(Span { start, end, label });
/// ```
///
/// # Drift is a compile error
///
/// The expansion opens with an **exhaustive destructuring** of `Self` (no
/// `..` rest pattern). Adding a field to the struct without adding it to this
/// macro's list therefore fails to compile ("pattern does not mention field
/// `x`") instead of silently dropping that field from the comparison — which
/// would be an over-suppressing `MemoEq`, i.e. a silently-stale subscriber.
/// That is the one failure mode a hand-written `&&`-chain cannot be trusted
/// to avoid, and the reason this macro exists.
///
/// Generic structs are supported by naming the parameters — each one picks up
/// a `MemoEq` bound: `memo_eq_fields!(Pair<A, B> { a, b });`.
#[macro_export]
macro_rules! memo_eq_fields {
    ($t:ident $(<$($p:ident),+ $(,)?>)? { $($f:ident),+ $(,)? }) => {
        impl $(<$($p: $crate::MemoEq),+>)? $crate::MemoEq for $t $(<$($p),+>)? {
            #[inline]
            fn memo_eq(&self, other: &Self) -> bool {
                // Exhaustiveness pin: no `..` rest pattern, so a field added
                // to the struct and NOT to this list is a compile error.
                let Self { $($f: _),+ } = self;
                true $(&& $crate::MemoEq::memo_eq(&self.$f, &other.$f))+
            }
        }
    };
}

// ---------------------------------------------------------------------------
// `std` leaves
// ---------------------------------------------------------------------------

reflexive_eq!(
    (),
    bool,
    char,
    i8,
    i16,
    i32,
    i64,
    i128,
    isize,
    u8,
    u16,
    u32,
    u64,
    u128,
    usize,
    String,
    PathBuf,
    Duration,
    std::time::Instant,
    std::num::NonZeroI8,
    std::num::NonZeroI16,
    std::num::NonZeroI32,
    std::num::NonZeroI64,
    std::num::NonZeroI128,
    std::num::NonZeroIsize,
    std::num::NonZeroU8,
    std::num::NonZeroU16,
    std::num::NonZeroU32,
    std::num::NonZeroU64,
    std::num::NonZeroU128,
    std::num::NonZeroUsize,
    std::cmp::Ordering,
    std::net::IpAddr,
    std::net::Ipv4Addr,
    std::net::Ipv6Addr,
    std::net::SocketAddr,
    str,
    &str,
    std::path::Path,
    &std::path::Path,
    std::ffi::OsString,
);

// Sets: their element type is `Eq + Hash` / `Eq + Ord` by construction, so set
// equality is already reflexive. Declared as `ReflexiveEq` (not forwarded)
// because there is no float-bearing set.
impl<T: Eq + Hash, S: BuildHasher> ReflexiveEq for HashSet<T, S> {}
impl<T: Eq + Ord> ReflexiveEq for BTreeSet<T> {}

/// `f32`: `==` **plus** `NaN ≡ NaN`.
///
/// This is the entire P1 repair. `0.0 == -0.0` remains equal (it is equal
/// under `PartialEq`, and the two are indistinguishable to every consumer that
/// reads the value); two `NaN`s — of whatever payload — are equal, because a
/// UI value has no way to tell them apart either. Nothing that compares
/// unequal under `PartialEq` and is *not* a NaN pair becomes equal here, so
/// the impl can never suppress a real change.
impl MemoEq for f32 {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self == other || (self.is_nan() && other.is_nan())
    }
}

/// `f64`: `==` **plus** `NaN ≡ NaN`. See [`MemoEq for f32`](MemoEq#impl-MemoEq-for-f32).
impl MemoEq for f64 {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self == other || (self.is_nan() && other.is_nan())
    }
}

impl<T: MemoEq> MemoEq for Option<T> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (None, None) => true,
            (Some(a), Some(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

impl<T: MemoEq, E: MemoEq> MemoEq for Result<T, E> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Ok(a), Ok(b)) => a.memo_eq(b),
            (Err(a), Err(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

impl<T: MemoEq> MemoEq for Vec<T> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a.memo_eq(b))
    }
}

impl<T: MemoEq> MemoEq for std::ops::Range<T> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.start.memo_eq(&other.start) && self.end.memo_eq(&other.end)
    }
}

impl<T: ReflexiveEq + ToOwned + ?Sized> ReflexiveEq for std::borrow::Cow<'_, T> where T::Owned: Eq {}

impl<T: MemoEq> MemoEq for VecDeque<T> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a.memo_eq(b))
    }
}

impl<T: MemoEq> MemoEq for [T] {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other).all(|(a, b)| a.memo_eq(b))
    }
}

impl<T: MemoEq, const N: usize> MemoEq for [T; N] {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.iter().zip(other).all(|(a, b)| a.memo_eq(b))
    }
}

// `Box<T>` is `#[fundamental]`, so a downstream crate may write
// `impl ReflexiveEq for Box<TheirType>` — which makes a forwarding
// `impl<T: MemoEq> MemoEq for Box<T>` a coherence conflict with the blanket.
// Declared through the marker instead: a boxed reflexive value is reflexive.
// A `Box<f32>` therefore has no `MemoEq`; reach it via
// `openapp_signals::derived_with_eq` (or unbox before the compare).
impl<T: ReflexiveEq + ?Sized> ReflexiveEq for Box<T> {}

impl<T: MemoEq + ?Sized> MemoEq for Rc<T> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        (**self).memo_eq(&**other)
    }
}

/// The `Arc<T>` mirror of the `Rc<T>` forwarding impl above.
///
/// **The bounds were exactly inverted, and the gap was the one shape that
/// matters.** `Signal::new` requires `T: Send` (the cycle-proof payload rule),
/// so `Signal::new(Rc::new(v))` is rejected outright — `Rc` is not `Send`. The
/// shared payload a SOURCE signal can actually hold is therefore `Arc<T>`, and
/// `Arc` did not appear in this file at all: the tier reached the one pointer a
/// source signal cannot carry and missed the one it can.
///
/// An application could not repair it. `Arc` and `MemoEq` are both foreign to
/// it, so `impl MemoEq for Arc<Vec<Row>>` is orphan-blocked in exactly the way
/// this tier exists to avoid — and the `#[diagnostic::on_unimplemented]` note
/// helpfully suggested `impl ReflexiveEq for Arc<u32> {}`, which is
/// orphan-blocked too. The only followable suggestion was `derived_with_eq`,
/// which opts the value straight back out of the total-equality tier.
///
/// Declared as a forwarding `MemoEq` rather than a `ReflexiveEq` marker, for
/// the same reason `Rc<T>` is: an `Arc<f32>` must still be reachable
/// element-wise through `f32`'s own total comparison instead of being rejected
/// for having no `Eq`.
impl<T: MemoEq + ?Sized> MemoEq for std::sync::Arc<T> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        (**self).memo_eq(&**other)
    }
}

impl<K: Eq + Hash, V: MemoEq, S: BuildHasher> MemoEq for HashMap<K, V, S> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .all(|(k, v)| other.get(k).is_some_and(|w| v.memo_eq(w)))
    }
}

impl<K: Eq + Ord, V: MemoEq> MemoEq for BTreeMap<K, V> {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .iter()
                .all(|(k, v)| other.get(k).is_some_and(|w| v.memo_eq(w)))
    }
}

macro_rules! memo_eq_for_tuple {
    ($(($($n:tt $t:ident),+))+) => {
        $(
            impl<$($t: MemoEq),+> MemoEq for ($($t,)+) {
                #[inline]
                fn memo_eq(&self, other: &Self) -> bool {
                    $(self.$n.memo_eq(&other.$n))&&+
                }
            }
        )+
    };
}

memo_eq_for_tuple! {
    (0 A)
    (0 A, 1 B)
    (0 A, 1 B, 2 C)
    (0 A, 1 B, 2 C, 3 D)
    (0 A, 1 B, 2 C, 3 D, 4 E)
    (0 A, 1 B, 2 C, 3 D, 4 E, 5 F)
    (0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G)
    (0 A, 1 B, 2 C, 3 D, 4 E, 5 F, 6 G, 7 H)
}

// ---------------------------------------------------------------------------
// This crate's own public value types
// ---------------------------------------------------------------------------
//
// Layer-0 primitives are the most likely `derived` outputs in the whole
// framework (`derived(|| viewport.size())`, `derived(|| locale)`), so they are
// blessed here rather than left to every consumer.

reflexive_eq!(
    crate::Alignment,
    crate::AlignItems,
    crate::CursorIcon,
    crate::FlexDirection,
    crate::JustifyContent,
    crate::LayoutDirection,
    crate::Locale,
    crate::Orientation,
    crate::ParseLocaleError,
    crate::WidgetId,
);

memo_eq_fields!(Size { width, height });
memo_eq_fields!(Insets {
    top,
    right,
    bottom,
    left
});
memo_eq_fields!(BoxConstraints { min, max });

/// `Affine`'s six coefficients live in a private tuple field, so the field-wise
/// compare goes through the public `as_array` accessor — element-wise via the
/// `[T; N]` impl, so a `NaN` coefficient is still reflexive.
impl MemoEq for crate::Affine {
    #[inline]
    fn memo_eq(&self, other: &Self) -> bool {
        self.as_array().memo_eq(&other.as_array())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Point, Rect};

    #[test]
    fn float_leaf_is_reflexive_on_nan() {
        assert!(f32::NAN.memo_eq(&f32::NAN));
        assert!(f64::NAN.memo_eq(&f64::NAN));
        assert!(!(1.0_f32).memo_eq(&2.0_f32));
    }

    #[test]
    fn geo_primitives_are_reflexive_on_nan() {
        let p = Point::new(f32::NAN, 1.0);
        assert!(p.memo_eq(&p));
        let q = Point::new(f32::NAN, 2.0);
        // The changed sibling field is STILL seen — no over-suppression.
        assert!(!p.memo_eq(&q));

        let s = Size {
            width: f32::NAN,
            height: f32::NAN,
        };
        assert!(s.memo_eq(&s));

        let r = Rect { origin: p, size: s };
        assert!(r.memo_eq(&r));
        assert!(!r.memo_eq(&Rect { origin: q, size: s }));

        let i = Insets {
            top: f32::NAN,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        };
        assert!(i.memo_eq(&i));

        let bc = BoxConstraints { min: s, max: s };
        assert!(bc.memo_eq(&bc));

        let a = crate::Affine::translate(f32::NAN, 0.0);
        assert!(a.memo_eq(&a));
        assert!(!a.memo_eq(&crate::Affine::translate(f32::NAN, 1.0)));
    }

    #[test]
    fn eq_leaves_ride_the_marker() {
        assert!(crate::LayoutDirection::Ltr.memo_eq(&crate::LayoutDirection::Ltr));
        assert!(!crate::LayoutDirection::Ltr.memo_eq(&crate::LayoutDirection::Rtl));
        assert!(crate::Alignment::TopLeft.memo_eq(&crate::Alignment::TopLeft));
    }
}
