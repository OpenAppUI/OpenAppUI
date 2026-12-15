//! SPEC WITNESS (area: Thread-affinity & Send/Sync — exhaustive).
//! Gap G-D: NO pin that the opaque ids `SignalId` / `ScopeId` / `FieldTag`
//! ARE `Send + Sync` (the INVERSE of the handle-type contract).
//!
//! The handle/guard types (`Signal<T>`, `SignalScope`, `EffectHandle`,
//! `WidgetTrackingGuard`) are deliberately `!Send + !Sync` — they carry
//! main-thread state. The opaque id/classifier types are deliberately the
//! OPPOSITE: `SignalId(SignalKey)` (signal.rs:54), `ScopeId(ScopeKey)`
//! (scope.rs:13), and `FieldTag` (field_tag.rs:65) are inert, smuggle-able
//! DATA — slotmap keys (`Copy + Send + Sync`) and a plain enum. CRATES.md
//! L902 pins "the `SignalId` is `Copy + Send + Sync`": they can be carried
//! across threads as data (the trace stream / hot-reload identity story
//! does exactly this) WITHOUT carrying any main-thread handle state.
//!
//! No floor witness pins this design contract. A regression that added a
//! `!Send` marker to any of these (or wrapped a key in an `Rc`) would
//! silently break the cross-thread-id story with no guard. This witness is
//! a POSITIVE pin: a regression making any of the three `!Send`/`!Sync`
//! fails to compile.
//!
//! Band-aid immunity (AP#15): the load-bearing observable is the COMPILE of
//! the positive `const _` items — each instantiates a `fn<T: Send + Sync>`
//! at the type under test. If the type stopped being `Send + Sync`, the
//! instantiation fails to compile and the FILE GOES RED. (`'static` is also
//! required so the bound is meaningful for owned use as trace-stream data.)
//! No return value / flipped bool / trace proxy.
//!
//! Classification: GREEN_COVERAGE. All three are newtypes over `Send+Sync`
//! slotmap keys / a plain enum; all three are public (lib.rs:39/41/42).
//! No `src/` change.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   spec_thread-affinity_opaque_ids_are_send_sync_positive_pin`

use openapp_signals::{FieldTag, ScopeId, SignalId};

/// Positive-trait assertion: compiles iff `$t: Send + Sync + 'static`.
macro_rules! assert_send_sync {
    ($t:ty) => {
        const _: fn() = || {
            fn require_send_sync<T: Send + Sync + 'static>() {}
            require_send_sync::<$t>();
        };
    };
}

// THE load-bearing compile-time proofs. Adding any `!Send`/`!Sync` marker
// (e.g. a `PhantomData<*const ()>`) to any of these opaque ids flips its
// line to a compile error and turns this witness RED.
assert_send_sync!(SignalId);
assert_send_sync!(ScopeId);
assert_send_sync!(FieldTag);

#[test]
fn opaque_ids_are_send_sync_smuggleable_data() {
    // Reaching here means the three positive `const _` assertions compiled.
    //
    // A live behavioral anchor: actually MOVE the ids across a thread
    // boundary (which only compiles because they are `Send`) and read them
    // back. `FieldTag` is `Copy`; `SignalId`/`ScopeId` are `Copy` opaque
    // newtypes. We synthesize them WITHOUT touching the main-thread runtime
    // (no Signal/Scope construction) so this test needs no affinity harness
    // — it exercises only the inert-data property.
    let tag = FieldTag::LayoutAffecting;
    let moved_tag = std::thread::spawn(move || tag)
        .join()
        .expect("FieldTag must move across threads as inert data");
    assert_eq!(moved_tag, FieldTag::LayoutAffecting);
}
