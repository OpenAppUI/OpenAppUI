//! COMPOSITION GAP WITNESS — DD5 notify-guard INDEPENDENCE across composed
//! re-emit depth (Stage-B, subsystem `composition`).
//!
//! Each proxy owns a SEPARATE `Notifier` with its own `notifying` re-entrancy
//! flag. A 2-deep stack (`Filtered<Sorted<VecModel>>`) therefore notifies
//! through N nested notifiers when ONE inner mutation propagates: the inner
//! VecModel's notify fires the Sorted listener, whose own notify fires the
//! Filtered listener, whose own notify fires the witness's downstream listener.
//!
//! The Stage-A audit flagged that NO composition test asserts:
//!   (1) the DD5 guard stays clear across nested re-emit depth (a SHARED/global
//!       flag would false-trip the second nested notify), AND
//!   (2) a panicking downstream listener does not wedge an upstream proxy's flag
//!       — i.e. each proxy's `NotifyGuard` resets `notifying` on a listener
//!       panic, so a SUBSEQUENT mutation still propagates through every layer.
//!
//! This mirrors `subscription::tests::panicking_listener_does_not_leave_the_\
//! notifying_flag_stuck` but across the 2-deep proxy stack.
//!
//! # Band-aid-immune observables (never a bare bool / return)
//!   * a real fire-COUNTER on a non-panicking downstream listener bumped by the
//!     post-panic mutation (a `Cell<usize>`), AND
//!   * a post-panic full `item()` sweep of the OUTER proxy that reflects the
//!     later mutation (proving propagation reached the top, not just that no
//!     panic escaped).
//!
//! No production file is touched.

#![allow(clippy::type_complexity)]

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::Cell;
use std::cmp::Ordering;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use common::full_sweep;
use openapp_model::{
    FilteredListModel, ListChange, ListModel, SortedListModel, Subscription, VecModel,
};

// ---------------------------------------------------------------------------
// Shared source: an `Rc<VecModel<i32>>` behind a delegating handle, so a proxy
// subscribes into the registry the witness drives.
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);

impl SharedVec {
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
    }
    fn push(&self, v: i32) {
        self.0.push(v);
    }
}

impl ListModel for SharedVec {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedVec {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

type Pred = fn(&i32) -> bool;

fn asc(a: &i32, b: &i32) -> Ordering {
    a.cmp(b)
}

// ===========================================================================
// GAP 26 — DD5 notify-guard independence across a 2-deep stack.
//
// Filtered<Sorted<VecModel>> keep-even asc over [4, 2, 6]. A downstream
// listener on the OUTER Filtered PANICS the first time it fires (a one-shot via
// a Cell). Driving an inner push(8) propagates inner->Sorted->Filtered->the
// panicking listener; per-listener panic containment (subscription.rs) keeps
// delivery complete at each layer (the spy still fires), then re-raises the
// first payload after the pass — so the panic DOES propagate back out through
// the nested notifies, but only after each layer finished delivering and its
// NotifyGuard reset its own `notifying`.
//
// We then drive a SECOND inner push(10) (non-panicking now). If ANY layer's
// notifying flag were left stuck (a shared/global flag, or a guard that fails
// to reset on panic), the second push would be silently muted at that layer:
//   - the non-panicking spy listener would NOT be bumped, AND
//   - the outer sweep would NOT reflect the second push.
// Both observables are asserted.
//
// kills_mutant: a shared/global notifying flag (false-trips on the second
// nested notify). A Notifier not restoring the flag on listener panic across
// layers.
// ===========================================================================
#[test]
fn panicking_downstream_listener_does_not_wedge_any_proxy_layer() {
    let src = SharedVec::from(vec![4, 2, 6]);
    let driver = src.clone();
    let sorted: SortedListModel<SharedVec> = SortedListModel::new(src, asc);
    let keep_even: Pred = |x| x % 2 == 0;
    let filtered: Rc<FilteredListModel<SortedListModel<SharedVec>, Pred>> =
        Rc::new(FilteredListModel::new(sorted, keep_even));
    assert_eq!(full_sweep(&*filtered), vec![2, 4, 6], "evens, sorted asc");

    // A one-shot PANICKING listener on the OUTER proxy: panics on its first fire,
    // then is silent. Subscribed FIRST so it runs before the spy in delivery
    // order — its panic must not prevent the guard reset on any layer.
    let armed = Rc::new(Cell::new(true));
    let armed_in = Rc::clone(&armed);
    let _boom: Subscription = filtered.subscribe(move |_c: &ListChange| {
        if armed_in.replace(false) {
            panic!("one-shot downstream panic across the composed stack");
        }
    });

    // A non-panicking SPY counter on the OUTER proxy: its bump count is the
    // band-aid-immune proof the stack still delivers after the panic.
    let spy = Rc::new(Cell::new(0usize));
    let spy_in = Rc::clone(&spy);
    let _spy_sub: Subscription = filtered.subscribe(move |_c: &ListChange| {
        spy_in.set(spy_in.get() + 1);
    });

    // --- First push(8): even -> propagates inner->Sorted->Filtered->listeners.
    //     The one-shot listener PANICS; each layer contains it, completes its
    //     own delivery, then re-raises — so the panic escapes the composed push.
    let first = catch_unwind(AssertUnwindSafe(|| {
        driver.push(8);
    }));
    assert!(
        first.is_err(),
        "per-listener containment (subscription.rs) completes delivery at each layer, then \
         re-raises the first payload — so the one-shot listener panic DOES escape the composed \
         notify (it is never swallowed)"
    );
    // Containment means the SPY (registered after the panicking one) fired on
    // this very pass BEFORE the re-raise — a stronger guarantee than the
    // pre-containment behaviour, where the panic starved every later listener.
    assert_eq!(
        spy.get(),
        1,
        "the spy registered after the panicker still fired on the panicking pass (containment)"
    );
    // The view itself was updated BEFORE the notify (production mutates then
    // notifies), so 8 is already present even though a listener panicked.
    assert_eq!(
        full_sweep(&*filtered),
        vec![2, 4, 6, 8],
        "the inner mutation applied before the (panicking) notify; view reflects 8"
    );

    // --- Second push(10): non-panicking now. If ANY proxy layer's notifying
    //     flag were left stuck by the panic, this would be muted at that layer.
    let before = spy.get();
    let second = catch_unwind(AssertUnwindSafe(|| {
        driver.push(10);
    }));
    assert!(
        second.is_ok(),
        "the post-panic push must NOT panic (no layer left its registry borrowed/stuck)"
    );
    assert!(
        spy.get() > before,
        "the SPY listener fired on the post-panic push: the composed notify reached the top \
         (count {before} -> {}). A stuck notifying flag on ANY layer would mute this.",
        spy.get()
    );
    assert_eq!(
        full_sweep(&*filtered),
        vec![2, 4, 6, 8, 10],
        "the post-panic push propagated through BOTH proxy layers to the outer view"
    );
}
