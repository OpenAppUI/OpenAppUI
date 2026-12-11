//! FILTERED `flip_predicate` invariants — band-aid-immune witnesses for the two
//! signal-bound flip gaps the W-41.1 witness does not pin:
//!
//!   - GAP 10: a flip producing an IDENTICAL kept map STILL emits exactly one
//!     `Reset` (the flip is UNCONDITIONAL — no before/after compare). Kills a
//!     mutant that conditionalizes `notify(Reset)` on a kept-changed check, and
//!     one that moves the notify BEFORE `rebuild_kept`.
//!   - GAP 11: the flip STORES the new predicate into `self.core.predicate`
//!     (not just uses it transiently for the rebuild), so a SUBSEQUENT
//!     incremental inner change is tested against the NEW predicate. Kills a
//!     mutant that deletes the `*self.core.predicate.borrow_mut() = …` store
//!     (the flip-only W-41.1 witness passes against that mutant; only a
//!     follow-on incremental change exposes it).
//!
//! # Why one binary, one `#[test]`
//!
//! Both witnesses are signal-bound (`Signal<F>` + `flip_predicate`). The
//! `openapp-signals` runtime is **thread-affine** (debug-mode
//! `assert_main_thread`: the first thread to touch the runtime pins it
//! process-wide, `crates/openapp-signals/src/runtime.rs:41`). libtest runs a
//! binary's `#[test]`s across a worker-thread pool, so two signal-touching
//! `#[test]`s in one binary could land on different threads and trip the pin.
//! This file therefore holds the two witnesses as a SINGLE `#[test]` (sequential
//! within one body, since they are independent) — exactly one thread ever
//! touches signals here. This mirrors the existing single-test-per-binary
//! precedent of `filtered_predicate_change_emits_reset.rs` (the W-41.1 witness).
//!
//! # Observables (AP#15)
//!
//! Each prong asserts a real captured-change buffer (`== [..]`, element-wise)
//! AND a post-change `item()` sweep of the real read surface — never a bare
//! bool / return value.

use openapp_model::ModelChannels;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{FilteredListModel, ListChange, ListModel, VecModel};
use openapp_signals::Signal;

/// The predicate type (non-capturing fn-ptr; `Copy`/`Clone`/`'static`).
type Pred = fn(&i32) -> bool;

// ---------------------------------------------------------------------------
// FIXTURE: EmitList — a Vec<i32> backing + the production ListSubstrate, with an
// out-of-band insert seam to drive a post-flip incremental Inserted (GAP 11).
// VecModel cannot drive a post-flip insert through a *shared* handle here, so a
// thin custom backing with an `insert`+emit seam is used (legitimate custom
// ListModel backing, MODEL_VIEW.md:36).
// ---------------------------------------------------------------------------

use openapp_model::Notifier;

struct EmitListInner {
    rows: RefCell<Vec<i32>>,
    notifier: Notifier<ListChange>,
}

#[derive(Clone)]
struct EmitList(Rc<EmitListInner>);

impl EmitList {
    fn from(items: Vec<i32>) -> Self {
        EmitList(Rc::new(EmitListInner {
            rows: RefCell::new(items),
            notifier: Notifier::<ListChange>::new(),
        }))
    }
    /// Insert one row at inner `start`, then emit `Inserted { start, len: 1 }`.
    fn insert_one(&self, start: usize, value: i32) {
        self.0.rows.borrow_mut().insert(start, value);
        self.0
            .notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }
}

impl ListModel for EmitList {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.rows.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.rows.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for EmitList {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier.clone()
    }
}

#[test]
fn flip_predicate_is_unconditional_and_stores_the_new_predicate() {
    // =====================================================================
    // GAP 10 — a flip to an IDENTICAL kept set STILL emits exactly one Reset.
    // =====================================================================
    {
        // Inner [1, 6, 7, 8], signal-bound gt5 (kept [6,7,8]). Flip to `>= 6` —
        // which ALSO keeps exactly [6,7,8] (identical kept set). The flip must
        // STILL emit one Reset (flip_predicate is unconditional). A "skip Reset
        // if unchanged" mutant emits nothing → buffer empty → RED.
        let inner = VecModel::from(vec![1, 6, 7, 8]);
        let gt5: Pred = |x: &i32| *x > 5;
        let signal: Signal<Pred> = Signal::new(gt5);
        let f: FilteredListModel<VecModel<i32>, Pred> =
            FilteredListModel::with_signal_predicate(inner, signal.clone());

        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = f.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });

        let ge6: Pred = |x: &i32| *x >= 6;
        signal.set(ge6);
        openapp_signals::SignalRuntime::flush();

        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Reset],
            "flip_predicate emits Reset UNCONDITIONALLY, even when the kept set is identical"
        );
        assert_eq!(
            (0..f.len()).map(|o| f.item(o).unwrap()).collect::<Vec<_>>(),
            vec![6, 7, 8],
            "the kept map is rebuilt (identical here) and exposes the same passers"
        );
    }

    // =====================================================================
    // GAP 11 — the flip STORES the new predicate; a SUBSEQUENT incremental
    //          inner insert is tested against the NEW predicate.
    // =====================================================================
    {
        // Signal-bound proxy over an EmitList so we can drive a post-flip inner
        // insert. Inner [1, 2, 6, 7], gt5 (kept [6, 7]). Flip to `< 5` → kept
        // [1, 2]. THEN insert 3 (passes < 5, FAILS > 5). The post-flip insert
        // must be tested against the NEW stored predicate (< 5): if flip stored
        // it, 3 is inserted (Inserted emitted, sweep [1,2,3]); if flip did NOT
        // store it, on_inner_inserted tests 3 against the stale gt5 and drops it
        // → no Inserted → RED.
        let inner = EmitList::from(vec![1, 2, 6, 7]);
        let driver = inner.clone();
        let gt5: Pred = |x: &i32| *x > 5;
        let signal: Signal<Pred> = Signal::new(gt5);
        let f: FilteredListModel<EmitList, Pred> =
            FilteredListModel::with_signal_predicate(inner, signal.clone());

        let sweep = |f: &FilteredListModel<EmitList, Pred>| -> Vec<i32> {
            (0..f.len()).map(|o| f.item(o).unwrap()).collect()
        };
        assert_eq!(sweep(&f), vec![6, 7], "seed kept (gt5)");

        let lt5: Pred = |x: &i32| *x < 5;
        signal.set(lt5);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(sweep(&f), vec![1, 2], "post-flip kept (lt5)");

        // Capture and drive a post-flip incremental insert of 3 (passes lt5).
        let buf: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let buf_in = buf.clone();
        let _sub = f.subscribe(move |c: &ListChange| {
            buf_in.borrow_mut().push(c.clone());
        });
        driver.insert_one(2, 3); // backing -> [1, 2, 3, 6, 7]; 3 at inner idx 2

        assert_eq!(
            *buf.borrow(),
            vec![ListChange::Inserted { start: 2, len: 1 }],
            "the post-flip insert is tested against the STORED new predicate (< 5): 3 passes \
             → Inserted. A flip that failed to STORE the predicate would test 3 against the \
             stale gt5 and drop it (no Inserted)"
        );
        assert_eq!(
            sweep(&f),
            vec![1, 2, 3],
            "the new-predicate passer 3 joined the kept view"
        );
    }
}
