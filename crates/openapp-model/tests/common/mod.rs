//! Shared property-test infrastructure for the `openapp-model` test suite.
//!
//! This module is the **load-bearing oracle layer** every later differential /
//! property stage asserts against. It is intentionally split into five pieces,
//! each of which is trivially, obviously correct on inspection:
//!
//! 1. [`replay`] / [`apply_change`] — the **replay oracle**: a pure, model-free
//!    shadow-`Vec` reducer over a stream of [`CapturedChange`]s (a [`ListChange`]
//!    paired with the values it introduced, snapshotted at emit time by
//!    [`ValueCapture`], since the bare change enum omits payloads). A correct
//!    model's captured stream, replayed, must reproduce the model's own `item()`
//!    sweep.
//! 2. [`reference`] — **naive, trivially-correct reference models**:
//!    `ref_sorted` / `ref_filtered` / `ref_mapped` / `ref_chained`, for
//!    differential equivalence against the real proxies.
//! 3. [`strategies`] — **proptest strategies**: a bounded `ListOp` op-sequence
//!    generator (always emitting in-bounds indices) plus small-model generators.
//! 4. [`Capture`] — the **change-capture helper**: subscribe a listener that
//!    records every [`ListChange`] into an `Rc<RefCell<Vec<ListChange>>>` — the
//!    band-aid-immune observable used everywhere.
//! 5. [`CountingCmp`] / [`CountingPred`] — **call-counting** comparator /
//!    predicate wrappers (a `Cell<usize>` counter) for complexity assertions.
//!
//! Reusable across every `tests/*.rs` file via `mod common;` (Cargo compiles
//! `tests/common/mod.rs` into each test binary that declares it). The family
//! `main.rs` declares it under `#[allow(dead_code, unused_imports)]`: any single
//! test binary uses only a subset, and an unused helper here is not a defect.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Subscription};

// ===========================================================================
// 1. REPLAY ORACLE
// ===========================================================================
//
// The replay oracle is the load-bearing, model-FREE reducer. It must be
// trivially, obviously correct — so it is split into two layers:
//
//   * `CapturedChange<T>` — a `ListChange` paired with the *values* the change
//     introduced, snapshotted from the model AT EMIT TIME. The bare
//     `ListChange` carries only positions and counts (`Inserted { start, len }`
//     never says WHICH values), so a model-free reducer cannot reconstruct
//     contents from it. Capturing the values at emit time — when the model
//     reflects exactly that one step — closes the gap WITHOUT making the
//     reducer re-read a later (wrong) model state.
//   * `apply_change` / `replay` — a pure `Vec`-in / `Vec`-out reducer over a
//     stream of `CapturedChange<T>`. No model, no live re-read; just the
//     documented index-shift arithmetic against the snapshotted values. This is
//     why it is obviously correct: every branch is a plain `Vec` splice/drain.
//
// A model's captured stream, replayed from the initial snapshot, must equal a
// fresh `full_sweep` of the model. Because the oracle never duplicates a proxy's
// translation arithmetic (it only does the canonical `ListChange` shifts), a
// proxy bug surfaces as a divergence — not as a matched bug on both sides.

/// One [`ListChange`] paired with the **values it introduced**, snapshotted from
/// the model at the instant the change was emitted.
///
/// - `Inserted` carries the `len` newly-inserted values (read from
///   `model.item(start..start+len)` at emit time).
/// - `Updated` carries the `len` new in-place values.
/// - `Moved` carries the `len` moved values (read at their NEW positions).
/// - `Removed` / `Reset` carry no values — `Removed` only deletes, and `Reset`'s
///   post-image is captured separately as a full snapshot.
///
/// For `Reset` the reducer needs the model's WHOLE post-reset contents, so a
/// `Reset` `CapturedChange` stores that full snapshot in `values`.
#[derive(Clone, Debug, PartialEq)]
pub struct CapturedChange<T> {
    /// The raw change (positions + counts).
    pub change: ListChange,
    /// The values the change introduced, snapshotted at emit time. Empty for
    /// `Removed`; the full post-reset contents for `Reset`.
    pub values: Vec<T>,
}

/// Apply ONE [`CapturedChange`] against a shadow `Vec` — the pure, model-free
/// reducer. Every branch is a plain `Vec` splice/drain over the snapshotted
/// values, so it is correct by inspection.
///
/// Index-shift semantics mirror the documented [`ListChange`] contract
/// (`crates/openapp-model/src/list.rs`):
///
/// - `Inserted { start, len }`: splice the `len` captured values in at `start`
///   (indices `>= start` shift up by `len`).
/// - `Removed { start, len }`: drain `[start, start+len)` (indices
///   `>= start+len` shift down by `len`).
/// - `Updated { start, len }`: overwrite `[start, start+len)` with the captured
///   values in place (positions unchanged).
/// - `Moved { from, to, len }`: drain the block at `from`, then splice the
///   captured (post-move) values in at `to` — `to` is in the coordinate space
///   of the view AFTER the source block is removed (the `SortedListModel`
///   convention).
/// - `Reset`: replace the whole shadow with the captured full post-reset
///   snapshot.
///
/// A future `#[non_exhaustive]` variant has no defined shift here; it is treated
/// as a `Reset` IF a full snapshot was captured (`values` non-empty or the model
/// was empty), else it panics loudly so a new variant cannot be silently
/// mishandled by an out-of-date oracle.
pub fn apply_change<T: Clone>(shadow: &mut Vec<T>, captured: &CapturedChange<T>) {
    match captured.change {
        ListChange::Inserted { start, len } => {
            debug_assert_eq!(
                captured.values.len(),
                len,
                "Inserted CapturedChange must carry exactly `len` values"
            );
            assert!(
                start <= shadow.len(),
                "Inserted start ({start}) past shadow end (len {})",
                shadow.len()
            );
            shadow.splice(start..start, captured.values.iter().cloned());
        }
        ListChange::Removed { start, len } => {
            let end = start + len;
            assert!(
                end <= shadow.len(),
                "Removed [{start}, {end}) out of shadow range (len {})",
                shadow.len()
            );
            shadow.drain(start..end);
        }
        ListChange::Updated { start, len } => {
            debug_assert_eq!(
                captured.values.len(),
                len,
                "Updated CapturedChange must carry exactly `len` values"
            );
            assert!(
                start + len <= shadow.len(),
                "Updated [{start}, {}) out of shadow range (len {})",
                start + len,
                shadow.len()
            );
            for (offset, v) in captured.values.iter().enumerate() {
                shadow[start + offset] = v.clone();
            }
        }
        ListChange::Moved { from, to, len } => {
            debug_assert_eq!(
                captured.values.len(),
                len,
                "Moved CapturedChange must carry exactly `len` values"
            );
            assert!(
                from + len <= shadow.len(),
                "Moved source [{from}, {}) out of shadow range (len {})",
                from + len,
                shadow.len()
            );
            shadow.drain(from..from + len);
            assert!(
                to <= shadow.len(),
                "Moved dest ({to}) past shadow end after drain (len {})",
                shadow.len()
            );
            shadow.splice(to..to, captured.values.iter().cloned());
        }
        ListChange::Reset => {
            *shadow = captured.values.clone();
        } // `ListChange` is exhaustive (policy P1): a new variant is a compile
          // error here, so the oracle is taught it before it can corrupt a replay.
    }
}

/// Replay an entire stream of [`CapturedChange`]s against an initial `Vec`,
/// returning the final shadow — the pure, model-free oracle.
///
/// The high-level differential entry point: [`ValueCapture`] records a model's
/// `CapturedChange` stream across a batch of mutations; `replay(initial,
/// &stream)` reproduces the rendered view from the initial snapshot alone, and
/// the caller asserts it equals `full_sweep(model)`.
pub fn replay<T: Clone>(initial: Vec<T>, changes: &[CapturedChange<T>]) -> Vec<T> {
    let mut shadow = initial;
    for captured in changes {
        apply_change(&mut shadow, captured);
    }
    shadow
}

/// A full `item(0)..item(len)` sweep of a model into an owned `Vec`.
///
/// Every position in `0..len()` must be `Some` (a fully-materialized model);
/// this is the canonical "what does the view render right now" snapshot.
pub fn full_sweep<M: ListModel>(model: &M) -> Vec<M::Item> {
    (0..model.len())
        .map(|i| {
            model
                .item(i)
                .expect("full_sweep: every position in 0..len() must materialize")
        })
        .collect()
}

// ===========================================================================
// 2. REFERENCE MODELS (naive, trivially correct)
// ===========================================================================
//
// Each reference is a plain function over `Vec`s — no listeners, no
// indirection, no incremental translation. They are the "obviously right"
// definitions the real proxies must match on a full-sweep comparison.

/// A stable sort by `cmp` — the reference for [`SortedListModel`]'s view order.
///
/// `Vec::sort_by` is a **stable** sort, so equal keys retain their input order
/// — exactly the `SortedListModel` DD-40b stability guarantee (equal keys
/// render in insertion order). The real proxy maintains this incrementally;
/// this reference recomputes it from scratch.
///
/// [`SortedListModel`]: openapp_model::SortedListModel
pub fn ref_sorted<T: Clone, C>(items: &[T], mut cmp: C) -> Vec<T>
where
    C: FnMut(&T, &T) -> Ordering,
{
    let mut out = items.to_vec();
    out.sort_by(|a, b| cmp(a, b));
    out
}

/// The kept-in-order passers of `pred` — the reference for
/// [`FilteredListModel`]'s view.
///
/// Retains exactly the items for which `pred` is `true`, in input order — the
/// `FilteredListModel` contract (passers in inner order). The real proxy
/// maintains a kept-index map incrementally; this reference recomputes it.
///
/// [`FilteredListModel`]: openapp_model::FilteredListModel
pub fn ref_filtered<T: Clone, P>(items: &[T], mut pred: P) -> Vec<T>
where
    P: FnMut(&T) -> bool,
{
    items.iter().filter(|x| pred(x)).cloned().collect()
}

/// The positional projection of `items` through `f` — the reference for
/// [`MappedListModel`]'s view.
///
/// A 1:1 projection: position `k` maps to `f(items[k])`, length unchanged.
///
/// [`MappedListModel`]: openapp_model::MappedListModel
pub fn ref_mapped<T, U, F>(items: &[T], f: F) -> Vec<U>
where
    F: FnMut(&T) -> U,
{
    items.iter().map(f).collect()
}

/// The concatenation `a ++ b` — the reference for [`ChainedListModel`]'s view.
///
/// `a` occupies positions `[0, a.len())`, `b` occupies `[a.len(),
/// a.len()+b.len())` — exactly the `ChainedListModel` split.
///
/// [`ChainedListModel`]: openapp_model::ChainedListModel
pub fn ref_chained<T: Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    out.extend_from_slice(a);
    out.extend_from_slice(b);
    out
}

// ===========================================================================
// 3. PROPTEST STRATEGIES
// ===========================================================================

/// One bounded mutation in a generated op-sequence.
///
/// `Insert`/`Remove`/`Update` carry a **fraction** in `[0, 1)` rather than an
/// absolute index: the absolute index is resolved against the model's *live*
/// length at apply time (see [`apply_op`]), so every op is in-bounds no matter
/// what preceded it. This is what makes an arbitrary generated sequence always
/// legal against `VecModel`'s panic-on-OOB mutators.
#[derive(Clone, Debug, PartialEq)]
pub enum ListOp {
    /// Append a value at the tail (`VecModel::push`).
    Push(i32),
    /// Insert a value at `floor(frac * (len+1))` (`VecModel::insert`; valid for
    /// the whole `0..=len` range, including the tail).
    Insert { frac: f64, value: i32 },
    /// Remove the item at `floor(frac * len)` — a no-op when the model is empty.
    Remove { frac: f64 },
    /// Update the item at `floor(frac * len)` — a no-op when the model is empty.
    Update { frac: f64, value: i32 },
    /// Move the item at `floor(from_frac * len)` to `floor(to_frac * len)`
    /// (`VecModel::move_item`) — a no-op when the model is empty, and a no-op
    /// (no `Moved` emitted) when the resolved indices coincide.
    Move { from_frac: f64, to_frac: f64 },
    /// Clear every item (`VecModel::clear`).
    Clear,
}

/// Resolve a `frac` in `[0, 1)` to an in-bounds index in `0..upper`.
///
/// `upper` is `len` for remove/update (`0..len`) and `len+1` for insert
/// (`0..=len`). Clamped so a `frac` at the very top of the range never lands at
/// `upper` (which would be out of bounds for remove/update). Returns `None`
/// when `upper == 0` (an empty model — remove/update become no-ops).
pub fn resolve_index(frac: f64, upper: usize) -> Option<usize> {
    if upper == 0 {
        return None;
    }
    // `frac` is generated in `[0.0, 1.0)`, so `frac * upper` is in `[0, upper)`;
    // the `min` is a belt-and-braces clamp against floating-point edge cases.
    let idx = ((frac.clamp(0.0, 0.999_999_999) * upper as f64) as usize).min(upper - 1);
    Some(idx)
}

/// Apply one [`ListOp`] to a `VecModel<i32>`, resolving fractional indices
/// against the model's live length so the op is always in-bounds.
///
/// Returns the absolute index actually touched (for `Push`/`Insert`/`Update`),
/// or `None` for a no-op (`Remove`/`Update` on an empty model, or `Clear`).
/// This is the canonical driver used by the differential tests: apply the same
/// `ListOp` to both the real `VecModel` and a plain `Vec` and compare.
pub fn apply_op(model: &openapp_model::VecModel<i32>, op: &ListOp) -> Option<usize> {
    let len = model.len();
    match *op {
        ListOp::Push(v) => {
            model.push(v);
            Some(len) // the new item's index
        }
        ListOp::Insert { frac, value } => {
            // Insert is valid over `0..=len` (the tail is legal), so `upper`
            // is `len + 1`.
            let idx = resolve_index(frac, len + 1).unwrap_or(0);
            model.insert(idx, value);
            Some(idx)
        }
        ListOp::Remove { frac } => match resolve_index(frac, len) {
            Some(idx) => {
                model.remove(idx);
                Some(idx)
            }
            None => None, // empty model — no-op
        },
        ListOp::Update { frac, value } => match resolve_index(frac, len) {
            Some(idx) => {
                model.update(idx, value);
                Some(idx)
            }
            None => None, // empty model — no-op
        },
        ListOp::Move { from_frac, to_frac } => {
            // Both indices resolve against the SAME live length into `0..len`;
            // `move_item` is a no-op when they coincide (and unreachable when the
            // model is empty — `resolve_index` yields `None`).
            match (resolve_index(from_frac, len), resolve_index(to_frac, len)) {
                (Some(from), Some(to)) => {
                    model.move_item(from, to);
                    Some(to)
                }
                _ => None, // empty model — no-op
            }
        }
        ListOp::Clear => {
            model.clear();
            None
        }
    }
}

/// Apply the SAME [`ListOp`] to a plain `Vec<i32>` (the trivially-correct shadow
/// for a `VecModel`), using the identical fractional-index resolution as
/// [`apply_op`]. The two stay in lockstep, so a differential test can assert
/// `full_sweep(&model) == shadow` after every op.
pub fn apply_op_to_vec(shadow: &mut Vec<i32>, op: &ListOp) {
    let len = shadow.len();
    match *op {
        ListOp::Push(v) => shadow.push(v),
        ListOp::Insert { frac, value } => {
            let idx = resolve_index(frac, len + 1).unwrap_or(0);
            shadow.insert(idx, value);
        }
        ListOp::Remove { frac } => {
            if let Some(idx) = resolve_index(frac, len) {
                shadow.remove(idx);
            }
        }
        ListOp::Update { frac, value } => {
            if let Some(idx) = resolve_index(frac, len) {
                shadow[idx] = value;
            }
        }
        ListOp::Move { from_frac, to_frac } => {
            // Mirror `move_item`'s remove-then-insert-at-`to` (post-removal
            // space) exactly, so the shadow stays in lockstep with the model. A
            // coincident `from`/`to` is the identity — as it is on the model.
            if let (Some(from), Some(to)) =
                (resolve_index(from_frac, len), resolve_index(to_frac, len))
            {
                let v = shadow.remove(from);
                shadow.insert(to, v);
            }
        }
        ListOp::Clear => shadow.clear(),
    }
}

/// The proptest strategies. Behind `pub mod` so a test file can
/// `use common::strategies::*` for the generators.
pub mod strategies {
    use super::ListOp;
    use proptest::prelude::*;

    /// A strategy for a single [`ListOp`] with a bounded value range and a
    /// uniformly-distributed fractional index.
    ///
    /// The `frac` is generated in the half-open `[0.0, 1.0)` so
    /// [`super::resolve_index`] can map it onto an in-bounds index for any live
    /// length. The value range is kept small (`-50..50`) so equal-key / equal-
    /// value collisions (the stability-sensitive cases) occur frequently.
    pub fn list_op() -> impl Strategy<Value = ListOp> {
        prop_oneof![
            // Push and Insert are weighted up so generated sequences tend to
            // grow the model rather than starve it to empty.
            3 => (-50i32..50).prop_map(ListOp::Push),
            3 => (0.0f64..1.0, -50i32..50)
                .prop_map(|(frac, value)| ListOp::Insert { frac, value }),
            2 => (0.0f64..1.0).prop_map(|frac| ListOp::Remove { frac }),
            2 => (0.0f64..1.0, -50i32..50)
                .prop_map(|(frac, value)| ListOp::Update { frac, value }),
            1 => Just(ListOp::Clear),
        ]
    }

    /// A bounded op-sequence of up to `max_len` operations.
    ///
    /// The default differential harness uses `op_sequence(0..40)` — long enough
    /// to exercise grow/shrink/clear interleavings, short enough to keep a
    /// proptest case fast.
    pub fn op_sequence(len: std::ops::Range<usize>) -> impl Strategy<Value = Vec<ListOp>> {
        prop::collection::vec(list_op(), len)
    }

    /// [`list_op`] **plus** the reorder op [`ListOp::Move`].
    ///
    /// Kept SEPARATE from [`list_op`] on purpose: the proxy differential tests
    /// (`prop_s3_*`) drive their inner `VecModel` through `list_op` and pin
    /// distributions that predate the reorder mutator. A `VecModel`-focused test
    /// that wants to exercise `move_item` + its `Moved` replay opts in here
    /// without perturbing those.
    pub fn list_op_with_move() -> impl Strategy<Value = ListOp> {
        prop_oneof![
            3 => (-50i32..50).prop_map(ListOp::Push),
            3 => (0.0f64..1.0, -50i32..50)
                .prop_map(|(frac, value)| ListOp::Insert { frac, value }),
            2 => (0.0f64..1.0).prop_map(|frac| ListOp::Remove { frac }),
            2 => (0.0f64..1.0, -50i32..50)
                .prop_map(|(frac, value)| ListOp::Update { frac, value }),
            // Weighted like the other position-touching ops so reorderings occur
            // frequently in a generated sequence.
            2 => (0.0f64..1.0, 0.0f64..1.0)
                .prop_map(|(from_frac, to_frac)| ListOp::Move { from_frac, to_frac }),
            1 => Just(ListOp::Clear),
        ]
    }

    /// A bounded op-sequence drawn from [`list_op_with_move`] (includes reorder).
    pub fn op_sequence_with_move(
        len: std::ops::Range<usize>,
    ) -> impl Strategy<Value = Vec<ListOp>> {
        prop::collection::vec(list_op_with_move(), len)
    }

    /// A small model: a `Vec<i32>` of up to `max_len` items with values in a
    /// narrow range (so duplicates — the stability- and filter-boundary-
    /// sensitive cases — are common).
    pub fn small_model(max_len: usize) -> impl Strategy<Value = Vec<i32>> {
        prop::collection::vec(-20i32..20, 0..=max_len)
    }

    /// A pair of small models (for [`super::ref_chained`] / `ChainedListModel`
    /// differential tests).
    pub fn small_model_pair(max_len: usize) -> impl Strategy<Value = (Vec<i32>, Vec<i32>)> {
        (small_model(max_len), small_model(max_len))
    }
}

// ===========================================================================
// 4. CHANGE-CAPTURE HELPER
// ===========================================================================

/// A change-capture probe: subscribes a listener that records **every**
/// [`ListChange`] (in delivery order) into a shared `Rc<RefCell<Vec<…>>>`.
///
/// This is the band-aid-immune observable used across the suite: a stub that
/// emits nothing, the wrong variant, or the wrong order is caught by an exact
/// `==` against the recorded `Vec`. The held [`Subscription`] keeps the
/// listener registered; dropping the `Capture` unsubscribes (so a test can
/// prove post-drop silence).
pub struct Capture {
    /// The recorded change log, shared with the registered listener closure.
    log: Rc<RefCell<Vec<ListChange>>>,
    /// The live subscription. Held so the listener stays registered for the
    /// `Capture`'s lifetime; `Drop` auto-unregisters it.
    _sub: Subscription,
}

impl Capture {
    /// Subscribe a recording listener to `model`, returning the probe.
    pub fn new<M: ListModel>(model: &M) -> Self {
        let log: Rc<RefCell<Vec<ListChange>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in = Rc::clone(&log);
        let sub = model.subscribe(move |c: &ListChange| {
            log_in.borrow_mut().push(c.clone());
        });
        Capture { log, _sub: sub }
    }

    /// A snapshot clone of every change recorded so far, in delivery order.
    pub fn changes(&self) -> Vec<ListChange> {
        self.log.borrow().clone()
    }

    /// The number of changes recorded so far.
    pub fn count(&self) -> usize {
        self.log.borrow().len()
    }

    /// Whether no change has been recorded (the band-aid-immune "stayed silent"
    /// assertion).
    pub fn is_empty(&self) -> bool {
        self.log.borrow().is_empty()
    }

    /// Clear the recorded log without unsubscribing — to scope a capture window
    /// to a specific later mutation.
    pub fn reset(&self) {
        self.log.borrow_mut().clear();
    }

    /// The shared log handle, for a test that wants to keep reading it after the
    /// `Capture` itself is moved/dropped.
    pub fn log_handle(&self) -> Rc<RefCell<Vec<ListChange>>> {
        Rc::clone(&self.log)
    }
}

/// A **value-capturing** probe: records each [`ListChange`] as a
/// [`CapturedChange`], snapshotting the values the change introduced **at emit
/// time** (when the model reflects exactly that change). This is what feeds the
/// model-free [`replay`] oracle.
///
/// The listener captures a `snapshot: Rc<dyn Fn() -> Vec<T>>` closure (a full
/// `item()` sweep of the model). Production emits each change *after* mutating,
/// so at emit time the snapshot is the post-change view, and the change's
/// introduced values are read from it by position:
///
/// - `Inserted { start, len }` / `Updated { start, len }` → `snapshot[start..start+len]`
/// - `Moved { from, to, len }` → `snapshot[to..to+len]` (the moved rows at their
///   new positions)
/// - `Removed` → no values
/// - `Reset` → the whole `snapshot`
///
/// Multiple changes from one mutation each fire after the model's state is
/// final for that mutation, so each captured value-slice is consistent and the
/// captured stream replays exactly.
pub struct ValueCapture<T> {
    /// The recorded `CapturedChange` stream, shared with the listener closure.
    log: Rc<RefCell<Vec<CapturedChange<T>>>>,
    /// The live subscription; `Drop` auto-unregisters.
    _sub: Subscription,
}

impl<T: Clone + 'static> ValueCapture<T> {
    /// Subscribe a value-recording listener to `model`. `model` must be wrapped
    /// in an [`Rc`] (or otherwise shareable) because the snapshot closure reads
    /// it from inside the listener; the closure captures a clone of that `Rc`.
    ///
    /// `read` produces the model's full current sweep — typically
    /// `move || full_sweep(&*model_rc)`.
    pub fn new<M, S>(model: &M, snapshot: S) -> Self
    where
        M: ListModel,
        S: Fn() -> Vec<T> + 'static,
    {
        let log: Rc<RefCell<Vec<CapturedChange<T>>>> = Rc::new(RefCell::new(Vec::new()));
        let log_in = Rc::clone(&log);
        let snapshot = Rc::new(snapshot);
        let sub = model.subscribe(move |c: &ListChange| {
            let values = capture_values(c, &*snapshot);
            log_in.borrow_mut().push(CapturedChange {
                change: c.clone(),
                values,
            });
        });
        ValueCapture { log, _sub: sub }
    }

    /// A snapshot clone of the recorded `CapturedChange` stream.
    pub fn captured(&self) -> Vec<CapturedChange<T>> {
        self.log.borrow().clone()
    }

    /// The number of captured changes so far.
    pub fn count(&self) -> usize {
        self.log.borrow().len()
    }
}

/// Derive the values a single change introduced from a full post-emit model
/// snapshot. Shared by [`ValueCapture`].
fn capture_values<T: Clone>(change: &ListChange, snapshot: &dyn Fn() -> Vec<T>) -> Vec<T> {
    match *change {
        ListChange::Inserted { start, len } | ListChange::Updated { start, len } => {
            let full = snapshot();
            full[start..start + len].to_vec()
        }
        ListChange::Moved { to, len, .. } => {
            let full = snapshot();
            full[to..to + len].to_vec()
        }
        ListChange::Removed { .. } => Vec::new(),
        ListChange::Reset => snapshot(),
    }
}

// ===========================================================================
// 5. COUNTING COMPARATOR / PREDICATE
// ===========================================================================

/// A comparator wrapper that counts how many times it is invoked.
///
/// Wraps a `cmp: Fn(&T, &T) -> Ordering` and bumps a `Cell<usize>` on every
/// call. The shared counter is exposed via [`CountingCmp::handle`] so a
/// complexity assertion can read the invocation count after driving the model
/// (e.g. "an incremental insert into a sorted proxy of `n` rows makes
/// `O(log n)` comparator calls, not `O(n)`"). The closure handed to the proxy
/// is produced by [`CountingCmp::into_fn`], which moves the wrapper so the
/// counter survives behind the shared `Rc`.
/// The boxed comparator type a [`CountingCmp`] wraps (factored out to keep the
/// struct field readable, per clippy's `type_complexity`).
type BoxedCmp<T> = Box<dyn Fn(&T, &T) -> Ordering>;

pub struct CountingCmp<T> {
    /// The wrapped comparator.
    cmp: BoxedCmp<T>,
    /// The shared invocation counter.
    count: Rc<Cell<usize>>,
}

impl<T: 'static> CountingCmp<T> {
    /// Wrap `cmp` with a fresh zeroed counter.
    pub fn new(cmp: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        CountingCmp {
            cmp: Box::new(cmp),
            count: Rc::new(Cell::new(0)),
        }
    }

    /// A shared handle to the invocation counter — clone it *before*
    /// [`into_fn`](CountingCmp::into_fn) moves the wrapper into the proxy, then
    /// read `.get()` after the mutation to assert the call count.
    pub fn handle(&self) -> Rc<Cell<usize>> {
        Rc::clone(&self.count)
    }

    /// Consume the wrapper into an `FnMut(&T, &T) -> Ordering` closure suitable
    /// for `SortedListModel::new`. Each invocation bumps the shared counter.
    pub fn into_fn(self) -> impl FnMut(&T, &T) -> Ordering + 'static {
        let CountingCmp { cmp, count } = self;
        move |a: &T, b: &T| {
            count.set(count.get() + 1);
            cmp(a, b)
        }
    }
}

/// A predicate wrapper that counts how many times it is invoked.
///
/// The filter analogue of [`CountingCmp`]: wraps a `pred: Fn(&T) -> bool` and
/// bumps a `Cell<usize>` per call, so a test can assert how many predicate
/// evaluations a `FilteredListModel` operation performed (e.g. "an inner insert
/// of one row evaluates the predicate exactly once, not over the whole model").
pub struct CountingPred<T> {
    /// The wrapped predicate.
    pred: Box<dyn Fn(&T) -> bool>,
    /// The shared invocation counter.
    count: Rc<Cell<usize>>,
}

impl<T: 'static> CountingPred<T> {
    /// Wrap `pred` with a fresh zeroed counter.
    pub fn new(pred: impl Fn(&T) -> bool + 'static) -> Self {
        CountingPred {
            pred: Box::new(pred),
            count: Rc::new(Cell::new(0)),
        }
    }

    /// A shared handle to the invocation counter (clone before [`into_fn`](CountingPred::into_fn)).
    pub fn handle(&self) -> Rc<Cell<usize>> {
        Rc::clone(&self.count)
    }

    /// Consume the wrapper into an `Fn(&T) -> bool` closure suitable for
    /// `FilteredListModel::new`. Each invocation bumps the shared counter.
    pub fn into_fn(self) -> impl Fn(&T) -> bool + 'static {
        let CountingPred { pred, count } = self;
        move |x: &T| {
            count.set(count.get() + 1);
            pred(x)
        }
    }
}
