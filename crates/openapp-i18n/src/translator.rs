//! The translation seam: the [`Translator`] trait, the openapp-owned
//! [`TranslationArgs`] arg map, the process-install slot, and the two free fns
//! ([`translate`] / [`tr`]) every consumer routes through.
//!
//! The seam is deliberately **fluent-free**: no `fluent`/`unic-langid`/`icu`
//! type appears in any public signature here, so the surface does not change
//! with the backend's version. The default backend that fills the slot is
//! `FluentTranslator`, reading `.ftl` bundles.
//!
//! # Install slot (the `openapp-async` spawner precedent)
//!
//! The installed translator lives in a **replaceable** `thread_local!` slot
//! guarded by ONE accessor that `debug_assert_eq!`s the owner `ThreadId` on every
//! read — mirroring `openapp_async::spawner::with_spawner`. It is `thread_local!`,
//! not a `static OnceLock`, precisely because [`Translator`] carries a bare
//! `: 'static` bound (NO `Send + Sync`); a process-global `OnceLock` would demand
//! `Sync` and not compile. The slot is **REPLACEABLE** (a second
//! [`install_translator`] overwrites it), NOT first-install-wins — runtime locale
//! switching and catalog hot reload SWAP the installed translator.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread::{self, ThreadId};

use openapp_geo::{Locale, MemoEq};

/// The seam apps swap to translate a message key into resolved, locale-aware
/// text (default backend: `FluentTranslator` reading `.ftl` bundles).
///
/// The trait carries a bare `: 'static` bound and **NO `Send + Sync`** — the
/// installed impl lives in a `thread_local!` and never crosses a thread (see the
/// module docs). This is why [`install_translator`] stores it in a replaceable
/// `thread_local!`, not a `static OnceLock`.
///
/// No `fluent`/`icu`/`unic-langid` type appears in this signature, so the trait
/// does not change with the backend's version.
///
/// User-implementable: required `translate`, `supported_locales`; every other item has a default.
pub trait Translator: 'static {
    /// Resolve `key` against the active locale's bundles, interpolating `args`.
    ///
    /// Returns a [`Cow<'static, str>`] — in practice [`Cow::Owned`] (the
    /// `'static` bound forbids borrowing transient state out of the translator;
    /// [`Cow::Borrowed`] is reserved for true `'static` fallbacks).
    ///
    /// # The DD1 / drift-G terminal contract
    ///
    /// When `key` is absent from EVERY bundle (including the en-US source), the
    /// impl MUST return the **key literal** and emit a [`log::error!`] — never a
    /// silent return of the id, never a panic, never an empty string. (Strict-CI
    /// release-unreachability is enforced elsewhere, not by the impl.)
    ///
    /// [`Cow<'static, str>`]: std::borrow::Cow
    fn translate(&self, key: &str, args: &TranslationArgs) -> Cow<'static, str>;

    /// The locales this translator has bundles for (the negotiation/fallback
    /// chain is built over this set). `Locale` is `openapp_geo::Locale` (Q1).
    fn supported_locales(&self) -> &[Locale];
}

/// A single positional argument value carried by [`TranslationArgs`].
///
/// Crate-internal — the public surface is the [`TranslationArgs`] builder. The
/// numeric variants are **load-bearing**: `FluentTranslator` converts
/// `I64`/`U64`/`F64` to `FluentValue::Number` so fluent-bundle's transitive CLDR
/// selector picks the correct plural category (Q5). No fluent type leaks into
/// this enum — the `→ FluentValue` conversion is `FluentTranslator`-internal.
/// `pub(crate)` because no public fn takes or returns it (as `pub` it would
/// reach the umbrella root through the `openapp_i18n::*` glob without a
/// public use).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ArgValue {
    /// A string argument (e.g. a name).
    Str(Cow<'static, str>),
    /// A signed integer argument.
    I64(i64),
    /// An unsigned integer argument.
    U64(u64),
    /// A floating-point argument.
    F64(f64),
}

/// The openapp-owned, **fluent-free** argument map passed to
/// [`Translator::translate`].
///
/// An **insertion-order-preserving** name→value map. Ordering is observable (it
/// keeps resolution deterministic — the conformance witness's byte-identical
/// determinism assertion relies on it — and makes error messages stable), so this
/// is a `Vec` of pairs rather than a hashed map.
///
/// The numeric variants flow through to fluent's CLDR plural selector; the public
/// builder never exposes a fluent type (the `→ FluentArgs` conversion is
/// `FluentTranslator`-internal).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TranslationArgs {
    args: Vec<(Cow<'static, str>, ArgValue)>,
}

/// Element-wise `MemoEq` (the **total** equality `openapp_signals::derived`
/// memoizes on). `ArgValue::F64` makes this type float-bearing, so
/// `set_number("count", f64::NAN)` — a real shape, a formatter handed a
/// zero-divided-by-zero ratio — would otherwise compare unequal to ITSELF and
/// permanently defeat the memo of a `TranslationArgs`-valued `derived` (P1).
/// Written here rather than in `memo_eq_impls.rs` because `args` is private to
/// this module.
impl MemoEq for TranslationArgs {
    fn memo_eq(&self, other: &Self) -> bool {
        // Destructure with NO `..` so a new field forces an update here too.
        let TranslationArgs { args } = self;
        // `Vec` forwards element-wise, the pair forwards component-wise, and
        // `Cow<'static, str>` rides the `ReflexiveEq` marker — so ONLY the
        // `ArgValue` leg below decides a float.
        args.memo_eq(&other.args)
    }
}

/// Variant-wise. [`ArgValue::F64`] compares through
/// [`f64`](openapp_geo::MemoEq)'s total equality (so `F64(NaN)` is reflexive);
/// the integer/string variants are already total; a **variant** change always
/// compares unequal, which is the safe direction. Note this is strictly
/// FINER than the `PartialEq` derive — it adds the `NaN ≡ NaN` pair and
/// removes none, so it can never suppress a real argument change.
impl MemoEq for ArgValue {
    fn memo_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (ArgValue::Str(a), ArgValue::Str(b)) => a == b,
            (ArgValue::I64(a), ArgValue::I64(b)) => a == b,
            (ArgValue::U64(a), ArgValue::U64(b)) => a == b,
            (ArgValue::F64(a), ArgValue::F64(b)) => a.memo_eq(b),
            _ => false,
        }
    }
}

impl TranslationArgs {
    /// An empty argument map.
    #[inline]
    pub fn new() -> Self {
        TranslationArgs { args: Vec::new() }
    }

    /// Set a **string** argument `name = value`, preserving insertion order.
    ///
    /// Re-setting an existing `name` overwrites its value in place (the original
    /// insertion position is retained, keeping ordering deterministic).
    pub fn set_str(
        &mut self,
        name: impl Into<Cow<'static, str>>,
        value: impl Into<Cow<'static, str>>,
    ) -> &mut Self {
        self.insert(name.into(), ArgValue::Str(value.into()));
        self
    }

    /// Set a **numeric** argument `name = value`, preserving insertion order.
    /// Accepts every primitive integer and float ([`ArgNumber`]), so a count
    /// passes as it is: `set_number("count", items.len())`.
    ///
    /// The numeric value reaches fluent-bundle's CLDR plural selector in
    /// fluent, so `{ $count }` placeables select the right plural category.
    pub fn set_number(
        &mut self,
        name: impl Into<Cow<'static, str>>,
        value: impl ArgNumber,
    ) -> &mut Self {
        self.insert(name.into(), arg_value_of(value));
        self
    }

    /// Insert (or overwrite-in-place) a name→value pair, preserving order.
    fn insert(&mut self, name: Cow<'static, str>, value: ArgValue) {
        if let Some(slot) = self.args.iter_mut().find(|(n, _)| *n == name) {
            slot.1 = value;
        } else {
            self.args.push((name, value));
        }
    }

    /// Iterate the (name, value) pairs in insertion order.
    ///
    /// Crate-internal — the `FluentTranslator` backend reads this to build its
    /// `FluentArgs`; it is not part of the public surface.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, &ArgValue)> {
        self.args.iter().map(|(n, v)| (n.as_ref(), v))
    }
}

/// The numbers [`TranslationArgs::set_number`] accepts: every primitive integer
/// (`i8`..`i64`, `isize`, `u8`..`u64`, `usize`) and float (`f32`, `f64`).
///
/// Sealed (the supertrait is crate-private): the set is the primitive numbers,
/// and no downstream type can widen it. A signed integer travels as `i64`, an
/// unsigned one as `u64` and a float as `f64`; `i128` / `u128` are not
/// accepted, since a plural selector cannot use more than 64 bits. The conversion method
/// lives on the crate-private supertrait so the crate-internal `ArgValue` does
/// not leak through a public trait method.
//
// `private_bounds` is the intended effect of the sealed-trait idiom: `ArgNumber`
// is `pub` (it appears in `set_number`'s bound) but its `pub(crate) Sealed`
// supertrait is unnameable downstream, which is exactly what seals it. The
// `'static` bound is what lets the crate-private conversion below inspect the
// value as `dyn Any`; every number the seal admits is a primitive anyway.
#[allow(private_bounds)]
pub trait ArgNumber: sealed::Sealed + 'static {}

pub(crate) mod sealed {
    /// Crate-private MARKER supertrait: it seals [`ArgNumber`](super::ArgNumber)
    /// and carries no method, so no contract — public or sealed — names the
    /// crate-internal `ArgValue` (a sealing supertrait's contract
    /// counts as public signature, which would put `ArgValue` on the
    /// umbrella). The conversion lives in
    /// `arg_value_of` instead.
    pub(crate) trait Sealed {}
}

macro_rules! arg_numbers {
    ($($t:ty),*) => {$(
        impl ArgNumber for $t {}
        impl sealed::Sealed for $t {}
    )*};
}
arg_numbers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize, f32, f64);

/// The `→ ArgValue` conversion for the sealed numbers: signed integers widen
/// to `I64`, unsigned to `U64`, floats to `F64` (all lossless; `isize` and
/// `usize` are at most 64 bits on every supported target). Exhaustive by
/// construction: the `arg_numbers!` list above is the whole sealed set and
/// nothing downstream can add an impl, so the final arm is unreachable — a new
/// number in that list must add its arm here.
fn arg_value_of<N: ArgNumber>(value: N) -> ArgValue {
    let any: &dyn std::any::Any = &value;
    macro_rules! widen {
        ($($t:ty => $variant:ident as $wide:ty),* $(,)?) => {
            $(if let Some(n) = any.downcast_ref::<$t>() {
                return ArgValue::$variant(<$wide>::from(*n));
            })*
        };
    }
    widen!(
        i8 => I64 as i64, i16 => I64 as i64, i32 => I64 as i64, i64 => I64 as i64,
        u8 => U64 as u64, u16 => U64 as u64, u32 => U64 as u64, u64 => U64 as u64,
        f32 => F64 as f64, f64 => F64 as f64,
    );
    if let Some(n) = any.downcast_ref::<isize>() {
        return ArgValue::I64(i64::try_from(*n).expect("isize is at most 64 bits"));
    }
    if let Some(n) = any.downcast_ref::<usize>() {
        return ArgValue::U64(u64::try_from(*n).expect("usize is at most 64 bits"));
    }
    unreachable!("ArgNumber is sealed to the primitive integers and floats")
}

thread_local! {
    // The REPLACEABLE install slot. Stores the OWNER ThreadId alongside the boxed
    // translator so every read can debug_assert current == owner — the spawner.rs
    // guard requirement (storing a bare `: 'static` non-Sync trait object in a
    // `static`/`OnceLock` would not compile, so a debug ThreadId assert guards the
    // thread_local! slot against being read off the install thread). REPLACEABLE
    // (overwrite on re-install), NOT first-install-wins.
    static TRANSLATOR: RefCell<Option<(ThreadId, Rc<dyn Translator>)>> =
        const { RefCell::new(None) };

    /// Every [`install_translator`] on this thread, counted (see
    /// [`install_count`]).
    static INSTALLS: Cell<u64> = const { Cell::new(0) };

    /// Whether the installed translator is the FRAMEWORK's default:
    /// set by [`install_default_translator`], cleared by every
    /// [`install_translator`]. It is what tells an app's catalogs from the
    /// compiled-in widget catalogs the bootstrap filled an empty slot with —
    /// a property of the installed translator, not of which app got there first.
    static TRANSLATOR_IS_DEFAULT: Cell<bool> = const { Cell::new(false) };
}

/// THE single guarded accessor — no call path may skip the `ThreadId` assert.
///
/// The indirection is **load-bearing**: it puts the `debug_assert_eq!` in ONE
/// place so the thread-affinity guard cannot be circumvented by a second read
/// path (the spawner precedent). `f` is invoked with `Some(&dyn Translator)` when
/// a translator is installed, `None` otherwise — the free fns apply the drift-G
/// no-translator fallback on `None`.
fn with_translator<R>(f: impl FnOnce(Option<&dyn Translator>) -> R) -> R {
    // The thread-local is named only in the non-generic fn below (tests/misc_12/conf_tls_outside_hot_patches.rs).
    let mut f = Some(f);
    let mut out = None;
    with_translator_dyn(&mut |t| {
        out = Some((Option::take(&mut f)
            .expect("with_translator_dyn runs its closure once"))(
            t
        ))
    });
    out.expect("with_translator_dyn ran its closure")
}

#[cfg_attr(debug_assertions, inline(never))]
fn with_translator_dyn(f: &mut dyn FnMut(Option<&dyn Translator>)) {
    TRANSLATOR.with(|slot| {
        let b = slot.borrow();
        match b.as_ref() {
            Some((owner, t)) => {
                debug_assert_eq!(
                    thread::current().id(),
                    *owner,
                    "Translator slot dereferenced off the install thread"
                );
                f(Some(t.as_ref()))
            }
            None => f(None),
        }
    })
}

/// Install (or **replace**) the process translator — the ONE install door
/// (the umbrella re-exports it as `openapp::install_translator`).
///
/// Takes a shareable `Rc<dyn Translator>`: the ownership a host app holds
/// when one translator serves several windows or is swapped on hot reload; the
/// slot keeps a clone. **Rc, not Arc, on purpose**:
/// the slot is a main-thread `thread_local!` and [`Translator`] is deliberately
/// not `Send + Sync` (the reference `FluentTranslator` holds `!Send` ICU data),
/// so an `Arc` would buy no sharing and cost a `clippy::arc_with_non_send_sync`
/// allow at every install. A translator built for a reload is built ON the main
/// thread (the hot-reload watcher posts a unit `ReloadReady`, never a
/// translator). Overwrites the slot — a second call swaps the installed
/// translator (the REPLACEABLE contract C9 hot-reload / runtime locale
/// switching depend on), and records the current thread as the owner. Not
/// first-install-wins.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_translator(translator: Rc<dyn Translator>) {
    TRANSLATOR.with(|slot| *slot.borrow_mut() = Some((thread::current().id(), translator)));
    TRANSLATOR_IS_DEFAULT.with(|d| d.set(false));
    INSTALLS.with(|n| n.set(n.get() + 1));
}

/// How many translators this thread has installed. The `.ftl` watch compares
/// it with the count after its own install: a different count means someone
/// installed another translator since, and the watch steps aside.
#[cfg(feature = "hot-reload")]
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn install_count() -> u64 {
    INSTALLS.with(Cell::get)
}

/// Install (or replace) the process translator as the **framework's default**
/// — the compiled-in widget catalogs the bootstrap installs when the app did
/// not install its own.
///
/// The same slot as [`install_translator`], marked so
/// [`installed_translator_is_default`] can tell it from an app's translator.
/// Apps install theirs with [`install_translator`] (or the umbrella's
/// `WidgetApp::translations`), never with this.
#[cfg_attr(debug_assertions, inline(never))]
pub fn install_default_translator(translator: Rc<dyn Translator>) {
    install_translator(translator);
    TRANSLATOR_IS_DEFAULT.with(|d| d.set(true));
}

/// Whether the installed translator is the framework's default
/// ([`install_default_translator`]) — `false` when no translator is installed
/// or when the app installed its own.
// AP#11-DEFERRED: production caller is the umbrella `crates/openapp/src/widget_app.rs::WidgetApp::new` (card w5-85); the audit's framework-caller scope is the dash-suffixed `crates/openapp-*/src` trees, which excludes the umbrella.
#[cfg_attr(debug_assertions, inline(never))]
pub fn installed_translator_is_default() -> bool {
    is_translator_installed() && TRANSLATOR_IS_DEFAULT.with(Cell::get)
}

/// Report whether a translator is currently installed in this thread's slot.
///
/// Reads the same REPLACEABLE `thread_local!` slot [`install_translator`]
/// writes and [`translate`] reads: `true` between an `install_translator` call
/// and thread exit, `false` on a fresh thread that has never installed one (the
/// state in which [`translate`] applies the drift-G key-literal fallback).
///
/// The framework bootstrap uses this to install its compiled-in default catalog
/// ONLY when an app has not already installed its own translator — a
/// first-install-wins *default* layered under the REPLACEABLE explicit-install
/// contract, never clobbering an app-supplied translator. It is a plain slot
/// read (no `ThreadId` deref), so it is safe to call before any install.
#[cfg_attr(debug_assertions, inline(never))]
pub fn is_translator_installed() -> bool {
    TRANSLATOR.with(|slot| slot.borrow().is_some())
}

/// The installed translator's catalog locales
/// ([`Translator::supported_locales`]), in its table order — empty when no
/// translator is installed.
///
/// This is the catalog table the umbrella reduces into its negotiation set
/// ([`negotiation_locales`](crate::negotiation_locales)): the
/// shipped locales are read from what is installed, never from a second list.
// AP#11-DEFERRED: production caller is the umbrella `crates/openapp/src/widget_app.rs::WidgetApp::new` (card w5-85); the audit's framework-caller scope is the dash-suffixed `crates/openapp-*/src` trees, which excludes the umbrella.
pub fn installed_translator_locales() -> Vec<Locale> {
    with_translator(|t| {
        t.map(|t| t.supported_locales().to_vec())
            .unwrap_or_default()
    })
}

/// Resolve `key` against the installed [`Translator`], interpolating `args`.
///
/// **The canonical runtime entrypoint** the `tr!` macro expansion targets (ruling
/// R6; I18N.md:71). Reads the install slot via the single guarded accessor and
/// delegates to [`Translator::translate`].
///
/// # The DD1 / drift-G terminal contract
///
/// If **no translator is installed**, this applies the terminal contract directly
/// — returns the **key literal** and emits a [`log::error!`]. It never panics: a
/// `tr` before install loudly degrades rather than aborting. (When a translator
/// IS installed, the all-bundles-miss case is handled inside the impl, which
/// returns the same key-literal + `log::error` observable.)
pub fn translate(key: &str, args: &TranslationArgs) -> Cow<'static, str> {
    with_translator(|t| match t {
        Some(t) => t.translate(key, args),
        None => missing_key_fallback(key),
    })
}

/// Free-fn alias of [`translate`] (CRATES.md surface name; the C2 conformance
/// witness driver). Defined as a call to [`translate`] so the macro-target fn and
/// the witness-driver fn can never diverge (ruling R6).
#[inline]
pub fn tr(key: &str, args: &TranslationArgs) -> Cow<'static, str> {
    translate(key, args)
}

/// The drift-G terminal fallback: return the key literal and emit a loud
/// `log::error`.
///
/// Authored ONCE here so the absent-key error-count delta is exactly +1 per
/// missing call (the conformance witness's assertion (3) checks this). Used by the
/// free fns when no translator is installed; the installed-but-all-bundles-miss
/// case produces the identical observable inside the impl.
fn missing_key_fallback(key: &str) -> Cow<'static, str> {
    log::error!(
        "i18n: translation key {key:?} is absent from every bundle (no translator installed); \
         returning the key literal as the terminal fallback"
    );
    Cow::Owned(key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-rolled translator that returns a fixed sentinel for any key — the
    /// slot-routing micro-proof (gate 2). Stands in for `FluentTranslator` (which
    /// is the production implementation) so the slot/free-fn path can be proven locally.
    struct SentinelTranslator {
        sentinel: &'static str,
        locales: Vec<Locale>,
    }
    impl Translator for SentinelTranslator {
        fn translate(&self, _key: &str, _args: &TranslationArgs) -> Cow<'static, str> {
            Cow::Borrowed(self.sentinel)
        }
        fn supported_locales(&self) -> &[Locale] {
            &self.locales
        }
    }

    /// Gate 2 — the slot routing leg: an installed `Translator` is reached by the
    /// free fn `tr()`. Reverting the slot write or the `with_translator` read path
    /// breaks this (it falls through to the key-literal fallback).
    #[test]
    fn tr_routes_through_the_installed_translator() {
        install_translator(Rc::new(SentinelTranslator {
            sentinel: "ROUTED-SENTINEL",
            locales: vec![Locale::EN_US],
        }));
        let args = TranslationArgs::new();
        assert_eq!(tr("any-key", &args).as_ref(), "ROUTED-SENTINEL");
        // `translate` and `tr` are the same path (R6 alias).
        assert_eq!(translate("any-key", &args).as_ref(), "ROUTED-SENTINEL");
    }

    /// Gate 4 — replaceable-slot semantics: a second `install_translator`
    /// OVERWRITES the slot (NOT first-install-wins). This is the contract C9
    /// hot-reload swaps against.
    #[test]
    fn second_install_replaces_the_first() {
        install_translator(Rc::new(SentinelTranslator {
            sentinel: "FIRST",
            locales: vec![Locale::EN_US],
        }));
        install_translator(Rc::new(SentinelTranslator {
            sentinel: "SECOND",
            locales: vec![Locale::EN_US],
        }));
        assert_eq!(tr("k", &TranslationArgs::new()).as_ref(), "SECOND");
    }

    /// `TranslationArgs` preserves insertion order, and re-setting a name
    /// overwrites in place (determinism precondition for the conformance witness).
    #[test]
    fn translation_args_preserve_insertion_order_and_overwrite_in_place() {
        let mut args = TranslationArgs::new();
        args.set_str("first", "1");
        args.set_number("second", 2i64);
        args.set_str("first", "1-updated");
        let collected: Vec<(&str, ArgValue)> = args.iter().map(|(n, v)| (n, v.clone())).collect();
        assert_eq!(
            collected,
            vec![
                ("first", ArgValue::Str(Cow::Borrowed("1-updated"))),
                ("second", ArgValue::I64(2)),
            ]
        );
    }

    /// `set_number` carries each numeric width through to the right `ArgValue`
    /// variant (the CLDR-plural-selector precondition).
    #[test]
    fn set_number_carries_each_numeric_width() {
        let mut args = TranslationArgs::new();
        args.set_number("i", -3i64);
        args.set_number("u", 7u64);
        args.set_number("f", 2.5f64);
        let vals: Vec<ArgValue> = args.iter().map(|(_, v)| v.clone()).collect();
        assert_eq!(
            vals,
            vec![ArgValue::I64(-3), ArgValue::U64(7), ArgValue::F64(2.5)]
        );
    }
}
