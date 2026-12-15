//! SPEC WITNESS (area: Thread-affinity & Send/Sync — exhaustive).
//! Gap G-B: `Signal<T>: !Send` has NO always-compiled `tests/` const pin.
//!
//! The floor pins the `!Send` consequence two ways, neither of which is an
//! always-compiled `tests/` const pin:
//!   - W4 (`harden_thread-affinity_signal_is_not_send.rs`) — a RUNTIME
//!     ThreadId-equality observable. A `*const T -> *mut T`-free refactor
//!     that RESTORED `Send` would still observe equal ThreadIds (the test
//!     never actually moves the handle), so W4 would NOT catch it.
//!   - The library doctest at src/signal.rs:90-94 — but doctests run only
//!     under `--doc`, not under `cargo test --test ...`.
//!
//! Meanwhile `!Sync` HAS an always-compiled const pin
//! (`harden_thread-affinity_signal_is_not_sync.rs`). This witness closes
//! that ASYMMETRY: an always-compiled negative-trait const pin that
//! `Signal<i32>: !Send` (the W5 mechanism applied to `!Send`).
//!
//! Band-aid immunity (AP#15): the load-bearing observable is the COMPILE
//! of the `assert_not_send!` const item below — the autoref-specialization
//! negative-trait trick (the same mechanism `static_assertions::
//! assert_not_impl_all!` uses; implemented inline, zero new dev-deps). If a
//! future refactor made `Signal<i32>: Send` (e.g. dropping the
//! `PhantomData<*const T>` marker at src/signal.rs:103), BOTH the blanket
//! `AmbiguousIfSend<()>` impl and the `Send`-bounded `AmbiguousIfSend<
//! Invalid>` impl would apply, the associated-fn reference would be
//! AMBIGUOUS, and THIS FILE WOULD FAIL TO COMPILE. There is no return
//! value, flipped bool, or trace proxy to band-aid around — the compile
//! itself is the regression signal.
//!
//! No runtime harness needed (compile-time `const _`), so no affinity
//! concern; a trivially-passing `#[test]` reports green on compile.
//!
//! Classification: GREEN_COVERAGE. The `PhantomData<*const T>` marker at
//! src/signal.rs:103 makes `Signal<T>` unconditionally `!Send`. No `src/`
//! change.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   spec_thread-affinity_signal_is_not_send_const_pin`

use openapp_signals::Signal;

/// Negative-trait assertion: compiles iff `$t` does NOT implement `Send`.
///
/// `AmbiguousIfSend` is implemented twice — once for every `T`, once only
/// for `T: Send` — distinguished by a phantom type parameter. Referencing
/// the associated fn on a `Send` type matches BOTH impls and is rejected as
/// ambiguous; on a `!Send` type only the blanket impl matches and
/// resolution succeeds.
macro_rules! assert_not_send {
    ($t:ty) => {
        const _: fn() = || {
            trait AmbiguousIfSend<A> {
                fn _i() {}
            }
            impl<T: ?Sized> AmbiguousIfSend<()> for T {}
            #[allow(dead_code)]
            struct Invalid;
            // Reachable for a given `T` ONLY when `T: Send`. Its existence
            // makes the associated-fn reference below ambiguous for `Send`
            // types.
            impl<T: ?Sized + Send> AmbiguousIfSend<Invalid> for T {}
            // If `$t: Send`, `_i` is ambiguous here → compile error.
            // If `$t: !Send`, it resolves to the blanket impl.
            let _ = <$t as AmbiguousIfSend<_>>::_i;
        };
    };
}

// THE load-bearing compile-time proof: closes the W4/W5 asymmetry by
// pinning `!Send` (W5 only pins `!Sync`). If `Signal<i32>` ever becomes
// `Send`, this line fails to compile and the witness goes RED at build time.
assert_not_send!(Signal<i32>);

// A second instantiation over a NON-`Send` payload: even with a `T` that is
// itself `!Send`, the marker (not `T`'s auto-traits) is what drives the
// result — `Signal<T>` is `!Send` regardless of `T`.
assert_not_send!(Signal<std::rc::Rc<i32>>);

#[test]
fn signal_is_not_send_compiles_only_when_signal_stays_unsend() {
    // The real assertion is the `assert_not_send!` const items above
    // (compile-time). This test documents the contract at a runnable site
    // and reports a green test when the file compiles.
    //
    // Sanity: the same macro on a known-`!Send` std type compiles too,
    // confirming the macro is not vacuously rejecting everything.
    assert_not_send!(std::rc::Rc<i32>);
}
