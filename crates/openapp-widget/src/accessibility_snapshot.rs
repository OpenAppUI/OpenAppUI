//! Disposable reads of related widget accessibility hooks for one publication.
use crate::{AccessibilityNode, WidgetArena, WidgetId};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Original source ordering over existing synthetic node families. This adds
/// no identity allocator or text offsets; missing/duplicate entries are ignored.
#[derive(Clone, Copy, Debug)]
pub enum AxSourceChild {
    /// An existing primary text-run index (a heading wrapper stays intact).
    TextRun(usize),
    /// An existing synthetic item key.
    Item(u64),
    /// An existing original grid key.
    Grid(u64),
}

/// Related semantic/text outputs captured by one widget-owned read operation.
/// Geometry can be refused consistently after application callbacks while
/// logical text survives. This value owns no widget, layout cache or clock.
/// Build one from [`Default`] and set the public fields; the struct is
/// `#[non_exhaustive]`, so a later field is not a break.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct WidgetAccessibilitySnapshot {
    /// Raw widget semantics, before the runtime's declared/disabled folds.
    pub node: Option<AccessibilityNode>,
    /// Nontext original source nodes, using the shared synthetic item allocator.
    pub items: Option<openapp_a11y::AxItemCollection>,
    /// Optional source order for mixed text, grids and original semantic items.
    pub source_order: Vec<AxSourceChild>,
    /// The existing primary text stream; the normal publisher packs its runs.
    pub text: Option<openapp_a11y::AxTextContent>,
    /// Semantic headings over that exact primary stream.
    pub headings: Vec<openapp_a11y::AxTextHeading>,
    /// Existing structured grid descendants in this same capture.
    pub grids: Vec<(u64, openapp_a11y::AxGrid)>,
    /// Existing additional-source topology; source identities and packing stay
    /// owned by the common full/incremental text-surface allocator.
    pub surfaces: Option<openapp_a11y::AxTextSurfaces>,
}
/// Stack-owned publication records bridge the publisher's independent resolver
/// closures. They are dropped at the end of the actual full/incremental call;
/// no Busy guard or accepted native preparation is retained between hooks.
#[derive(Default)]
pub(crate) struct PublicationReads {
    records: RefCell<HashMap<WidgetId, Option<Rc<WidgetAccessibilitySnapshot>>>>,
}
impl PublicationReads {
    pub(crate) fn get(
        &self,
        arena: &WidgetArena,
        id: WidgetId,
    ) -> Option<Rc<WidgetAccessibilitySnapshot>> {
        if let Some(decision) = self.records.borrow().get(&id).cloned() {
            return decision;
        }
        let widget = arena.get(id)?;
        // The record borrow ended before any widget/application callback.
        let _tracking = openapp_signals::SignalRuntime::push_widget_tracking(
            id,
            openapp_signals::FieldTag::AccessibilityOnly,
        );
        let decision = widget.accessibility_snapshot().map(Rc::new);
        // None is also one publication decision: later resolver hooks must not
        // switch this same widget from legacy to an aggregate mid-publication.
        self.records.borrow_mut().insert(id, decision.clone());
        decision
    }
}

impl PublicationReads {
    pub(crate) fn order_sources(
        &self,
        nodes: &mut [(accesskit::NodeId, accesskit::Node)],
        state: &crate::accessibility_publish::WindowAxState,
    ) {
        use crate::accessibility_publish::GridNodeKey;
        use std::collections::{HashMap, HashSet};
        let locations: HashMap<_, _> = nodes
            .iter()
            .enumerate()
            .map(|(index, (id, _))| (*id, index))
            .collect();
        for (widget, record) in self.records.borrow().iter() {
            let Some(snapshot) = record else {
                continue;
            };
            if snapshot.source_order.is_empty() {
                continue;
            }
            let root = crate::accessibility_publish::WindowAxState::node_id_for(*widget);
            let primary = state
                .ax_text_surfaces
                .primary_parent(*widget)
                .unwrap_or(root);
            let Some(&parent_index) = locations.get(&primary) else {
                continue;
            };
            let mut original = nodes[parent_index].1.children().to_vec();
            let extras: HashSet<_> = snapshot
                .source_order
                .iter()
                .filter_map(|child| match child {
                    AxSourceChild::Item(key) => state.ax_item_nodes.get(&(*widget, *key)).copied(),
                    AxSourceChild::Grid(key) => state
                        .ax_grid_nodes
                        .get(&(*widget, GridNodeKey::Grid(*key)))
                        .copied(),
                    _ => None,
                })
                .collect();
            if primary != root {
                if let Some(&index) = locations.get(&root) {
                    let keep = nodes[index]
                        .1
                        .children()
                        .iter()
                        .copied()
                        .filter(|id| !extras.contains(id))
                        .collect::<Vec<_>>();
                    nodes[index].1.set_children(keep);
                }
            }
            let mut available: HashSet<_> = original.iter().copied().collect();
            for id in &extras {
                if available.insert(*id) {
                    original.push(*id);
                }
            }
            let mut text_parent = HashMap::new();
            for child in &original {
                if let Some(&index) = locations.get(child) {
                    for run in nodes[index].1.children() {
                        text_parent.insert(*run, *child);
                    }
                }
            }
            let mut ordered = Vec::new();
            let mut seen = HashSet::new();
            for child in &snapshot.source_order {
                let id = match child {
                    AxSourceChild::Item(key) => state.ax_item_nodes.get(&(*widget, *key)).copied(),
                    AxSourceChild::Grid(key) => state
                        .ax_grid_nodes
                        .get(&(*widget, GridNodeKey::Grid(*key)))
                        .copied(),
                    AxSourceChild::TextRun(index) => state
                        .ax_text_run_nodes
                        .get(widget)
                        .and_then(|runs| runs.get(*index))
                        .and_then(|run| {
                            if available.contains(run) {
                                Some(*run)
                            } else {
                                text_parent.get(run).copied()
                            }
                        }),
                };
                if let Some(id) = id.filter(|id| available.contains(id) && seen.insert(*id)) {
                    ordered.push(id);
                }
            }
            for id in original {
                if seen.insert(id) {
                    ordered.push(id);
                }
            }
            nodes[parent_index].1.set_children(ordered);
        }
    }
}
