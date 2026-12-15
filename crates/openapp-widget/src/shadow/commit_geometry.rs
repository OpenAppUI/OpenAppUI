//! Independent, diagnostic-only commit contracts over raw solved node facts.
//! This module never collects geometry through the production accumulator.
//! Parent/attachment equations are checked against already-validated parents;
//! expected membership comes from the input graph, never the candidate map.
#![cfg(any(test, debug_assertions, feature = "__test-support"))]

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Popup>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Popup>;

use super::ShadowTree;
use crate::root_geometry::PopupBounds;

type NodeKey = u64;
type RectBits = [u32; 4];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GeometryViolation {
    InvalidInput {
        node: Option<NodeKey>,
        widget: Option<WidgetId>,
        reason: &'static str,
    },
    MissingNode {
        widget: WidgetId,
        node: NodeKey,
        relation: &'static str,
        anchor: Option<NodeKey>,
        expected: RectBits,
    },
    ExtraNode {
        widget: WidgetId,
        actual: RectBits,
    },
    RectMismatch {
        widget: WidgetId,
        node: NodeKey,
        relation: &'static str,
        anchor: Option<NodeKey>,
        field: &'static str,
        expected: RectBits,
        actual: RectBits,
    },
}

impl fmt::Display for GeometryViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput { node, widget, reason } => {
                write!(f, "InvalidInput: {reason}")?;
                if let Some(widget) = widget { write!(f, "; WidgetId {}", widget.raw().get())?; }
                if let Some(node) = node { write!(f, "; node {node}")?; }
                Ok(())
            }
            Self::MissingNode { widget, node, relation, anchor, expected } => write!(f,
                "MissingNode: WidgetId {} node {node}, relation {relation}, anchor {anchor:?}; expected bits {expected:?}", widget.raw().get()),
            Self::ExtraNode { widget, actual } => write!(f,
                "ExtraNode: WidgetId {} is outside expected membership; actual bits {actual:?}", widget.raw().get()),
            Self::RectMismatch { widget, node, relation, anchor, field, expected, actual } => write!(f,
                "RectMismatch: WidgetId {} node {node}, relation {relation}, anchor {anchor:?}, field {field}; expected bits {expected:?}, actual bits {actual:?}", widget.raw().get()),
        }
    }
}

fn invalid(
    node: Option<NodeKey>,
    widget: Option<WidgetId>,
    reason: &'static str,
) -> GeometryViolation {
    GeometryViolation::InvalidInput {
        node,
        widget,
        reason,
    }
}

/// Actual operations, including repeated/duplicate work, not just output ids.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct GeometryWork {
    pub(crate) snapshot_visits: usize,
    pub(crate) edge_examinations: usize,
    pub(crate) stack_operations: usize,
    pub(crate) classification_visits: usize,
    pub(crate) node_checks: usize,
    pub(crate) max_stack_len: usize,
    pub(crate) steps: usize,
    limit: usize,
}

#[derive(Clone, Copy)]
enum WorkKind {
    Snapshot,
    Edge,
    Stack,
    Classify,
    Check,
}

impl GeometryWork {
    fn new(nodes: usize, attachments: usize) -> Self {
        // The input Taffy slot count also bounds unmapped internal nodes. The
        // constant is an explicit safety guard; tests pin tighter measured work.
        let size = nodes.saturating_add(attachments).saturating_add(1);
        Self {
            limit: size.saturating_mul(128),
            ..Self::default()
        }
    }
    fn add_candidate_budget(&mut self, count: usize) {
        self.limit = self.limit.saturating_add(count.saturating_mul(4));
    }
    fn charge(&mut self, kind: WorkKind) -> Result<(), GeometryViolation> {
        let counter = match kind {
            WorkKind::Snapshot => &mut self.snapshot_visits,
            WorkKind::Edge => &mut self.edge_examinations,
            WorkKind::Stack => &mut self.stack_operations,
            WorkKind::Classify => &mut self.classification_visits,
            WorkKind::Check => &mut self.node_checks,
        };
        *counter = counter.saturating_add(1);
        self.steps = self
            .steps
            .checked_add(1)
            .ok_or_else(|| invalid(None, None, "geometry work counter overflow"))?;
        if self.steps > self.limit {
            return Err(invalid(
                None,
                None,
                "geometry dependency work bound exceeded",
            ));
        }
        Ok(())
    }
    fn pushed(&mut self, len: usize) -> Result<(), GeometryViolation> {
        self.max_stack_len = self.max_stack_len.max(len);
        self.charge(WorkKind::Stack)
    }
}

struct NodeFact {
    key: NodeKey,
    widget: Option<WidgetId>,
    parent: Option<NodeKey>,
    children: Vec<NodeKey>,
    local: Rect,
    hidden_stamp: Option<Rect>,
}

#[derive(Clone, Copy)]
enum Relation {
    Root,
    Ordinary(usize),
    Scroll {
        viewport: usize,
        fill_viewport: bool,
    },
    Boundary {
        owner: usize,
    },
    Unattached,
}

impl Relation {
    fn dependency(self) -> Option<usize> {
        match self {
            Self::Ordinary(parent) => Some(parent),
            Self::Scroll { viewport, .. } => Some(viewport),
            Self::Boundary { owner } => Some(owner),
            Self::Root | Self::Unattached => None,
        }
    }
}

struct ContractGraph {
    nodes: Vec<NodeFact>,
    by_widget: HashMap<WidgetId, usize>,
    relations: Vec<Relation>,
    order: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flow {
    Absent,
    Current,
    Previous,
}

#[derive(Clone, Copy)]
struct Membership {
    flow: Flow,
    publishes: bool,
    freezes_children: bool,
}

impl Membership {
    const ABSENT: Self = Self {
        flow: Flow::Absent,
        publishes: false,
        freezes_children: false,
    };
}

/// Prepared before the live collector when the hook is enabled. The immutable
/// raw graph is reused afterward, so malformed dependencies fail before any
/// production walk can loop. This is per invocation, never a lifecycle cache.
pub(crate) struct CommitGeometryContract<'a> {
    graph: Option<ContractGraph>,
    previous: &'a PopupBounds,
    membership: Vec<Membership>,
    zero_scroll: Vec<bool>,
    work: GeometryWork,
}

impl ShadowTree {
    pub(crate) fn prepare_commit_geometry<'a>(
        &self,
        previous: &'a PopupBounds,
    ) -> Result<CommitGeometryContract<'a>, GeometryViolation> {
        let mut work = GeometryWork::new(
            self.tree.total_node_count(),
            self.scroll_content_roots
                .len()
                .saturating_add(self.layout_boundary_roots.len()),
        );
        prepare(self, previous, &mut work).map(|(graph, membership, zero_scroll)| {
            CommitGeometryContract {
                graph,
                previous,
                membership,
                zero_scroll,
                work,
            }
        })
    }

    #[cfg(test)]
    pub(crate) fn validate_commit_geometry(
        &self,
        candidate: &HashMap<WidgetId, Rect>,
        previous: &PopupBounds,
    ) -> Result<(), GeometryViolation> {
        self.prepare_commit_geometry(previous)?.validate(candidate)
    }
}

type Prepared = (Option<ContractGraph>, Vec<Membership>, Vec<bool>);

fn prepare(
    shadow: &ShadowTree,
    previous: &PopupBounds,
    work: &mut GeometryWork,
) -> Result<Prepared, GeometryViolation> {
    let Some(root) = shadow.root_widget else {
        return Ok((None, Vec::new(), Vec::new()));
    };
    if !shadow.nodes.contains_key(&root) {
        return Err(invalid(
            None,
            Some(root),
            "claimed window root has no node mapping",
        ));
    }
    let graph = ContractGraph::read(shadow, root, work)?;
    let anchored = graph.classify(previous, None, None, work)?;
    let mut zero_scroll = Vec::with_capacity(graph.relations.len());
    for (index, relation) in graph.relations.iter().enumerate() {
        work.charge(WorkKind::Classify)?;
        zero_scroll.push(
            matches!(relation, Relation::Scroll { .. }) && anchored[index].flow == Flow::Absent,
        );
    }
    // Freeze the whole unresolved set before a single fallback anchor is used.
    let with_fallback = graph.classify(previous, Some(&zero_scroll), None, work)?;
    // Boundary owners are selected from the completed pre-boundary phase. A
    // boundary cannot bootstrap another boundary; the composition fence below
    // independently rejects that topology.
    let complete = graph.classify(previous, Some(&zero_scroll), Some(&with_fallback), work)?;
    Ok((Some(graph), complete, zero_scroll))
}

impl ContractGraph {
    fn read(
        shadow: &ShadowTree,
        root: WidgetId,
        work: &mut GeometryWork,
    ) -> Result<Self, GeometryViolation> {
        let mut widget_at = HashMap::new();
        let mut pending = Vec::new();
        for (&widget, &node) in &shadow.nodes {
            work.charge(WorkKind::Snapshot)?;
            let key = u64::from(node);
            if widget_at.insert(key, widget).is_some() {
                return Err(invalid(
                    Some(key),
                    Some(widget),
                    "non-unique widget-to-node mapping",
                ));
            }
            pending.push(node);
            work.pushed(pending.len())?;
        }
        for &(_, inner) in &shadow.layout_boundary_roots {
            work.charge(WorkKind::Snapshot)?;
            pending.push(inner);
            work.pushed(pending.len())?;
        }
        let mut nodes = Vec::new();
        let mut index = HashMap::new();
        while let Some(node) = pending.pop() {
            work.charge(WorkKind::Stack)?;
            work.charge(WorkKind::Snapshot)?;
            let key = u64::from(node);
            if index.contains_key(&key) {
                continue;
            }
            let widget = widget_at.get(&key).copied();
            let fact = read_fact(shadow, node, widget)?;
            let parent = fact.parent;
            let children = fact.children.clone();
            index.insert(key, nodes.len());
            nodes.push(fact);
            if let Some(parent) = parent {
                work.charge(WorkKind::Edge)?;
                pending.push(taffy::NodeId::from(parent));
                work.pushed(pending.len())?;
            }
            for child in children {
                work.charge(WorkKind::Edge)?;
                pending.push(taffy::NodeId::from(child));
                work.pushed(pending.len())?;
            }
        }
        let mut by_widget = HashMap::new();
        let mut relations = Vec::with_capacity(nodes.len());
        let mut incoming = vec![0usize; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            work.charge(WorkKind::Snapshot)?;
            if let Some(widget) = node.widget {
                by_widget.insert(widget, i);
            }
            relations.push(match node.parent {
                Some(parent) => Relation::Ordinary(*index.get(&parent).ok_or_else(|| {
                    invalid(Some(node.key), node.widget, "unindexed ordinary parent")
                })?),
                None => Relation::Unattached,
            });
            let mut unique = HashSet::new();
            for child in &node.children {
                work.charge(WorkKind::Edge)?;
                let child_index = *index
                    .get(child)
                    .ok_or_else(|| invalid(Some(*child), None, "unindexed ordinary child"))?;
                if !unique.insert(*child) || nodes[child_index].parent != Some(node.key) {
                    return Err(invalid(
                        Some(*child),
                        nodes[child_index].widget,
                        "ordinary parent/child edges disagree or repeat",
                    ));
                }
                incoming[child_index] += 1;
            }
        }
        for (i, node) in nodes.iter().enumerate() {
            work.charge(WorkKind::Snapshot)?;
            if incoming[i] != usize::from(node.parent.is_some()) {
                return Err(invalid(
                    Some(node.key),
                    node.widget,
                    "ordinary node has conflicting or missing incoming edge",
                ));
            }
        }
        let root_index = *by_widget
            .get(&root)
            .ok_or_else(|| invalid(None, Some(root), "claimed window root was not indexed"))?;
        attach(&nodes, &mut relations, root_index, Relation::Root)?;
        let mut viewports = HashSet::new();
        for &(viewport, _, _) in &shadow.scroll_content_roots {
            work.charge(WorkKind::Edge)?;
            if !viewports.insert(viewport) {
                return Err(invalid(
                    None,
                    Some(viewport),
                    "viewport has more than one content attachment",
                ));
            }
        }
        for &(viewport, content, _) in &shadow.scroll_content_roots {
            work.charge(WorkKind::Edge)?;
            if shadow.independent_roots {
                if !by_widget.contains_key(&viewport) {
                    return Err(invalid(
                        None,
                        Some(viewport),
                        "child root has no owned viewport",
                    ));
                }
                if by_widget.contains_key(&content) {
                    return Err(invalid(
                        None,
                        Some(content),
                        "child root is also owned by its parent tree",
                    ));
                }
                continue;
            }
            let owner = *by_widget.get(&viewport).ok_or_else(|| {
                invalid(
                    None,
                    Some(viewport),
                    "scroll attachment has no viewport mapping",
                )
            })?;
            let child = *by_widget.get(&content).ok_or_else(|| {
                invalid(
                    None,
                    Some(content),
                    "scroll attachment has no content mapping",
                )
            })?;
            attach(
                &nodes,
                &mut relations,
                child,
                Relation::Scroll {
                    viewport: owner,
                    fill_viewport: viewports.contains(&content),
                },
            )?;
        }
        let mut boundary_owners = HashSet::new();
        for &(owner, inner) in &shadow.layout_boundary_roots {
            work.charge(WorkKind::Edge)?;
            if !boundary_owners.insert(owner) {
                return Err(invalid(
                    None,
                    Some(owner),
                    "boundary has more than one interior attachment",
                ));
            }
            let owner_index = *by_widget.get(&owner).ok_or_else(|| {
                invalid(
                    None,
                    Some(owner),
                    "boundary attachment has no owner mapping",
                )
            })?;
            let inner_key = u64::from(inner);
            let inner_index = *index.get(&inner_key).ok_or_else(|| {
                invalid(Some(inner_key), None, "boundary interior was not indexed")
            })?;
            if nodes[inner_index].widget.is_some() {
                return Err(invalid(
                    Some(inner_key),
                    nodes[inner_index].widget,
                    "boundary interior must be an unmapped internal node",
                ));
            }
            attach(
                &nodes,
                &mut relations,
                inner_index,
                Relation::Boundary { owner: owner_index },
            )?;
        }
        let order = dependency_order(&nodes, &relations, work)?;
        // Physical segments use ONLY ordinary Taffy edges, not logical arena
        // ancestry. The existing boundary composition fence excludes other
        // detached roots and structural placement from an interior segment.
        let mut segment = vec![0usize; nodes.len()];
        for &i in &order {
            work.charge(WorkKind::Classify)?;
            segment[i] = match relations[i] {
                Relation::Ordinary(parent) => segment[parent],
                _ => i,
            };
        }
        for (i, relation) in relations.iter().copied().enumerate() {
            work.charge(WorkKind::Edge)?;
            let owner = match relation {
                Relation::Scroll { viewport, .. } => Some(viewport),
                Relation::Boundary { owner } => Some(owner),
                _ => None,
            };
            if owner
                .is_some_and(|owner| matches!(relations[segment[owner]], Relation::Boundary { .. }))
            {
                return Err(invalid(
                    Some(nodes[i].key),
                    nodes[i].widget,
                    "detached attachment crosses a split boundary interior fence",
                ));
            }
        }
        for &(container, _) in &shadow.structural_placement_containers {
            work.charge(WorkKind::Edge)?;
            if let Some(&i) = by_widget.get(&container) {
                if matches!(relations[segment[i]], Relation::Boundary { .. }) {
                    return Err(invalid(
                        Some(nodes[i].key),
                        Some(container),
                        "structural placement crosses a split boundary interior fence",
                    ));
                }
            }
        }
        Ok(Self {
            nodes,
            by_widget,
            relations,
            order,
        })
    }

    fn classify(
        &self,
        previous: &PopupBounds,
        zero_scroll: Option<&[bool]>,
        pre_boundary: Option<&[Membership]>,
        work: &mut GeometryWork,
    ) -> Result<Vec<Membership>, GeometryViolation> {
        let mut states = vec![Membership::ABSENT; self.nodes.len()];
        for &i in &self.order {
            work.charge(WorkKind::Classify)?;
            let node = &self.nodes[i];
            let flow = match self.relations[i] {
                Relation::Root => Flow::Current,
                Relation::Unattached => Flow::Absent,
                Relation::Ordinary(parent) => {
                    if states[parent].flow == Flow::Absent {
                        Flow::Absent
                    } else if states[parent].freezes_children {
                        Flow::Previous
                    } else {
                        Flow::Current
                    }
                }
                Relation::Scroll { viewport, .. } => {
                    if zero_scroll.is_some_and(|zero| zero[i]) || states[viewport].publishes {
                        Flow::Current
                    } else {
                        Flow::Absent
                    }
                }
                Relation::Boundary { owner } => {
                    if pre_boundary.is_some_and(|before| before[owner].publishes) {
                        Flow::Current
                    } else {
                        Flow::Absent
                    }
                }
            };
            let publishes = match flow {
                Flow::Absent => false,
                Flow::Current => node.widget.is_some(),
                Flow::Previous => node
                    .widget
                    .is_some_and(|widget| previous.get(widget).is_some()),
            };
            states[i] = Membership {
                flow,
                publishes,
                freezes_children: flow == Flow::Previous
                    || (flow == Flow::Current && node.hidden_stamp.is_some()),
            };
        }
        Ok(states)
    }
}

/// Taffy 0.7.7's nominal Result getters index a private SlotMap and can panic
/// for stale NodeIds; it has no public non-panicking membership query. Guard
/// only these immutable getters, not validator logic or application callbacks.
/// AssertUnwindSafe is justified by the read-only access: no state is mutated,
/// this helper acquires no locks, and no panic hook or global setting changes.
/// Recovery requires an unwind-enabled build; panic=abort cannot convert the
/// upstream panic to a diagnostic. Normal valid-node reads do not unwind.
fn read_fact(
    shadow: &ShadowTree,
    node: taffy::NodeId,
    widget: Option<WidgetId>,
) -> Result<NodeFact, GeometryViolation> {
    let key = u64::from(node);
    catch_unwind(AssertUnwindSafe(|| {
        let layout = shadow.tree.layout(node).map_err(|_| {
            invalid(
                Some(key),
                widget,
                "referenced node has no readable solved layout",
            )
        })?;
        let style = shadow
            .tree
            .style(node)
            .map_err(|_| invalid(Some(key), widget, "referenced node has no readable style"))?;
        let local = Rect {
            origin: Point::new(layout.location.x, layout.location.y),
            size: Size {
                width: layout.size.width,
                height: layout.size.height,
            },
        };
        let hidden_stamp = (style.display == taffy::Display::None).then_some(Rect {
            origin: Point::new(
                match style.inset.left.expand() {
                    taffy::style::ExpandedLengthPercentageAuto::Length(v) => v,
                    _ => 0.0,
                },
                match style.inset.top.expand() {
                    taffy::style::ExpandedLengthPercentageAuto::Length(v) => v,
                    _ => 0.0,
                },
            ),
            size: Size {
                width: style.size.width.into_option().unwrap_or(0.0),
                height: style.size.height.into_option().unwrap_or(0.0),
            },
        });
        let parent = shadow.tree.parent(node).map(u64::from);
        let children = shadow
            .tree
            .children(node)
            .map_err(|_| {
                invalid(
                    Some(key),
                    widget,
                    "referenced node has no readable child list",
                )
            })?
            .into_iter()
            .map(u64::from)
            .collect();
        Ok(NodeFact {
            key,
            widget,
            parent,
            children,
            local,
            hidden_stamp,
        })
    }))
    .map_err(|_| invalid(Some(key), widget, "invalid Taffy node: raw getter panicked"))?
}

fn attach(
    nodes: &[NodeFact],
    relations: &mut [Relation],
    child: usize,
    relation: Relation,
) -> Result<(), GeometryViolation> {
    if !matches!(relations[child], Relation::Unattached) {
        return Err(invalid(
            Some(nodes[child].key),
            nodes[child].widget,
            "node has conflicting ordinary/root/attachment ownership",
        ));
    }
    relations[child] = relation;
    Ok(())
}

fn dependency_order(
    nodes: &[NodeFact],
    relations: &[Relation],
    work: &mut GeometryWork,
) -> Result<Vec<usize>, GeometryViolation> {
    let mut state = vec![0u8; nodes.len()];
    let mut order = Vec::with_capacity(nodes.len());
    for start in 0..nodes.len() {
        work.charge(WorkKind::Classify)?;
        if state[start] == 2 {
            continue;
        }
        let mut pending = vec![(start, false)];
        work.pushed(pending.len())?;
        while let Some((i, leaving)) = pending.pop() {
            work.charge(WorkKind::Stack)?;
            if leaving {
                state[i] = 2;
                order.push(i);
                continue;
            }
            if state[i] == 2 {
                continue;
            }
            if state[i] == 1 {
                return Err(invalid(
                    Some(nodes[i].key),
                    nodes[i].widget,
                    "combined ordinary/attachment dependency cycle",
                ));
            }
            state[i] = 1;
            pending.push((i, true));
            work.pushed(pending.len())?;
            if let Some(parent) = relations[i].dependency() {
                work.charge(WorkKind::Edge)?;
                pending.push((parent, false));
                work.pushed(pending.len())?;
            }
        }
    }
    Ok(order)
}

impl CommitGeometryContract<'_> {
    /// Active root attachments derive from raw dependency reachability and
    /// hidden-history membership, never from a candidate rectangle map.
    pub(crate) fn active_owned_viewports(
        &mut self,
        viewports: impl Iterator<Item = (WidgetId, bool, bool)>,
    ) -> (Result<HashSet<WidgetId>, GeometryViolation>, GeometryWork) {
        let result = (|| {
            let Some(graph) = &self.graph else {
                return Ok(HashSet::new());
            };
            let mut reachable = vec![false; graph.nodes.len()];
            for &index in &graph.order {
                self.work.charge(WorkKind::Classify)?;
                reachable[index] = match graph.relations[index] {
                    Relation::Root => true,
                    Relation::Unattached => false,
                    relation => relation
                        .dependency()
                        .is_some_and(|parent| reachable[parent]),
                };
            }
            let mut active = HashSet::new();
            for (viewport, content_was_published, content_hidden) in viewports {
                self.work.charge(WorkKind::Edge)?;
                let Some(&index) = graph.by_widget.get(&viewport) else {
                    return Err(invalid(
                        None,
                        Some(viewport),
                        "owned child viewport is unmapped",
                    ));
                };
                if !reachable[index] {
                    return Err(invalid(
                        Some(graph.nodes[index].key),
                        Some(viewport),
                        "owned child viewport is unattached",
                    ));
                }
                let member = self.membership[index];
                if content_was_published && !member.publishes {
                    return Err(invalid(
                        Some(graph.nodes[index].key),
                        Some(viewport),
                        "published content has no retained viewport publication",
                    ));
                }
                // A hidden viewport's own stamp alone does not mint a content
                // root. Visible content always requires an owner; parked
                // content requires it only after independent canonical publication.
                let visible =
                    member.flow == Flow::Current && !member.freezes_children && !content_hidden;
                if visible || content_was_published {
                    active.insert(viewport);
                }
            }
            Ok(active)
        })();
        (result, self.work)
    }

    pub(crate) fn validate(
        self,
        candidate: &HashMap<WidgetId, Rect>,
    ) -> Result<(), GeometryViolation> {
        self.finish(candidate).0
    }

    pub(super) fn finish(
        mut self,
        candidate: &HashMap<WidgetId, Rect>,
    ) -> (Result<(), GeometryViolation>, GeometryWork) {
        self.work.add_candidate_budget(candidate.len());
        let result = self.check(candidate);
        (result, self.work)
    }

    fn check(&mut self, candidate: &HashMap<WidgetId, Rect>) -> Result<(), GeometryViolation> {
        let Some(graph) = &self.graph else {
            return match candidate.iter().next() {
                Some((&widget, &rect)) => Err(GeometryViolation::ExtraNode {
                    widget,
                    actual: bits(rect),
                }),
                None => Ok(()),
            };
        };
        // Only unmapped nodes and mapped publication overrides need a separate
        // walk origin. Ordinary mapped origins come from the validated candidate.
        let mut raw_origins: Vec<Option<Point>> = vec![None; graph.nodes.len()];
        for &i in &graph.order {
            self.work.charge(WorkKind::Check)?;
            let node = &graph.nodes[i];
            let membership = self.membership[i];
            if !membership.publishes {
                if let Some(widget) = node.widget {
                    if let Some(&rect) = candidate.get(&widget) {
                        return Err(GeometryViolation::ExtraNode {
                            widget,
                            actual: bits(rect),
                        });
                    }
                }
            }
            if membership.flow == Flow::Absent {
                continue;
            }
            if membership.flow == Flow::Previous {
                if let Some(widget) = node.widget {
                    if let Some(expected) = self.previous.get(widget) {
                        check_rect(candidate, node, "hidden previous history", None, expected)?;
                    }
                }
                continue;
            }
            let relation = graph.relations[i];
            let anchor_node = relation.dependency().map(|parent| graph.nodes[parent].key);
            let (anchor, description) =
                match relation {
                    Relation::Root => (Point::new(0.0, 0.0), "root-local origin"),
                    Relation::Ordinary(parent) => {
                        let origin =
                            match raw_origins[parent] {
                                Some(origin) => origin,
                                None => {
                                    let widget = graph.nodes[parent].widget.ok_or_else(|| {
                                        invalid(
                                            Some(graph.nodes[parent].key),
                                            None,
                                            "unmapped parent lacks a validated raw origin",
                                        )
                                    })?;
                                    candidate
                                        .get(&widget)
                                        .ok_or_else(|| {
                                            invalid(Some(graph.nodes[parent].key), Some(widget),
                                "ordinary parent was not validated before its child")
                                        })?
                                        .origin
                                }
                            };
                        (origin, "ordinary parent plus local")
                    }
                    Relation::Scroll { viewport, .. } => {
                        if self.zero_scroll[i] {
                            (Point::new(0.0, 0.0), "frozen zero scroll anchor")
                        } else {
                            (
                                published(graph, candidate, viewport)?.origin,
                                "scroll viewport plus local",
                            )
                        }
                    }
                    Relation::Boundary { owner } => (
                        published(graph, candidate, owner)?.origin,
                        "boundary owner plus local",
                    ),
                    Relation::Unattached => {
                        return Err(invalid(
                            Some(node.key),
                            node.widget,
                            "unattached node classified as current",
                        ))
                    }
                };
            let origin = Point::new(
                anchor.x + node.local.origin.x,
                anchor.y + node.local.origin.y,
            );
            let mut expected = Rect {
                origin,
                size: node.local.size,
            };
            let mut description = description;
            if let Some(stamp) = node.hidden_stamp {
                expected = Rect {
                    origin: Point::new(anchor.x + stamp.origin.x, anchor.y + stamp.origin.y),
                    size: stamp.size,
                };
                description = "hidden placement stamp";
            }
            let fill = matches!(
                relation,
                Relation::Scroll {
                    fill_viewport: true,
                    ..
                }
            );
            if let Relation::Scroll {
                viewport,
                fill_viewport: true,
            } = relation
            {
                expected = if self.zero_scroll[i] {
                    Rect {
                        origin: Point::new(0.0, 0.0),
                        size: Size {
                            width: 0.0,
                            height: 0.0,
                        },
                    }
                } else {
                    published(graph, candidate, viewport)?
                };
                description = "nested viewport fill override";
            }
            if node.widget.is_none() || fill {
                raw_origins[i] = Some(origin);
            }
            if membership.publishes {
                check_rect(candidate, node, description, anchor_node, expected)?;
            }
        }
        for (&widget, &rect) in candidate {
            self.work.charge(WorkKind::Check)?;
            if !graph.by_widget.contains_key(&widget) {
                return Err(GeometryViolation::ExtraNode {
                    widget,
                    actual: bits(rect),
                });
            }
        }
        Ok(())
    }
}

fn published(
    graph: &ContractGraph,
    candidate: &HashMap<WidgetId, Rect>,
    i: usize,
) -> Result<Rect, GeometryViolation> {
    let node = &graph.nodes[i];
    let widget = node
        .widget
        .ok_or_else(|| invalid(Some(node.key), None, "attachment owner is unmapped"))?;
    candidate.get(&widget).copied().ok_or_else(|| {
        invalid(
            Some(node.key),
            Some(widget),
            "attachment owner was not validated before its content",
        )
    })
}

fn bits(rect: Rect) -> RectBits {
    [
        rect.origin.x.to_bits(),
        rect.origin.y.to_bits(),
        rect.size.width.to_bits(),
        rect.size.height.to_bits(),
    ]
}

fn check_rect(
    candidate: &HashMap<WidgetId, Rect>,
    node: &NodeFact,
    relation: &'static str,
    anchor: Option<NodeKey>,
    expected: Rect,
) -> Result<(), GeometryViolation> {
    let widget = node.widget.ok_or_else(|| {
        invalid(
            Some(node.key),
            None,
            "attempted to publish an unmapped node",
        )
    })?;
    let expected = bits(expected);
    let Some(&actual) = candidate.get(&widget) else {
        return Err(GeometryViolation::MissingNode {
            widget,
            node: node.key,
            relation,
            anchor,
            expected,
        });
    };
    let actual = bits(actual);
    for (index, field) in ["x", "y", "width", "height"].into_iter().enumerate() {
        if expected[index] != actual[index] {
            return Err(GeometryViolation::RectMismatch {
                widget,
                node: node.key,
                relation,
                anchor,
                field,
                expected,
                actual,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod work_bound_tests {
    use super::{GeometryViolation, GeometryWork, WorkKind};

    #[test]
    fn actual_work_guard_rejects_the_first_operation_over_its_limit() {
        let mut work = GeometryWork {
            limit: 3,
            ..GeometryWork::default()
        };
        work.charge(WorkKind::Snapshot)
            .expect("operation one is within the limit");
        work.charge(WorkKind::Edge)
            .expect("operation two is within the limit");
        work.charge(WorkKind::Check)
            .expect("operation three is within the limit");
        assert_eq!(work.steps, 3);
        assert_eq!(
            (
                work.snapshot_visits,
                work.edge_examinations,
                work.node_checks
            ),
            (1, 1, 1)
        );
        let error = work
            .charge(WorkKind::Classify)
            .expect_err("operation four exceeded the explicit work limit but was accepted");
        assert_eq!(
            error,
            GeometryViolation::InvalidInput {
                node: None,
                widget: None,
                reason: "geometry dependency work bound exceeded",
            }
        );
        assert_eq!(
            error.to_string(),
            "InvalidInput: geometry dependency work bound exceeded"
        );
        assert_eq!(
            work.steps, 4,
            "the rejected operation still contributes actual work"
        );
        assert_eq!(work.classification_visits, 1);
    }
}
