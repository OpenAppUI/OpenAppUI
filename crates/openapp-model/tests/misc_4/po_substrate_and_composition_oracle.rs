//! PROPERTY-ORACLE — substrate panic-safety + recursive proxy-stack composition
//! + dropped-proxy-fires-zero suites.
//!
//! Subsystem: `property-oracle` (model-testing Stage-B). Covers property-oracle
//! gap entries:
//!
//!   * **#10 — RE-ENTRANCY / NO-PANIC TOTALITY (panic-safety half):** a
//!     PANICKING listener never wedges the `notifying` flag — the panic is
//!     CONTAINED per-listener (subscription.rs) so it never abandons delivery
//!     mid-pass, then re-raised after the pass (so it still escapes `notify`,
//!     never swallowed); and a fresh notify afterward delivers cleanly (the
//!     panic-safe `NotifyGuard` reset), over RANDOM counts of
//!     panicking-then-clean cycles; and every listener — BEFORE and AFTER the
//!     panicking one — still fires on the panicking pass (per-listener
//!     containment completes delivery before the re-raise). (The debug
//!     re-entrant panic + release-drop arms are the `#[should_panic]` / release
//!     seam witnesses; the release early-return is a documented mutation blind
//!     spot.)
//!   * **#15 — PROXY-OVER-PROXY composition oracle:** a RECURSIVE generated
//!     proxy stack (2-4 deep: identity / Sorted / Filtered / Mapped over a base
//!     VecModel) equals the composition of the per-proxy reference semantics
//!     under random base ops, AND the universal replay invariant holds at the
//!     OUTERMOST proxy.
//!   * **#16 — DROPPED-PROXY fires zero:** after a proxy is dropped, a random
//!     sequence of inner mutations fires ZERO outer callbacks (the
//!     Weak-upgrade-fails chain) and never panics, over random proxy kinds.
//!
//! Band-aid-immune: the panic-safety observable is a per-listener fire-count spy
//! plus a post-panic delivery count; the composition observable is the FULL
//! sweep against an independently-composed reference closure plus the replay
//! oracle; the dropped-proxy observable is a spy `Cell<usize>` frozen across all
//! post-drop writes.

#![allow(clippy::type_complexity)]

use crate::common;
#[allow(unused_imports)]
use openapp_model::ModelChannels;

use std::cell::Cell;
use std::cmp::Ordering;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use common::{full_sweep, replay, ValueCapture};
use openapp_model::{
    FilteredListModel, ListChange, ListModel, MappedListModel, Notifier, SortedListModel,
    Subscription, VecModel,
};
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Shared source handle.
// ---------------------------------------------------------------------------
#[derive(Clone)]
struct SharedVec(Rc<VecModel<i32>>);
impl SharedVec {
    fn from(items: Vec<i32>) -> Self {
        SharedVec(Rc::new(VecModel::from(items)))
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

fn asc(a: &i32, b: &i32) -> Ordering {
    a.cmp(b)
}

// ===========================================================================
// #15 — a recursive proxy-stack generator. A `StackSpec` is a tree of proxy
// constructors over a base; `build` materializes the live proxy AND a matching
// reference closure (the composition of the per-proxy reference semantics, in
// the SAME order). Because both are i32-typed (Mapped uses x -> x, a structure-
// preserving identity-on-type map so the stack stays i32), the differential
// equality is a plain Vec<i32> comparison.
// ===========================================================================
#[derive(Clone, Debug)]
enum StackSpec {
    Base,
    Sorted(Box<StackSpec>),
    Filtered(Box<StackSpec>),
    Mapped(Box<StackSpec>), // x -> x*2 (an injective i32->i32 map)
}

/// A live boxed list model the stack erases to (so different proxy types share
/// one return type), wrapped in a SIZED, `Clone`-able newtype that implements
/// `ListModel`. The newtype is what `ValueCapture` / `full_sweep` / the next
/// proxy layer all consume (a `dyn ListModel` trait object is unsized and could
/// not satisfy the `M: ListModel` sized bound on the proxy constructors or
/// `ValueCapture::new`).
#[derive(Clone)]
struct StackModel(Rc<dyn ListModel<Item = i32>>);
impl ListModel for StackModel {
    type Item = i32;
    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }
    fn item_untracked(&self, index: usize) -> Option<i32> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for StackModel {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// Build the live stack over `base` and the matching reference closure.
fn build_stack(spec: &StackSpec, base: SharedVec) -> (StackModel, Rc<dyn Fn(&[i32]) -> Vec<i32>>) {
    match spec {
        StackSpec::Base => {
            let m = StackModel(Rc::new(base));
            let r: Rc<dyn Fn(&[i32]) -> Vec<i32>> = Rc::new(|v: &[i32]| v.to_vec());
            (m, r)
        }
        StackSpec::Sorted(inner) => {
            let (im, ir) = build_stack(inner, base);
            let m = StackModel(Rc::new(SortedListModel::new(im, asc)));
            let r: Rc<dyn Fn(&[i32]) -> Vec<i32>> = Rc::new(move |v: &[i32]| {
                let mut out = ir(v);
                // Stable sort matches `ref_sorted` / the proxy's DD-40b stability;
                // for plain `i32` `sort()` (stable) equals `sort_by(Ord::cmp)`.
                out.sort();
                out
            });
            (m, r)
        }
        StackSpec::Filtered(inner) => {
            let (im, ir) = build_stack(inner, base);
            let pred: fn(&i32) -> bool = |x| x % 2 == 0;
            let m = StackModel(Rc::new(FilteredListModel::new(im, pred)));
            let r: Rc<dyn Fn(&[i32]) -> Vec<i32>> =
                Rc::new(move |v: &[i32]| ir(v).into_iter().filter(|x| x % 2 == 0).collect());
            (m, r)
        }
        StackSpec::Mapped(inner) => {
            let (im, ir) = build_stack(inner, base);
            let f: fn(&i32) -> i32 = |x| x.wrapping_mul(2);
            let m = StackModel(Rc::new(MappedListModel::new(im, f)));
            let r: Rc<dyn Fn(&[i32]) -> Vec<i32>> =
                Rc::new(move |v: &[i32]| ir(v).into_iter().map(|x| x.wrapping_mul(2)).collect());
            (m, r)
        }
    }
}

/// Generate a proxy stack of bounded depth (2-4 proxies over the base).
fn stack_spec() -> impl Strategy<Value = StackSpec> {
    let leaf = Just(StackSpec::Base);
    leaf.prop_recursive(4, 16, 1, |inner| {
        prop_oneof![
            inner.clone().prop_map(|s| StackSpec::Sorted(Box::new(s))),
            inner.clone().prop_map(|s| StackSpec::Filtered(Box::new(s))),
            inner.prop_map(|s| StackSpec::Mapped(Box::new(s))),
        ]
    })
}

proptest! {
    // =======================================================================
    // #15 — recursive proxy-stack composition equals the composed reference,
    // AND the outermost emit stream replays to the rendered view.
    // =======================================================================
    #[test]
    fn proxy_stack_equals_composed_reference_and_replays(
        spec in stack_spec(),
        seed in proptest::collection::vec(-30i32..30, 0..14),
        ops in proptest::collection::vec((-30i32..30, 0usize..4), 0..24),
    ) {
        let base = SharedVec::from(seed.clone());
        let driver = base.clone();
        let (stack, refer) = build_stack(&spec, base);

        // Differential equivalence against the composed reference, after each op.
        let mut live: Vec<i32> = seed.clone();

        // Capture the OUTERMOST stream for the replay invariant. The `StackModel`
        // newtype is Clone (it wraps an Rc), so the snapshot closure captures a
        // cheap clone of the outer model.
        let initial = full_sweep(&stack);
        let snap = stack.clone();
        let cap = ValueCapture::new(&stack, move || full_sweep(&snap));

        // Initial differential.
        prop_assert_eq!(full_sweep(&stack), refer(&live), "initial stack == composed reference");

        for (val, kind) in &ops {
            // Apply a base mutation (push / insert / remove / update).
            let len = driver.0.len();
            match kind {
                0 => { driver.0.push(*val); live.push(*val); }
                1 => {
                    let idx = if len == 0 { 0 } else { (*val as usize).wrapping_rem(len + 1).min(len) };
                    driver.0.insert(idx, *val);
                    live.insert(idx, *val);
                }
                2 => {
                    if len > 0 {
                        let idx = (*val as usize).wrapping_rem(len);
                        driver.0.remove(idx);
                        live.remove(idx);
                    }
                }
                _ => {
                    if len > 0 {
                        let idx = (*val as usize).wrapping_rem(len);
                        driver.0.update(idx, *val);
                        live[idx] = *val;
                    }
                }
            }
            // The live stack equals the composed reference over the live base.
            prop_assert_eq!(full_sweep(&stack), refer(&live),
                "proxy stack {:?} must equal the composed reference after every op", spec);
        }

        // The OUTERMOST captured stream replays to the rendered view.
        let replayed = replay(initial, &cap.captured());
        prop_assert_eq!(replayed, full_sweep(&stack),
            "outermost emit stream must replay to the rendered view for stack {:?}", spec);
    }

    // =======================================================================
    // #16 — DROPPED-PROXY fires zero: drop the proxy, then a random sequence of
    // inner mutations fires ZERO outer callbacks and never panics.
    // =======================================================================
    #[test]
    fn dropped_proxy_fires_zero_over_random_inner_ops(
        kind in 0usize..3, // 0=Sorted, 1=Filtered, 2=Mapped
        seed in proptest::collection::vec(-30i32..30, 0..10),
        post in proptest::collection::vec((-30i32..30, 0usize..3), 0..200),
    ) {
        // The inner is Rc-shared so it OUTLIVES the proxy.
        let inner = SharedVec::from(seed);
        let driver = inner.clone();
        let fires = Rc::new(Cell::new(0usize));

        // Build the chosen proxy + subscribe a counting OUTER listener, then
        // drop BOTH the proxy and the outer Subscription.
        let pred: fn(&i32) -> bool = |x| x % 2 == 0;
        let f: fn(&i32) -> i32 = |x| x.wrapping_mul(2);
        {
            let fires_in = fires.clone();
            let outer_sub: Subscription;
            // Hold the proxy in a scope; its inner subscription registers a Weak
            // back-pointer into `inner`'s registry.
            let _keep: StackModel = match kind {
                0 => {
                    let p = StackModel(Rc::new(SortedListModel::new(inner.clone(), asc)));
                    outer_sub = p.subscribe(move |_c: &ListChange| {
                        fires_in.set(fires_in.get() + 1);
                    });
                    p
                }
                1 => {
                    let p = StackModel(Rc::new(FilteredListModel::new(inner.clone(), pred)));
                    outer_sub = p.subscribe(move |_c: &ListChange| {
                        fires_in.set(fires_in.get() + 1);
                    });
                    p
                }
                _ => {
                    let p = StackModel(Rc::new(MappedListModel::new(inner.clone(), f)));
                    outer_sub = p.subscribe(move |_c: &ListChange| {
                        fires_in.set(fires_in.get() + 1);
                    });
                    p
                }
            };
            // A baseline mutation WHILE the proxy is alive fires the outer listener
            // (proves the spy is wired).
            driver.0.push(0);
            prop_assert!(fires.get() >= 1, "outer listener must fire while the proxy is alive");
            // Drop the proxy AND the outer Subscription.
            drop(_keep);
            drop(outer_sub);
        }

        let baseline = fires.get();
        // A random sequence of inner mutations after the proxy is gone.
        for (val, op) in &post {
            let len = driver.0.len();
            match op {
                0 => driver.0.push(*val),
                1 => {
                    let idx = if len == 0 { 0 } else { (*val as usize).wrapping_rem(len + 1).min(len) };
                    driver.0.insert(idx, *val);
                }
                _ => {
                    if len > 0 {
                        let idx = (*val as usize).wrapping_rem(len);
                        driver.0.update(idx, *val);
                    }
                }
            }
        }
        // ZERO further fires: the dropped proxy's inner listener Weak-upgrades to
        // None every time.
        prop_assert_eq!(fires.get(), baseline,
            "after the proxy is dropped, inner mutations must fire ZERO outer callbacks");
    }

    // =======================================================================
    // #10 — PANIC-SAFETY: a panicking listener never wedges the notifying flag.
    // Over random counts of panicking-then-clean cycles, a fresh notify always
    // delivers; and listeners registered BEFORE the panicking one fired during
    // the aborted pass.
    // =======================================================================
    #[test]
    fn panicking_listener_does_not_wedge_notify_flag(
        cycles in 1usize..16,
    ) {
        let model = Notifier::<ListChange>::new();

        // L0 fires a spy BEFORE the panicking listener: it must fire on every
        // pass, including the aborted (panicking) ones.
        let pre_fires = Rc::new(Cell::new(0usize));
        let pre_in = pre_fires.clone();
        let _pre_sub = model.subscribe(move |_c: &ListChange| {
            pre_in.set(pre_in.get() + 1);
        });

        // L1 panics — a toggle lets us turn the panic on (panicking cycle) or off
        // (clean cycle). Registered AFTER L0 so L0 always fires first.
        let should_panic = Rc::new(Cell::new(false));
        let sp_in = should_panic.clone();
        let _panic_sub = model.subscribe(move |_c: &ListChange| {
            if sp_in.get() {
                panic!("listener panic (not re-entrant)");
            }
        });

        // A post-panic listener: with per-listener panic containment
        // (subscription.rs), L1's panic no longer aborts the pass, so L2 fires
        // on EVERY pass — the panicking one and the clean one alike
        // (pre-containment it fired only on clean passes, because the panic
        // unwound the loop before reaching it). The first payload is re-raised
        // only AFTER the pass completes delivery.
        let post_fires = Rc::new(Cell::new(0usize));
        let post_in = post_fires.clone();
        let _post_sub = model.subscribe(move |_c: &ListChange| {
            post_in.set(post_in.get() + 1);
        });

        // Per 1-based cycle `c`: L0 (pre) and L2 (post) BOTH fire on the
        // panicking pass and the clean pass (2 each per cycle) — L1's panic no
        // longer starves its successors. Derived from the cycle index so the
        // expectations are not a bare running counter.
        for cycle in 0..cycles {
            let c = cycle + 1; // 1-based
            // PANICKING pass: L0 fires, L1 panics (contained per-listener), L2
            // STILL fires. The NotifyGuard resets `notifying`, THEN the first
            // payload is re-raised — so the panic escapes `notify` (caught here)
            // only after complete delivery.
            should_panic.set(true);
            let r = catch_unwind(AssertUnwindSafe(|| model.notify(&ListChange::Inserted { start: 0, len: 1 })));
            prop_assert!(r.is_err(), "the panicking listener is re-raised after delivery — it escapes notify, not swallowed");
            // After the panicking pass of cycle c: both pre and post have fired
            // (2c-1) times total (once per pass so far, including this one).
            prop_assert_eq!(pre_fires.get(), 2 * c - 1, "pre-listener fires even on the panicking pass");
            prop_assert_eq!(post_fires.get(), 2 * c - 1, "post-listener fires even on the panicking pass (isolation)");

            // CLEAN pass: the flag was reset, so this notify delivers to ALL
            // listeners (L0, L1-no-panic, L2).
            should_panic.set(false);
            model.notify(&ListChange::Inserted { start: 0, len: 1 });
            prop_assert_eq!(pre_fires.get(), 2 * c, "after a panic, a fresh notify delivers (flag reset)");
            prop_assert_eq!(post_fires.get(), 2 * c, "post-listener delivers on the clean pass too");
        }
    }
}
