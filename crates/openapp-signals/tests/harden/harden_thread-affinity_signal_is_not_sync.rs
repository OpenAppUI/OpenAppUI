//! W5 (gap G4) — HARDENING WITNESS: `Signal<T>` is `!Sync`. This gap was
//! previously UNPINNED: the library doctests cover `!Send` only
//! (src/signal.rs:90-94); there is no `!Sync` doctest for `Signal<T>`
//! (the asymmetry noted in the audit — `WidgetTrackingGuard` HAS a
//! `!Sync` doctest at src/runtime.rs:749-753, but `Signal<T>` does not).
//!
//! `Signal<T>` is `!Sync` because `PhantomData<*const T>` is `!Sync`
//! (a raw pointer is neither `Send` nor `Sync`) — src/signal.rs:99-104.
//! A future `*const T -> AtomicPtr`/`Cell`/`UnsafeCell`-free refactor
//! could silently restore `Sync`; this witness catches that.
//!
//! Band-aid immunity / why not a doctest: doctests inside an integration
//! test file (`tests/*.rs`) are never extracted or run by `cargo test`,
//! so a `compile_fail` doctest here would be an inert false-green. This
//! file instead uses an ALWAYS-COMPILED negative-trait assertion (the
//! autoref-specialization disambiguation trick, the same mechanism
//! `static_assertions::assert_not_impl_all!` uses — implemented inline,
//! zero new dev-deps):
//!
//!   Two trait impls of `AmbiguousIfSync` are provided — a blanket one
//!   for all `T`, and one bounded on `Sync`. If `Signal<i32>: Sync`,
//!   BOTH impls apply to it, the associated-fn reference is AMBIGUOUS,
//!   and THIS FILE FAILS TO COMPILE. If `Signal<i32>: !Sync` (the
//!   contract), only the blanket impl applies, resolution succeeds, and
//!   the file compiles. The compile itself is the load-bearing,
//!   regression-proof observable — there is no return value or bool to
//!   band-aid around.
//!
//! This needs no runtime harness (it is a compile-time `const _` check),
//! so there is no affinity concern and no `--test-threads=1` requirement
//! for the assertion itself. A trivially-passing `#[test]` is included so
//! the binary reports a green test when it compiles.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   harden_thread-affinity_signal_is_not_sync`

use openapp_signals::Signal;

/// Negative-trait assertion: compiles iff `$t` does NOT implement `Sync`.
///
/// Mechanism: `AmbiguousIfSync` is implemented twice — once for every
/// `T`, once only for `T: Sync` — with the impls distinguished by a
/// phantom type parameter. Referencing the associated fn on a `Sync`
/// type matches BOTH impls and is rejected as ambiguous; on a `!Sync`
/// type only the blanket impl matches and resolution succeeds.
macro_rules! assert_not_sync {
    ($t:ty) => {
        const _: fn() = || {
            trait AmbiguousIfSync<A> {
                fn _some_item() {}
            }
            impl<T: ?Sized> AmbiguousIfSync<()> for T {}
            // SAFETY/soundness: this second impl is reachable for a given
            // `T` ONLY when `T: Sync`. Its mere existence makes the
            // associated-fn reference below ambiguous for `Sync` types.
            #[allow(dead_code)]
            struct Invalid;
            impl<T: ?Sized + Sync> AmbiguousIfSync<Invalid> for T {}

            // If `$t: Sync`, `_some_item` is ambiguous here → compile
            // error. If `$t: !Sync`, it resolves to the blanket impl.
            let _ = <$t as AmbiguousIfSync<_>>::_some_item;
        };
    };
}

// THE load-bearing compile-time proof. If `Signal<i32>` ever becomes
// `Sync`, this line fails to compile and the witness goes RED at build
// time.
assert_not_sync!(Signal<i32>);

#[test]
fn signal_is_not_sync_compiles_only_when_signal_stays_unsync() {
    // The real assertion is the `assert_not_sync!` above (compile-time).
    // This test exists so the binary reports a green test on success and
    // documents the contract at a runnable site.
    //
    // Sanity: the same macro on a known-`!Sync` std type compiles too,
    // confirming the macro itself is not vacuously rejecting everything.
    assert_not_sync!(std::rc::Rc<i32>);
}
