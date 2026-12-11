//! Opt-in semantics for keyboard and assistive-technology navigation.

/// Stable object identity within one scene. Never use a vector position for a
/// mutable graph, and never reuse an ID for a different object while mounted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneNodeId(pub u64);
openapp_geo::reflexive_eq!(SceneNodeId);

/// Semantic content of an interactive graph object. Decorations return `None`
/// from `SceneNode::scene_semantics` and are skipped by keyboard and AT walks.
/// IDs must be unique and immutable. Node order defines keyboard reading order,
/// independently of paint z-order. Connections describe outgoing edges.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SceneNodeSemantics {
    /// Stable model key.
    pub id: SceneNodeId,
    /// Human-readable object name.
    pub name: String,
    /// Additional explanation, including port labels if useful.
    pub description: String,
    /// Destination object IDs, in announcement order.
    pub connections: Vec<SceneNodeId>,
    /// Model selection, independent of keyboard focus.
    pub selected: bool,
}
impl SceneNodeSemantics {
    /// Name a graph object with a stable ID.
    pub fn new(id: SceneNodeId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            description: String::new(),
            connections: Vec::new(),
            selected: false,
        }
    }
    /// Supply a screen-reader explanation.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
    /// Supply outgoing connections. Missing destinations are omitted from speech.
    pub fn connections(mut self, connections: Vec<SceneNodeId>) -> Self {
        self.connections = connections;
        self
    }
    /// Publish the model's selection independently of logical focus.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}
