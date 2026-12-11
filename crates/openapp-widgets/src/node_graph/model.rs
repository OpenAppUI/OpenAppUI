//! Application-owned graph data and bounded, pure edit validation.
use crate::{PropertyError, PropertyErrorKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

/// A graph node's identity; node, port and edge IDs share one nonzero document-wide space.
///
/// Names a [`GraphNode`](crate::GraphNode) in a [`GraphDocument`](crate::GraphDocument) and in [`GraphEdit`](crate::GraphEdit) commands.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct GraphNodeId(u64);
impl GraphNodeId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for GraphNodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// A graph port's identity; node, port and edge IDs share one nonzero document-wide space.
///
/// Names a [`GraphPort`](crate::GraphPort) in a [`GraphDocument`](crate::GraphDocument) and in [`GraphEdit`](crate::GraphEdit) commands.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct GraphPortId(u64);
impl GraphPortId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for GraphPortId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// A graph edge's identity; node, port and edge IDs share one nonzero document-wide space.
///
/// Names a [`GraphEdge`](crate::GraphEdge) in a [`GraphDocument`](crate::GraphDocument) and in [`GraphEdit`](crate::GraphEdit) commands.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct GraphEdgeId(u64);
impl GraphEdgeId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for GraphEdgeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

/// Node position and identity; the host owns semantic contents and execution.
///
/// A [`GraphDocument`](crate::GraphDocument) holds the nodes, and a [`GraphPort`](crate::GraphPort) names its node by id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct GraphNode {
    /// Stable, nonzero document-wide ID.
    pub id: GraphNodeId,
    /// Accessible name.
    pub label: String,
    /// Horizontal scene position.
    pub x: f32,
    /// Vertical scene position.
    pub y: f32,
    /// Prevent movement, metadata and connection edits.
    pub locked: bool,
}
/// One selectable object of a node graph: a node, a port or an edge.
///
/// Read from [`NodeGraphHandle::selection_signal`](crate::NodeGraphHandle::selection_signal)
/// and passed to [`NodeGraphHandle::select`](crate::NodeGraphHandle::select).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GraphObject {
    /// A node.
    Node(GraphNodeId),
    /// A port.
    Port(GraphPortId),
    /// An edge.
    Edge(GraphEdgeId),
}
impl GraphObject {
    /// The document-wide number the three kinds share.
    pub(super) fn raw(self) -> u64 {
        match self {
            Self::Node(id) => id.get(),
            Self::Port(id) => id.get(),
            Self::Edge(id) => id.get(),
        }
    }
}
/// The direction a typed port accepts.
///
/// An `Output` port starts a connection and an `Input` port receives one; see [`GraphPort`](crate::GraphPort).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortDirection {
    /// Receives edges.
    Input,
    /// Emits edges.
    Output,
}
/// A typed endpoint owned by one node.
///
/// Its [`PortDirection`](crate::PortDirection) and type key decide which [`GraphEdge`](crate::GraphEdge)s it accepts.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct GraphPort {
    /// Stable document-wide ID.
    pub id: GraphPortId,
    /// Owning node ID.
    pub node: GraphNodeId,
    /// Accessible endpoint name.
    pub label: String,
    /// Exact compatibility key; hosts may impose additional rules on commit.
    pub type_key: String,
    /// Edge direction.
    pub direction: PortDirection,
    /// Maximum incident edges; None permits fan-out. Some(0) disables connections.
    pub capacity: Option<usize>,
}
/// A directed connection between an output and an input.
///
/// Both ends are [`GraphPort`](crate::GraphPort) ids, and a [`GraphDocument`](crate::GraphDocument) holds the edges.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct GraphEdge {
    /// Stable document-wide ID.
    pub id: GraphEdgeId,
    /// Output port ID.
    pub from: GraphPortId,
    /// Input port ID.
    pub to: GraphPortId,
}
/// Validation policy; no execution or implicit type conversions are performed.
///
/// Set on a document with [`GraphDocument::rules`](crate::GraphDocument::rules).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct GraphRules {
    /// Permit directed cycles, including self-connections. Default false.
    pub allow_cycles: bool,
}
/// Authoritative application-owned graph.
///
/// `revision` counts the document's changes. The node graph advances it by one
/// with each edit it applies, and refuses an edit prepared against another
/// revision. Advance it yourself only when your own code changes the document
/// outside the graph (a reload, a remote change), so an edit in flight is
/// refused as stale instead of overwriting that change.
///
/// Built by [`GraphDocument::new`](crate::GraphDocument::new) from its [`GraphNode`](crate::GraphNode)s, [`GraphPort`](crate::GraphPort)s and [`GraphEdge`](crate::GraphEdge)s.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct GraphDocument {
    /// The change count compared before an edit applies; see the type's docs.
    pub revision: u64,
    /// Connection policy.
    pub rules: GraphRules,
    /// Stable ordered nodes.
    pub nodes: Vec<GraphNode>,
    /// Stable ordered ports.
    pub ports: Vec<GraphPort>,
    /// Stable ordered edges.
    pub edges: Vec<GraphEdge>,
}
impl GraphNode {
    /// An unlocked node at the canvas position `(x, y)`.
    pub fn new(id: GraphNodeId, label: impl Into<String>, x: f32, y: f32) -> Self {
        Self {
            id,
            label: label.into(),
            x,
            y,
            locked: false,
        }
    }
    /// Refuse moving or deleting this node.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}
impl GraphPort {
    /// A port of `node` without a connection limit. Ports connect when their
    /// `type_key`s are equal and their directions oppose.
    pub fn new(
        id: GraphPortId,
        node: GraphNodeId,
        label: impl Into<String>,
        type_key: impl Into<String>,
        direction: PortDirection,
    ) -> Self {
        Self {
            id,
            node,
            label: label.into(),
            type_key: type_key.into(),
            direction,
            capacity: None,
        }
    }
    /// Limit the number of connections; `None` is unlimited.
    pub fn capacity(mut self, capacity: Option<usize>) -> Self {
        self.capacity = capacity;
        self
    }
}
impl GraphEdge {
    /// A connection from the output port `from` to the input port `to`.
    pub fn new(id: GraphEdgeId, from: GraphPortId, to: GraphPortId) -> Self {
        Self { id, from, to }
    }
}
impl GraphRules {
    /// The default rules: directed cycles are refused.
    pub fn new() -> Self {
        Self::default()
    }
    /// Permit directed cycles, including self-connections.
    pub fn allow_cycles(mut self, allow_cycles: bool) -> Self {
        self.allow_cycles = allow_cycles;
        self
    }
}
impl GraphDocument {
    /// A revision-zero document under the default rules. The graph
    /// constructor validates its contents.
    pub fn new(nodes: Vec<GraphNode>, ports: Vec<GraphPort>, edges: Vec<GraphEdge>) -> Self {
        Self {
            revision: 0,
            rules: GraphRules::default(),
            nodes,
            ports,
            edges,
        }
    }
    /// Replace the connection rules.
    pub fn rules(mut self, rules: GraphRules) -> Self {
        self.rules = rules;
        self
    }
    /// Start from a stored revision instead of zero.
    pub fn revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }
}
impl crate::canvas_editor::RevisionedDocument for GraphDocument {
    fn revision(&self) -> u64 {
        self.revision
    }
    fn set_revision(&mut self, v: u64) {
        self.revision = v;
    }
}
/// A shown edit/validation error; callers pass the catalog's message.
pub(super) fn error(kind: crate::PropertyErrorKind, message: impl Into<String>) -> PropertyError {
    PropertyError::new(kind, message)
}
/// Validate IDs, finite coordinates, endpoints, exact types, capacities and cycles.
/// Bounded to 1,024 nodes, 4,096 ports, 8,192 edges and 4 KiB labels.
pub fn validate_graph(d: &GraphDocument) -> Result<(), PropertyError> {
    if d.nodes.len() > 1024 || d.ports.len() > 4096 || d.edges.len() > 8192 {
        return Err(error(
            PropertyErrorKind::Limit,
            crate::bundled_i18n::tr!("graph-error-size-limit"),
        ));
    }
    let mut ids = HashSet::new();
    for id in d
        .nodes
        .iter()
        .map(|n| n.id.get())
        .chain(d.ports.iter().map(|p| p.id.get()))
        .chain(d.edges.iter().map(|e| e.id.get()))
    {
        if id == 0 || !ids.insert(id) {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("graph-error-ids-unique"),
            ));
        }
    }
    let nodes: HashMap<_, _> = d.nodes.iter().map(|n| (n.id, n)).collect();
    for n in &d.nodes {
        if !n.x.is_finite()
            || !n.y.is_finite()
            || n.x.abs() > 1_000_000.
            || n.y.abs() > 1_000_000.
            || n.label.len() > 4096
        {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("graph-error-invalid-node"),
            ));
        }
    }
    let ports: HashMap<_, _> = d.ports.iter().map(|p| (p.id, p)).collect();
    for p in &d.ports {
        if !nodes.contains_key(&p.node)
            || p.label.len() > 4096
            || p.type_key.is_empty()
            || p.type_key.len() > 128
        {
            return Err(error(
                PropertyErrorKind::Invalid,
                crate::bundled_i18n::tr!("graph-error-invalid-port"),
            ));
        }
    }
    let mut pairs = HashSet::new();
    let mut degree = HashMap::<GraphPortId, usize>::new();
    let mut incoming: HashMap<GraphNodeId, usize> = nodes.keys().map(|id| (*id, 0)).collect();
    let mut adjacent = HashMap::<GraphNodeId, Vec<GraphNodeId>>::new();
    for e in &d.edges {
        let a = ports.get(&e.from).ok_or_else(|| {
            error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("graph-error-output-port-removed"),
            )
        })?;
        let b = ports.get(&e.to).ok_or_else(|| {
            error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("graph-error-input-port-removed"),
            )
        })?;
        if a.direction != PortDirection::Output
            || b.direction != PortDirection::Input
            || a.type_key != b.type_key
        {
            return Err(error(
                PropertyErrorKind::Rule,
                crate::bundled_i18n::tr!("graph-error-type-mismatch"),
            ));
        }
        if !pairs.insert((e.from, e.to)) {
            return Err(error(
                PropertyErrorKind::Rule,
                crate::bundled_i18n::tr!("graph-error-duplicate-connection"),
            ));
        }
        *degree.entry(e.from).or_default() += 1;
        *degree.entry(e.to).or_default() += 1;
        // Every port's node was admitted above, so its counter exists.
        if let Some(count) = incoming.get_mut(&b.node) {
            *count += 1;
        }
        adjacent.entry(a.node).or_default().push(b.node);
    }
    for p in &d.ports {
        if p.capacity
            .is_some_and(|cap| degree.get(&p.id).copied().unwrap_or(0) > cap)
        {
            return Err(error(
                PropertyErrorKind::Rule,
                crate::bundled_i18n::tr!("graph-error-port-capacity"),
            ));
        }
    }
    if !d.rules.allow_cycles {
        let mut ready: VecDeque<_> = incoming
            .iter()
            .filter(|(_, n)| **n == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut visited = 0;
        while let Some(id) = ready.pop_front() {
            visited += 1;
            for next in adjacent.get(&id).into_iter().flatten() {
                let Some(n) = incoming.get_mut(next) else {
                    continue;
                };
                *n -= 1;
                if *n == 0 {
                    ready.push_back(*next);
                }
            }
        }
        if visited != nodes.len() {
            return Err(error(
                PropertyErrorKind::Rule,
                crate::bundled_i18n::tr!("graph-error-cycle"),
            ));
        }
    }
    Ok(())
}
fn editable(d: &GraphDocument, id: GraphNodeId) -> Result<(), PropertyError> {
    let n = d.nodes.iter().find(|n| n.id == id).ok_or_else(|| {
        error(
            PropertyErrorKind::Missing,
            crate::bundled_i18n::tr!("graph-error-node-removed"),
        )
    })?;
    if n.locked {
        Err(error(
            PropertyErrorKind::Locked,
            crate::bundled_i18n::tr!("graph-error-node-locked"),
        ))
    } else {
        Ok(())
    }
}
fn editable_edge(d: &GraphDocument, e: &GraphEdge) -> Result<(), PropertyError> {
    for id in [e.from, e.to] {
        let p = d.ports.iter().find(|p| p.id == id).ok_or_else(|| {
            error(
                PropertyErrorKind::Missing,
                crate::bundled_i18n::tr!("graph-error-port-removed"),
            )
        })?;
        editable(d, p.node)?;
    }
    Ok(())
}
/// Typed commands shared by pointer, keyboard, inspector and host integrations.
///
/// Each is applied to a [`GraphDocument`](crate::GraphDocument) as one change or refused whole.
#[derive(Clone, Debug, PartialEq)]
pub enum GraphEdit {
    /// Add a host-created node; add ports separately or use Paste for a batch.
    AddNode(GraphNode),
    /// Add a typed endpoint on an unlocked node.
    AddPort(GraphPort),
    /// Move one unlocked node.
    MoveNode {
        /// Node ID.
        id: GraphNodeId,
        /// New horizontal position.
        x: f32,
        /// New vertical position.
        y: f32,
    },
    /// Rename an unlocked node.
    RenameNode {
        /// Node ID.
        id: GraphNodeId,
        /// New label.
        label: String,
    },
    /// Connect typed endpoints with a fresh host-owned edge ID.
    Connect(GraphEdge),
    /// Remove an edge whose nodes are editable.
    Disconnect(GraphEdgeId),
    /// Remove a node, its ports and all incident edges atomically.
    RemoveNode(GraphNodeId),
    /// Remove a port and its incident edges atomically.
    RemovePort(GraphPortId),
    /// Paste a validated fragment with newly allocated IDs and a position offset.
    Paste {
        /// Portable fragment.
        fragment: GraphFragment,
        /// Horizontal offset.
        dx: f32,
        /// Vertical offset.
        dy: f32,
    },
}
impl GraphEdit {
    /// Apply to a candidate snapshot. DocumentSession validates and publishes once.
    pub fn apply(&self, d: &mut GraphDocument) -> Result<(), PropertyError> {
        self.apply_after(d, 0)
    }
    pub(super) fn apply_after(
        &self,
        d: &mut GraphDocument,
        last_id: u64,
    ) -> Result<(), PropertyError> {
        match self {
            Self::AddNode(n) => d.nodes.push(n.clone()),
            Self::AddPort(p) => {
                editable(d, p.node)?;
                d.ports.push(p.clone());
            }
            Self::MoveNode { id, x, y } => {
                editable(d, *id)?;
                let n = d.nodes.iter_mut().find(|n| n.id == *id).unwrap();
                n.x = *x;
                n.y = *y;
            }
            Self::RenameNode { id, label } => {
                editable(d, *id)?;
                d.nodes.iter_mut().find(|n| n.id == *id).unwrap().label = label.clone();
            }
            Self::Connect(e) => {
                editable_edge(d, e)?;
                d.edges.push(e.clone());
            }
            Self::Disconnect(id) => {
                let e = d.edges.iter().find(|e| e.id == *id).ok_or_else(|| {
                    error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("graph-error-edge-removed"),
                    )
                })?;
                editable_edge(d, e)?;
                d.edges.retain(|e| e.id != *id);
            }
            Self::RemoveNode(id) => {
                editable(d, *id)?;
                let ports: HashSet<_> = d
                    .ports
                    .iter()
                    .filter(|p| p.node == *id)
                    .map(|p| p.id)
                    .collect();
                for e in &d.edges {
                    if ports.contains(&e.from) || ports.contains(&e.to) {
                        editable_edge(d, e)?;
                    }
                }
                d.edges
                    .retain(|e| !ports.contains(&e.from) && !ports.contains(&e.to));
                d.ports.retain(|p| p.node != *id);
                d.nodes.retain(|n| n.id != *id);
            }
            Self::RemovePort(id) => {
                let p = d.ports.iter().find(|p| p.id == *id).ok_or_else(|| {
                    error(
                        PropertyErrorKind::Missing,
                        crate::bundled_i18n::tr!("graph-error-port-removed"),
                    )
                })?;
                editable(d, p.node)?;
                for e in &d.edges {
                    if e.from == *id || e.to == *id {
                        editable_edge(d, e)?;
                    }
                }
                d.edges.retain(|e| e.from != *id && e.to != *id);
                d.ports.retain(|p| p.id != *id);
            }
            Self::Paste { fragment, dx, dy } => {
                fragment.validate()?;
                if !dx.is_finite() || !dy.is_finite() {
                    return Err(error(
                        PropertyErrorKind::Invalid,
                        crate::bundled_i18n::tr!("graph-error-paste-offset"),
                    ));
                }
                let mut next = next_id_after(
                    d,
                    last_id.max(
                        fragment
                            .nodes
                            .iter()
                            .map(|n| n.id.get())
                            .chain(fragment.ports.iter().map(|p| p.id.get()))
                            .chain(fragment.edges.iter().map(|e| e.id.get()))
                            .max()
                            .unwrap_or(0),
                    ),
                )?;
                let mut map = HashMap::new();
                for id in fragment
                    .nodes
                    .iter()
                    .map(|n| n.id.get())
                    .chain(fragment.ports.iter().map(|p| p.id.get()))
                    .chain(fragment.edges.iter().map(|e| e.id.get()))
                {
                    map.insert(id, next);
                    next = next.checked_add(1).ok_or_else(|| {
                        error(
                            PropertyErrorKind::Limit,
                            crate::bundled_i18n::tr!("graph-error-ids-exhausted"),
                        )
                    })?;
                }
                d.nodes.extend(fragment.nodes.iter().map(|n| GraphNode {
                    id: GraphNodeId::new(map[&n.id.get()]),
                    x: n.x + dx,
                    y: n.y + dy,
                    ..n.clone()
                }));
                d.ports.extend(fragment.ports.iter().map(|p| GraphPort {
                    id: GraphPortId::new(map[&p.id.get()]),
                    node: GraphNodeId::new(map[&p.node.get()]),
                    ..p.clone()
                }));
                d.edges.extend(fragment.edges.iter().map(|e| GraphEdge {
                    id: GraphEdgeId::new(map[&e.id.get()]),
                    from: GraphPortId::new(map[&e.from.get()]),
                    to: GraphPortId::new(map[&e.to.get()]),
                }));
            }
        }
        validate_graph(d)
    }
}
pub(super) fn max_id(d: &GraphDocument) -> u64 {
    d.nodes
        .iter()
        .map(|n| n.id.get())
        .chain(d.ports.iter().map(|p| p.id.get()))
        .chain(d.edges.iter().map(|e| e.id.get()))
        .max()
        .unwrap_or(0)
}
pub(super) fn next_id_after(d: &GraphDocument, last_id: u64) -> Result<u64, PropertyError> {
    max_id(d).max(last_id).checked_add(1).ok_or_else(|| {
        error(
            PropertyErrorKind::Limit,
            crate::bundled_i18n::tr!("graph-error-ids-exhausted"),
        )
    })
}
/// Versioned JSON clipboard payload; pasted IDs never reuse the source identities.
///
/// Made with [`GraphFragment::from_nodes`](crate::GraphFragment::from_nodes) and pasted through a [`GraphEdit`](crate::GraphEdit).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct GraphFragment {
    /// Payload version, currently 1.
    pub version: u32,
    /// Copied nodes.
    pub nodes: Vec<GraphNode>,
    /// Ports belonging to those nodes.
    pub ports: Vec<GraphPort>,
    /// Edges entirely contained in the selection.
    pub edges: Vec<GraphEdge>,
}
impl GraphFragment {
    fn validate(&self) -> Result<(), PropertyError> {
        if self.version != 1 {
            return Err(error(
                PropertyErrorKind::Malformed,
                crate::bundled_i18n::tr!("graph-error-clipboard-version"),
            ));
        }
        validate_graph(&GraphDocument {
            revision: 0,
            rules: GraphRules { allow_cycles: true },
            nodes: self.nodes.clone(),
            ports: self.ports.clone(),
            edges: self.edges.clone(),
        })
    }
    /// Copy a set of existing node IDs and the edges between them.
    pub fn from_nodes(d: &GraphDocument, ids: &[GraphNodeId]) -> Result<Self, PropertyError> {
        validate_graph(d)?;
        let ids: HashSet<_> = ids.iter().copied().collect();
        if ids.is_empty() || ids.iter().any(|id| !d.nodes.iter().any(|n| n.id == *id)) {
            return Err(error(
                PropertyErrorKind::NoTarget,
                crate::bundled_i18n::tr!("graph-error-copy-selection"),
            ));
        }
        let nodes = d
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .cloned()
            .collect();
        let ports: Vec<_> = d
            .ports
            .iter()
            .filter(|p| ids.contains(&p.node))
            .cloned()
            .collect();
        let endpoints: HashSet<_> = ports.iter().map(|p| p.id).collect();
        Ok(Self {
            version: 1,
            nodes,
            ports,
            edges: d
                .edges
                .iter()
                .filter(|e| endpoints.contains(&e.from) && endpoints.contains(&e.to))
                .cloned()
                .collect(),
        })
    }
    /// Serialize using the existing JSON codec; reject payloads over 1 MiB.
    pub fn to_json(&self) -> Result<String, PropertyError> {
        self.validate()?;
        let s = serde_json::to_string(self)
            .map_err(|e| PropertyError::new(PropertyErrorKind::Malformed, e.to_string()))?;
        if s.len() > 1_048_576 {
            Err(error(
                PropertyErrorKind::Malformed,
                crate::bundled_i18n::tr!("graph-error-clipboard-size"),
            ))
        } else {
            Ok(s)
        }
    }
    /// Parse a bounded versioned payload, then validate all references and IDs.
    pub fn from_json(s: &str) -> Result<Self, PropertyError> {
        if s.len() > 1_048_576 {
            return Err(error(
                PropertyErrorKind::Malformed,
                crate::bundled_i18n::tr!("graph-error-clipboard-size"),
            ));
        }
        let f: Self = serde_json::from_str(s)
            .map_err(|e| PropertyError::new(PropertyErrorKind::Malformed, e.to_string()))?;
        f.validate()?;
        Ok(f)
    }
}
