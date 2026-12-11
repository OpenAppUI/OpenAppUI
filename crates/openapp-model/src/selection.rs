//! View-side selection state — [`Selection<K>`] and [`SelectionMode`].
//!
//! # Why view-side, signal-agnostic (DD-D)
//!
//! Selection is a **view** concern, not a model concern (`docs/MODEL_VIEW.md:237`):
//! one `ListModel` can drive N views, each with independent selection. So
//! `Selection` lives here as a plain `Clone` **value type** — it carries no
//! listener, emits no `Change`, and depends on no signal primitive. Cross-view
//! sync (e.g. master/detail) is done by the caller wrapping it in a shared
//! `Signal<Selection<K>>` (`docs/MODEL_VIEW.md:257`); the `Clone` here is
//! exactly what that wrapper requires.
//!
//! # Keyed by the model, not by the row
//!
//! A selection holds the model's STABLE keys (a tree's `NodeId`, a flat
//! view's `key` function over its rows), never row positions. A position
//! names whatever item sits there now: a sort, a filter, a move or an insert
//! above it silently retargets a positional selection onto another item, and
//! a deleted item leaves it pointing at the row that slid into its place. A
//! key names the item itself, so the selection follows it through every
//! reorder, and a key the model no longer has simply drops out
//! ([`Selection::retain_present`]) — there is no phantom and no jump.
//!
//! [`Selection::retain_present`] is THE one vanished-key drop:
//! every view that holds a shared `Signal<Selection<K>>` drops the keys its
//! model no longer has through it, and nothing else removes keys by a
//! predicate. It is the one operation here that touches the shared signal
//! wrapper, because "write only when something dropped" is a property of
//! the shared value, not of a snapshot.
//!
//! The one operation that needs positions is the shift-extend RANGE: "from
//! the anchor to here" is a range in the order the user SEES. The view hands
//! that order to [`Selection::shift_click`] as a [`KeyOrder`].
//!
//! # The mode-gated transition logic
//!
//! The load-bearing behavior is the click / modifier-click / shift-extend
//! logic, gated on [`SelectionMode`] per the table in
//! `docs/MODEL_VIEW.md:246-252`. The `anchor` is the last clicked key, read by
//! [`shift_click`](Selection::shift_click) to build a contiguous range.

use std::hash::Hash;
use std::sync::{Arc, Mutex};

use indexmap::IndexSet;

/// How a [`Selection`] responds to clicks (`docs/MODEL_VIEW.md:246-252`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum SelectionMode {
    /// Selection disabled. Every transition is a no-op (DD-B).
    None,
    /// At most one item selected. A click replaces the selection.
    Single,
    /// Any number selected. A click toggles the clicked item.
    Multiple,
    /// Multi-select gated by Cmd/Ctrl. **Bare clicks replace**; a
    /// modifier-click toggles the clicked item into the set.
    MultipleWithModifier,
}

/// The order a view presents its keys in — what a shift-extend range spans.
///
/// A view implements it over its LIVE rows (after sort and filter), so "from
/// the anchor to here" is the range the user sees.
///
/// Sealed: the framework's orders (ranges, vectors, snapshots and the
/// indexed order of [`OrderSnapshot::indexed`]) are the implementations; each
/// is sized and owned, because a shift-extend range stores its order.
pub trait KeyOrder<K>: sealed::KeyOrder {
    /// The position of `key` in the view, if the view shows it.
    fn position(&self, key: &K) -> Option<usize>;
    /// The key at `position`, if the view has that many rows.
    fn key_at(&self, position: usize) -> Option<K>;
    /// Number of materialized keys in an inclusive positional range.
    /// Dense orders and indexed snapshots compute this without walking rows.
    fn count_keys(&self, lo: usize, hi: usize) -> usize {
        (lo..=hi).filter(|&p| self.key_at(p).is_some()).count()
    }
    /// The view's shared order behind this one, when it is a shared snapshot.
    /// Ranges taken over the same snapshot can share and merge their runs.
    fn shared(&self) -> Option<&Arc<dyn KeyOrder<K> + Send + Sync>> {
        None
    }
}

impl sealed::KeyOrder for std::ops::Range<usize> {}
/// Positions keyed by themselves: `0..n` is the order of an `n`-row view
/// whose key IS the row (fixtures, and the private selection of a view no
/// app observes).
impl KeyOrder<usize> for std::ops::Range<usize> {
    fn count_keys(&self, lo: usize, hi: usize) -> usize {
        hi.saturating_add(1)
            .min(self.end.saturating_sub(self.start))
            .saturating_sub(lo)
    }
    fn position(&self, key: &usize) -> Option<usize> {
        self.contains(key).then(|| key - self.start)
    }
    fn key_at(&self, position: usize) -> Option<usize> {
        let key = self.start.checked_add(position)?;
        self.contains(&key).then_some(key)
    }
}

impl<K: Clone + Eq> sealed::KeyOrder for Vec<K> {}
/// A view's keys in display order.
impl<K: Clone + Eq> KeyOrder<K> for Vec<K> {
    fn count_keys(&self, lo: usize, hi: usize) -> usize {
        hi.saturating_add(1).min(self.len()).saturating_sub(lo)
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.iter().position(|k| k == key)
    }
    fn key_at(&self, position: usize) -> Option<K> {
        self.get(position).cloned()
    }
}

pub(crate) mod sealed {
    /// The seal of [`super::KeyOrder`].
    pub trait KeyOrder {}
    /// The seal of [`super::Presence`].
    pub trait Presence<K> {}
}

/// The key index of one snapshot of a view's rows: the key at each position
/// (`None` for a row whose item is not materialized yet) and the position of
/// each key.
#[derive(Clone)]
pub(crate) struct KeyIndex<K: Clone> {
    keys: imbl::Vector<Option<K>>,
    index: imbl::HashMap<K, i128>,
    counts: imbl::Vector<i128>,
    base: i128,
    duplicates: bool,
}

impl<K: Clone + Eq + Hash> KeyIndex<K> {
    /// Writable addresses must reject duplicates; selection still uses the first.
    pub(crate) fn unique_position(&self, key: &K) -> Option<usize> {
        let first = self.position(key)?;
        if !self.duplicates {
            return Some(first);
        }
        self.keys
            .iter()
            .skip(first + 1)
            .all(|other| other.as_ref() != Some(key))
            .then_some(first)
    }

    pub(crate) fn matches(&self, position: usize, key: &K) -> bool {
        self.keys.get(position).and_then(Option::as_ref) == Some(key)
    }

    /// Keys should be unique; a key the rows repeat names its FIRST row.
    pub(crate) fn new(keys: Vec<Option<K>>) -> Self {
        let mut index = imbl::HashMap::new();
        let mut duplicates = false;
        let mut counts = imbl::Vector::new();
        counts.push_back(0);
        let mut count = 0i128;
        for (position, key) in keys.iter().enumerate() {
            if let Some(key) = key {
                if index.contains_key(key) {
                    duplicates = true;
                } else {
                    index.insert(key.clone(), position as i128);
                }
                count += 1;
            }
            counts.push_back(count);
        }
        Self {
            keys: keys.into_iter().collect(),
            index,
            counts,
            base: 0,
            duplicates,
        }
    }

    // Persistent roots preserve every range's old order. Appending and removing
    // a leading prefix touch only changed keys and logarithmic tree paths.
    fn splice(&self, start: usize, removed: usize, replacement: Vec<Option<K>>) -> Option<Self> {
        let end = start.checked_add(removed)?;
        if end > self.keys.len() {
            return None;
        }
        let mut next = self.clone();
        if !self.duplicates && start == 0 && removed == 0 && !replacement.is_empty() {
            next.base = next.base.checked_sub(replacement.len() as i128)?;
            for (i, key) in replacement.into_iter().enumerate().rev() {
                if let Some(key) = &key {
                    if next.index.contains_key(key) {
                        next.duplicates = true;
                    }
                    next.index.insert(key.clone(), next.base + i as i128);
                }
                let prefix = *next.counts.front()? - i128::from(key.is_some());
                next.keys.push_front(key);
                next.counts.push_front(prefix);
            }
            return Some(next);
        }
        if !self.duplicates && start == 0 && removed > 0 {
            for _ in 0..removed {
                if let Some(Some(key)) = next.keys.pop_front() {
                    next.index.remove(&key);
                }
                next.counts.pop_front();
            }
            next.base = next.base.checked_add(removed as i128)?;
            return next.splice(0, 0, replacement);
        }
        let fast =
            !self.duplicates && (end == self.keys.len() || (start == 0 && replacement.is_empty()));
        if fast {
            if start == 0 && removed > 0 && replacement.is_empty() {
                for _ in 0..removed {
                    if let Some(Some(key)) = next.keys.pop_front() {
                        next.index.remove(&key);
                    }
                    next.counts.pop_front();
                }
                next.base = next.base.checked_add(removed as i128)?;
            }
            if start > 0 || (start == 0 && !replacement.is_empty()) {
                while next.keys.len() > start {
                    if let Some(Some(key)) = next.keys.pop_back() {
                        next.index.remove(&key);
                    }
                    next.counts.pop_back();
                }
            }
            for key in replacement {
                let position = next.base.checked_add(next.keys.len() as i128)?;
                let count = *next.counts.back()? + i128::from(key.is_some());
                if let Some(key) = &key {
                    if next.index.contains_key(key) {
                        next.duplicates = true;
                    } else {
                        next.index.insert(key.clone(), position);
                    }
                }
                next.keys.push_back(key);
                next.counts.push_back(count);
            }
            return Some(next);
        }
        if !self.duplicates
            && removed == replacement.len()
            && replacement
                .iter()
                .enumerate()
                .all(|(i, k)| self.keys[start + i].is_some() == k.is_some())
        {
            for i in start..end {
                if let Some(key) = &next.keys[i] {
                    next.index.remove(key);
                }
            }
            for (i, key) in replacement.iter().enumerate() {
                if let Some(key) = key {
                    if next.index.contains_key(key) {
                        next.duplicates = true;
                    } else {
                        next.index
                            .insert(key.clone(), self.base + start as i128 + i as i128);
                    }
                }
                next.keys.set(start + i, key.clone());
            }
            if !next.duplicates {
                return Some(next);
            }
        }
        // Interior changes reindex affected positional metadata without reading
        // model records. They deliberately keep the same canonical index owner.
        let mut keys: Vec<_> = self.keys.iter().cloned().collect();
        keys.splice(start..end, replacement);
        Some(Self::new(keys))
    }
}

impl<K: Clone + Eq + Hash> sealed::KeyOrder for KeyIndex<K> {}
impl<K: Clone + Eq + Hash> KeyOrder<K> for KeyIndex<K> {
    fn count_keys(&self, lo: usize, hi: usize) -> usize {
        usize::try_from(
            self.counts[hi.saturating_add(1).min(self.keys.len())]
                .saturating_sub(self.counts[lo.min(self.keys.len())]),
        )
        .unwrap_or(0)
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.index
            .get(key)
            .and_then(|position| usize::try_from(position.checked_sub(self.base)?).ok())
    }
    fn key_at(&self, position: usize) -> Option<K> {
        self.keys.get(position).cloned().flatten()
    }
}

/// The view's order as it stood at a shift-extend — what a stored range is
/// resolved through.
///
/// A range keeps its endpoints, not its rows: `(lo, hi)` positions in THIS
/// snapshot. A view builds its order once per model change and shares it
/// ([`OrderSnapshot::shared`]), so storing a range costs O(1) whatever its
/// span, and the range keeps naming the rows the user saw when they clicked —
/// a later sort or filter does not retarget it (a selection follows
/// its items).
///
/// **The retained-snapshot cost.** A range holds its snapshot alive after the
/// view has moved on to a newer one (a model change), so an old range keeps
/// that order's O(rows) index in memory until the range is cleared or
/// replaced. It allocates nothing new; it only delays a free.
///
/// **Why collection keys are `Send + Sync`.** A `Signal` value is `Send`, so
/// the range's shared order is an `Arc<dyn KeyOrder<K> + Send + Sync>` — and a
/// view's key index behind it needs its keys `Send + Sync`.
pub struct OrderSnapshot<K: 'static>(
    Arc<dyn KeyOrder<K> + Send + Sync>,
    Option<Arc<dyn std::any::Any + Send + Sync>>,
);

impl<K: 'static> Clone for OrderSnapshot<K> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0), self.1.clone())
    }
}

impl<K: 'static> OrderSnapshot<K> {
    /// The view's own shared order (no copy).
    pub fn shared(order: Arc<dyn KeyOrder<K> + Send + Sync>) -> Self {
        Self(order, None)
    }
    /// A view's rows as keys in display order, indexed once for fast key/position queries. `None` is a row whose item is not materialized yet (it
    /// has no key). Keys should be unique; a key the rows repeat names its
    /// FIRST row.
    pub fn indexed(keys: Vec<Option<K>>) -> Self
    where
        K: Clone + Eq + Hash + Send + Sync,
    {
        let index = Arc::new(KeyIndex::new(keys));
        Self(index.clone(), Some(index))
    }
    /// Produce an immutable indexed order with a positional splice. Returns
    /// None for an opaque shared order or invalid coordinates. Existing range
    /// snapshots retain their original keys. Tail append and leading removal
    /// share persistent vector/map nodes instead of copying the loaded index.
    pub fn splice(&self, start: usize, removed: usize, replacement: Vec<Option<K>>) -> Option<Self>
    where
        K: Clone + Eq + Hash + Send + Sync,
    {
        let index = self.1.as_ref()?.downcast_ref::<KeyIndex<K>>()?;
        let index = Arc::new(index.splice(start, removed, replacement)?);
        Some(Self(index.clone(), Some(index)))
    }

    fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<K: 'static> sealed::KeyOrder for OrderSnapshot<K> {}
impl<K: 'static> KeyOrder<K> for OrderSnapshot<K> {
    fn count_keys(&self, lo: usize, hi: usize) -> usize {
        self.0.count_keys(lo, hi)
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.0.position(key)
    }
    fn key_at(&self, position: usize) -> Option<K> {
        self.0.key_at(position)
    }
    fn shared(&self) -> Option<&Arc<dyn KeyOrder<K> + Send + Sync>> {
        Some(&self.0)
    }
}

/// One contiguous stretch of a range: rows `lo..=hi` of its span's snapshot.
/// `lo_key` is the key at `lo`, kept so [`Selection::first`] can lend it.
#[derive(Clone)]
struct Run<K> {
    lo: usize,
    hi: usize,
    lo_key: K,
    hi_key: Option<K>,
}

/// The ranges resolved through ONE snapshot: sorted by `lo`, disjoint and
/// never adjacent (merged), so membership is one position query and a binary
/// search.
#[derive(Clone)]
struct Span<K: 'static> {
    order: OrderSnapshot<K>,
    runs: Vec<Run<K>>,
    /// The live order every row of `runs` was last found present in — a
    /// CACHE shared by every clone of this span (a `Signal::peek` hands out a
    /// clone, and a check that finds nothing absent must not write). Never
    /// part of the value: equality ignores it. Adding rows detaches it.
    validated: Arc<Mutex<Option<OrderSnapshot<K>>>>,
}

/// What the one vanished-key drop asks of a view: is this key still shown?
///
/// A closure answers key by key (and a range is walked on every call). A view
/// that shares its live order also names it ([`Presence::snapshot`]): a range
/// taken over that order, or already found present in it, is skipped without
/// a single order query, so a frame whose rows did not change costs nothing
/// per range; a new snapshot (a model change) walks each range once.
///
/// Sealed: a closure `Fn(&K) -> bool` and an [`OrderSnapshot`] (a view's
/// shared live order) are the implementations.
pub trait Presence<K: 'static>: sealed::Presence<K> {
    /// Whether `key` is still shown.
    fn present(&self, key: &K) -> bool;
    /// The live order the answers come from, when the view shares one.
    fn snapshot(&self) -> Option<OrderSnapshot<K>> {
        None
    }
}

impl<K: 'static, F: Fn(&K) -> bool> sealed::Presence<K> for F {}
impl<K: 'static, F: Fn(&K) -> bool> Presence<K> for F {
    fn present(&self, key: &K) -> bool {
        self(key)
    }
}

/// A view's shared live order answers presence itself: a key is present when
/// the order shows it, and a range over this order (or one already found
/// present in it) is skipped without a query.
impl<K: 'static> sealed::Presence<K> for OrderSnapshot<K> {}
impl<K: 'static> Presence<K> for OrderSnapshot<K> {
    fn present(&self, key: &K) -> bool {
        self.position(key).is_some()
    }
    fn snapshot(&self) -> Option<OrderSnapshot<K>> {
        Some(self.clone())
    }
}

impl<K: Clone + 'static> Span<K> {
    fn new(order: OrderSnapshot<K>) -> Self {
        Self {
            order,
            runs: Vec::new(),
            validated: Arc::new(Mutex::new(None)),
        }
    }
    /// Whether every row is known present in `live` without asking: the span
    /// was taken over `live` itself, or already found present in it.
    fn current(&self, live: Option<&OrderSnapshot<K>>) -> bool {
        live.is_some_and(|live| {
            self.order.same(live)
                || self
                    .validated
                    .lock()
                    .expect("validated cache")
                    .as_ref()
                    .is_some_and(|v| v.same(live))
        })
    }
    fn mark_validated(&self, live: Option<&OrderSnapshot<K>>) {
        if let Some(live) = live {
            *self.validated.lock().expect("validated cache") = Some(live.clone());
        }
    }
    /// The run holding row `p`, by binary search.
    fn run_at(&self, p: usize) -> Option<usize> {
        let i = self.runs.partition_point(|r| r.hi < p);
        (i < self.runs.len() && self.runs[i].lo <= p).then_some(i)
    }
    fn rows(&self) -> usize {
        self.runs
            .iter()
            .map(|r| self.order.0.count_keys(r.lo, r.hi))
            .sum()
    }
    /// Whether every row of every run is still present (a walk).
    fn all_present(&self, present: &impl Presence<K>) -> bool {
        self.runs
            .iter()
            .flat_map(|r| r.lo..=r.hi)
            .all(|p| self.order.0.key_at(p).is_some_and(|k| present.present(&k)))
    }
    /// Remove row `p`, splitting its run. Returns whether it was there.
    fn remove_row(&mut self, p: usize) -> bool {
        let Some(i) = self.run_at(p) else {
            return false;
        };
        let run = self.runs[i].clone();
        let right = (p < run.hi)
            .then(|| {
                (p + 1..=run.hi).find_map(|lo| {
                    self.order.0.key_at(lo).map(|lo_key| Run {
                        lo,
                        hi: run.hi,
                        lo_key,
                        hi_key: run.hi_key.clone(),
                    })
                })
            })
            .flatten();
        let left = (run.lo < p).then(|| Run {
            lo: run.lo,
            hi: p - 1,
            lo_key: run.lo_key.clone(),
            hi_key: self.order.0.key_at(p - 1),
        });
        self.runs.splice(i..=i, left.into_iter().chain(right));
        true
    }
    /// Add rows `lo..=hi`, merging with any run they overlap or touch. The
    /// new rows are not validated: the span leaves the shared cache.
    fn add(&mut self, lo: usize, hi: usize, lo_key: K, hi_key: K) {
        self.validated = Arc::new(Mutex::new(None));
        let first = self.runs.partition_point(|r| r.hi.saturating_add(1) < lo);
        let last = self.runs.partition_point(|r| r.lo <= hi.saturating_add(1));
        let mut merged = Run {
            lo,
            hi,
            lo_key,
            hi_key: Some(hi_key),
        };
        for r in &self.runs[first..last] {
            if r.lo < merged.lo {
                merged.lo = r.lo;
                merged.lo_key = r.lo_key.clone();
            }
            if r.hi > merged.hi {
                merged.hi = r.hi;
                merged.hi_key = r.hi_key.clone();
            }
        }
        self.runs.splice(first..last, std::iter::once(merged));
    }
}

/// View-side selection state for a collection view (`docs/MODEL_VIEW.md:240-244`),
/// keyed by the model's stable key `K` (see the module docs).
///
/// It couples a [`SelectionMode`] with the selected keys and an `anchor` — the
/// last clicked key, read by [`shift_click`](Selection::shift_click) to build a
/// contiguous range.
///
/// # Explicit keys and ranges
///
/// A clicked key is stored as itself. A shift-extended RANGE is stored as a
/// run over the view's [`OrderSnapshot`] — its endpoints, not its rows — so a
/// shift-click across a million rows costs O(1): membership asks the snapshot
/// for the key's position once and binary-searches the runs; iteration walks
/// the snapshot lazily; [`len`](Selection::len) sums the runs. Toggling a key
/// inside a range splits its run, and a vanished key inside a range splits it
/// the same way ([`Selection::retain_present`]). The explicit keys and the runs
/// never overlap. The retained-snapshot cost is described at
/// [`OrderSnapshot`].
///
/// Equality is SET equality: two selections are equal when their modes,
/// anchors, current keys and key sets are, whatever order the keys were selected in and
/// whether a key is held explicitly or inside a run.
#[derive(Clone)]
pub struct Selection<K: Clone + Eq + Hash + 'static> {
    /// The active selection mode; gates every transition.
    mode: SelectionMode,
    /// The explicitly selected keys, in selection order (never inside a run).
    keys: IndexSet<K>,
    /// The shift-extended ranges, one span per order snapshot.
    spans: Vec<Span<K>>,
    /// The last clicked key, for shift-extend. `None` until the first
    /// `click`/`modifier_click` in a selecting mode.
    anchor: Option<K>,
    /// Navigation endpoint, distinct from the fixed Shift-range anchor.
    current: Option<K>,
    /// **What the anchor's click left**: the explicit keys and ranges
    /// as they stood before the current anchor's first shift-click. Every
    /// later shift-click from the same anchor starts over from it, so a second
    /// Shift press REPLACES the previous range (Finder, `NSTableView`): click
    /// 0, Shift 3, Shift 1 selects 0..=1. `None` until a shift-click; any
    /// other transition (a click, a toggle, `select_only`, `clear`, a
    /// vanished-key drop) forgets it. Gesture memory, not part of the value:
    /// equality ignores it.
    shift_base: Option<Box<ShiftBase<K>>>,
}

/// The selection a shift-click range is laid over (see `Selection::shift_base`).
#[derive(Clone)]
struct ShiftBase<K: 'static> {
    keys: IndexSet<K>,
    spans: Vec<Span<K>>,
}

impl<K: Clone + Eq + Hash + std::fmt::Debug + 'static> std::fmt::Debug for Selection<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let runs: Vec<Vec<(usize, usize)>> = self
            .spans
            .iter()
            .map(|s| s.runs.iter().map(|r| (r.lo, r.hi)).collect())
            .collect();
        f.debug_struct("Selection")
            .field("mode", &self.mode)
            .field("keys", &self.keys)
            .field("runs", &runs)
            .field("anchor", &self.anchor)
            .field("current", &self.current)
            .finish()
    }
}

impl<K: Clone + Eq + Hash + 'static> PartialEq for Selection<K> {
    fn eq(&self, other: &Self) -> bool {
        if self.mode != other.mode || self.anchor != other.anchor || self.current != other.current {
            return false;
        }
        let same_keys =
            self.keys.len() == other.keys.len() && self.keys.iter().all(|k| other.keys.contains(k));
        let same_runs = self.spans.len() == other.spans.len()
            && self.spans.iter().zip(&other.spans).all(|(a, b)| {
                a.order.same(&b.order)
                    && a.runs.len() == b.runs.len()
                    && a.runs
                        .iter()
                        .zip(&b.runs)
                        .all(|(x, y)| x.lo == y.lo && x.hi == y.hi)
            });
        if same_keys && same_runs {
            return true;
        }
        if self.spans.is_empty() && other.spans.is_empty() {
            return false;
        }
        // Different shapes may still hold the same set (a range vs the same
        // keys clicked one by one): compare the sets, cheapest test first.
        self.len() == other.len() && self.iter().all(|k| other.contains(&k))
    }
}

impl<K: Clone + Eq + Hash + 'static> Eq for Selection<K> {}

impl<K: Clone + Eq + Hash + 'static> Selection<K> {
    /// A new, empty selection in `mode` (no `anchor`).
    pub fn new(mode: SelectionMode) -> Self {
        Self {
            mode,
            keys: IndexSet::new(),
            spans: Vec::new(),
            anchor: None,
            current: None,
            shift_base: None,
        }
    }

    /// A [`SelectionMode::Single`] selection holding `key` (its anchor too).
    pub fn single(key: K) -> Self {
        let mut selection = Self::new(SelectionMode::Single);
        selection.select_only(key);
        selection
    }

    /// The active [`SelectionMode`].
    pub fn mode(&self) -> SelectionMode {
        self.mode
    }

    /// Whether `key` is selected — explicitly, or inside a range (one
    /// position query per order snapshot, then a binary search over its runs).
    pub fn contains(&self, key: &K) -> bool {
        self.keys.contains(key) || self.in_runs(key)
    }

    fn in_runs(&self, key: &K) -> bool {
        self.spans.iter().any(|span| {
            span.order
                .0
                .position(key)
                .is_some_and(|p| span.run_at(p).is_some())
        })
    }

    /// The number of selected keys: the explicit keys plus the rows of every
    /// run. O(runs) over one order snapshot; ranges over SEVERAL snapshots (a
    /// model change between shift-clicks) may share keys, so that rare case
    /// counts distinct keys by walking them.
    pub fn len(&self) -> usize {
        if self.spans.len() <= 1 {
            self.keys.len() + self.spans.iter().map(Span::rows).sum::<usize>()
        } else {
            self.iter().count()
        }
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.spans.is_empty()
    }

    /// The stored anchor — the last clicked key. Set by `click` /
    /// `modifier_click` / `select_only`; **left unchanged** by `shift_click`
    /// (DD-E).
    pub fn anchor(&self) -> Option<&K> {
        self.anchor.as_ref()
    }
    /// Last interaction/navigation endpoint. Shift extension keeps `anchor`
    /// fixed while moving this key; views sharing a selection share its cursor.
    /// A toggled-off key can remain current until removed from the model.
    pub fn current(&self) -> Option<&K> {
        self.current.as_ref()
    }
    /// Move the navigation endpoint without changing membership or the Shift
    /// anchor. Views supply eligibility from their live model; None removes it.
    pub fn set_current(&mut self, key: Option<K>) {
        self.current = key;
    }

    /// The selected keys: the explicit keys in the order they were selected,
    /// then each range's rows in its view order — walked lazily through the
    /// order snapshot (no key is materialised ahead of the walk). A key held by
    /// ranges over two snapshots is yielded once.
    pub fn iter(&self) -> impl Iterator<Item = K> + '_ {
        let ranged = self.spans.iter().enumerate().flat_map(move |(i, span)| {
            span.runs
                .iter()
                .flat_map(move |run| (run.lo..=run.hi).filter_map(move |p| span.order.0.key_at(p)))
                .filter(move |k| {
                    !self.spans[..i].iter().any(|earlier| {
                        earlier
                            .order
                            .0
                            .position(k)
                            .is_some_and(|p| earlier.run_at(p).is_some())
                    })
                })
        });
        self.keys.iter().cloned().chain(ranged)
    }

    /// The first selected key — THE selection of a single-select view: the
    /// first explicit key, else the first row of the first range.
    pub fn first(&self) -> Option<&K> {
        self.keys.first().or_else(|| {
            self.spans
                .first()
                .and_then(|s| s.runs.first())
                .map(|r| &r.lo_key)
        })
    }

    /// Clear the selection and its anchor (the mode is kept).
    pub fn clear(&mut self) {
        self.keys.clear();
        self.spans.clear();
        self.anchor = None;
        self.current = None;
        self.shift_base = None;
    }

    /// Switch to `mode`, clearing the selection (and `anchor`) when the new
    /// mode **narrows** below the live cardinality (DD-C): any transition into
    /// [`SelectionMode::None`] (capacity 0), or into [`SelectionMode::Single`]
    /// while `len() > 1` (capacity 1). Non-narrowing transitions preserve the
    /// selection.
    pub fn set_mode(&mut self, mode: SelectionMode) {
        let narrows = match mode {
            SelectionMode::None => true,
            SelectionMode::Single => self.len() > 1,
            SelectionMode::Multiple | SelectionMode::MultipleWithModifier => false,
        };
        if narrows {
            self.clear();
        }
        self.mode = mode;
    }

    /// **The one vanished-key drop**: drop from the
    /// shared `selection` every key `present` rejects — a deleted or
    /// filtered-out item leaves the selection; no other row takes its place.
    /// The kept keys keep their order; an anchor that is dropped is cleared;
    /// a vanished key inside a range splits its run. The
    /// signal is written only when a key actually dropped (an untracked check
    /// first, so a view may call this on every prepare, and a read never
    /// subscribes). Returns whether it wrote.
    pub fn retain_present(
        selection: impl Into<openapp_signals::SignalBinding<Self>>,
        present: impl Presence<K>,
    ) -> bool {
        let selection = selection.into();
        let sel = selection.peek();
        let live = if sel.spans.is_empty() {
            None
        } else {
            present.snapshot()
        };
        let keys_ok = sel.keys.iter().all(|k| present.present(k));
        let spans_ok = sel
            .spans
            .iter()
            .all(|span| span.current(live.as_ref()) || span.all_present(&present));
        let anchor_ok = sel.anchor.as_ref().is_none_or(|key| {
            // Reuse the membership already established above, including cached
            // range endpoints, without querying an unchanged order again.
            (keys_ok && sel.keys.contains(key))
                || (spans_ok
                    && sel
                        .spans
                        .iter()
                        .any(|span| span.runs.iter().any(|run| &run.lo_key == key)))
                || present.present(key)
        });
        let current_ok = sel.current.as_ref().is_none_or(|key| {
            (keys_ok && sel.keys.contains(key))
                || (spans_ok
                    && sel.spans.iter().any(|span| {
                        span.runs
                            .iter()
                            .any(|run| &run.lo_key == key || run.hi_key.as_ref() == Some(key))
                    }))
                || present.present(key)
        });
        if keys_ok && spans_ok && anchor_ok && current_ok {
            for span in &sel.spans {
                span.mark_validated(live.as_ref());
            }
            return false;
        }
        selection.update_if_changed(|selection| selection.drop_absent(&present, live.as_ref()))
    }

    fn drop_absent(&mut self, present: &impl Presence<K>, live: Option<&OrderSnapshot<K>>) {
        self.shift_base = None;
        self.keys.retain(|k| present.present(k));
        for span in &mut self.spans {
            if span.current(live) {
                continue;
            }
            let gone: Vec<usize> = span
                .runs
                .iter()
                .flat_map(|r| r.lo..=r.hi)
                .filter(|&p| span.order.0.key_at(p).is_none_or(|k| !present.present(&k)))
                .collect();
            for p in gone {
                span.remove_row(p);
            }
            span.mark_validated(live);
        }
        self.spans.retain(|s| !s.runs.is_empty());
        if self.anchor.as_ref().is_some_and(|a| !present.present(a)) {
            self.anchor = None;
        }
        if self.current.as_ref().is_some_and(|a| !present.present(a)) {
            self.current = None;
        }
    }

    /// Select exactly `key` — what a keyboard move does in every selecting
    /// mode (native lists: an arrow key moves the selection, it never toggles
    /// rows into it). The anchor becomes `key`. No-op in `None`.
    pub fn select_only(&mut self, key: K) {
        if self.mode == SelectionMode::None {
            return;
        }
        self.keys.clear();
        self.spans.clear();
        self.shift_base = None;
        self.keys.insert(key.clone());
        self.current = Some(key.clone());
        self.anchor = Some(key);
    }

    /// A primary (bare) click on `key`. Mode-gated
    /// (`docs/MODEL_VIEW.md:246-252`):
    ///
    /// - `None`: no-op (DD-B).
    /// - `Single` / `MultipleWithModifier`: **replace** — select `key` alone;
    ///   the anchor becomes `key`.
    /// - `Multiple`: **toggle** `key`; the anchor becomes `key`.
    pub fn click(&mut self, key: K) {
        match self.mode {
            SelectionMode::None => {}
            SelectionMode::Single | SelectionMode::MultipleWithModifier => self.select_only(key),
            SelectionMode::Multiple => {
                self.toggle(&key);
                self.current = Some(key.clone());
                self.anchor = Some(key);
            }
        }
    }

    /// A Cmd/Ctrl-modified click on `key`. Mode-gated:
    ///
    /// - `None`: no-op (DD-B).
    /// - `Single`: treated as a bare [`click`](Selection::click) (replace).
    /// - `Multiple` / `MultipleWithModifier`: **toggle** `key` into the set
    ///   (a key inside a range splits its run); the anchor becomes `key`.
    pub fn modifier_click(&mut self, key: K) {
        match self.mode {
            SelectionMode::None => {}
            SelectionMode::Single => self.click(key),
            SelectionMode::Multiple | SelectionMode::MultipleWithModifier => {
                self.toggle(&key);
                self.current = Some(key.clone());
                self.anchor = Some(key);
            }
        }
    }

    /// A Shift-modified click on `key`, selecting the contiguous range from
    /// the **stored** anchor to `key` in the view's `order`. Mode-gated:
    ///
    /// - `None`: no-op (DD-B).
    /// - `Single`: select `key` alone; the anchor becomes `key`.
    /// - `Multiple` / `MultipleWithModifier`: select every row the view shows
    ///   between the anchor and `key`, both included — stored as one run over
    ///   `order` (O(1), whatever the span) — on top of what
    ///   the anchor's click left. The anchor is **read, never written**
    ///   (DD-E), and a later shift-click from the same anchor REPLACES the
    ///   previous range rather than adding to it (as in a desktop list: click
    ///   0, Shift 3, Shift 1 selects 0..=1; rows a Cmd-click selected before
    ///   the anchor stay). With no anchor — or an anchor the view no longer
    ///   shows — it is a plain click: `key` alone is selected (the rows
    ///   selected before are cleared) and becomes the anchor.
    pub fn shift_click<O: KeyOrder<K> + Send + Sync + 'static>(&mut self, key: K, order: O) {
        let current = key.clone();
        match self.mode {
            SelectionMode::None => {}
            SelectionMode::Single => self.select_only(key),
            SelectionMode::Multiple | SelectionMode::MultipleWithModifier => {
                let order = match order.shared() {
                    Some(shared) => OrderSnapshot(Arc::clone(shared), None),
                    None => OrderSnapshot(Arc::new(order), None),
                };
                let anchor = self.anchor.clone();
                let range = anchor
                    .as_ref()
                    .and_then(|a| order.0.position(a).map(|p| (p, a.clone())))
                    .zip(order.0.position(&key));
                match range {
                    Some(((a, anchor_key), b)) => {
                        // D-03: start over from what the anchor's click left.
                        match &self.shift_base {
                            Some(base) => {
                                self.keys = base.keys.clone();
                                self.spans = base.spans.clone();
                            }
                            None => {
                                self.shift_base = Some(Box::new(ShiftBase {
                                    keys: self.keys.clone(),
                                    spans: self.spans.clone(),
                                }));
                            }
                        }
                        let (lo, hi, lo_key, hi_key) = if a <= b {
                            (a, b, anchor_key, key)
                        } else {
                            (b, a, key, anchor_key)
                        };
                        // The explicit keys and the runs never overlap.
                        self.keys
                            .retain(|k| order.0.position(k).is_none_or(|p| p < lo || p > hi));
                        let span = match self.spans.iter().position(|s| s.order.same(&order)) {
                            Some(i) => &mut self.spans[i],
                            None => {
                                self.spans.push(Span::new(order.clone()));
                                let pushed = self.spans.len() - 1;
                                &mut self.spans[pushed]
                            }
                        };
                        span.add(lo, hi, lo_key, hi_key);
                    }
                    // No anchor, or one (or `key`) the view does not show:
                    // a plain click on `key`.
                    None => self.select_only(key),
                }
            }
        }
        if self.mode != SelectionMode::None {
            self.current = Some(current);
        }
    }

    /// Toggle membership of `key`: remove it (explicitly held, or a row of a
    /// range — the run splits), else insert it.
    fn toggle(&mut self, key: &K) {
        self.shift_base = None;
        if self.keys.shift_remove(key) {
            return;
        }
        let mut removed = false;
        for span in &mut self.spans {
            if let Some(p) = span.order.0.position(key) {
                removed |= span.remove_row(p);
            }
        }
        self.spans.retain(|s| !s.runs.is_empty());
        if !removed {
            self.keys.insert(key.clone());
        }
    }
}

/// `Selection::default()` is an empty [`SelectionMode::Single`] selection
/// (DD-F — the most common list-selection default).
impl<K: Clone + Eq + Hash + 'static> Default for Selection<K> {
    fn default() -> Self {
        Self::new(SelectionMode::Single)
    }
}

/// The `SelectionMode` totality witness, moved here from the conformance test
/// `misc_7::conf_s3_3_6_selection` (api-h2 lane E2): `SelectionMode` is
/// `#[non_exhaustive]` (P1, a growable INPUT enum), so only this crate can
/// still match it without a `_` arm.
#[cfg(test)]
mod mode_totality {
    use super::SelectionMode;

    /// DOC: `SelectionMode` has 4 variants — None, Single, Multiple,
    /// MultipleWithModifier. This match has no `_`
    /// arm, so a fifth mode fails to compile HERE until the doc, this witness
    /// and the transition oracle (`tests/misc_4/po_selection_oracle.rs`) model
    /// it.
    #[test]
    fn selection_mode_has_exactly_four_variants() {
        for mode in [
            SelectionMode::None,
            SelectionMode::Single,
            SelectionMode::Multiple,
            SelectionMode::MultipleWithModifier,
        ] {
            let tag = match mode {
                SelectionMode::None => "none",
                SelectionMode::Single => "single",
                SelectionMode::Multiple => "multiple",
                SelectionMode::MultipleWithModifier => "multi_mod",
            };
            assert!(["none", "single", "multiple", "multi_mod"].contains(&tag));
        }
    }
}

#[cfg(test)]
mod persistent_order_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[derive(Debug)]
    struct Counted(usize, Arc<AtomicUsize>);
    impl Clone for Counted {
        fn clone(&self) -> Self {
            self.1.fetch_add(1, Ordering::Relaxed);
            Self(self.0, self.1.clone())
        }
    }
    impl PartialEq for Counted {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }
    impl Eq for Counted {}
    impl Hash for Counted {
        fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
            self.0.hash(h)
        }
    }
    #[test]
    fn append_and_leading_removal_share_old_index_instead_of_copying_every_key() {
        let clones = Arc::new(AtomicUsize::new(0));
        let old = OrderSnapshot::indexed(
            (0..100_000)
                .map(|i| Some(Counted(i, clones.clone())))
                .collect(),
        );
        clones.store(0, Ordering::Relaxed);
        let appended = old
            .splice(100_000, 0, vec![Some(Counted(100_000, clones.clone()))])
            .unwrap();
        assert!(
            clones.load(Ordering::Relaxed) < 4096,
            "append cloned {} keys",
            clones.load(Ordering::Relaxed)
        );
        clones.store(0, Ordering::Relaxed);
        let prepended = old
            .splice(0, 0, vec![Some(Counted(200_000, clones.clone()))])
            .unwrap();
        assert!(
            clones.load(Ordering::Relaxed) < 4096,
            "prepend copied the loaded order"
        );
        assert_eq!(prepended.position(&Counted(0, clones.clone())), Some(1));
        assert_eq!(prepended.count_keys(0, usize::MAX), 100_001);
        clones.store(0, Ordering::Relaxed);
        let trimmed = appended.splice(0, 2, Vec::new()).unwrap();
        assert!(
            clones.load(Ordering::Relaxed) < 4096,
            "trim cloned {} keys",
            clones.load(Ordering::Relaxed)
        );
        assert_eq!(old.position(&Counted(2, clones.clone())), Some(2));
        assert_eq!(trimmed.position(&Counted(2, clones.clone())), Some(0));
        assert_eq!(old.key_at(100_000), None);
        assert_eq!(trimmed.count_keys(0, usize::MAX), 99_999);
    }
}
