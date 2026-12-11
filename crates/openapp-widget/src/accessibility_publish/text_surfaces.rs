//! One allocator and topology contract for full and incremental text publication.
use super::*;
use crate::AxActionTarget;
use openapp_a11y::{AxRole, AxTextSurfaceTarget, AxTextSurfaces};

/// Complete identity carried by every editable text run in one window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AxTextOwner {
    /// The widget's existing primary text stream.
    Primary(WidgetId),
    /// One original keyed source, independent of physical occurrences.
    Surface {
        /// The native widget which publishes this source.
        widget: WidgetId,
        /// The producer's stable source key within that widget.
        key: u64,
    },
}
impl AxTextOwner {
    pub(crate) fn widget(self) -> WidgetId {
        match self {
            Self::Primary(id) | Self::Surface { widget: id, .. } => id,
        }
    }
    pub(crate) fn target(self, mode: Publication) -> AxActionTarget {
        match self {
            Self::Primary(_) if mode == Publication::Legacy => AxActionTarget::Node,
            Self::Primary(_) => AxActionTarget::PrimaryText,
            Self::Surface { key, .. } => AxActionTarget::TextSurface(key),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Publication {
    Legacy,
    Compound,
    Rejected,
}
#[derive(Clone, Copy, Debug)]
struct Published {
    mode: Publication,
    focus: Option<AxTextSurfaceTarget>,
}
/// Display-byte packing accepted by the actual full/incremental publisher.
/// No geometry, model address, source version or independent identity owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PublishedText {
    pub(crate) text: String,
    pub(crate) runs: Vec<(Vec<u8>, bool)>,
    pub(crate) activations: Vec<Option<u64>>,
}
impl PublishedText {
    pub(crate) fn of(content: &AxTextContent) -> Self {
        Self {
            activations: content.runs.iter().map(|r| r.activation).collect(),
            text: content.runs.iter().map(|run| run.text.as_str()).collect(),
            runs: content
                .runs
                .iter()
                .map(|run| (run.character_lengths.clone(), run.text.ends_with('\n')))
                .collect(),
        }
    }
}
#[derive(Default, Debug)]
pub(crate) struct TextSurfaceState {
    parents: HashMap<AxTextOwner, accesskit::NodeId>,
    runs: HashMap<(WidgetId, u64), Vec<accesskit::NodeId>>,
    headings: HashMap<(WidgetId, u64), HashMap<u64, accesskit::NodeId>>,
    published: HashMap<WidgetId, Published>,
    text: HashMap<AxTextOwner, PublishedText>,
}
pub(crate) struct TextSurfaceAllocator<'a> {
    pub state: &'a mut TextSurfaceState,
    pub(crate) published_nodes: &'a mut HashMap<WidgetId, accesskit::NodeId>,
    pub parent_of: &'a mut HashMap<WidgetId, WidgetId>,
}

pub(crate) fn valid(descriptor: &AxTextSurfaces) -> bool {
    let mut keys = HashSet::new();
    descriptor.container.role == AxRole::Group
        && descriptor.container.value.is_none()
        && !descriptor.additional.is_empty()
        && descriptor.additional.iter().all(|source| {
            let rect_valid = source.rect.is_none_or(|rect| {
                rect.iter().all(|x| x.is_finite()) && rect[2] >= 0.0 && rect[3] >= 0.0
            });
            keys.insert(source.key)
                && rect_valid
                && headings::validated(&source.headings, source.content.runs.len()).is_some()
        })
}
pub(crate) fn classification(descriptor: Option<&AxTextSurfaces>) -> Publication {
    match descriptor {
        None => Publication::Legacy,
        Some(d) if valid(d) => Publication::Compound,
        Some(_) => Publication::Rejected,
    }
}
impl TextSurfaceState {
    pub(crate) fn primary_parent(&self, widget: WidgetId) -> Option<accesskit::NodeId> {
        self.parents.get(&AxTextOwner::Primary(widget)).copied()
    }

    fn parent(&mut self, owner: AxTextOwner, next: &mut u64) -> accesskit::NodeId {
        *self.parents.entry(owner).or_insert_with(|| {
            let id = accesskit::NodeId(*next);
            *next += 1;
            id
        })
    }
    pub(crate) fn published_text(&self, owner: AxTextOwner) -> Option<&PublishedText> {
        self.text.get(&owner)
    }
    pub(crate) fn mode(&self, widget: WidgetId) -> Publication {
        self.published
            .get(&widget)
            .map_or(Publication::Legacy, |p| p.mode)
    }
    /// A target must still be present in this window's last accepted topology.
    pub(crate) fn owner_for_node(&self, id: accesskit::NodeId) -> Option<AxTextOwner> {
        self.parents
            .iter()
            .find_map(|(owner, node)| (*node == id).then_some(*owner))
    }
    pub(crate) fn accepts(&self, owner: AxTextOwner, target: AxActionTarget) -> bool {
        let widget = owner.widget();
        match owner {
            AxTextOwner::Primary(_) => target == owner.target(self.mode(widget)),
            AxTextOwner::Surface { .. } => {
                self.mode(widget) == Publication::Compound
                    && self.parents.contains_key(&owner)
                    && target == owner.target(Publication::Compound)
            }
        }
    }
    pub(crate) fn focus(&self, widget: WidgetId) -> accesskit::NodeId {
        let root = WindowAxState::node_id_for(widget);
        let Some(published) = self.published.get(&widget) else {
            return root;
        };
        match (published.mode, published.focus) {
            (Publication::Legacy, _) => root,
            (Publication::Compound, Some(AxTextSurfaceTarget::Primary)) => self
                .parents
                .get(&AxTextOwner::Primary(widget))
                .copied()
                .unwrap_or(root),
            (Publication::Compound, Some(AxTextSurfaceTarget::Source(key))) => self
                .parents
                .get(&AxTextOwner::Surface { widget, key })
                .copied()
                .unwrap_or(root),
            (Publication::Compound, None) => root,
            (Publication::Rejected, Some(AxTextSurfaceTarget::Primary)) => root,
            (Publication::Rejected, _) => AX_WINDOW_ROOT_NODE_ID,
        }
    }
    fn retire_except(
        &mut self,
        widget: WidgetId,
        keep: &HashSet<AxTextOwner>,
        owner: &mut HashMap<accesskit::NodeId, (AxTextOwner, usize)>,
        mut versions: RunVersionGate<'_>,
        dropped: &mut Vec<accesskit::NodeId>,
    ) {
        self.text
            .retain(|source, _| source.widget() != widget || keep.contains(source));
        self.parents.retain(|source, id| {
            if source.widget() != widget || keep.contains(source) {
                true
            } else {
                dropped.push(*id);
                false
            }
        });
        let retired: Vec<_> = self
            .runs
            .keys()
            .copied()
            .filter(|&(id, key)| {
                id == widget && !keep.contains(&AxTextOwner::Surface { widget: id, key })
            })
            .collect();
        for key in retired {
            if let Some(ids) = self.runs.remove(&key) {
                for id in ids {
                    owner.remove(&id);
                    if let Some(v) = versions.as_deref_mut() {
                        v.remove(&id);
                    }
                    dropped.push(id);
                }
            }
            if let Some(ids) = self.headings.remove(&key) {
                dropped.extend(ids.into_values());
            }
        }
    }
    pub(crate) fn shed(
        &mut self,
        widget: WidgetId,
        owner: &mut HashMap<accesskit::NodeId, (AxTextOwner, usize)>,
        versions: RunVersionGate<'_>,
        dropped: &mut Vec<accesskit::NodeId>,
    ) {
        self.retire_except(widget, &HashSet::new(), owner, versions, dropped);
        self.published.remove(&widget);
    }
    pub(crate) fn shed_missing(
        &mut self,
        live: &HashSet<WidgetId>,
        owner: &mut HashMap<accesskit::NodeId, (AxTextOwner, usize)>,
        mut versions: RunVersionGate<'_>,
        dropped: &mut Vec<accesskit::NodeId>,
    ) {
        let retired: Vec<_> = self
            .published
            .keys()
            .copied()
            .filter(|id| !live.contains(id))
            .collect();
        for id in retired {
            self.shed(id, owner, versions.as_deref_mut(), dropped);
        }
    }
}

/// Both publishers call this function, including malformed and recovery paths.
#[allow(clippy::too_many_arguments)]
pub(crate) fn attach<A>(
    root: &mut accesskit::Node,
    primary: &AccessibilityNode,
    content: Option<AxTextContent>,
    heading_data: &[openapp_a11y::AxTextHeading],
    descriptor: Option<AxTextSurfaces>,
    widget: WidgetId,
    bounds: Option<accesskit::Rect>,
    scale: f64,
    alloc: &mut TextRunAllocator<'_>,
    primary_headings: &mut HeadingNodeMaps,
    state: &mut TextSurfaceState,
    dropped: &mut Vec<accesskit::NodeId>,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    mut versions: RunVersionGate<'_>,
    actions: &mut A,
) where
    A: FnMut(WidgetId, AxActionTarget, &AccessibilityNode) -> crate::AxActionDeclarations,
{
    let mode = classification(descriptor.as_ref());
    let mut primary = primary.clone();
    if mode == Publication::Compound {
        primary.state.disabled |= descriptor
            .as_ref()
            .expect("validated descriptor")
            .container
            .state
            .disabled;
    }
    let primary = &primary;
    let focus = descriptor.as_ref().and_then(|d| d.focus);
    let mut keep = HashSet::new();
    if mode == Publication::Compound {
        keep.insert(AxTextOwner::Primary(widget));
        keep.extend(
            descriptor
                .as_ref()
                .expect("validated descriptor")
                .additional
                .iter()
                .map(|s| AxTextOwner::Surface { widget, key: s.key }),
        );
    }
    state.retire_except(widget, &keep, alloc.owner, versions.as_deref_mut(), dropped);
    state.published.insert(widget, Published { mode, focus });
    let mut primary_node = ax_node_to_accesskit_a11y(primary);
    if let Some(bounds) = bounds {
        primary_node.set_bounds(bounds);
    }
    actions(widget, AxTextOwner::Primary(widget).target(mode), primary).apply_to(&mut primary_node);
    if let Some(content) = content {
        state
            .text
            .insert(AxTextOwner::Primary(widget), PublishedText::of(&content));
        let ids = alloc.map.entry(widget).or_default();
        let headings = primary_headings.entry(widget).or_default();
        attach_text_runs(
            &mut primary_node,
            &content,
            AxTextOwner::Primary(widget),
            bounds,
            scale,
            ids,
            alloc.next,
            alloc.owner,
            dropped,
            nodes,
            versions.as_deref_mut(),
            heading_data,
            headings,
            &mut |key| actions(widget, AxActionTarget::InlineText(key), primary),
        );
    } else {
        state.text.remove(&AxTextOwner::Primary(widget));
        headings::shed_widget(widget, primary_headings, dropped);
        if let Some(ids) = alloc.map.remove(&widget) {
            for id in ids {
                alloc.owner.remove(&id);
                if let Some(v) = versions.as_deref_mut() {
                    v.remove(&id);
                }
                dropped.push(id);
            }
        }
    }
    if mode != Publication::Compound {
        *root = primary_node;
        return;
    }
    let descriptor = descriptor.expect("validated descriptor");
    *root = ax_node_to_accesskit_a11y(&descriptor.container);
    if let Some(bounds) = bounds {
        root.set_bounds(bounds);
    }
    actions(widget, AxActionTarget::Node, &descriptor.container)
        .without_text_selection()
        .apply_to(root);
    let primary_id = state.parent(AxTextOwner::Primary(widget), alloc.next);
    root.push_child(primary_id);
    nodes.push((primary_id, primary_node));
    for surface in descriptor.additional {
        let source = AxTextOwner::Surface {
            widget,
            key: surface.key,
        };
        let id = state.parent(source, alloc.next);
        let mut semantic = surface.node;
        semantic.state.disabled |= primary.state.disabled || descriptor.container.state.disabled;
        let mut node = ax_node_to_accesskit_a11y(&semantic);
        // Parent and run rectangles share the original widget's window origin.
        // The additional parent origin is never added to its runs a second time.
        if let Some(rect) = compose_local_rect(bounds, surface.rect, scale) {
            node.set_bounds(rect);
        }
        actions(widget, source.target(mode), &semantic).apply_to(&mut node);
        let mut content = surface.content;
        state.text.insert(source, PublishedText::of(&content));
        if surface.rect.is_none() {
            for run in &mut content.runs {
                run.bounds = None;
                run.character_positions = None;
                run.character_widths = None;
            }
        }
        let geometry = if surface.rect.is_some() { bounds } else { None };
        attach_text_runs(
            &mut node,
            &content,
            source,
            geometry,
            scale,
            state.runs.entry((widget, surface.key)).or_default(),
            alloc.next,
            alloc.owner,
            dropped,
            nodes,
            versions.as_deref_mut(),
            &surface.headings,
            state.headings.entry((widget, surface.key)).or_default(),
            &mut |key| actions(widget, AxActionTarget::InlineText(key), &semantic),
        );
        root.push_child(id);
        nodes.push((id, node));
    }
}

/// Read the same requested canonical source before and after IME settlement.
/// No active-editor inference or root-byte interpretation is allowed here.
pub(crate) fn live_source(
    widget: &dyn crate::Widget,
    owner: AxTextOwner,
    mode: Publication,
) -> Option<(AccessibilityNode, AxTextContent)> {
    let snapshot = widget.accessibility_snapshot();
    let aggregate = snapshot.is_some();
    let (mut primary, descriptor, text) = match snapshot {
        Some(snapshot) => (snapshot.node?, snapshot.surfaces, snapshot.text),
        None => (
            widget.accessibility()?,
            widget.accessibility_text_surfaces(),
            None,
        ),
    };
    if classification(descriptor.as_ref()) != mode {
        return None;
    }
    if mode == Publication::Compound {
        primary.state.disabled |= descriptor
            .as_ref()
            .expect("validated descriptor")
            .container
            .state
            .disabled;
    }
    match owner {
        AxTextOwner::Primary(_) => Some((
            primary,
            if aggregate {
                text?
            } else {
                widget.accessibility_text()?
            },
        )),
        AxTextOwner::Surface { key, .. } => {
            let descriptor = descriptor?;
            let mut source = descriptor
                .additional
                .into_iter()
                .find(|source| source.key == key)?;
            source.node.state.disabled |=
                primary.state.disabled || descriptor.container.state.disabled;
            Some((source.node, source.content))
        }
    }
}
