//! Multi-object field editing composed from ordinary projected bindings.
use crate::{EditSession, EditSessionError, ReadSignal, SignalBinding, ValueEdit};
use std::{cell::RefCell, rc::Rc};

/// Reading a property across the selected, present objects. A uniform `None`
/// remains distinct from a mixed selection or an empty selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AggregateValue<T> {
    /// No selected object remains in the collection.
    Empty,
    /// Every selected object has this value.
    Uniform(T),
    /// At least two selected objects disagree.
    Mixed,
}

/// Writes one property value back into a row.
type Writer<R, V> = Rc<dyn Fn(&mut R, V)>;
/// The history entry an accepted aggregate edit produces.
type AcceptedEdit<K, V> = Result<Option<ValueEdit<Vec<(K, V)>>>, EditSessionError>;

/// Writable property of a selection. Keys must be unique in the source; duplicate
/// selection keys are harmless. Selectors must be pure. Each mutation publishes
/// the collection once, preserving other fields through SignalBinding::project.
#[derive(Clone)]
pub struct AggregateBinding<
    R: Clone + PartialEq + 'static,
    K: Clone + Eq + 'static,
    V: Clone + PartialEq + 'static,
> {
    rows: SignalBinding<Vec<R>>,
    selected: ReadSignal<Vec<K>>,
    key: Rc<dyn Fn(&R) -> K>,
    read: Rc<dyn Fn(&R) -> V>,
    write: Writer<R, V>,
    // Live-read acceleration shared by clones. Never authoritative: every
    // position is revalidated against the current rows before use.
    hints: Rc<RefCell<ReadHints<K>>>,
}
impl<R: Clone + PartialEq + 'static, K: Clone + Eq + 'static, V: Clone + PartialEq + 'static>
    AggregateBinding<R, K, V>
{
    /// Bind one property by stable identity, without copying editable state.
    pub fn new(
        rows: impl Into<SignalBinding<Vec<R>>>,
        selected: ReadSignal<Vec<K>>,
        key: impl Fn(&R) -> K + 'static,
        read: impl Fn(&R) -> V + 'static,
        write: impl Fn(&mut R, V) + 'static,
    ) -> Self {
        Self {
            rows: rows.into(),
            selected,
            key: Rc::new(key),
            read: Rc::new(read),
            write: Rc::new(write),
            hints: Rc::new(RefCell::new(ReadHints::default())),
        }
    }
    /// Read and track both selection and source changes.
    pub fn get(&self) -> AggregateValue<V> {
        self.aggregate(self.selected.get(), self.rows.get())
    }
    /// Read without subscribing to selection or source changes.
    pub fn peek(&self) -> AggregateValue<V> {
        self.aggregate(self.selected.peek(), self.rows.peek())
    }
    /// Resolve selected keys against rows and combine their property values.
    fn aggregate(&self, keys: Vec<K>, rows: Vec<R>) -> AggregateValue<V> {
        let positions = self.positions(keys, &rows);
        aggregate_values(positions.into_iter().map(|index| (self.read)(&rows[index])))
    }
    /// Row positions of the present selected objects: keys deduplicated once
    /// per selection, the previous read's positions revalidated, misses found
    /// in one pass over the rows.
    fn positions(&self, selected: Vec<K>, rows: &[R]) -> Vec<usize> {
        // No data borrow spans a selector callback.
        let mut hints = self.hints.take();
        if hints.selected != selected {
            hints.keys = unique_keys(selected.clone());
            hints.indices = vec![None; hints.keys.len()];
            hints.selected = selected;
        }
        resolve_positions(&hints.keys, &mut hints.indices, rows, &*self.key);
        let present = hints.indices.iter().flatten().copied().collect();
        self.hints.replace(hints);
        present
    }
    /// Reactive, read-only aggregate state; distinguishes mixed and empty.
    pub fn state_signal(&self) -> ReadSignal<AggregateValue<V>> {
        let source = self.clone();
        crate::derived_with_eq(|a, b| a == b, move || source.get())
    }
    /// Numeric/editor view: `None` means mixed or empty; writing `Some` applies
    /// an absolute value to the current selection. Writing `None` is ignored.
    /// Use [`Self::state_signal`] to distinguish absence from disagreement. To
    /// preview with undo/cancel, use [`Self::begin_edit`] instead of editing
    /// this live view.
    pub fn uniform_binding(&self) -> SignalBinding<Option<V>> {
        let tracked = self.clone();
        let untracked = self.clone();
        let writer = self.clone();
        SignalBinding::with_accessors(
            move || uniform(tracked.get()),
            move || uniform(untracked.peek()),
            move |value| value.is_some_and(|value| writer.set(value)),
        )
    }
    /// Apply an absolute value to the currently selected objects, in one write.
    pub fn set(&self, value: V) -> bool {
        let keys = self.selected.peek();
        if keys.is_empty() {
            return false;
        }
        self.rows.update_if_changed(|rows| {
            for index in self.positions(keys, rows) {
                (self.write)(&mut rows[index], value.clone());
            }
        })
    }
    /// Capture this selection's property values for preview/accept/cancel. The
    /// selection is frozen for the gesture. Reordering preserves identity;
    /// deletion or an external edit causes EditSessionError::Conflict. Unselected rows
    /// and sibling properties are never restored from an old snapshot.
    pub fn begin_edit(&self) -> AggregateEdit<K, V> {
        // Only identity hints are cached; values always come from the latest rows.
        // Revalidate every hint before use, including on undo after a reorder.
        let keys = unique_keys(self.selected.peek());
        let selection = Rc::new(SelectionIndex {
            indices: RefCell::new(vec![None; keys.len()]),
            keys,
            key: self.key.clone(),
        });
        let reader = selection.clone();
        let read = self.read.clone();
        let write = self.write.clone();
        let projection = self.rows.project(
            move |rows| {
                reader
                    .keys
                    .iter()
                    .zip(reader.resolve(rows))
                    .filter_map(|(key, index)| index.map(|index| (key.clone(), read(&rows[index]))))
                    .collect()
            },
            move |rows, values: Vec<(K, V)>| {
                let indices = selection.resolve(rows);
                let present = selection
                    .keys
                    .iter()
                    .zip(indices)
                    .filter_map(|(key, index)| index.map(|index| (key, index)))
                    .collect::<Vec<_>>();
                // A missing identity must never redirect a positional write.
                if present.len() != values.len()
                    || present
                        .iter()
                        .zip(&values)
                        .any(|((key, _), (next, _))| *key != next)
                {
                    return;
                }
                for ((_, index), (_, value)) in present.into_iter().zip(values) {
                    write(&mut rows[index], value);
                }
            },
        );
        AggregateEdit {
            session: EditSession::new(projection),
        }
    }
}

// A session-local acceleration hint, never an index into authoritative state.
// Eq-only keys retain their existing API; no Hash bound or persistent key registry.
struct SelectionIndex<R, K> {
    keys: Vec<K>,
    key: Rc<dyn Fn(&R) -> K>,
    indices: RefCell<Vec<Option<usize>>>,
}
impl<R, K: Eq> SelectionIndex<R, K> {
    /// Resolve frozen keys using validated position hints and one fallback pass.
    fn resolve(&self, rows: &[R]) -> Vec<Option<usize>> {
        let mut indices = self.indices.borrow().clone();
        resolve_positions(&self.keys, &mut indices, rows, &*self.key);
        // No data borrow spans a selector callback.
        self.indices.replace(indices.clone());
        indices
    }
}

/// The last live read's selection: as given, deduplicated, and the row
/// position of each deduplicated key at that read.
struct ReadHints<K> {
    selected: Vec<K>,
    keys: Vec<K>,
    indices: Vec<Option<usize>>,
}
impl<K> Default for ReadHints<K> {
    fn default() -> Self {
        Self {
            selected: Vec::new(),
            keys: Vec::new(),
            indices: Vec::new(),
        }
    }
}

/// Selection keys in first-seen order without duplicates (Eq-only keys).
fn unique_keys<K: Eq>(selected: Vec<K>) -> Vec<K> {
    let mut keys = Vec::with_capacity(selected.len());
    for key in selected {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// Bring `indices[i]` to the first row whose key is `keys[i]` (or `None`).
/// A still-valid position costs one selector call; the misses are then found
/// together in a single pass over the rows that stops once all are resolved,
/// so a steady selection never scans the collection. Keys are unique in the
/// source, so the first match is the object.
fn resolve_positions<R, K: Eq>(
    keys: &[K],
    indices: &mut [Option<usize>],
    rows: &[R],
    key: &dyn Fn(&R) -> K,
) {
    let mut missing = Vec::new();
    for (slot, (wanted, index)) in keys.iter().zip(indices.iter_mut()).enumerate() {
        if !index
            .and_then(|index| rows.get(index))
            .is_some_and(|row| key(row) == *wanted)
        {
            *index = None;
            missing.push(slot);
        }
    }
    for (position, row) in rows.iter().enumerate() {
        if missing.is_empty() {
            break;
        }
        let found = key(row);
        if let Some(at) = missing.iter().position(|&slot| keys[slot] == found) {
            indices[missing.swap_remove(at)] = Some(position);
        }
    }
}

/// One selection's edit session. Stable keys are private so preview cannot
/// accidentally redirect an edit to an unselected object. Clones share the
/// original snapshot and lifecycle without copying selected property values.
#[must_use = "Accept or cancel the aggregate edit explicitly"]
#[derive(Clone)]
pub struct AggregateEdit<K: Clone + Eq + 'static, V: Clone + PartialEq + 'static> {
    session: EditSession<Vec<(K, V)>>,
}
impl<K: Clone + Eq + 'static, V: Clone + PartialEq + 'static> AggregateEdit<K, V> {
    /// Reactive aggregate state of the captured objects.
    pub fn state_signal(&self) -> ReadSignal<AggregateValue<V>> {
        let binding = self.session.binding();
        crate::derived_with_eq(
            |a, b| a == b,
            move || aggregate_values(binding.get().into_iter().map(|(_, value)| value)),
        )
    }
    /// A uniform-value widget view of this session. Mixed/empty reads are None;
    /// clearing is ignored. Writes cannot change the captured object identities.
    pub fn binding(&self) -> SignalBinding<Option<V>> {
        self.session.binding().project(
            |values| {
                uniform(aggregate_values(
                    values.iter().map(|(_, value)| value.clone()),
                ))
            },
            |values, next| {
                if let Some(next) = next {
                    for (_, value) in values {
                        *value = next.clone();
                    }
                }
            },
        )
    }
    /// Completion state shared with every clone and widget view.
    pub fn finished_signal(&self) -> ReadSignal<bool> {
        self.session.finished_signal()
    }
    /// Last session error, including rejected widget writes.
    pub fn error_signal(&self) -> ReadSignal<Option<EditSessionError>> {
        self.session.error_signal()
    }
    /// Preview one absolute value on every captured object.
    pub fn preview(&self, value: V) -> Result<(), EditSessionError> {
        self.preview_with(|_| value.clone())
    }
    /// Preview a pure transformation of each ORIGINAL property value. Repeated
    /// previews do not compound a relative adjustment (e.g. drag distance).
    pub fn preview_with(&self, transform: impl Fn(&V) -> V) -> Result<(), EditSessionError> {
        self.session.preview(
            self.session
                .original()
                .iter()
                .map(|(key, value)| (key.clone(), transform(value)))
                .collect(),
        )
    }
    /// Accept as one history entry; no changes produce no entry.
    pub fn accept(&self) -> AcceptedEdit<K, V> {
        self.session.accept()
    }
    /// Restore captured properties while preserving siblings and unselected rows.
    pub fn cancel(&self) -> Result<(), EditSessionError> {
        self.session.cancel()
    }
}

/// Return the property value only when the aggregate is uniform.
fn uniform<V>(value: AggregateValue<V>) -> Option<V> {
    match value {
        AggregateValue::Uniform(value) => Some(value),
        _ => None,
    }
}
/// Compare selected property values to distinguish empty, uniform and mixed states.
fn aggregate_values<V: PartialEq>(mut values: impl Iterator<Item = V>) -> AggregateValue<V> {
    let Some(first) = values.next() else {
        return AggregateValue::Empty;
    };
    if values.all(|value| value == first) {
        AggregateValue::Uniform(first)
    } else {
        AggregateValue::Mixed
    }
}
