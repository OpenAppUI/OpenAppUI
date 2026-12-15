//! RED witnesses — `FilteredListModel` invokes the caller's predicate while
//! holding its `kept` `RefCell` **mutably**, so any predicate that observes the
//! proxy panics `RefCell already mutably borrowed`.
//!
//! `on_inner_inserted` (`filtered.rs:134`) takes `self.kept.borrow_mut()` at the
//! top of the handler and holds it across the `predicate(&item)` calls in the
//! passer loop. `FilteredListModel::len()` (`:443`) and `item()` (`:450`) both
//! `self.core.kept.borrow()` — an immutable borrow that cannot be granted while
//! the mutable one is live. So the panic is unconditional for a predicate that
//! reads its own proxy, on the ordinary `inner.push(..)` path.
//!
//! The predicate is a caller-supplied `F: Fn(&M::Item) -> bool` with **no
//! documented restriction** on what it may observe, and "cap the visible rows at
//! N" / "hide a duplicate of the first visible row" are ordinary predicate
//! shapes. Nothing in `docs/MODEL_VIEW.md` §8 or the type's own docs warns that
//! the predicate runs inside a live borrow of proxy state.
//!
//! Both witnesses are safe Rust — no `unsafe`, no raw pointers. The `Weak` is
//! filled in after construction, which is the only wiring order the API allows.
//!
//! `c_control_*` is the paired control: the SAME observation from a downstream
//! listener is fine. That pins the hazard to the borrow held across the
//! predicate call rather than to observing the proxy at all — so a band-aid that
//! merely blocks proxy reads everywhere would fail the control.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::{Rc, Weak};

use openapp_model::{FilteredListModel, ListChange, ListModel, VecModel};

type Pred = Box<dyn Fn(&i32) -> bool>;
type Proxy = FilteredListModel<Rc<VecModel<i32>>, Pred>;

/// **RED (B-1).** A predicate that reads `proxy.len()` — the "cap the filtered
/// view at N rows" shape — panics on the next `inner.push`.
#[test]
fn b1_predicate_reading_proxy_len_must_not_panic() {
    let hole: Rc<RefCell<Weak<Proxy>>> = Rc::new(RefCell::new(Weak::new()));
    let h2 = Rc::clone(&hole);
    let pred: Pred = Box::new(move |v: &i32| {
        if let Some(p) = h2.borrow().upgrade() {
            // "Keep at most 3 rows visible."
            return *v > 0 && p.len() < 3;
        }
        *v > 0
    });

    let inner = Rc::new(VecModel::from(vec![1, 2]));
    let proxy = Rc::new(FilteredListModel::new(Rc::clone(&inner), pred));
    *hole.borrow_mut() = Rc::downgrade(&proxy);

    let sweep = |p: &Proxy| (0..p.len()).filter_map(|i| p.item(i)).collect::<Vec<_>>();
    assert_eq!(sweep(&proxy), vec![1, 2], "seeded view");

    // One ordinary documented mutation.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.push(3)));
    assert!(
        outcome.is_ok(),
        "pushing to the inner model must not panic because the predicate read \
         the proxy it filters (predicate has no documented observation ban)"
    );
    assert_eq!(sweep(&proxy), vec![1, 2, 3], "the new passer is visible");
}

/// **RED (B-2).** Same defect via `proxy.item(..)` — a different accessor, the
/// same held borrow. Pinned separately so a fix to only one accessor is caught.
#[test]
fn b2_predicate_reading_proxy_item_must_not_panic() {
    let hole: Rc<RefCell<Weak<Proxy>>> = Rc::new(RefCell::new(Weak::new()));
    let h2 = Rc::clone(&hole);

    // DIRECT observable: count predicate ENTRIES and COMPLETIONS. If the proxy
    // read panics mid-call, the entry is counted and the completion is not, so
    // `entered != completed` proves the predicate was aborted part-way — without
    // having to infer it from downstream view state. This is the observable the
    // defect actually has (a panic inside the predicate call), so it stays valid
    // no matter what a sibling fix does to panic propagation.
    let entered = Rc::new(std::cell::Cell::new(0usize));
    let completed = Rc::new(std::cell::Cell::new(0usize));
    let ent = Rc::clone(&entered);
    let comp = Rc::clone(&completed);

    let pred: Pred = Box::new(move |v: &i32| {
        ent.set(ent.get() + 1);
        let verdict = {
            if let Some(p) = h2.borrow().upgrade() {
                // "Hide a row that duplicates the first visible row." This
                // `item(0)` is the call that panics against a held `kept` borrow.
                if p.item(0) == Some(*v) {
                    false
                } else {
                    *v > 0
                }
            } else {
                *v > 0
            }
        };
        comp.set(comp.get() + 1);
        verdict
    });

    let inner = Rc::new(VecModel::from(vec![1, 2]));
    let proxy = Rc::new(FilteredListModel::new(Rc::clone(&inner), pred));
    *hole.borrow_mut() = Rc::downgrade(&proxy);

    // Push a NON-duplicate. This choice is load-bearing: see the discriminator
    // note below.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.push(3)));
    assert!(
        outcome.is_ok(),
        "pushing to the inner model must not panic because the predicate called \
         proxy.item(..)"
    );

    // POST-STATE — the load-bearing observable. `is_ok()` alone is NOT sufficient:
    // once `Notifier::notify` contains listener panics per-listener, a still-broken
    // predicate path is swallowed and `is_ok()` passes regardless.
    //
    // DISCRIMINATOR NOTE (found by AP#18 revert-replay, after TWO wrong attempts):
    // the pushed value must NOT be a duplicate of the first visible row. An earlier
    // repair pushed `1` (a duplicate) and asserted the view stayed `[1, 2]` — but
    // `[1, 2]` is the outcome in BOTH worlds: with the fix the predicate correctly
    // excludes the duplicate, and WITHOUT the fix the predicate panics, the
    // contained panic aborts the proxy's inner-change handler, and the row is never
    // added either. Identical observable, so it discriminated nothing and still
    // passed with the fix reverted.
    //
    // Pushing a non-duplicate separates them: the predicate must RUN, must
    // successfully read `item(0)`, and must ADMIT the row.
    //   with the fix    -> [1, 2, 3]
    //   fix reverted    -> [1, 2]     (predicate panicked; handler aborted)
    let sweep = |p: &Proxy| (0..p.len()).filter_map(|i| p.item(i)).collect::<Vec<_>>();
    assert_eq!(
        sweep(&proxy),
        vec![1, 2, 3],
        "the pushed 3 does not duplicate the first visible row, so a predicate that \
         successfully read `proxy.item(0)` must ADMIT it — proving the predicate \
         both ran and completed, not merely that no panic escaped the push"
    );

    // And the predicate's actual logic still works: a duplicate of the first
    // visible row IS excluded. Checked second, once the proxy is known live.
    let dup = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner.push(1)));
    assert!(dup.is_ok(), "a second push must not panic either");
    assert_eq!(
        sweep(&proxy),
        vec![1, 2, 3],
        "a row duplicating the first visible row is excluded by the predicate"
    );

    // The direct observable, asserted last so its message is the clearest signal:
    // every predicate call that STARTED also FINISHED. A predicate aborted by a
    // `RefCell already mutably borrowed` panic increments `entered` without ever
    // reaching `completed`.
    assert!(
        entered.get() > 0,
        "the predicate was never invoked at all — the test proves nothing"
    );
    assert_eq!(
        completed.get(),
        entered.get(),
        "{} of {} predicate invocation(s) were ABORTED part-way — the proxy read \
         inside the predicate panicked against a held `kept` borrow. This is the \
         defect's direct signature, independent of any downstream view state and \
         of whether the notifier contains the panic.",
        entered.get() - completed.get(),
        entered.get()
    );
}

/// **CONTROL (must stay GREEN).** The same proxy observation from a downstream
/// LISTENER is fine today and must remain fine. This is what makes B-1/B-2
/// band-aid-immune: a fix that forbids reading the proxy during change handling
/// wholesale would turn this control RED.
#[test]
fn c_control_listener_observing_the_proxy_is_fine() {
    let inner = Rc::new(VecModel::from(vec![1, 2]));
    let proxy = Rc::new(FilteredListModel::new(Rc::clone(&inner), |v: &i32| *v > 0));
    let p2 = Rc::clone(&proxy);
    let seen: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
    let s2 = Rc::clone(&seen);
    let _sub = proxy.subscribe(move |_c: &ListChange| {
        s2.borrow_mut().push(p2.len());
    });

    inner.push(3);
    assert_eq!(
        *seen.borrow(),
        vec![3],
        "a listener sees the post-change length"
    );
}
