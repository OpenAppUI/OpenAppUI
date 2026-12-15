//! Bounded typed aggregation, shared by outline/table consumers.
mod reduce;
mod types;
use crate::{
    CellKind, CellValue, ListModel, ModelChannels, ModelPublisher, Notifier, Subscription,
    TableModel, TreeChange, TreeChildren, TreeModel, TreeNavigation,
};
use reduce::Reducer;
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    hash::Hash,
    rc::Rc,
};
pub use types::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Missing,
    Text(String),
    Int(i64),
    Float(u64),
    Bool(bool),
}
impl Key {
    fn new(value: Option<&CellValue>) -> Result<Self, PivotError> {
        Ok(match value {
            None => Self::Missing,
            Some(CellValue::Text(s)) => Self::Text(s.clone()),
            Some(CellValue::Int(v)) => Self::Int(*v),
            Some(CellValue::Bool(v)) => Self::Bool(*v),
            Some(CellValue::Float(v)) if v.is_finite() => Self::Float(if *v == 0. {
                0f64.to_bits()
            } else {
                v.to_bits()
            }),
            _ => return Err(PivotError::NonFinite),
        })
    }
    fn value(&self) -> Option<CellValue> {
        Some(match self {
            Self::Missing => return None,
            Self::Text(v) => CellValue::Text(v.clone()),
            Self::Int(v) => CellValue::Int(*v),
            Self::Float(v) => CellValue::Float(f64::from_bits(*v)),
            Self::Bool(v) => CellValue::Bool(*v),
        })
    }
}
impl Ord for Key {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let rank = |v: &Self| match v {
            Self::Missing => 0,
            Self::Text(_) => 1,
            Self::Int(_) => 2,
            Self::Float(_) => 3,
            Self::Bool(_) => 4,
        };
        rank(self)
            .cmp(&rank(other))
            .then_with(|| match (self, other) {
                (Self::Float(a), Self::Float(b)) => {
                    f64::from_bits(*a).total_cmp(&f64::from_bits(*b))
                }
                (Self::Text(a), Self::Text(b)) => a.cmp(b),
                (Self::Int(a), Self::Int(b)) => a.cmp(b),
                (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
                _ => std::cmp::Ordering::Equal,
            })
    }
}
impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
type Path = Vec<(PivotFieldId, Key)>;
/// Leaf columns: a column path and the measure it shows, by column id.
type ColumnPool = Pool<(Path, PivotMeasureId)>;
fn public_path(path: &Path) -> Vec<(PivotFieldId, Option<CellValue>)> {
    path.iter()
        .map(|(field, key)| (*field, key.value()))
        .collect()
}
#[derive(Clone)]
struct Pool<P> {
    ids: HashMap<P, u64>,
    next: u64,
}
impl<P: Eq + Hash + Clone> Pool<P> {
    fn new(next: u64) -> Self {
        Self {
            ids: HashMap::new(),
            next,
        }
    }
    fn intern(&mut self, path: P) -> Result<u64, PivotError> {
        if let Some(id) = self.ids.get(&path) {
            return Ok(*id);
        }
        let id = self.next;
        self.next = self.next.checked_add(1).ok_or(PivotError::Overflow)?;
        self.ids.insert(path, id);
        Ok(id)
    }
}
struct Input<K> {
    key: K,
    values: HashMap<PivotFieldId, Option<CellValue>>,
}
#[derive(Clone)]
struct Membership<K> {
    key: K,
    row: Path,
    column: Path,
}
#[derive(Clone)]
struct Snapshot<K> {
    rows: HashMap<PivotNodeId, PivotRow>,
    children: HashMap<PivotNodeId, Vec<PivotNodeId>>,
    parents: HashMap<PivotNodeId, PivotNodeId>,
    columns: Vec<PivotColumn>,
    membership: Vec<Membership<K>>,
    status: PivotStatus,
}
impl<K> Snapshot<K> {
    fn failed(error: PivotError) -> Self {
        Self {
            rows: HashMap::from([(
                PivotNodeId::GRAND_TOTAL,
                PivotRow {
                    path: vec![],
                    cells: vec![],
                },
            )]),
            children: HashMap::new(),
            parents: HashMap::new(),
            columns: vec![],
            membership: vec![],
            status: PivotStatus::Failed(error),
        }
    }
}
type ReadInput<K> = Rc<dyn Fn(&[PivotField], &PivotLimits) -> Result<Vec<Input<K>>, PivotError>>;
struct Core<K> {
    fields: Vec<PivotField>,
    spec: RefCell<PivotSpec>,
    limits: PivotLimits,
    read: ReadInput<K>,
    revision: Rc<dyn Fn() -> u64>,
    accepted: RefCell<Rc<Snapshot<K>>>,
    nodes: RefCell<Pool<Path>>,
    columns: RefCell<ColumnPool>,
    notifier: Notifier<TreeChange>,
    subscription: RefCell<Option<Subscription>>,
    building: Cell<bool>,
    pending: Cell<bool>,
    sort: Cell<Option<crate::ColumnSort<PivotColumnId>>>,
}
/// A reusable aggregation projection with one tree publisher and RAII source
/// subscription. Clones share the accepted immutable result and specification.
/// Source reads occur on source changes or checked `set_spec`, never on paint.
/// Node 1 is the grand total; all other node/column IDs are monotonic interns.
pub struct PivotModel<K: Clone + Eq + Hash + 'static> {
    core: Rc<Core<K>>,
}
impl<K: Clone + Eq + Hash + 'static> Clone for PivotModel<K> {
    fn clone(&self) -> Self {
        Self {
            core: self.core.clone(),
        }
    }
}
impl<K: Clone + Eq + Hash + 'static> PivotModel<K> {
    /// Aggregate an existing ListModel without copying it into a writable model.
    /// `value` returning None denotes a domain missing value; an absent source
    /// item is unavailable and refuses the complete rebuild.
    /// # Errors
    /// Invalid specification, unavailable data, invalid values or exceeded limits.
    pub fn from_list<M: ListModel>(
        source: M,
        fields: Vec<PivotField>,
        key: impl Fn(&M::Item) -> K + 'static,
        value: impl Fn(&M::Item, PivotFieldId) -> Option<CellValue> + 'static,
        spec: PivotSpec,
    ) -> Result<Self, PivotError> {
        Self::from_list_with_limits(source, fields, key, value, spec, PivotLimits::default())
    }
    /// Aggregate an existing ListModel over `fields`, each declared once
    /// with its reader ([`PivotFields::field`]); `spec` names them by the ids
    /// the declarations returned.
    /// # Errors
    /// The same admission errors as `from_list`.
    pub fn from_fields<M: ListModel>(
        source: M,
        fields: PivotFields<M::Item>,
        key: impl Fn(&M::Item) -> K + 'static,
        spec: PivotSpec,
    ) -> Result<Self, PivotError> {
        let definitions = fields.fields.clone();
        Self::from_list(
            source,
            definitions,
            key,
            move |item, id| fields.read(item, id),
            spec,
        )
    }
    /// List aggregation with explicit admission budgets.
    /// # Errors
    /// The same admission errors as `from_list`.
    pub fn from_list_with_limits<M: ListModel>(
        source: M,
        fields: Vec<PivotField>,
        key: impl Fn(&M::Item) -> K + 'static,
        value: impl Fn(&M::Item, PivotFieldId) -> Option<CellValue> + 'static,
        spec: PivotSpec,
        limits: PivotLimits,
    ) -> Result<Self, PivotError> {
        let source = Rc::new(source);
        let notifier = source.notifier();
        let revision = notifier.clone();
        let read: ReadInput<K> = Rc::new(move |needed, limits| {
            let count = source.len_untracked();
            if count > limits.source_rows || count > i64::MAX as usize {
                return Err(PivotError::Limit);
            }
            let mut out = Vec::with_capacity(count);
            for i in 0..count {
                let item = source.item_untracked(i).ok_or(PivotError::Unavailable)?;
                out.push(Input {
                    key: key(&item),
                    values: needed.iter().map(|f| (f.id, value(&item, f.id))).collect(),
                });
            }
            Ok(out)
        });
        let model = Self::build(
            fields,
            spec,
            limits,
            read,
            Rc::new(move || revision.current_revision()),
        )?;
        let weak = Rc::downgrade(&model.core);
        *model.core.subscription.borrow_mut() = Some(notifier.subscribe(move |_| {
            if let Some(c) = weak.upgrade() {
                c.refresh_source()
            }
        }));
        Ok(model)
    }
    /// Aggregate a TableModel's typed cells. None from `cell` means unavailable;
    /// None from `value` means domain missing. `key` uses the original source.
    /// # Errors
    /// Invalid/missing schema, unavailable data, invalid values or budget refusal.
    pub fn from_table<M: TableModel>(
        source: M,
        fields: Vec<(PivotField, M::ColumnId)>,
        key: impl Fn(&M, usize) -> Option<K> + 'static,
        value: impl Fn(&M::Item) -> Option<CellValue> + 'static,
        spec: PivotSpec,
    ) -> Result<Self, PivotError> {
        Self::from_table_filtered(
            source,
            fields,
            key,
            value,
            |_, _| true,
            spec,
            PivotLimits::default(),
        )
    }
    /// Table aggregation with a source-row admission predicate and budgets.
    /// The predicate decides, row by row, what is aggregated. To apply a
    /// filter built with the filter builder widget, call its evaluator
    /// (`openapp::matches_filter`) from the predicate; this model introduces
    /// no second expression evaluator or filtered-table engine.
    /// # Errors
    /// The same admission errors as `from_table`.
    pub fn from_table_filtered<M: TableModel>(
        source: M,
        fields: Vec<(PivotField, M::ColumnId)>,
        key: impl Fn(&M, usize) -> Option<K> + 'static,
        value: impl Fn(&M::Item) -> Option<CellValue> + 'static,
        admit: impl Fn(&M, usize) -> bool + 'static,
        spec: PivotSpec,
        limits: PivotLimits,
    ) -> Result<Self, PivotError> {
        let definitions = fields.iter().map(|(f, _)| f.clone()).collect();
        let source = Rc::new(source);
        let notifier = source.notifier();
        let revision = notifier.clone();
        let read: ReadInput<K> = Rc::new(move |needed, limits| {
            let count = source.row_count_untracked();
            if count > limits.source_rows || count > i64::MAX as usize {
                return Err(PivotError::Limit);
            }
            let schema = source.columns_untracked();
            for f in needed {
                let col = fields
                    .iter()
                    .find(|(d, _)| d.id == f.id)
                    .ok_or(PivotError::InvalidSpec)?
                    .1;
                if !schema.iter().any(|s| s.id == col) {
                    return Err(PivotError::InvalidSpec);
                }
            }
            let mut out = Vec::new();
            for i in 0..count {
                if !admit(&source, i) {
                    continue;
                }
                let mut values = HashMap::new();
                for field in needed {
                    let column = fields
                        .iter()
                        .find(|(f, _)| f.id == field.id)
                        .ok_or(PivotError::InvalidSpec)?
                        .1;
                    let cell = source
                        .cell_untracked(i, column)
                        .ok_or(PivotError::Unavailable)?;
                    values.insert(field.id, value(&cell));
                }
                out.push(Input {
                    key: key(&source, i).ok_or(PivotError::Unavailable)?,
                    values,
                });
            }
            Ok(out)
        });
        let model = Self::build(
            definitions,
            spec,
            limits,
            read,
            Rc::new(move || revision.current_revision()),
        )?;
        let weak = Rc::downgrade(&model.core);
        *model.core.subscription.borrow_mut() = Some(notifier.subscribe(move |_| {
            if let Some(c) = weak.upgrade() {
                c.refresh_source()
            }
        }));
        Ok(model)
    }
    fn build(
        fields: Vec<PivotField>,
        spec: PivotSpec,
        limits: PivotLimits,
        read: ReadInput<K>,
        revision: Rc<dyn Fn() -> u64>,
    ) -> Result<Self, PivotError> {
        let core = Rc::new(Core {
            fields,
            spec: RefCell::new(spec.clone()),
            limits,
            read,
            revision,
            accepted: RefCell::new(Rc::new(Snapshot::failed(PivotError::Unavailable))),
            nodes: RefCell::new(Pool::new(2)),
            columns: RefCell::new(Pool::new(1)),
            notifier: Notifier::new(),
            subscription: RefCell::new(None),
            building: Cell::new(false),
            pending: Cell::new(false),
            sort: Cell::new(None),
        });
        core.accept(&spec)?;
        Ok(Self { core })
    }
    /// Available field descriptors. They are not a copied records collection.
    pub fn fields(&self) -> &[PivotField] {
        &self.core.fields
    }
    /// Read the accepted specification through the same model publisher.
    pub fn spec(&self) -> PivotSpec {
        self.reactivity().track_content();
        self.core.spec.borrow().clone()
    }
    /// Validate/rebuild first, then atomically accept and publish once. Refusal
    /// retains the old accepted specification/result. An equal spec is quiet.
    /// # Errors
    /// Invalid source/specification, reentrant extraction or exceeded budgets.
    pub fn set_spec(&self, spec: PivotSpec) -> Result<bool, PivotError> {
        if *self.core.spec.borrow() == spec {
            return Ok(false);
        }
        let revision = (self.core.revision)();
        if let Err(error) = self.core.accept(&spec) {
            // A source notification deferred by the candidate rebuild must not
            // leave a stale result under the previously accepted specification.
            if (self.core.revision)() != revision || self.core.pending.get() {
                self.core.refresh_source();
            }
            return Err(error);
        }
        *self.core.spec.borrow_mut() = spec;
        self.core.notifier.notify(&TreeChange::Reset);
        Ok(true)
    }
    /// Current aggregate sibling ordering. None uses typed semantic group order.
    pub fn sort(&self) -> Option<crate::ColumnSort<PivotColumnId>> {
        self.reactivity().track_geometry();
        self.core.sort.get()
    }
    /// Order every sibling group by an accepted aggregate column, without
    /// rescanning source records. Empty/error cells sort before ready cells;
    /// ties retain canonical semantic-path order. Unknown columns are refused.
    pub fn set_sort(&self, sort: Option<crate::ColumnSort<PivotColumnId>>) -> bool {
        if self.core.sort.get() == sort {
            return false;
        }
        let snapshot = self.core.accepted.borrow().clone();
        if sort.is_some_and(|s| !snapshot.columns.iter().any(|c| c.id == *s.column())) {
            return false;
        }
        self.core.sort.set(sort);
        let mut next = (*snapshot).clone();
        self.core.order(&mut next);
        *self.core.accepted.borrow_mut() = Rc::new(next);
        self.core.notifier.notify(&TreeChange::Reset);
        true
    }
    /// Re-evaluate an explicitly changed host table admission predicate.
    /// Source-driven changes already rebuild automatically.
    /// # Errors
    /// Current source/admission failures; the failed result is made explicit.
    pub fn refresh(&self) -> Result<(), PivotError> {
        self.core.refresh_source();
        match self.status() {
            PivotStatus::Ready => Ok(()),
            PivotStatus::Failed(e) => Err(e),
        }
    }
    /// Generated columns from the current immutable accepted result.
    pub fn columns(&self) -> Vec<PivotColumn> {
        self.reactivity().track_geometry();
        self.core.accepted.borrow().columns.clone()
    }
    /// Whether the current complete source could be aggregated.
    pub fn status(&self) -> PivotStatus {
        self.reactivity().track_content();
        self.core.accepted.borrow().status.clone()
    }
    /// Stable source keys belonging to this group and generated column. This
    /// command scans only accepted membership keys, never rereads source items.
    pub fn drill_through(&self, node: PivotNodeId, column: PivotColumnId) -> Vec<K> {
        self.reactivity().track_content();
        let snapshot = self.core.accepted.borrow();
        let Some(row) = snapshot.rows.get(&node) else {
            return vec![];
        };
        let Some(col) = snapshot.columns.iter().find(|c| c.id == column) else {
            return vec![];
        };
        snapshot
            .membership
            .iter()
            .filter(|m| {
                public_path(&m.row).starts_with(&row.path)
                    && (col.grand_total || public_path(&m.column) == col.path)
            })
            .map(|m| m.key.clone())
            .collect()
    }
}
impl<K: Clone + Eq + Hash + 'static> Core<K> {
    fn validate(&self, spec: &PivotSpec) -> Result<Vec<PivotField>, PivotError> {
        let mut ids = HashSet::new();
        if self.fields.len() > 256
            || self
                .fields
                .iter()
                .any(|f| f.id.get() == 0 || !ids.insert(f.id))
        {
            return Err(PivotError::InvalidSpec);
        }
        let mut dims = HashSet::new();
        if spec.rows.len() + spec.columns.len() > 8
            || spec.measures.is_empty()
            || spec.measures.len() > 16
            || spec
                .rows
                .iter()
                .chain(&spec.columns)
                .any(|id| !ids.contains(id) || !dims.insert(*id))
        {
            return Err(PivotError::InvalidSpec);
        }
        let mut measures = HashSet::new();
        for m in &spec.measures {
            if m.id.get() == 0 || !measures.insert(m.id) {
                return Err(PivotError::InvalidSpec);
            }
            match (m.aggregate, m.field) {
                (PivotAggregate::CountRows, None) => {}
                (PivotAggregate::CountRows, Some(_)) | (_, None) => {
                    return Err(PivotError::InvalidSpec)
                }
                (op, Some(id)) => {
                    let f = self
                        .fields
                        .iter()
                        .find(|f| f.id == id)
                        .ok_or(PivotError::InvalidSpec)?;
                    if matches!(op, PivotAggregate::Sum | PivotAggregate::Mean)
                        && !matches!(f.kind, CellKind::Int | CellKind::Float)
                    {
                        return Err(PivotError::InvalidSpec);
                    }
                    dims.insert(id);
                }
            }
        }
        Ok(self
            .fields
            .iter()
            .filter(|f| dims.contains(&f.id))
            .cloned()
            .collect())
    }
    fn accept(&self, spec: &PivotSpec) -> Result<(), PivotError> {
        if self.building.replace(true) {
            self.pending.set(true);
            return Err(PivotError::SourceChanged);
        }
        let result = (|| {
            let needed = self.validate(spec)?;
            for _ in 0..8 {
                self.pending.set(false);
                let revision = (self.revision)();
                let result = (self.read)(&needed, &self.limits)
                    .and_then(|records| self.aggregate(spec, &needed, records));
                if (self.revision)() != revision || self.pending.get() {
                    continue;
                }
                let (mut snapshot, nodes, columns) = result?;
                self.order(&mut snapshot);
                *self.nodes.borrow_mut() = nodes;
                *self.columns.borrow_mut() = columns;
                *self.accepted.borrow_mut() = Rc::new(snapshot);
                return Ok(());
            }
            Err(PivotError::SourceChanged)
        })();
        self.building.set(false);
        result
    }
    fn order(&self, snapshot: &mut Snapshot<K>) {
        let sort = self.sort.get();
        if sort.is_some_and(|s| !snapshot.columns.iter().any(|c| c.id == *s.column())) {
            self.sort.set(None)
        }
        let sort = self.sort.get();
        for children in snapshot.children.values_mut() {
            children.sort_by(|a, b| {
                let lhs = &snapshot.rows[a];
                let rhs = &snapshot.rows[b];
                let canonical = || {
                    lhs.path
                        .iter()
                        .map(|(id, v)| (*id, Key::new(v.as_ref()).unwrap_or(Key::Missing)))
                        .cmp(
                            rhs.path
                                .iter()
                                .map(|(id, v)| (*id, Key::new(v.as_ref()).unwrap_or(Key::Missing))),
                        )
                };
                let Some(sort) = sort else { return canonical() };
                let cmp = match (scalar(lhs, *sort.column()), scalar(rhs, *sort.column())) {
                    (Some(a), Some(b)) => a
                        .partial_cmp_same_kind(b)
                        .unwrap_or(std::cmp::Ordering::Equal),
                    (None, Some(_)) => std::cmp::Ordering::Less,
                    (Some(_), None) => std::cmp::Ordering::Greater,
                    _ => std::cmp::Ordering::Equal,
                };
                let cmp = if sort.order() == crate::SortOrder::Descending {
                    cmp.reverse()
                } else {
                    cmp
                };
                cmp.then_with(canonical)
            });
        }
    }
    fn refresh_source(&self) {
        if self.building.get() {
            self.pending.set(true);
            return;
        }
        let spec = self.spec.borrow().clone();
        if let Err(e) = self.accept(&spec) {
            *self.accepted.borrow_mut() = Rc::new(Snapshot::failed(e))
        }
        // Publish after releasing every result/spec borrow. Notifier owns
        // reentrant delivery and Reset substitution, as for all model proxies.
        self.notifier.notify(&TreeChange::Reset)
    }
    fn aggregate(
        &self,
        spec: &PivotSpec,
        needed: &[PivotField],
        records: Vec<Input<K>>,
    ) -> Result<(Snapshot<K>, Pool<Path>, ColumnPool), PivotError> {
        let work = records
            .len()
            .checked_mul(spec.rows.len() + 1)
            .and_then(|n| n.checked_mul(spec.measures.len()))
            .and_then(|n| n.checked_mul(if spec.columns.is_empty() { 1 } else { 2 }))
            .ok_or(PivotError::Limit)?;
        if work > self.limits.work {
            return Err(PivotError::Limit);
        }
        let mut groups = BTreeSet::from([Vec::new()]);
        let mut tuples = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut membership = Vec::with_capacity(records.len());
        for record in &records {
            if !seen.insert(record.key.clone()) {
                return Err(PivotError::DuplicateKey);
            }
            for f in needed {
                if let Some(v) = record.values.get(&f.id).and_then(Option::as_ref) {
                    if v.kind() != f.kind {
                        return Err(PivotError::TypeMismatch);
                    }
                    Key::new(Some(v))?;
                }
            }
            let path = |fields: &[PivotFieldId]| -> Result<Path, PivotError> {
                fields
                    .iter()
                    .map(|id| {
                        Ok((
                            *id,
                            Key::new(record.values.get(id).and_then(Option::as_ref))?,
                        ))
                    })
                    .collect()
            };
            let row = path(&spec.rows)?;
            let column = path(&spec.columns)?;
            for n in 1..=row.len() {
                groups.insert(row[..n].to_vec());
            }
            tuples.insert(column.clone());
            if groups.len() > self.limits.groups
                || tuples
                    .len()
                    .checked_mul(spec.measures.len())
                    .is_none_or(|n| n > self.limits.columns)
            {
                return Err(PivotError::Limit);
            }
            membership.push(Membership {
                key: record.key.clone(),
                row,
                column,
            });
        }
        let mut nodes = self.nodes.borrow().clone();
        let mut columns = self.columns.borrow().clone();
        let mut row_ids = BTreeMap::from([(Vec::new(), PivotNodeId::GRAND_TOTAL)]);
        for path in &groups {
            if !path.is_empty() {
                row_ids.insert(path.clone(), PivotNodeId(nodes.intern(path.clone())?));
            }
        }
        let mut descriptors = Vec::new();
        let mut targets = Vec::new();
        // Grand-total measure columns always exist; observed tuples follow only
        // when column dimensions are present. There is no Cartesian product.
        let paths = std::iter::once((Vec::new(), true)).chain(
            tuples
                .into_iter()
                .filter(|p| !p.is_empty())
                .map(|p| (p, false)),
        );
        for (path, grand) in paths {
            for measure in &spec.measures {
                let id = PivotColumnId(columns.intern((path.clone(), measure.id))?);
                targets.push((path.clone(), measure.clone(), id));
                descriptors.push(PivotColumn {
                    id,
                    path: public_path(&path),
                    measure: measure.clone(),
                    grand_total: grand,
                });
            }
        }
        if descriptors.len() > self.limits.columns
            || groups
                .len()
                .checked_mul(descriptors.len())
                .is_none_or(|n| n > self.limits.cells)
        {
            return Err(PivotError::Limit);
        }
        let mut reducers: HashMap<(PivotNodeId, PivotColumnId), Reducer> = HashMap::new();
        let mut by_tuple: HashMap<Path, Vec<(&PivotMeasure, PivotColumnId)>> = HashMap::new();
        for (path, measure, id) in &targets {
            by_tuple
                .entry(path.clone())
                .or_default()
                .push((measure, *id));
        }
        let grand = by_tuple.get(&Vec::new()).ok_or(PivotError::InvalidSpec)?;
        for (record, member) in records.iter().zip(&membership) {
            let tuple = if member.column.is_empty() {
                None
            } else {
                by_tuple.get(&member.column)
            };
            for n in 0..=member.row.len() {
                let node = row_ids[&member.row[..n]];
                for (measure, column) in grand.iter().chain(tuple.into_iter().flatten()) {
                    reducers.entry((node, *column)).or_default().push(
                        measure.aggregate,
                        measure
                            .field
                            .and_then(|id| record.values.get(&id).and_then(Option::as_ref)),
                    );
                }
            }
        }
        let mut rows = HashMap::new();
        let mut children: HashMap<PivotNodeId, Vec<PivotNodeId>> = HashMap::new();
        let mut parents = HashMap::new();
        for (path, id) in &row_ids {
            if !path.is_empty() {
                let parent = row_ids[&path[..path.len() - 1]];
                parents.insert(*id, parent);
                children.entry(parent).or_default().push(*id);
            }
            let cells = targets
                .iter()
                .map(|(_, measure, col)| {
                    (
                        *col,
                        reducers
                            .get(&(*id, *col))
                            .cloned()
                            .unwrap_or_default()
                            .finish(measure.aggregate),
                    )
                })
                .collect();
            rows.insert(
                *id,
                PivotRow {
                    path: public_path(path),
                    cells,
                },
            );
        }
        nodes.ids.retain(|p, _| groups.contains(p));
        let live: HashSet<_> = targets.iter().map(|(p, m, _)| (p.clone(), m.id)).collect();
        columns.ids.retain(|p, _| live.contains(p));
        Ok((
            Snapshot {
                rows,
                children,
                parents,
                columns: descriptors,
                membership,
                status: PivotStatus::Ready,
            },
            nodes,
            columns,
        ))
    }
}
impl<K: Clone + Eq + Hash + 'static> ModelPublisher for PivotModel<K> {
    type Change = TreeChange;
    fn notifier(&self) -> Notifier<TreeChange> {
        self.core.notifier.clone()
    }
}
impl<K: Clone + Eq + Hash + 'static> TreeNavigation for PivotModel<K> {
    type NodeId = PivotNodeId;
    fn root_untracked(&self) -> PivotNodeId {
        PivotNodeId::GRAND_TOTAL
    }
    fn child_slots_untracked(&self, node: PivotNodeId) -> TreeChildren<PivotNodeId> {
        TreeChildren::dense(
            self.core
                .accepted
                .borrow()
                .children
                .get(&node)
                .cloned()
                .unwrap_or_default(),
        )
    }
}
impl<K: Clone + Eq + Hash + 'static> TreeModel for PivotModel<K> {
    type Item = PivotRow;
    fn parent_untracked(&self, node: PivotNodeId) -> Option<PivotNodeId> {
        self.core.accepted.borrow().parents.get(&node).copied()
    }
    fn item_untracked(&self, node: PivotNodeId) -> Option<PivotRow> {
        self.core.accepted.borrow().rows.get(&node).cloned()
    }
}

fn scalar(row: &PivotRow, column: PivotColumnId) -> Option<&CellValue> {
    match row.cell(column) {
        Some(PivotCell::Value(v)) => Some(v),
        _ => None,
    }
}
