//! W6 (gaps G5, G6) — HARDENING WITNESS: the model-facing CONSUMED types
//! `EffectHandle` (src/effect.rs) and `SignalScope` (src/scope.rs) are now
//! ENFORCED `!Send + !Sync` (everything in this crate is main-thread-pinned
//! per ARCH §4.3:734). Each carries a `PhantomData<*const ()>` marker:
//!
//!   - `EffectHandle { key: Option<ComputationKey>, _marker: PhantomData<*const ()> }`
//!   - `SignalScope   { key: ScopeKey, _marker: PhantomData<*const ()> }`
//!
//! `ComputationKey` / `ScopeKey` are `slotmap::new_key_type!` newtypes
//! (src/graph.rs:25-36) — `Copy + Send + Sync`. WITHOUT a marker both structs
//! would auto-derive `Send + Sync`, letting a model author move an
//! `EffectHandle` (or `SignalScope`) to a worker thread and drop it there,
//! where its `Drop` reaches into the thread-local runtime
//! (src/effect.rs / src/scope.rs) on the WRONG thread. The
//! `PhantomData<*const ()>` marker statically forbids that (the same
//! `forbid(unsafe_code)`-friendly mechanism as `Signal<T>`'s marker and
//! `WidgetTrackingGuard`, src/runtime.rs:762-768).
//!
//! Classification: REAL_BUG_FIX (B2). This witness pins the ENFORCED
//! contract (`!Send`/`!Sync`) and now passes against the fixed source.
//!
//! Band-aid immunity: the load-bearing observable is the COMPILE of the
//! `assert_not_send!`/`assert_not_sync!` const checks below (the
//! always-compiled autoref-specialization negative-trait assertion, same
//! mechanism as W5 / `static_assertions::assert_not_impl_all!`). If the
//! marker were ever removed from either struct, these const items would
//! FAIL TO COMPILE — the strongest possible regression signal. They replace
//! the original PART-A `thread::spawn(move ...)` repros, which can no longer
//! be written at all: a `!Send` type cannot be moved into a spawned thread,
//! so those repros would not compile and have been removed in favor of these
//! strictly-stronger, always-compiled negative-trait pins.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   harden_thread-affinity_consumed_types_not_send_sync -- --test-threads=1`

#![allow(unused_imports)]

use openapp_signals::{EffectHandle, SignalScope};

// ===========================================================================
// COMPILE-TIME contract assertions. These encode the ENFORCED
// `!Send`/`!Sync` contract via the always-compiled negative-trait trick.
// They compile iff the type is NOT `Send` (resp. NOT `Sync`): if the type
// were `Send`, BOTH `AmbiguousIfSend<()>` and `AmbiguousIfSend<Invalid>`
// would apply and the `_i` resolution would be ambiguous, breaking the
// build. The post-B2 marker makes both `EffectHandle` and `SignalScope`
// `!Send + !Sync`, so these resolve unambiguously and the file compiles —
// the GREEN, band-aid-immune contract pin.
// ===========================================================================

macro_rules! assert_not_send {
    ($t:ty) => {
        const _: fn() = || {
            trait AmbiguousIfSend<A> {
                fn _i() {}
            }
            impl<T: ?Sized> AmbiguousIfSend<()> for T {}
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
            struct Invalid;
            impl<T: ?Sized + Sync> AmbiguousIfSync<Invalid> for T {}
            let _ = <$t as AmbiguousIfSync<_>>::_i;
        };
    };
}

assert_not_send!(EffectHandle); // compiles iff EffectHandle: !Send
assert_not_sync!(EffectHandle); // compiles iff EffectHandle: !Sync
assert_not_send!(SignalScope); // compiles iff SignalScope: !Send
assert_not_sync!(SignalScope); // compiles iff SignalScope: !Sync

/// A no-op runtime test so the file still produces a green test result (the
/// real, load-bearing contract is the compile of the `const _` items above).
#[test]
fn consumed_types_are_not_send_or_sync_compile_time_pin() {
    // Reaching this line means the four negative-trait `const _` assertions
    // above compiled — i.e. neither `EffectHandle` nor `SignalScope` is
    // `Send`/`Sync`. Nothing to do at runtime.
}
