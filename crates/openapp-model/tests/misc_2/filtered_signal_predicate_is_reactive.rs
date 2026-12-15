//! A signal-bound filter predicate is REACTIVE: writing the bound signal
//! re-filters the proxy on the next flush, with no second call.
//!
//! The defect this pins: `with_signal_predicate` took the predicate twice (the
//! signal plus an "initial value") and never subscribed to the signal, so a
//! `Signal::set` changed nothing until the host also called an imperative
//! `flip_predicate` — which silently did nothing on a proxy built with `new`.
//!
//! Observables (real state, no proxy): the proxy's `len` / `item` sweep, and
//! the changes a listener subscribed through the real `subscribe` seam
//! receives. The invariant: after `signal.set(p)` + one flush, the visible rows
//! are exactly the inner rows passing `p`, and listeners heard one `Reset`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{FilteredListModel, ListChange, ListModel, ModelChannels, VecModel};
use openapp_signals::{Signal, SignalRuntime};

type Pred = fn(&i32) -> bool;

fn sweep(filtered: &FilteredListModel<VecModel<i32>, Pred>) -> Vec<i32> {
    (0..filtered.len())
        .filter_map(|o| filtered.item(o))
        .collect()
}

#[test]
fn writing_the_bound_signal_refilters_on_the_next_flush() {
    let gt5: Pred = |x: &i32| *x > 5;
    let lt3: Pred = |x: &i32| *x < 3;
    let predicate = Signal::new(gt5);
    let filtered = FilteredListModel::with_signal_predicate(
        VecModel::from(vec![1, 2, 3, 4, 5, 6, 7, 8]),
        predicate.clone(),
    );
    assert_eq!(
        sweep(&filtered),
        vec![6, 7, 8],
        "the signal's value at build time filters"
    );

    let heard: Rc<RefCell<Vec<ListChange>>> = Rc::default();
    let sink = heard.clone();
    let _sub = filtered.subscribe(move |c: &ListChange| sink.borrow_mut().push(c.clone()));

    predicate.set(lt3);
    SignalRuntime::flush();

    assert_eq!(
        sweep(&filtered),
        vec![1, 2],
        "a Signal::set on the bound predicate must re-filter the proxy by itself"
    );
    assert_eq!(
        *heard.borrow(),
        vec![ListChange::Reset],
        "listeners hear exactly one Reset"
    );

    // A second write keeps following the signal.
    predicate.set(gt5);
    SignalRuntime::flush();
    assert_eq!(sweep(&filtered), vec![6, 7, 8]);
    assert_eq!(heard.borrow().len(), 2);
}

#[test]
fn dropping_the_proxy_stops_following_the_signal() {
    let all: Pred = |_: &i32| true;
    let none: Pred = |_: &i32| false;
    let predicate = Signal::new(all);
    let filtered =
        FilteredListModel::with_signal_predicate(VecModel::from(vec![1, 2, 3]), predicate.clone());
    assert_eq!(filtered.len(), 3);
    let effects_with_proxy = SignalRuntime::effect_count();
    drop(filtered);
    assert!(
        SignalRuntime::effect_count() < effects_with_proxy,
        "the proxy owns its signal subscription: dropping it disposes the subscription"
    );
    predicate.set(none);
    SignalRuntime::flush();
}
