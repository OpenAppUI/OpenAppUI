//! A collection's rows as stable keys in display order.
//!
//! A collection view SELECTS by key — the model's stable identity, so a
//! selection follows its item through sorts, filters, moves and inserts —
//! while input, paint and the accessibility tree work in ROW positions.
//! [`RowKeys`] is the one translation between the two for a view's live
//! rows: the key at a position, the position of a key. The same value is the
//! [`KeyOrder`] a shift-extend range spans and the row source the keyboard
//! cursor walks.

use std::hash::Hash;
use std::rc::Rc;

use openapp_model::{KeyOrder, OrderSnapshot, Selection};

/// A view's live rows as keys, in display order — the ONE key trait, which
/// the runtime's item host reads too.
pub(crate) use openapp_widget::RowKeys;

/// The live row keys a view reads — a tracked read inside a reactive
/// computation, so a model change re-runs it.
pub(crate) type KeySource<K> = Rc<dyn Fn() -> Rc<dyn RowKeys<K>>>;

/// Rows keyed by their own position — the private selection of a view no app
/// bound: it has no item identity to follow, and nothing outside the view reads it.
pub(crate) struct PositionKeys(pub usize);

impl RowKeys<usize> for PositionKeys {
    fn len(&self) -> usize {
        self.0
    }
    fn position(&self, key: &usize) -> Option<usize> {
        (*key < self.0).then_some(*key)
    }
    fn key_at(&self, position: usize) -> Option<usize> {
        (position < self.0).then_some(position)
    }
}

/// Rows keyed by the app's key function, snapshotted once per model change.
/// A row whose item is not materialized yet (an async model) has no key. The
/// index is the shared order itself, so a selection range is stored over this
/// very snapshot ([`RowKeys::shared_order`]) — no copy.
pub(crate) struct ItemKeys<K: 'static> {
    len: usize,
    order: OrderSnapshot<K>,
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> ItemKeys<K> {
    /// Keys should be unique; a key the rows repeat names its FIRST row.
    pub(crate) fn new(keys: Vec<Option<K>>) -> Self {
        Self {
            len: keys.len(),
            order: OrderSnapshot::indexed(keys),
        }
    }
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> RowKeys<K> for ItemKeys<K> {
    fn len(&self) -> usize {
        self.len
    }
    fn position(&self, key: &K) -> Option<usize> {
        self.order.position(key)
    }
    fn key_at(&self, position: usize) -> Option<K> {
        self.order.key_at(position)
    }
    fn shared_order(&self) -> Option<OrderSnapshot<K>> {
        Some(self.order.clone())
    }
}

/// A view's rows as the order a selection range is stored over: the view's
/// own snapshot when it shares one (O(1)), else a copy of the rows (a tree's
/// or a column's visible rows, which it builds per click anyway).
pub(crate) struct RowOrder<K: 'static>(OrderSnapshot<K>);

impl<K: Clone + Eq + Hash + Send + Sync + 'static> From<Rc<dyn RowKeys<K>>> for RowOrder<K> {
    fn from(keys: Rc<dyn RowKeys<K>>) -> Self {
        Self(keys.shared_order().unwrap_or_else(|| {
            let rows = (0..keys.len())
                .map(|position| keys.key_at(position))
                .collect();
            OrderSnapshot::indexed(rows)
        }))
    }
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> From<&[K]> for RowOrder<K> {
    fn from(keys: &[K]) -> Self {
        Self(OrderSnapshot::indexed(
            keys.iter().cloned().map(Some).collect(),
        ))
    }
}

/// The one vanished-key drop, answered by a view's live rows: a key is
/// present when the rows show it, and a range over the rows' shared order (or
/// one already found present in it) is skipped without a query.
/// `Presence` is sealed; the shared order answers it itself.
pub(crate) fn retain_live<K: Clone + Eq + Hash + 'static>(
    selection: impl Into<openapp_signals::SignalBinding<Selection<K>>>,
    keys: &Rc<dyn RowKeys<K>>,
) -> bool {
    let selection = selection.into();

    match keys.shared_order() {
        Some(order) => Selection::retain_present(selection, order),
        None => Selection::retain_present(selection, |key: &K| keys.position(key).is_some()),
    }
}

/// Revision checking and dependency tracking shared by both closure adapters.
type Projection = Option<Rc<dyn std::any::Any>>;
#[allow(clippy::type_complexity)]
struct KeyCache<K: 'static>(std::cell::RefCell<Option<(u64, Projection, Rc<ItemKeys<K>>)>>);

impl<K: 'static> Default for KeyCache<K> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> KeyCache<K> {
    fn read(
        &self,
        reactivity: &openapp_model::ModelReactivity,
        projection: Projection,
        len: usize,
        at: impl Fn(usize) -> Option<K>,
    ) -> Rc<dyn RowKeys<K>> {
        reactivity.track_content();
        reactivity.track_geometry();
        let revision = reactivity.revision();
        let old = self.0.borrow().clone();
        let same =
            old.as_ref().is_some_and(
                |(_, owner, _)| match (owner.as_ref(), projection.as_ref()) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                    _ => false,
                },
            );
        if let Some((cached, _, keys)) = &old {
            if *cached == revision && same {
                return keys.clone();
            }
        }
        // The publisher keeps bounded edit metadata, not another listener/wake
        // bridge or a projected data vector. A gap/reset rebuilds from live data.
        let changes = reactivity.row_changes_since(old.as_ref().map_or(revision, |c| c.0));
        let updated = old
            .as_ref()
            .filter(|_| same)
            .and_then(|(_, _, keys)| update_keys(keys, changes.as_ref()?, len, &at));
        let keys = Rc::new(updated.unwrap_or_else(|| ItemKeys::new((0..len).map(&at).collect())));
        if reactivity.revision() == revision {
            *self.0.borrow_mut() = Some((revision, projection, keys.clone()));
        }
        keys
    }
}

fn update_keys<K: Clone + Eq + Hash + Send + Sync + 'static>(
    old: &ItemKeys<K>,
    changes: &[openapp_model::ListChange],
    final_len: usize,
    at: &impl Fn(usize) -> Option<K>,
) -> Option<ItemKeys<K>> {
    use openapp_model::ListChange::*;
    let mut len = old.len;
    let mut order = old.order.clone();
    let mut dirty: Vec<std::ops::Range<usize>> = Vec::new();
    for change in changes {
        let (start, removed, inserted) = match *change {
            Inserted { start, len } => (start, 0, len),
            Removed { start, len } => (start, len, 0),
            Updated { start, len: count } => {
                if start.checked_add(count)? > len {
                    return None;
                }
                dirty.push(start..start + count);
                continue;
            }
            Moved {
                from,
                to,
                len: count,
            } => {
                if !dirty.is_empty() || from.checked_add(count)? > len || to > len - count {
                    return None;
                }
                let keys = (from..from + count).map(|i| order.key_at(i)).collect();
                order = order.splice(from, count, Vec::new())?.splice(to, 0, keys)?;
                continue;
            }
            Reset => return None,
        };
        let end = start.checked_add(removed)?;
        if end > len {
            return None;
        }
        // Carry pending value reads into FINAL coordinates, so several appends
        // or a trim+append can be consumed before a reactive flush.
        dirty = dirty
            .into_iter()
            .flat_map(|r| {
                let mut parts = Vec::new();
                if r.start < start {
                    parts.push(r.start..r.end.min(start));
                }
                if r.end > end {
                    parts.push(
                        (r.start.max(end) - removed + inserted)..(r.end - removed + inserted),
                    );
                }
                parts
            })
            .collect();
        order = order.splice(start, removed, vec![None; inserted])?;
        if inserted > 0 {
            dirty.push(start..start + inserted);
        }
        len = len.checked_sub(removed)?.checked_add(inserted)?;
    }
    if len != final_len {
        return None;
    }
    dirty.sort_by_key(|r| r.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for r in dirty {
        if let Some(last) = merged.last_mut().filter(|last| last.end >= r.start) {
            last.end = last.end.max(r.end);
        } else {
            merged.push(r);
        }
    }
    for r in merged {
        order = order.splice(r.start, r.len(), r.clone().map(at).collect())?;
    }
    Some(ItemKeys { len, order })
}

/// Revision-checked shared row-key projection. Reads only inserted/updated
/// records for precise edits; resets and history gaps rebuild conservatively.
pub(crate) fn cached_keys<K: Clone + Eq + Hash + Send + Sync + 'static>(
    reactivity: openapp_model::ModelReactivity,
    len: impl Fn() -> usize + 'static,
    at: impl Fn(usize) -> Option<K> + 'static,
) -> KeySource<K> {
    let cache = KeyCache::default();
    Rc::new(move || cache.read(&reactivity, None, len(), &at))
}

pub(crate) type KeysOf<M, K> = Rc<dyn Fn(&M) -> Rc<dyn RowKeys<K>>>;

/// The same key projection for the model owned by TableView/TreeGrid.
pub(crate) fn cached_keys_of<M: 'static, K: Clone + Eq + Hash + Send + Sync + 'static>(
    reactivity: impl Fn(&M) -> (openapp_model::ModelReactivity, Projection) + 'static,
    len: impl Fn(&M) -> usize + 'static,
    at: impl Fn(&M, usize) -> Option<K> + 'static,
) -> KeysOf<M, K> {
    let cache = KeyCache::default();
    Rc::new(move |model: &M| {
        let (reactivity, projection) = reactivity(model);
        cache.read(&reactivity, projection, len(model), |i| at(model, i))
    })
}

/// The keyboard cursor walks the same rows.
impl<K: Clone + Eq> crate::row_cursor::RowSource<K> for dyn RowKeys<K> {
    fn len(&self) -> usize {
        RowKeys::len(self)
    }
    fn key_at(&self, index: usize) -> Option<K> {
        RowKeys::key_at(self, index)
    }
    fn index_of(&self, key: &K) -> Option<usize> {
        self.position(key)
    }
}

/// A selection read together with the rows it resolves against — "is row
/// `n` selected?" for a view that paints and publishes by row.
pub(crate) struct SelectedRows<K: Clone + Eq + Hash + 'static> {
    pub(crate) selection: Selection<K>,
    pub(crate) keys: Rc<dyn RowKeys<K>>,
}

impl<K: Clone + Eq + Hash + 'static> SelectedRows<K> {
    /// Whether the row at `position` is selected.
    pub(crate) fn is(&self, position: usize) -> bool {
        row_selected(&*self.keys, &self.selection, position)
    }
}

/// Whether the row at `position` is selected.
pub(crate) fn row_selected<K: Clone + Eq + Hash + 'static>(
    keys: &dyn RowKeys<K>,
    selection: &Selection<K>,
    position: usize,
) -> bool {
    !selection.is_empty()
        && keys
            .key_at(position)
            .is_some_and(|key| selection.contains(&key))
}

/// A key-driven collection's keyboard cursor: it stands on the selection's
/// anchor, an arrow REPLACES the selection with the row it lands on (in every
/// mode — native lists move, they never toggle rows in), and a vanished key is
/// dropped, never retargeted.
pub(crate) fn selection_cursor<K: Clone + Eq + Hash + 'static>(
    selection: impl Into<openapp_signals::SignalBinding<Selection<K>>>,
) -> crate::row_cursor::RowCursor<'static, K> {
    let selection = selection.into();

    let read = selection.clone();
    let write = selection.clone();
    crate::row_cursor::RowCursor::bind(
        move |tracked| {
            if tracked {
                read.get().current().cloned()
            } else {
                read.peek().current().cloned()
            }
        },
        move |next| {
            write.update_if_changed(|selection| match next {
                Some(key) => selection.select_only(key),
                None => selection.clear(),
            });
        },
        false,
    )
    .dropping_vanished()
}

/// Select the materialized/eligible collection, retaining Selection's mode.
/// A full enabled order stays a compact range rather than enumerated keys.
/// A selection that holds at most one row (`Single`, `None`) is left as it is:
/// Select All has nothing to extend there, and must not move the selected row.
pub(crate) fn select_all_rows<K: Clone + Eq + Hash + Send + Sync + 'static>(
    selection: impl Into<openapp_signals::SignalBinding<Selection<K>>>,
    keys: Rc<dyn RowKeys<K>>,
    mut enabled: impl FnMut(usize) -> bool,
) {
    let selection = selection.into();
    if matches!(
        selection.peek().mode(),
        openapp_model::SelectionMode::Single | openapp_model::SelectionMode::None
    ) {
        return;
    }
    let eligible: Vec<K> = (0..keys.len())
        .filter(|i| enabled(*i))
        .filter_map(|i| keys.key_at(i))
        .collect();
    selection.update_if_changed(|s| {
        s.clear();
        if let (Some(first), Some(last)) = (eligible.first(), eligible.last()) {
            if eligible.len() == keys.len() {
                s.select_only(first.clone());
                s.shift_click(last.clone(), RowOrder::from(keys.clone()).0);
            } else {
                for key in &eligible {
                    s.modifier_click(key.clone());
                }
            }
        }
    });
}

/// **The ONE click routine of the row collections**.
///
/// ListView, TableView, Tree and ColumnView answer a press on a row through
/// this function, and nothing else writes the `Selection` click verbs: Shift
/// extends from the anchor over `order` (the rows in display order), the
/// accelerator (Cmd on macOS, Ctrl elsewhere) toggles, a plain press clicks.
/// The selection's own [`openapp_model::SelectionMode`] decides what each
/// verb may do. A disabled row never reaches here: the caller skips it first.
pub(crate) fn click_row<K, O>(
    selection: impl Into<openapp_signals::SignalBinding<Selection<K>>>,
    key: K,
    modifiers: openapp_platform::Modifiers,
    order: O,
) where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    O: Into<RowOrder<K>>,
{
    let selection = selection.into();

    if modifiers.shift {
        // Card `w5-170`: the range is stored over the view's order snapshot
        // (no row is materialized). Only a Shift press converts the order.
        let order = order.into().0;
        selection.update_if_changed(|s| s.shift_click(key, order));
    } else if openapp_platform::Shortcut::accelerator_class(
        modifiers,
        crate::editor::caret_edit::nav_platform(),
    ) {
        selection.update_if_changed(|s| s.modifier_click(key));
    } else {
        selection.update_if_changed(|s| s.click(key));
    }
}

/// The order that [`click_row`] takes over rows of which some are not
/// `enabled`: a range that Shift extends leaves those out, as Select All does.
pub(crate) enum ClickOrder<K: 'static> {
    /// Every row of the view.
    All(Rc<dyn RowKeys<K>>),
    /// The rows of the range that can be selected.
    Range(RowOrder<K>),
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> From<ClickOrder<K>> for RowOrder<K> {
    fn from(order: ClickOrder<K>) -> Self {
        match order {
            ClickOrder::All(keys) => keys.into(),
            ClickOrder::Range(rows) => rows,
        }
    }
}

impl<K: Clone + Eq + Hash + Send + Sync + 'static> ClickOrder<K> {
    pub(crate) fn new(
        selection: &openapp_signals::SignalBinding<Selection<K>>,
        key: &K,
        modifiers: openapp_platform::Modifiers,
        keys: Rc<dyn RowKeys<K>>,
        enabled: Option<&dyn Fn(usize) -> bool>,
    ) -> Self {
        let range = enabled
            .filter(|_| modifiers.shift)
            .and_then(|enabled| enabled_range(&selection.peek(), key, &*keys, enabled));
        range.map_or(Self::All(keys), Self::Range)
    }
}

/// The rows from the selection's anchor to `key`, without the ones that are not
/// `enabled`. `None` where every row in between can be selected.
fn enabled_range<K>(
    selection: &Selection<K>,
    key: &K,
    keys: &dyn RowKeys<K>,
    enabled: &dyn Fn(usize) -> bool,
) -> Option<RowOrder<K>>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    let (from, to) = (keys.position(selection.anchor()?)?, keys.position(key)?);
    let (low, high) = (from.min(to), from.max(to));
    // The ends are the anchor and the pressed row.
    let left_out = |position: usize| position > low && position < high && !enabled(position);
    (low..=high).any(left_out).then(|| {
        let rows = (low..=high).map(|position| {
            (!left_out(position))
                .then(|| keys.key_at(position))
                .flatten()
        });
        RowOrder(OrderSnapshot::indexed(rows.collect()))
    })
}

/// **A press on a row of a list the app draws itself** — the framework's one
/// click routine for row collections (`click_row`, which ListView,
/// TableView, Tree and ColumnView answer a press through), open to any list:
/// a plain press selects the row alone, Shift extends from the anchor over
/// `rows` (the list's keys in display order), the accelerator (Cmd on macOS,
/// Ctrl elsewhere) toggles the row. The `selection`'s own
/// [`openapp_model::SelectionMode`] decides what each verb may do — seed it
/// `Selection::new(SelectionMode::MultipleWithModifier)` for a desktop list.
///
/// ```ignore
/// let selection = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
/// let rows = OrderSnapshot::indexed(keys.iter().cloned().map(Some).collect());
/// press_row(&selection, keys[3].clone(), modifiers, rows);
/// ```
pub fn press_row<K>(
    selection: impl Into<openapp_signals::SignalBinding<Selection<K>>>,
    key: K,
    modifiers: openapp_platform::Modifiers,
    rows: OrderSnapshot<K>,
) where
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    let selection = selection.into();

    click_row(selection, key, modifiers, RowOrder(rows));
}

/// Resolve a live accessibility row once, then use the host's selection and
/// reveal operations. Unknown keys and disabled clicks never mutate selection.
pub(crate) fn dispatch_ax_row<K: Hash>(
    keys: &dyn RowKeys<K>,
    key: u64,
    action: openapp_a11y::AxItemAction,
    enabled: impl FnOnce(usize) -> bool,
    click: impl FnOnce(K),
    reveal: impl FnOnce(usize),
) {
    let Some((row, key)) = openapp_widget::row_of_ax_key(keys, key) else {
        return;
    };
    match action {
        openapp_a11y::AxItemAction::Click => {
            if enabled(row) {
                click(key);
            }
        }
        openapp_a11y::AxItemAction::ScrollIntoView => reveal(row),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_model::{ListModel, ModelChannels, VecModel};
    use openapp_signals::{derived, SignalRuntime};
    use std::cell::Cell;

    #[test]
    fn both_cache_adapters_reuse_indexes_and_refresh_before_flush() {
        openapp_test_worker::on_main(|| {
            let model = Rc::new(VecModel::from(vec![10usize, 20]));
            let captured = model.clone();
            let length = captured.clone();
            let first = cached_keys(
                model.reactivity(),
                move || length.len_untracked(),
                move |i| captured.item_untracked(i),
            );
            let second = cached_keys_of(
                |m: &VecModel<usize>| (m.reactivity(), None),
                |m: &VecModel<usize>| m.len_untracked(),
                |m: &VecModel<usize>, i| m.item_untracked(i),
            );
            let a = first();
            let b = second(&model);
            assert!(Rc::ptr_eq(&a, &first()));
            assert!(Rc::ptr_eq(&b, &second(&model)));
            let first_read = first.clone();
            let second_read = second.clone();
            let owned_model = model.clone();
            let runs = Rc::new(Cell::new(0));
            let counter = runs.clone();
            let observed = derived(move || {
                counter.set(counter.get() + 1);
                (first_read().len(), second_read(&owned_model).len())
            });
            SignalRuntime::flush();
            let initial_runs = runs.get();
            model.push(30);
            let fresh_a = first();
            let fresh_b = second(&model);
            assert_eq!(fresh_a.key_at(2), Some(30));
            assert_eq!(fresh_b.key_at(2), Some(30));
            assert!(!Rc::ptr_eq(&a, &fresh_a));
            assert!(!Rc::ptr_eq(&b, &fresh_b));
            assert!(Rc::ptr_eq(&fresh_a, &first()));
            assert!(Rc::ptr_eq(&fresh_b, &second(&model)));
            SignalRuntime::flush();
            assert_eq!(observed.get(), (3, 3));
            assert_eq!(runs.get(), initial_runs + 1);
            model.update(0, 40);
            assert_eq!(first().key_at(0), Some(40));
            assert_eq!(second(&model).key_at(0), Some(40));
        });
    }
}

#[cfg(test)]
mod incremental_tests {
    use super::*;
    use openapp_model::{ListModel, ModelChannels, VecModel};
    use std::cell::Cell;

    #[test]
    fn precise_edits_read_only_changed_records_and_old_orders_are_immutable() {
        openapp_test_worker::on_main(|| {
            let model = Rc::new(VecModel::from((0..100_000usize).collect::<Vec<_>>()));
            let count = Rc::new(Cell::new(0));
            let (length, source, reads) = (model.clone(), model.clone(), count.clone());
            let keys = cached_keys(
                model.reactivity(),
                move || length.len_untracked(),
                move |i| {
                    reads.set(reads.get() + 1);
                    source.item_untracked(i)
                },
            );
            let initial = keys();
            assert_eq!(count.replace(0), 100_000);
            model.push(100_000);
            assert_eq!(keys().key_at(100_000), Some(100_000));
            assert_eq!(count.replace(0), 1);
            model.update(100, 200_000);
            assert_eq!(keys().position(&200_000), Some(100));
            assert_eq!(count.replace(0), 1);
            model.remove(0);
            assert_eq!(keys().position(&1), Some(0));
            assert_eq!(count.replace(0), 0);
            for i in 100_001..100_101 {
                model.push(i);
            }
            assert_eq!(keys().key_at(100_099), Some(100_100));
            assert_eq!(count.replace(0), 100);
            model.insert(2, 300_000);
            assert_eq!(keys().key_at(2), Some(300_000));
            assert_eq!(count.replace(0), 1);
            model.move_item(2, 10);
            assert_eq!(keys().key_at(10), Some(300_000));
            assert_eq!(count.replace(0), 0);
            model.insert(0, 500_000);
            assert_eq!(keys().position(&1), Some(1));
            assert_eq!(keys().key_at(0), Some(500_000));
            assert_eq!(count.replace(0), 1, "prepend reads only the new record");
            assert_eq!(initial.key_at(0), Some(0));
            assert_eq!(initial.position(&100), Some(100));
            assert_eq!(initial.position(&200_000), None);
            for i in 0..130 {
                model.update(i, 400_000 + i);
            }
            let current = keys();
            assert_eq!(count.get(), model.len());
            assert_eq!(current.key_at(129), Some(400_129));
        });
    }

    #[test]
    fn edits_between_reads_match_full_order_with_holes_duplicates_and_moves() {
        openapp_test_worker::on_main(|| {
            let model = Rc::new(VecModel::from(vec![Some(0usize), None, Some(2)]));
            let (length, source) = (model.clone(), model.clone());
            let keys = cached_keys(
                model.reactivity(),
                move || length.len_untracked(),
                move |i| source.item_untracked(i).flatten(),
            );
            let mut seed = 17usize;
            for step in 0..600 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let len = model.len_untracked();
                let i = seed % (len + 1);
                let value = (step % 5 != 0).then_some(step % 23);
                match step % 5 {
                    0 => model.insert(i, value),
                    1 if len > 0 => model.update(i % len, value),
                    2 if len > 0 => {
                        model.remove(i % len);
                    }
                    3 if len > 1 => model.move_item(i % len, (i + 3) % len),
                    _ => model.push(value),
                }
                if step % 3 != 0 {
                    continue;
                }
                let snapshot = keys();
                let expected = (0..model.len())
                    .map(|i| model.item(i).flatten())
                    .collect::<Vec<_>>();
                assert_eq!(snapshot.len(), expected.len());
                for (i, key) in expected.iter().enumerate() {
                    assert_eq!(snapshot.key_at(i), *key, "step {step}, row {i}");
                    if let Some(key) = key {
                        assert_eq!(
                            snapshot.position(key),
                            expected.iter().position(|v| v.as_ref() == Some(key))
                        );
                    }
                }
            }
        });
    }
}
