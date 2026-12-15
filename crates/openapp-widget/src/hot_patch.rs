//! Hot reload tier 3 — the window-body side of Rust code patching
//! (`openapp_async::hot_patch` is the engine side).
//!
//! - [`hot_body`] runs a body through `subsecond`, so after a patch the body's
//!   new code runs. It is generic ON PURPOSE: `subsecond` swaps code by the
//!   address of a callable's `call_it`, which is compiled where the callable's
//!   type is named — the app crate, the one crate a patch recompiles.
//! - each build records that address; after a patch, a body still at its
//!   launch address was not part of the patch (`Runtime::body_not_patched`).
//! - [`hot_call`] is the same wrapper for app code no body reaches.
//! - [`hot_patch_status`] is the patch state as a signal apps can show.

use openapp_async::hot_patch::{HotPatchEvent, HotPatchStatus};
use openapp_signals::{ReadSignal, Signal};
use std::cell::{Cell, RefCell};

/// Run a window body through `subsecond` (feature `hot-patch`): the latest
/// patched version of the body runs, and the runtime learns the patch address
/// it ran at. A plain call otherwise.
pub(crate) fn hot_body<R>(f: impl FnMut() -> R) -> R {
    patched(f, true)
}

/// Run `f` so a code patch reaches it (feature `hot-patch`, under
/// `dx serve --hot-patch`): after a patch, the patched version of `f` and of
/// everything it calls runs. A plain call otherwise, and in release builds.
///
/// Window bodies already run this way, and so does every closure a body
/// creates (a body reruns after each patch). Use `hot_call` for code no body
/// reaches: an effect, timer or task created once, outside every body (e.g.
/// in `WidgetApp::build`'s state closure), keeps the code it was created with
/// unless it routes its work through here:
///
/// ```ignore
/// let summary = Signal::new(String::new());
/// effect(move || summary.set(hot_call(|| summarize(count.get()))));
/// ```
pub fn hot_call<R>(f: impl FnMut() -> R) -> R {
    patched(f, false)
}

/// Call `f` through `subsecond`; `note` records the patch address it ran at
/// (window bodies only — a `hot_call` inside a body must not overwrite it).
#[cfg(feature = "hot-patch")]
fn patched<R>(f: impl FnMut() -> R, note: bool) -> R {
    // `subsecond` reads a callable exactly the size of a fn pointer AS a fn
    // pointer — a closure capturing one reference would be looked up by the
    // captured address and never patched. The pad keeps every callable wider,
    // and the closure names `wide` WHOLE: `(wide.f)()` alone would capture just
    // the field (closures capture disjoint fields) and drop the pad.
    let mut wide = Wide { f, _pad: [0; 2] };
    let callable = move || {
        let wide = &mut wide;
        (wide.f)()
    };
    assert_not_pointer_sized(&callable);
    let mut hot = subsecond::HotFn::current(callable);
    if note {
        note_body_address(hot.ptr_address().0);
    }
    // `subsecond::call`'s loop: a `HotFnPanic` from a nested stale call
    // unwinds to here and the (now patched) callable runs again.
    loop {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hot.call(()))) {
            Ok(out) => return out,
            Err(payload) if payload.is::<subsecond::HotFnPanic>() => continue,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
}

/// Call `f` (feature `hot-patch` off: a plain call).
#[cfg(not(feature = "hot-patch"))]
fn patched<R>(mut f: impl FnMut() -> R, _note: bool) -> R {
    f()
}

/// A callable plus padding: never the size of a fn pointer.
#[cfg(feature = "hot-patch")]
struct Wide<F> {
    f: F,
    _pad: [u64; 2],
}

/// A compile error (per instantiation) if `subsecond` would read the callable
/// as a fn pointer and never patch it.
#[cfg(feature = "hot-patch")]
fn assert_not_pointer_sized<T>(_: &T) {
    const {
        assert!(
            size_of::<T>() != size_of::<fn()>(),
            "subsecond would call a pointer-sized callable as a fn pointer and never patch it"
        )
    }
}

#[cfg(feature = "hot-patch")]
const _: () = assert!(
    size_of::<Wide<()>>() != size_of::<fn()>() && size_of::<Wide<&u8>>() != size_of::<fn()>(),
    "a padded body is never pointer-sized"
);

thread_local! {
    /// The patch address the last body build ran at (`hot_body` notes it, the
    /// runtime takes it right after the build).
    static BODY_ADDRESS: Cell<Option<u64>> = const { Cell::new(None) };
    /// The patch state apps read ([`hot_patch_status`]).
    static STATUS: RefCell<Option<Signal<HotPatchStatus>>> = const { RefCell::new(None) };
}

#[cfg(feature = "hot-patch")]
#[cfg_attr(debug_assertions, inline(never))]
fn note_body_address(address: u64) {
    BODY_ADDRESS.with(|slot| slot.set(Some(address)));
}

/// The patch address the body that just ran was called at, if it ran through
/// `subsecond`.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn take_body_address() -> Option<u64> {
    BODY_ADDRESS.with(Cell::take)
}

#[cfg_attr(debug_assertions, inline(never))]
fn status_signal() -> Signal<HotPatchStatus> {
    STATUS.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| Signal::new(HotPatchStatus::Off))
            .clone()
    })
}

/// The state of Rust code hot patching (`dx serve --hot-patch`, feature
/// `hot-patch`): [`HotPatchStatus::Off`] in a plain run, otherwise connected,
/// building, failed, or asking for a restart — for a status line in a
/// development build.
pub fn hot_patch_status() -> ReadSignal<HotPatchStatus> {
    status_signal().read_only()
}

/// Fold queued patch events into the status (once per event-loop turn).
pub(crate) fn apply_events(events: &[HotPatchEvent]) {
    if events.is_empty() {
        return;
    }
    let status = status_signal();
    let mut next = status.peek();
    for event in events {
        next = next.after(event);
    }
    if next != status.peek() {
        status.set(next);
    }
}

/// Clear the patch slots on the current thread (test sandbox): the body
/// address and the status signal.
#[cfg(any(test, feature = "__test-support"))]
fn clear_hot_patch_state_for_test() {
    BODY_ADDRESS.with(|slot| slot.set(None));
    STATUS.with(|slot| *slot.borrow_mut() = None);
}

/// Reset the patch state between tests that share a worker thread.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    use openapp_trace::__test_reset::{Affinity, Reset};
    registry.register(Reset::new(
        "openapp_widget::hot_patch::state",
        Affinity::OwnerThread,
        &[
            "openapp_widget::hot_patch::BODY_ADDRESS",
            "openapp_widget::hot_patch::STATUS",
        ],
        clear_hot_patch_state_for_test,
    ))
}
