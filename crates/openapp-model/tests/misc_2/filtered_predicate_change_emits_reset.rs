//! W-41.1 WITNESS — a signal-bound predicate **flip** on a `FilteredListModel`
//! emits **exactly one** `ListChange::Reset` into a real captured-change buffer,
//! and a post-flip `item()` sweep matches the **new** predicate.
//! Card: p5m-41 (docs/build/phase5.0-Model/p5m-41-filtered-list-model.md §4).
//! Registry: docs/build/phase5.0-Model/INDEX.md §5 (W-41.1).
//!
//! # Band-aid-immune observable (AP#15) — two prongs, both real state
//!
//!   1. **Captured-change buffer.** A real listener `subscribe`d to the proxy
//!      through the genuine `ListModel::subscribe` seam pushes every received
//!      `&ListChange` (by `Clone`) into a shared `Rc<RefCell<Vec<ListChange>>>`.
//!      Flipping the signal-bound predicate must record **exactly one
//!      `ListChange::Reset`** — asserted element-wise (`buf == [Reset]`), with
//!      no spurious extra events and no precise-diff variants. This is the
//!      captured emitted-change *kind* through the real listener path, not a
//!      return value.
//!
//!   2. **Post-flip `item()` sweep.** Immediately after the flip, sweeping
//!      `(0..filtered.len()).map(|o| filtered.item(o))` must equal the items
//!      passing the **new** predicate in inner order. This pins the **actual
//!      stored values** the rebuilt kept-index map now exposes.
//!
//! # Wrong-fixes this catches (card §4 is_red matrix)
//!
//!   - **(a) Silent swap** — the predicate is replaced but no change is emitted
//!     (buffer empty / missing `Reset`) → prong 1 fails.
//!   - **(b) Stale diff** — the kept map is NOT rebuilt against the new
//!     predicate (the post-flip sweep still reflects `x > 5`) → prong 2 fails.
//!   - **(c) Precise-diff storm** — emitting per-row `Inserted`/`Removed`
//!     instead of the v0.1-decided single `Reset` → prong 1's `[Reset]`
//!     element-wise assertion fails.
//!
//! The two-pronged observable is what makes it band-aid-immune: a stub that
//! emits `Reset` but does not rebuild fails (b); a stub that rebuilds but emits
//! nothing fails (a); a precise-diff stub fails (c).
//!
//! is_red = true (conceptual) — GREEN against correct wiring (the predicate-flip
//! handler rebuilds `kept` from a full inner sweep against the NEW predicate and
//! emits exactly one `Reset`); RED under each named wrong-fix above.
//!
//! # Greening mechanism (end-to-end trace)
//!
//! The predicate is bound to an `openapp_signals::Signal<F>` (the DD2 crate
//! edge this card justifies). The host writes the new predicate into the signal
//! (`signal.set(|x| *x < 5)` — the real signals set seam) and flushes
//! (`SignalRuntime::flush`). The proxy's subscription reads the signal's
//! value, installs it as the live predicate, **sweeps the inner
//! model** re-testing each row against the new predicate to **rebuild `kept`**,
//! then calls the proxy's p5m-01/p5m-02 registry `notify(&ListChange::Reset)`.
//! `notify` fires every listener synchronously, in registration order, inside
//! the `flip_predicate` call — so the subscribed listener pushes the `Reset`
//! into the buffer before the call returns (prong 1). The post-flip
//! `item(outer)` reads the rebuilt `kept` → `inner.item(inner_idx)`, yielding
//! the new-predicate passers (prong 2).
//!
//! The inner fixture is the production `VecModel<i32>` (p5m-03) — a real
//! `ListModel` — so the proxy's indirection is exercised end-to-end.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{FilteredListModel, ListChange, ListModel, VecModel};
use openapp_signals::Signal;

/// The predicate type the proxy binds. Both fixtures below are NON-capturing
/// closures, so they coerce to this function-pointer type — which is `Copy`,
/// `Clone`, and `'static`, exactly what `Signal<F>` + `flip_predicate` require.
type Pred = fn(&i32) -> bool;

/// Sweep the proxy's current contents via the real `len`/`item` read surface.
/// This reads the **actual stored values** the rebuilt kept-index map exposes —
/// the prong-2 observable.
fn sweep(filtered: &FilteredListModel<VecModel<i32>, Pred>) -> Vec<i32> {
    (0..filtered.len())
        .map(|o| filtered.item(o).expect("0..len() is in-bounds for item()"))
        .collect()
}

#[test]
fn signal_bound_predicate_flip_emits_exactly_reset_and_sweep_matches_new_predicate() {
    // Concrete inner model: the production `VecModel<i32>` over [1..=8].
    let inner = VecModel::from(vec![1, 2, 3, 4, 5, 6, 7, 8]);

    // The signal-bound predicate, seeded to `|x| *x > 5`. The signal carries the
    // live predicate (the source of truth); `with_signal_predicate` takes the
    // initial value too (it builds the initial kept sweep against it).
    let gt5: Pred = |x: &i32| *x > 5;
    let predicate_signal: Signal<Pred> = Signal::new(gt5);

    let filtered: FilteredListModel<VecModel<i32>, Pred> =
        FilteredListModel::with_signal_predicate(inner, predicate_signal.clone());

    // The captured-change buffer — the band-aid-immune prong-1 observable. A
    // real listener registered through the genuine `subscribe` seam pushes every
    // delivered change (by `Clone`); it captures NOTHING until a change fires.
    let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
    let buf_in = buf.clone();
    let _sub = filtered.subscribe(move |c: &ListChange| {
        buf_in.borrow_mut().push(c.clone());
    });

    // Pre-flip sanity: the initial predicate `x > 5` keeps [6, 7, 8] in inner
    // order, and no change has been emitted yet (construction does not notify;
    // there was no subscriber at build time anyway).
    assert_eq!(
        filtered.len(),
        3,
        "initial predicate x>5 keeps exactly [6,7,8] (len 3)"
    );
    assert_eq!(
        sweep(&filtered),
        vec![6, 7, 8],
        "initial kept map exposes the x>5 passers in inner order"
    );
    assert!(
        buf.borrow().is_empty(),
        "no change emitted before the flip (the buffer is empty)"
    );

    // ----- THE FLIP -----
    //
    // Write the new predicate into the bound signal (the real `openapp-signals`
    // set seam — the DD2 crate edge this card justifies), then apply it via the
    // proxy's flip handler. `flip_predicate` reads `signal.peek()`, rebuilds the
    // kept map from a full inner sweep against `x < 5`, and emits exactly one
    // outer `Reset`.
    let lt5: Pred = |x: &i32| *x < 5;
    predicate_signal.set(lt5);
    openapp_signals::SignalRuntime::flush();

    // ----- PRONG 1: the captured-change buffer holds exactly [Reset] -----
    //
    // Element-wise: a silent swap leaves the buffer empty (wrong-fix a); a
    // precise per-row diff storm produces `Inserted`/`Removed` instead of the
    // single v0.1 `Reset` (wrong-fix c). Either fails this exact-equality.
    assert_eq!(
        *buf.borrow(),
        vec![ListChange::Reset],
        "the signal-bound predicate flip must emit EXACTLY one ListChange::Reset \
         (not empty, not a precise-diff storm)"
    );

    // ----- PRONG 2: the post-flip sweep matches the NEW predicate -----
    //
    // After the flip the kept map must reflect `x < 5` → [1, 2, 3, 4], len 4. A
    // stale diff (kept not rebuilt) would still show [6, 7, 8], len 3
    // (wrong-fix b) and fail HERE.
    assert_eq!(
        filtered.len(),
        4,
        "after the flip to x<5 the proxy exposes exactly 4 rows"
    );
    assert_eq!(
        sweep(&filtered),
        vec![1, 2, 3, 4],
        "the rebuilt kept map exposes every x<5 row in inner order (the actual stored values)"
    );

    // Cross-check the read seam at the boundaries too: item(len) is None (no
    // panic, no wrap — DD-41f), and item(0) is the first new-predicate passer.
    assert_eq!(filtered.item(0), Some(1), "item(0) is the first x<5 passer");
    assert_eq!(filtered.item(3), Some(4), "item(3) is the last x<5 passer");
    assert_eq!(
        filtered.item(4),
        None,
        "item(len) returns None at the boundary (DD-41f), no panic"
    );
}
