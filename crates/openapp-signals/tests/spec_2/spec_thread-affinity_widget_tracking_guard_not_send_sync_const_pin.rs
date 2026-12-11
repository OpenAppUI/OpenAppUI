//! SPEC WITNESS (area: Thread-affinity & Send/Sync — exhaustive).
//! Gap G-C: `WidgetTrackingGuard` has NO always-compiled `tests/` const
//! pin for `!Send`/`!Sync`.
//!
//! `WidgetTrackingGuard` is public (lib.rs:40 `pub use runtime::{...,
//! WidgetTrackingGuard}`) and is `!Send + !Sync` via its
//! `_priv: PhantomData<*const ()>` marker (src/runtime.rs:768). The ONLY
//! pins today are the two `compile_fail` LIBRARY doctests at
//! src/runtime.rs:744-754. Those run under `--doc`, never under
//! `cargo test --test ...`; this file makes the contract a `tests/`-level
//! always-compiled const pin so the harden_/seam_ suite catches a marker
//! regression directly.
//!
//! Why this matters: the guard's `Drop` pops the thread-local
//! WIDGET_TRACKING_STACK (src/runtime.rs:771-779). If the marker were ever
//! removed (e.g. someone adds a `String` diagnostic field — the exact
//! hazard the marker's own doc-comment at src/runtime.rs:764-767 warns
//! about), the guard would auto-derive `Send + Sync`, letting it cross to a
//! worker thread and pop the WRONG thread's stack. This pin forbids that at
//! the type level.
//!
//! Band-aid immunity (AP#15): the load-bearing observable is the COMPILE of
//! the `assert_not_send!`/`assert_not_sync!` const items (the autoref-
//! specialization negative-trait trick — same mechanism as W5/W6 and
//! `static_assertions::assert_not_impl_all!`). Removing the marker makes
//! both impls apply, the associated-fn reference ambiguous, and the FILE
//! FAILS TO COMPILE. No return value / flipped bool / trace proxy.
//!
//! Classification: GREEN_COVERAGE. No `src/` change.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   spec_thread-affinity_widget_tracking_guard_not_send_sync_const_pin`

use openapp_signals::WidgetTrackingGuard;

macro_rules! assert_not_send {
    ($t:ty) => {
        const _: fn() = || {
            trait AmbiguousIfSend<A> {
                fn _i() {}
            }
            impl<T: ?Sized> AmbiguousIfSend<()> for T {}
            #[allow(dead_code)]
            struct Invalid;
            impl<T: ?Sized + Send> AmbiguousIfSend<Invalid> for T {}
            let _ = <$t as AmbiguousIfSend<_>>::_i;
        };
    };
}
macro_rules! assert_not_sync {
    ($t:ty) => {
        const _: fn() = || {
            trait AmbiguousIfSync<A> {
                fn _i() {}
            }
            impl<T: ?Sized> AmbiguousIfSync<()> for T {}
            #[allow(dead_code)]
            struct Invalid;
            impl<T: ?Sized + Sync> AmbiguousIfSync<Invalid> for T {}
            let _ = <$t as AmbiguousIfSync<_>>::_i;
        };
    };
}

// THE load-bearing compile-time proofs. Removing the `PhantomData<*const
// ()>` marker (src/runtime.rs:768) flips either of these to a compile error.
assert_not_send!(WidgetTrackingGuard); // compiles iff WidgetTrackingGuard: !Send
assert_not_sync!(WidgetTrackingGuard); // compiles iff WidgetTrackingGuard: !Sync

#[test]
fn widget_tracking_guard_is_neither_send_nor_sync() {
    // Reaching this line means the two negative-trait `const _` assertions
    // above compiled — i.e. WidgetTrackingGuard is neither Send nor Sync.
    //
    // Sanity anchors confirm the macros are not vacuously rejecting
    // everything: a known-`!Send`/`!Sync` std type compiles, the contract
    // is not trivially true.
    assert_not_send!(std::rc::Rc<i32>);
    assert_not_sync!(std::cell::Cell<i32>);
}
