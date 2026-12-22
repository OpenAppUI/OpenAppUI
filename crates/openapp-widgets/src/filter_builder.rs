//! Typed nested filter drafts with explicit application and ordinary controls.
use openapp_model::{CellKind, CellValue};
use openapp_signals::{derived, effect, Event, Signal};
use std::{
    cell::RefCell,
    collections::HashSet,
    rc::{Rc, Weak},
};
impl openapp_signals::ReflexiveEq for FilterOperator {}
/// A filter rule's or group's stable identity, independent of display order.
///
/// Names a [`FilterRule`] or [`FilterGroup`] in the [`FilterBuilderHandle`] edits.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct FilterNodeId(u64);
impl FilterNodeId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for FilterNodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
use crate::{
    button, column, row, Column, Property, PropertyError, PropertyErrorKind, PropertyValueState,
};

/// Boolean grouping of predicates.
///
/// `And` requires every child of a [`FilterGroup`] to match, `Or` any one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterLogic {
    /// Every child matches.
    And,
    /// At least one child matches.
    Or,
}
/// Semantic operators independent of translated labels.
///
/// A [`FilterField`] offers the operators of its kind, and a [`FilterRule`] stores one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterOperator {
    /// Equality.
    Equals,
    /// Inequality.
    NotEquals,
    /// Strictly less.
    Less,
    /// At most.
    LessEqual,
    /// Strictly greater.
    Greater,
    /// At least.
    GreaterEqual,
    /// Inclusive ordered interval.
    Between,
    /// Membership in a nonempty list.
    In,
    /// Substring.
    Contains,
    /// Prefix.
    StartsWith,
    /// Suffix.
    EndsWith,
    /// Absent value.
    IsNull,
    /// Present value.
    IsNotNull,
}
impl FilterOperator {
    /// The operator's label in the active locale (the bundled widget catalog);
    /// it never determines semantics.
    pub fn label(self) -> String {
        use crate::bundled_i18n::tr;
        match self {
            Self::Equals => tr!("filter-op-equals"),
            Self::NotEquals => tr!("filter-op-not-equals"),
            Self::Less => tr!("filter-op-less"),
            Self::LessEqual => tr!("filter-op-less-equal"),
            Self::Greater => tr!("filter-op-greater"),
            Self::GreaterEqual => tr!("filter-op-greater-equal"),
            Self::Between => tr!("filter-op-between"),
            Self::In => tr!("filter-op-in"),
            Self::Contains => tr!("filter-op-contains"),
            Self::StartsWith => tr!("filter-op-starts-with"),
            Self::EndsWith => tr!("filter-op-ends-with"),
            Self::IsNull => tr!("filter-op-is-null"),
            Self::IsNotNull => tr!("filter-op-is-not-null"),
        }
        .into_owned()
    }
}
/// Schema metadata for a primitive field; choice IDs are typed values.
///
/// Passed to [`filter_builder`](fn@crate::filter_builder) and [`validate_filter`]; [`FilterField::operators`] lists what its kind accepts.
/// [`FilterField::new`] makes a non-nullable field with no choices; chain
/// [`FilterField::nullable`] and [`FilterField::choices`] for the rest.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FilterField {
    /// Stable application field identity.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Primitive literal family.
    pub kind: CellKind,
    /// Whether null predicates are supported.
    pub nullable: bool,
    /// Closed choice values; empty means an unrestricted primitive.
    pub choices: Vec<CellValue>,
}
impl FilterField {
    /// A non-nullable primitive field.
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: CellKind) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            nullable: false,
            choices: Vec::new(),
        }
    }
    /// Whether the field may be absent. A nullable field also offers
    /// [`FilterOperator::IsNull`] and [`FilterOperator::IsNotNull`].
    pub fn nullable(mut self, nullable: bool) -> Self {
        self.nullable = nullable;
        self
    }
    /// Restrict the field to a closed set of values, each of the field's
    /// kind. The editor then offers a choice list, and the operators are
    /// equality and membership. An empty list (the default) leaves the field
    /// unrestricted.
    pub fn choices(mut self, choices: Vec<CellValue>) -> Self {
        self.choices = choices;
        self
    }
    /// Operators valid for this schema field.
    pub fn operators(&self) -> Vec<FilterOperator> {
        use FilterOperator::*;
        let mut ops = vec![Equals, NotEquals];
        if self.choices.is_empty() {
            match self.kind {
                CellKind::Text => ops.extend([Contains, StartsWith, EndsWith, In]),
                CellKind::Int | CellKind::Float => {
                    ops.extend([Less, LessEqual, Greater, GreaterEqual, Between, In])
                }
                CellKind::Bool => {}
            }
        } else {
            ops.push(In)
        }
        if self.nullable {
            ops.extend([IsNull, IsNotNull]);
        }
        ops
    }
}
/// A single predicate. Empty operands are permitted in drafts, never on Apply.
///
/// It names a [`FilterField`] by id, one [`FilterOperator`] and that operator's operands.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FilterRule {
    /// Stable node identity.
    pub id: FilterNodeId,
    /// Schema field identity.
    pub field: String,
    /// Predicate operation.
    pub operator: FilterOperator,
    /// Typed structured operands.
    pub operands: Vec<CellValue>,
}
/// An ordered group of rules and groups.
///
/// Its [`FilterLogic`] combines its [`FilterNode`] children, which keep their order.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FilterGroup {
    /// Stable node identity.
    pub id: FilterNodeId,
    /// Boolean combination.
    pub logic: FilterLogic,
    /// Ordered children.
    pub children: Vec<FilterNode>,
}
impl FilterRule {
    /// A rule comparing `field` with `operands` under `operator`.
    pub fn new(
        id: FilterNodeId,
        field: impl Into<String>,
        operator: FilterOperator,
        operands: Vec<CellValue>,
    ) -> Self {
        Self {
            id,
            field: field.into(),
            operator,
            operands,
        }
    }
}
impl FilterGroup {
    /// An empty group joining its children with `logic`.
    pub fn new(id: FilterNodeId, logic: FilterLogic) -> Self {
        Self {
            id,
            logic,
            children: Vec::new(),
        }
    }
    /// Replace the group's rules and nested groups.
    pub fn children(mut self, children: Vec<FilterNode>) -> Self {
        self.children = children;
        self
    }
}
/// One item in the filter hierarchy.
///
/// Either a [`FilterRule`] or a nested [`FilterGroup`].
#[derive(Clone, Debug, PartialEq)]
pub enum FilterNode {
    /// Predicate.
    Rule(FilterRule),
    /// Nested expression.
    Group(FilterGroup),
}
impl FilterNode {
    /// The stable identity, independent of display order.
    pub fn id(&self) -> FilterNodeId {
        match self {
            Self::Rule(r) => r.id,
            Self::Group(g) => g.id,
        }
    }
}
/// A validation error addressed by stable node identity.
///
/// Returned by [`validate_filter`] and by the [`FilterBuilderHandle`] edits that refuse a change.
/// [`Display`](std::fmt::Display) gives the message alone, in the active locale: the text the builder shows the user.
/// The offending node is the `node` field, for an app that marks or scrolls to it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FilterError {
    /// Offending node.
    pub node: FilterNodeId,
    /// Explanation, in the active locale.
    pub message: String,
}
impl std::fmt::Display for FilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for FilterError {}
/// Deepest group nesting a filter may use (the catalog's `filter-error-depth` spells it).
const MAX_DEPTH: usize = 8;
/// Most nodes a filter may hold (the catalog's `filter-error-size` spells it).
const MAX_NODES: usize = 200;
fn err(node: FilterNodeId, message: impl Into<String>) -> FilterError {
    FilterError {
        node,
        message: message.into(),
    }
}
fn compare(a: &CellValue, b: &CellValue) -> Option<std::cmp::Ordering> {
    a.partial_cmp_same_kind(b)
}
/// Validate IDs, schema, operator families, arity, bounds and bounded depth/size.
///
/// The first violation is returned as a [`FilterError`] that names the offending node.
pub fn validate_filter(group: &FilterGroup, fields: &[FilterField]) -> Result<(), FilterError> {
    let mut field_ids = HashSet::new();
    for f in fields {
        if !field_ids.insert(&f.id) {
            return Err(err(
                group.id,
                crate::bundled_i18n::tr!("filter-error-duplicate-field"),
            ));
        }
        if f.choices.iter().any(|v| v.kind() != f.kind) {
            return Err(err(
                group.id,
                crate::bundled_i18n::tr!("filter-error-choice-type"),
            ));
        }
    }
    fn walk(
        g: &FilterGroup,
        fields: &[FilterField],
        ids: &mut HashSet<FilterNodeId>,
        depth: usize,
    ) -> Result<(), FilterError> {
        if depth > MAX_DEPTH {
            return Err(err(g.id, crate::bundled_i18n::tr!("filter-error-depth")));
        }
        if !ids.insert(g.id) {
            return Err(err(
                g.id,
                crate::bundled_i18n::tr!("filter-error-duplicate-node"),
            ));
        }
        if g.children.is_empty() && (depth > 0 || g.logic == FilterLogic::Or) {
            return Err(err(
                g.id,
                crate::bundled_i18n::tr!("filter-error-empty-group"),
            ));
        }
        for n in &g.children {
            match n {
                FilterNode::Group(g) => walk(g, fields, ids, depth + 1)?,
                FilterNode::Rule(r) => {
                    if !ids.insert(r.id) {
                        return Err(err(
                            r.id,
                            crate::bundled_i18n::tr!("filter-error-duplicate-node"),
                        ));
                    }
                    let f = fields.iter().find(|f| f.id == r.field).ok_or_else(|| {
                        err(r.id, crate::bundled_i18n::tr!("filter-error-unknown-field"))
                    })?;
                    if !f.operators().contains(&r.operator) {
                        return Err(err(
                            r.id,
                            crate::bundled_i18n::tr!("filter-error-operator-incompatible"),
                        ));
                    }
                    use FilterOperator::*;
                    let valid = match r.operator {
                        IsNull | IsNotNull => r.operands.is_empty(),
                        Between => r.operands.len() == 2,
                        In => !r.operands.is_empty(),
                        _ => r.operands.len() == 1,
                    };
                    if !valid {
                        return Err(err(
                            r.id,
                            crate::bundled_i18n::tr!("filter-error-operands-required"),
                        ));
                    }
                    if r.operands.iter().any(|v| {
                        v.kind() != f.kind
                            || matches!(v,CellValue::Float(n) if !n.is_finite())
                            || (!f.choices.is_empty() && !f.choices.contains(v))
                    }) {
                        return Err(err(
                            r.id,
                            crate::bundled_i18n::tr!("filter-error-operand-invalid"),
                        ));
                    }
                    if r.operator == Between
                        && compare(&r.operands[0], &r.operands[1])
                            == Some(std::cmp::Ordering::Greater)
                    {
                        return Err(err(
                            r.id,
                            crate::bundled_i18n::tr!("filter-error-bounds-order"),
                        ));
                    }
                }
            }
        }
        if ids.len() > MAX_NODES {
            return Err(err(g.id, crate::bundled_i18n::tr!("filter-error-size")));
        }
        Ok(())
    }
    walk(group, fields, &mut HashSet::new(), 0)
}
/// Evaluate an already validated expression with case-sensitive text semantics.
/// Ordinary comparisons on null are false, including not-equals.
pub fn matches_filter(group: &FilterGroup, value: &impl Fn(&str) -> Option<CellValue>) -> bool {
    let test = |node: &FilterNode| match node {
        FilterNode::Group(g) => matches_filter(g, value),
        FilterNode::Rule(r) => {
            use FilterOperator::*;
            let v = value(&r.field);
            if r.operator == IsNull {
                return v.is_none();
            }
            if r.operator == IsNotNull {
                return v.is_some();
            }
            let Some(v) = v else {
                return false;
            };
            let Some(first) = r.operands.first() else {
                return false;
            };
            match r.operator {
                Equals => v == *first,
                NotEquals => v != *first,
                In => r.operands.contains(&v),
                Less => compare(&v, first) == Some(std::cmp::Ordering::Less),
                LessEqual => compare(&v, first).is_some_and(|o| o != std::cmp::Ordering::Greater),
                Greater => compare(&v, first) == Some(std::cmp::Ordering::Greater),
                GreaterEqual => compare(&v, first).is_some_and(|o| o != std::cmp::Ordering::Less),
                Between => r.operands.get(1).is_some_and(|last| {
                    compare(&v, first).is_some_and(|o| o != std::cmp::Ordering::Less)
                        && compare(&v, last).is_some_and(|o| o != std::cmp::Ordering::Greater)
                }),
                Contains | StartsWith | EndsWith => {
                    if let (CellValue::Text(v), CellValue::Text(s)) = (&v, first) {
                        match r.operator {
                            Contains => v.contains(s),
                            StartsWith => v.starts_with(s),
                            _ => v.ends_with(s),
                        }
                    } else {
                        false
                    }
                }
                _ => false,
            }
        }
    };
    match group.logic {
        FilterLogic::And => group.children.iter().all(test),
        FilterLogic::Or => group.children.iter().any(test),
    }
}
fn check_structure(group: &FilterGroup) -> Result<(), FilterError> {
    fn visit(
        g: &FilterGroup,
        depth: usize,
        ids: &mut HashSet<FilterNodeId>,
    ) -> Result<(), FilterError> {
        if depth > MAX_DEPTH {
            return Err(err(g.id, crate::bundled_i18n::tr!("filter-error-depth")));
        }
        if !ids.insert(g.id) {
            return Err(err(
                g.id,
                crate::bundled_i18n::tr!("filter-error-duplicate-node"),
            ));
        }
        for n in &g.children {
            match n {
                FilterNode::Group(g) => visit(g, depth + 1, ids)?,
                FilterNode::Rule(r) => {
                    if !ids.insert(r.id) {
                        return Err(err(
                            r.id,
                            crate::bundled_i18n::tr!("filter-error-duplicate-node"),
                        ));
                    }
                }
            }
            if ids.len() > MAX_NODES {
                return Err(err(g.id, crate::bundled_i18n::tr!("filter-error-size")));
            }
        }
        Ok(())
    }
    visit(group, 0, &mut HashSet::new())
}
fn group_mut(g: &mut FilterGroup, id: FilterNodeId) -> Option<&mut FilterGroup> {
    if g.id == id {
        return Some(g);
    }
    for n in &mut g.children {
        if let FilterNode::Group(child) = n {
            if let Some(found) = group_mut(child, id) {
                return Some(found);
            }
        }
    }
    None
}
fn node(g: &FilterGroup, id: FilterNodeId) -> Option<FilterNode> {
    for n in &g.children {
        if n.id() == id {
            return Some(n.clone());
        }
        if let FilterNode::Group(g) = n {
            if let Some(n) = node(g, id) {
                return Some(n);
            }
        }
    }
    None
}
fn remove(g: &mut FilterGroup, id: FilterNodeId) -> Option<FilterNode> {
    if let Some(i) = g.children.iter().position(|n| n.id() == id) {
        return Some(g.children.remove(i));
    }
    for n in &mut g.children {
        if let FilterNode::Group(g) = n {
            if let Some(n) = remove(g, id) {
                return Some(n);
            }
        }
    }
    None
}
fn rule_mut(g: &mut FilterGroup, id: FilterNodeId) -> Option<&mut FilterRule> {
    for n in &mut g.children {
        match n {
            FilterNode::Rule(r) if r.id == id => return Some(r),
            FilterNode::Group(g) => {
                if let Some(r) = rule_mut(g, id) {
                    return Some(r);
                }
            }
            _ => {}
        }
    }
    None
}
struct FilterEditor {
    apply: Rc<dyn Fn() -> Result<(), PropertyError>>,
    cancel: Rc<dyn Fn()>,
}
struct State {
    draft: Signal<FilterGroup>,
    applied: openapp_signals::SignalBinding<FilterGroup>,
    baseline: RefCell<FilterGroup>,
    fields: Vec<FilterField>,
    error: Signal<String>,
    event: crate::lazy_event::LazyEvent<FilterGroup>,
    locale: RefCell<Option<crate::Locale>>,
    preparations: RefCell<Vec<Weak<FilterEditor>>>,
}
/// Retained access to a filter draft and validated application boundary.
///
/// Obtained from [`FilterBuilder::handle`]; [`FilterBuilderHandle::apply`] validates the draft before it writes the applied expression.
#[derive(Clone)]
pub struct FilterBuilderHandle(Rc<State>);
impl FilterBuilderHandle {
    /// Current draft; edits do not execute a query.
    ///
    /// A tracked read: called inside a `derived`, an `effect` or a widget's
    /// reactive build closure it subscribes that computation to the draft, so
    /// the computation re-runs after every draft edit (each `add_rule`,
    /// `remove`, `move_node`, `set_draft`, `cancel` and every edit made in the
    /// builder's own controls). Called anywhere else, for example in an event
    /// listener, it reads the value and subscribes nothing.
    pub fn draft(&self) -> FilterGroup {
        self.0.draft.get()
    }
    /// Replace the editable draft; validation is performed on Apply.
    pub fn set_draft(&self, draft: FilterGroup) -> Result<(), FilterError> {
        check_structure(&draft)?;
        self.0.draft.set_if_changed(draft);
        Ok(())
    }
    /// Successful applications at the normal event boundary.
    pub fn applied(&self) -> Event<FilterGroup> {
        self.0.event.get()
    }
    /// Restore the currently applied source.
    pub fn cancel(&self) {
        let current = self.0.applied.peek();
        *self.0.baseline.borrow_mut() = current.clone();
        self.0.draft.set(current);
        let editors: Vec<_> = self
            .0
            .preparations
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        for e in editors {
            (e.cancel)();
        }
        self.0.error.set(String::new());
    }
    /// Prepare editors, validate, reject external conflicts and publish once.
    pub fn apply(&self) -> Result<bool, FilterError> {
        let result = (|| {
            let operations: Vec<_> = self
                .0
                .preparations
                .borrow()
                .iter()
                .filter_map(Weak::upgrade)
                .collect();
            for p in operations {
                (p.apply)().map_err(|e| err(self.draft().id, e.to_string()))?;
            }
            let next = self.draft();
            validate_filter(&next, &self.0.fields)?;
            if self.0.applied.peek() != *self.0.baseline.borrow() {
                return Err(err(
                    next.id,
                    crate::bundled_i18n::tr!("filter-error-applied-changed"),
                ));
            }
            if next == self.0.applied.peek() {
                return Ok(false);
            }
            self.0.applied.set(next.clone());
            *self.0.baseline.borrow_mut() = next.clone();
            self.0.error.set(String::new());
            self.0.event.fire(next);
            Ok(true)
        })();
        if let Err(e) = &result {
            self.0.error.set(e.to_string());
        }
        result
    }
    fn next_id(&self) -> Result<FilterNodeId, FilterError> {
        fn max(g: &FilterGroup) -> u64 {
            g.children
                .iter()
                .map(|n| match n {
                    FilterNode::Group(g) => max(g),
                    _ => n.id().get(),
                })
                .fold(g.id.get(), u64::max)
        }
        max(&self.draft())
            .checked_add(1)
            .map(FilterNodeId::new)
            .ok_or_else(|| {
                err(
                    self.draft().id,
                    crate::bundled_i18n::tr!("filter-error-ids-exhausted"),
                )
            })
    }
    /// Add an incomplete predicate to a group, returning its identity.
    pub fn add_rule(&self, parent: FilterNodeId) -> Result<FilterNodeId, FilterError> {
        let id = self.next_id()?;
        let mut d = self.draft();
        let field = self
            .0
            .fields
            .first()
            .ok_or_else(|| err(parent, crate::bundled_i18n::tr!("filter-error-no-fields")))?;
        let g = group_mut(&mut d, parent).ok_or_else(|| {
            err(
                parent,
                crate::bundled_i18n::tr!("filter-error-unknown-group"),
            )
        })?;
        g.children.push(FilterNode::Rule(FilterRule {
            id,
            field: field.id.clone(),
            operator: FilterOperator::Equals,
            operands: Vec::new(),
        }));
        self.set_draft(d)?;
        Ok(id)
    }
    /// Add an empty draft group.
    pub fn add_group(&self, parent: FilterNodeId) -> Result<FilterNodeId, FilterError> {
        let id = self.next_id()?;
        let mut d = self.draft();
        group_mut(&mut d, parent)
            .ok_or_else(|| {
                err(
                    parent,
                    crate::bundled_i18n::tr!("filter-error-unknown-group"),
                )
            })?
            .children
            .push(FilterNode::Group(FilterGroup {
                id,
                logic: FilterLogic::And,
                children: Vec::new(),
            }));
        self.set_draft(d)?;
        Ok(id)
    }
    /// Remove a subtree; the root itself cannot be removed.
    pub fn remove(&self, id: FilterNodeId) -> Result<(), FilterError> {
        let mut d = self.draft();
        remove(&mut d, id)
            .ok_or_else(|| err(id, crate::bundled_i18n::tr!("filter-error-unknown-node")))?;
        self.set_draft(d)?;
        Ok(())
    }
    /// Move a node to a group/position atomically, refusing descendant cycles.
    pub fn move_node(
        &self,
        id: FilterNodeId,
        parent: FilterNodeId,
        index: usize,
    ) -> Result<(), FilterError> {
        let mut d = self.draft();
        if id == parent {
            return Err(err(
                id,
                crate::bundled_i18n::tr!("filter-error-move-into-self"),
            ));
        }
        if let Some(FilterNode::Group(g)) = node(&d, id) {
            if node(&g, parent).is_some() {
                return Err(err(
                    id,
                    crate::bundled_i18n::tr!("filter-error-move-into-descendant"),
                ));
            }
        }
        let moving = remove(&mut d, id)
            .ok_or_else(|| err(id, crate::bundled_i18n::tr!("filter-error-unknown-node")))?;
        let target = group_mut(&mut d, parent).ok_or_else(|| {
            err(
                parent,
                crate::bundled_i18n::tr!("filter-error-unknown-group"),
            )
        })?;
        if index > target.children.len() {
            return Err(err(
                id,
                crate::bundled_i18n::tr!("filter-error-invalid-destination"),
            ));
        }
        target.children.insert(index, moving);
        self.set_draft(d)?;
        Ok(())
    }
    fn set_rule(&self, id: FilterNodeId, edit: impl FnOnce(&mut FilterRule)) {
        let mut d = self.0.draft.peek();
        if let Some(r) = rule_mut(&mut d, id) {
            edit(r);
            let _ = self.set_draft(d);
        }
    }
}
/// A composed nested query editor, using existing controls and typed literals.
///
/// Built by [`filter_builder`](fn@crate::filter_builder); [`FilterBuilder::handle`] gives programmatic access to the draft.
pub struct FilterBuilder {
    handle: FilterBuilderHandle,
}
impl FilterBuilder {
    /// Bind an application-owned applied expression; incomplete drafts stay local.
    /// An applied expression whose structure is invalid (nesting, size or
    /// duplicate node IDs) is refused with the offending node's error. Nothing
    /// is checked against `fields` here: [`FilterBuilderHandle::apply`] runs
    /// the full [`validate_filter`] on the draft.
    pub fn new(
        applied: impl Into<openapp_signals::SignalBinding<FilterGroup>>,
        fields: Vec<FilterField>,
    ) -> Result<Self, FilterError> {
        let applied = applied.into();
        let initial = applied.peek();
        check_structure(&initial)?;
        Ok(Self {
            handle: FilterBuilderHandle(Rc::new(State {
                draft: Signal::new(initial.clone()),
                applied,
                baseline: RefCell::new(initial),
                fields,
                error: Signal::new(String::new()),
                event: crate::lazy_event::LazyEvent::new(),
                preparations: RefCell::new(Vec::new()),
                locale: RefCell::new(None),
            })),
        })
    }
    /// Retain model operations and applied occurrences before building.
    pub fn handle(&self) -> FilterBuilderHandle {
        self.handle.clone()
    }
    /// Compose real child controls. No canvas or scene widget is involved.
    pub fn build(self) -> Column {
        let apply = button(crate::bundled_i18n::tr!("property-apply").into_owned());
        let h = self.handle.clone();
        apply.clicked().listen(move |_| {
            let _ = h.apply();
        });
        let cancel = button(crate::bundled_i18n::tr!("property-cancel").into_owned());
        let h = self.handle.clone();
        cancel.clicked().listen(move |_| h.cancel());
        column()
            .child(render_group(self.handle.clone(), self.handle.draft().id))
            .child(crate::form_error_summary(self.handle.0.error.clone()))
            .child(row().child(apply).child(cancel))
    }
    /// Format displayed numbers in `locale` instead of the app's format
    /// locale. An override: the view then does not follow a live locale switch.
    pub fn locale(self, locale: crate::Locale) -> Self {
        *self.handle.0.locale.borrow_mut() = Some(locale);
        self
    }
}
/// Construct a nested filter builder over an applied expression.
///
/// Only the expression's structure is checked here: nesting deeper than the limit, more nodes
/// than the limit or a repeated node ID returns a [`FilterError`] naming the offending node.
/// The expression is not checked against `fields` at construction, so an applied expression with an unknown field,
/// an operator its field does not accept or missing operands still opens for editing. The full
/// [`validate_filter`] runs on the draft in [`FilterBuilderHandle::apply`].
pub fn filter_builder(
    applied: impl Into<openapp_signals::SignalBinding<FilterGroup>>,
    fields: Vec<FilterField>,
) -> Result<FilterBuilder, FilterError> {
    FilterBuilder::new(applied, fields)
}
fn render_group(h: FilterBuilderHandle, id: FilterNodeId) -> Column {
    let logic = Signal::new({
        let mut d = h.draft();
        group_mut(&mut d, id)
            .map(|g| g.logic)
            .unwrap_or(FilterLogic::And)
    });
    let sync = logic.clone();
    let source = h.clone();
    effect(move || {
        let mut d = source.draft();
        if let Some(g) = group_mut(&mut d, id) {
            sync.set_if_changed(g.logic);
        }
    });
    let select = crate::dropdown(logic.clone())
        .option(
            FilterLogic::And,
            crate::bundled_i18n::tr!("filter-logic-and").into_owned(),
        )
        .option(
            FilterLogic::Or,
            crate::bundled_i18n::tr!("filter-logic-or").into_owned(),
        );
    let edit = h.clone();
    effect(move || {
        let logic = logic.get();
        // PEEK-IN-SCOPE-OK: this effect writes the draft; subscribing to it would re-run on its own write.
        let mut d = edit.0.draft.peek();
        if let Some(g) = group_mut(&mut d, id) {
            if g.logic != logic {
                g.logic = logic;
                let _ = edit.set_draft(d);
            }
        }
    });
    let add = button(crate::bundled_i18n::tr!("filter-add-rule").into_owned());
    let edit = h.clone();
    add.clicked().listen(move |_| {
        if let Err(error) = edit.add_rule(id) {
            edit.0.error.set(error.to_string());
        }
    });
    let add_group = button(crate::bundled_i18n::tr!("filter-add-group").into_owned());
    let edit = h.clone();
    add_group.clicked().listen(move |_| {
        if let Err(error) = edit.add_group(id) {
            edit.0.error.set(error.to_string());
        }
    });
    let source = h.clone();
    let render = h.clone();
    let rows = crate::keyed_form(
        move || {
            let mut d = source.draft();
            group_mut(&mut d, id)
                .map(|g| g.children.iter().map(FilterNode::id).collect())
                .unwrap_or_default()
        },
        Clone::clone,
        move |child_id| {
            let child_id = *child_id;
            let content = match node(&render.draft(), child_id) {
                Some(FilterNode::Group(_)) => render_group(render.clone(), child_id),
                Some(FilterNode::Rule(_)) => render_rule(render.clone(), child_id),
                _ => column(),
            };
            let delete = button(crate::bundled_i18n::tr!("filter-remove").into_owned());
            let edit = render.clone();
            delete.clicked().listen(move |_| {
                let _ = edit.remove(child_id);
            });
            let up = button(crate::bundled_i18n::tr!("filter-move-up").into_owned());
            let edit = render.clone();
            up.clicked().listen(move |_| {
                let mut d = edit.draft();
                if let Some(g) = group_mut(&mut d, id) {
                    if let Some(i) = g.children.iter().position(|n| n.id() == child_id) {
                        if i > 0 {
                            let _ = edit.move_node(child_id, id, i - 1);
                        }
                    }
                }
            });
            let down = button(crate::bundled_i18n::tr!("filter-move-down").into_owned());
            let edit = render.clone();
            down.clicked().listen(move |_| {
                let mut d = edit.draft();
                if let Some(g) = group_mut(&mut d, id) {
                    if let Some(i) = g.children.iter().position(|n| n.id() == child_id) {
                        if i + 1 < g.children.len() {
                            let _ = edit.move_node(child_id, id, i + 1);
                        }
                    }
                }
            });
            let source = render.clone();
            let destinations = derived(move || {
                fn collect(g: &FilterGroup, out: &mut Vec<FilterNodeId>) {
                    out.push(g.id);
                    for n in &g.children {
                        if let FilterNode::Group(g) = n {
                            collect(g, out);
                        }
                    }
                }
                let mut ids = Vec::new();
                collect(&source.draft(), &mut ids);
                ids
            });
            let destination = Signal::new(id);
            let moving = render.clone();
            let move_to = openapp_widget::dynamic(destinations, (), move |ids, _| {
                let selected = destination.clone();
                let picker = crate::dropdown(selected.clone()).options(
                    ids.iter()
                        .map(|id| {
                            (
                                *id,
                                crate::bundled_i18n::tr!("filter-group-name", id = id.get())
                                    .into_owned()
                                    .into(),
                            )
                        })
                        .collect(),
                );
                let action = button(crate::bundled_i18n::tr!("filter-move-to-group").into_owned());
                let edit = moving.clone();
                action.clicked().listen(move |_| {
                    let parent = selected.peek();
                    let mut draft = edit.draft();
                    let count = group_mut(&mut draft, parent)
                        .map(|g| g.children.iter().filter(|n| n.id() != child_id).count())
                        .unwrap_or(0);
                    if let Err(error) = edit.move_node(child_id, parent, count) {
                        edit.0.error.set(error.to_string());
                    }
                });
                row().child(picker).child(action)
            });
            crate::column()
                .child(content)
                .child(row().child(up).child(down).child(delete))
                .child(move_to)
        },
    );
    column()
        .child(crate::labeled(
            crate::bundled_i18n::tr!("filter-match").into_owned(),
            select,
        ))
        .child(rows)
        .child(row().child(add).child(add_group))
}
fn render_rule(h: FilterBuilderHandle, id: FilterNodeId) -> Column {
    let Some(FilterNode::Rule(rule)) = node(&h.draft(), id) else {
        return column();
    };
    let field = Signal::new(rule.field.clone());
    let options =
        h.0.fields
            .iter()
            .map(|f| (f.id.clone(), f.label.clone().into()))
            .collect();
    let selector = crate::dropdown(field.clone()).options(options);
    let sync = field.clone();
    let source = h.clone();
    effect(move || {
        if let Some(FilterNode::Rule(r)) = node(&source.draft(), id) {
            sync.set_if_changed(r.field);
        }
    });
    let edit = h.clone();
    effect(move || {
        let field = field.get();
        edit.set_rule(id, |r| {
            if r.field != field {
                r.field = field;
                r.operator = FilterOperator::Equals;
                r.operands.clear();
            }
        })
    });
    let source = h.clone();
    let shape = derived(move || match node(&source.draft(), id) {
        Some(FilterNode::Rule(r)) => (r.field, r.operator, r.operands.len()),
        _ => (String::new(), FilterOperator::Equals, 0),
    });
    column()
        .child(crate::labeled(
            crate::bundled_i18n::tr!("filter-field").into_owned(),
            selector,
        ))
        .child(openapp_widget::dynamic(
            shape,
            (),
            move |(field, op, count), _| {
                let mut col = column();
                let Some(f) = h.0.fields.iter().find(|f| &f.id == field) else {
                    return col;
                };
                let current = Signal::new(*op);
                let options = f
                    .operators()
                    .into_iter()
                    .map(|o| (o, o.label().into()))
                    .collect();
                let select = crate::dropdown(current.clone()).options(options);
                let edit = h.clone();
                effect(move || {
                    let op = current.get();
                    edit.set_rule(id, |r| {
                        if r.operator != op {
                            r.operator = op;
                            r.operands.clear();
                        }
                    });
                });
                col = col.child(crate::labeled(
                    crate::bundled_i18n::tr!("filter-operator").into_owned(),
                    select,
                ));
                if matches!(op, FilterOperator::IsNull | FilterOperator::IsNotNull) {
                    return col;
                }
                let needed = if *op == FilterOperator::Between {
                    2
                } else {
                    (*count).max(1)
                };
                for index in 0..needed {
                    let read = h.clone();
                    let write = h.clone();
                    let seed = match f.kind {
                        CellKind::Text => CellValue::Text(String::new()),
                        CellKind::Int => CellValue::Int(0),
                        CellKind::Float => CellValue::Float(0.),
                        CellKind::Bool => CellValue::Bool(false),
                    };
                    // Each operand uses the same staged property path; Apply value writes
                    // the filter draft, while the outer Apply validates the whole query.
                    let p = Property::new(
                        format!("{id}:{index}"),
                        crate::bundled_i18n::tr!(
                            "filter-value-numbered",
                            index = (index + 1) as u64
                        )
                        .into_owned(),
                        seed,
                        move || match node(&read.draft(), id) {
                            Some(FilterNode::Rule(r)) => r
                                .operands
                                .get(index)
                                .cloned()
                                .map(PropertyValueState::Value)
                                .unwrap_or(PropertyValueState::Mixed),
                            _ => PropertyValueState::Unavailable(
                                crate::bundled_i18n::tr!("filter-rule-removed").into(),
                            ),
                        },
                        move |_, value| {
                            let mut missing = false;
                            write.set_rule(id, |r| {
                                if index > r.operands.len() {
                                    missing = true
                                } else if index == r.operands.len() {
                                    r.operands.push(value)
                                } else {
                                    r.operands[index] = value
                                }
                            });
                            if missing {
                                Err(PropertyError::new(
                                    PropertyErrorKind::Invalid,
                                    crate::bundled_i18n::tr!("filter-error-earlier-operand"),
                                ))
                            } else {
                                Ok(())
                            }
                        },
                    );
                    let session = p.clone();
                    let cancel = p.clone();
                    let operation = Rc::new(FilterEditor {
                        // The operand is the value its editor shows, a starting
                        // 0 or an unticked box included. An empty text shows none.
                        apply: Rc::new(move || {
                            if session.draft_cell().peek() == CellValue::Text(String::new()) {
                                session.apply().map(|_| ())
                            } else {
                                session.accept_value()
                            }
                        }),
                        cancel: Rc::new(move || cancel.cancel()),
                    });
                    h.0.preparations
                        .borrow_mut()
                        .retain(|p| p.strong_count() > 0);
                    h.0.preparations
                        .borrow_mut()
                        .push(Rc::downgrade(&operation));
                    openapp_widget::__private::scope_owned_guard(operation);
                    let draft = p.draft_cell();
                    if !f.choices.is_empty() {
                        let choices = f.choices.clone();
                        let selected = Signal::new(
                            choices.iter().position(|v| v == &draft.peek()).unwrap_or(0),
                        );
                        let options = choices
                            .iter()
                            .enumerate()
                            .map(|(i, v)| {
                                let locale =
                                    crate::numeric_domain::format_locale(&h.0.locale.borrow());
                                (
                                    i,
                                    crate::numeric_domain::cell_value_display(v, &locale).into(),
                                )
                            })
                            .collect();
                        let control = crate::dropdown(selected.clone()).options(options);
                        effect(move || {
                            if let Some(value) = choices.get(selected.get()) {
                                draft.set_if_changed(value.clone());
                            }
                        });
                        col = col.child(p.editor(control, None));
                        continue;
                    }
                    match f.kind {
                        CellKind::Text => {
                            let local = Signal::new(match draft.peek() {
                                CellValue::Text(s) => s,
                                _ => String::new(),
                            });
                            let field = crate::text_field_bound(local.clone());
                            let handle = field.handle();
                            let d = draft.clone();
                            effect(move || {
                                d.set_if_changed(CellValue::Text(local.get()));
                            });
                            col = col.child(p.editor(field.build(), Some(handle.preparation())));
                        }
                        CellKind::Int => {
                            let bound = draft.project(
                                |v| match v {
                                    CellValue::Int(n) => *n,
                                    _ => 0,
                                },
                                |v, n| *v = CellValue::Int(n),
                            );
                            let field = crate::number_field(bound);
                            let prep = field.preparation();
                            col = col.child(p.editor(field, Some(prep)));
                        }
                        CellKind::Float => {
                            let bound = draft.project(
                                |v| match v {
                                    CellValue::Float(n) => *n,
                                    _ => 0.,
                                },
                                |v, n| *v = CellValue::Float(n),
                            );
                            let field = crate::number_field(bound);
                            let prep = field.preparation();
                            col = col.child(p.editor(field, Some(prep)));
                        }
                        CellKind::Bool => {
                            let local = Signal::new(matches!(draft.peek(), CellValue::Bool(true)));
                            let field = crate::checkbox(
                                crate::bundled_i18n::tr!("filter-value").into_owned(),
                                local.clone(),
                            );
                            effect(move || {
                                draft.set_if_changed(CellValue::Bool(local.get()));
                            });
                            col = col.child(p.editor(field, None));
                        }
                    }
                }
                if *op == FilterOperator::In {
                    let add = button(crate::bundled_i18n::tr!("filter-add-value").into_owned());
                    let edit = h.clone();
                    let kind = f.kind;
                    add.clicked().listen(move |_| {
                        edit.set_rule(id, |r| {
                            r.operands.push(match kind {
                                CellKind::Text => CellValue::Text(String::new()),
                                CellKind::Int => CellValue::Int(0),
                                CellKind::Float => CellValue::Float(0.),
                                CellKind::Bool => CellValue::Bool(false),
                            })
                        })
                    });
                    col = col.child(add);
                }
                col
            },
        ))
}
