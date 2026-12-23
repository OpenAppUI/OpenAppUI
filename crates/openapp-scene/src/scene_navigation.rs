//! Logical graph focus remains inside the canvas; no arena children are mounted.
use super::*;
use crate::{SceneNodeId, SceneNodeSemantics};
use openapp_a11y::{ax_readout, AccessibilityNode, AxItem, AxItemCollection, AxRole, AxState};
use openapp_geo::space::{Committed, Local};
use openapp_platform::{Key, Modifiers};
use openapp_widget::{AxActionTable, AxActionTarget, WidgetHandle};

/// The pan step of an arrow key, in screen pixels.
const KEY_PAN_STEP: f32 = 40.0;
/// The pan step of Shift+arrow, in screen pixels.
const KEY_PAN_STEP_LARGE: f32 = 200.0;
/// The zoom factor of one zoom-in key (a zoom-out key divides by it).
const KEY_ZOOM_FACTOR: f32 = 1.25;
/// The padding, in logical pixels, of the keyboard's fit-content commands.
const KEY_FIT_PADDING: f32 = 16.0;

impl<N: SceneNode> SceneView<N> {
    fn semantic_nodes(&self) -> Vec<(Rc<N>, SceneNodeSemantics)> {
        self.nodes
            .borrow()
            .iter()
            .filter_map(|node| {
                node.scene_semantics()
                    .map(|semantics| (node.clone(), semantics))
            })
            .collect()
    }

    // Track semantic-only edits even when the node's paint is culled. The
    // host's ordinary paint-dirty -> AX-dirty path republishes those changes.
    pub(super) fn track_semantics(&self) {
        // Avoid an intermediate Vec and Rc clones just to register reads.
        // scene_semantics returns owned payloads, so semantic nodes may still
        // allocate their strings/connections here. This cost is per node even
        // when culled; large semantic graphs need separate performance work.
        for node in self.nodes.borrow().iter() {
            let _ = node.scene_semantics();
        }
    }

    pub(super) fn validate_semantic_ids(nodes: &[Rc<N>]) {
        let mut ids = std::collections::HashSet::new();
        for node in nodes {
            if let Some(semantics) = node.scene_semantics() {
                assert!(
                    ids.insert(semantics.id),
                    "duplicate SceneNodeId: {:?}",
                    semantics.id
                );
            }
        }
    }

    pub(super) fn reconcile_active_node(&self) {
        let nodes = self.semantic_nodes();
        if let Some(id) = self.active_node.get() {
            if !nodes.iter().any(|(_, s)| s.id == id) {
                // Deletion has a deterministic fallback independent of z-order.
                self.active_node.set(
                    nodes
                        .iter()
                        .find(|(node, _)| self.node_view_rect(node).is_some())
                        .map(|(_, s)| s.id),
                );
            }
        }
    }

    /// The logical keyboard position, independent of model selection. Survives
    /// node replacement/reorder by ID; deletion falls back to the first semantic
    /// object. Losing window focus preserves this position without a focus ring.
    pub fn focused_node(&self) -> Option<SceneNodeId> {
        self.active_node.get()
    }

    /// Set the logical keyboard position and reveal it if laid out. Does not
    /// steal GUI focus from an inspector. Returns false for missing or singular
    /// objects. Before layout, focus is retained and revealed on focus entry.
    pub fn focus_node(&self, id: SceneNodeId) -> bool {
        let Some((node, _)) = self.semantic_nodes().into_iter().find(|(_, s)| s.id == id) else {
            return false;
        };
        if self.node_view_rect(&node).is_none() {
            return false;
        }
        self.active_node.set(Some(id));
        self.reveal_node(id);
        self.request_self_repaint();
        true
    }

    fn node_view_rect(&self, node: &N) -> Option<Rect<Local>> {
        self.node_view_bounds(node.scene_bounds(), node.scene_transform())
    }

    /// Reveal transformed bounds using the shared viewport reveal rule: fitting
    /// objects move minimally; oversized objects stay put while intersecting the
    /// view, otherwise their leading edge is aligned. The scene is unbounded,
    /// so no finite scroll-content clamp is applied.
    /// Returns false before layout, for an empty viewport, or an invalid object.
    /// Reveal does not activate, select, or move logical/GUI focus.
    pub fn reveal_node(&self, id: SceneNodeId) -> bool {
        let Some((node, _)) = self.semantic_nodes().into_iter().find(|(_, s)| s.id == id) else {
            return false;
        };
        let Some(rect) = self.node_view_rect(&node) else {
            return false;
        };
        self.reveal_view_rect(rect).is_some()
    }

    // Both logical objects and native descendants enter this one local-space
    // reveal path. Keep empty-allocation handling and pan publication identical.
    pub(super) fn reveal_view_rect(&self, rect: Rect<Local>) -> Option<Rect<Local>> {
        let bounds = self.control.geometry.peek()?;
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return None;
        }
        // The same rule as ScrollController::ensure_visible and editor reveal.
        // Its return is a content offset; scene pan has the opposite sign.
        let dx = -openapp_widget::viewport_reveal_offset(
            0.0,
            bounds.size.width,
            rect.origin.x,
            rect.size.width,
        );
        let dy = -openapp_widget::viewport_reveal_offset(
            0.0,
            bounds.size.height,
            rect.origin.y,
            rect.size.height,
        );
        if dx != 0.0 || dy != 0.0 {
            self.pan_by(dx, dy);
        }
        Some(Rect::new(
            rect.origin.x + dx,
            rect.origin.y + dy,
            rect.size.width,
            rect.size.height,
        ))
    }

    pub(super) fn request_host_focus(&self, ctx: &mut EventCtx<'_>) {
        if let Some(id) = ctx.widget_id().or(self.mounted_id.get()) {
            ctx.request_focus(WidgetHandle::<dyn Widget>::from_id(id));
        }
    }

    fn activate_node(&self, id: SceneNodeId, ctx: &mut EventCtx<'_>) {
        if !self.focus_node(id) {
            return;
        }
        self.request_host_focus(ctx);
        let node = self.semantic_nodes().into_iter().find(|(_, s)| s.id == id);
        if let Some((node, _)) = node {
            node.activate_scene(ctx);
        }
        self.request_self_repaint();
    }

    pub(super) fn handle_navigation(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> Option<EventResult> {
        match event {
            UiEvent::FocusGained => {
                let id = self.active_node.get().or_else(|| {
                    self.semantic_nodes()
                        .iter()
                        .find(|(node, _)| self.node_view_rect(node).is_some())
                        .map(|(_, s)| s.id)
                });
                if let Some(id) = id {
                    self.active_node.set(Some(id));
                    if ctx.focus_reveal_allowed() {
                        self.reveal_node(id);
                    }
                }
                self.request_self_repaint();
                None
            }
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
            } if !modifiers.ctrl
                && !modifiers.cmd
                && !modifiers.alt
                && !modifiers.accelerator
                && !modifiers.shift =>
            {
                let ids: Vec<_> = self
                    .semantic_nodes()
                    .into_iter()
                    .filter(|(node, _)| self.node_view_rect(node).is_some())
                    .map(|(_, s)| s.id)
                    .collect();
                if ids.is_empty() {
                    return None;
                }
                let current = self
                    .active_node
                    .get()
                    .and_then(|id| ids.iter().position(|n| *n == id));
                let index = match key {
                    Key::ArrowRight | Key::ArrowDown => {
                        current.map_or(0, |i| (i + 1).min(ids.len() - 1))
                    }
                    Key::ArrowLeft | Key::ArrowUp => current.map_or(0, |i| i.saturating_sub(1)),
                    Key::Home => 0,
                    Key::End => ids.len() - 1,
                    Key::Enter | Key::Space => {
                        if !*repeat {
                            self.activate_node(ids[current.unwrap_or(0)], ctx);
                        }
                        return Some(EventResult::Handled);
                    }
                    _ => return None, // In particular, Tab/Shift-Tab leave the host.
                };
                self.focus_node(ids[index]);
                Some(EventResult::Handled)
            }
            _ => None,
        }
    }

    /// The view keys (see the type's "Keyboard and accessibility" section):
    /// one scheme, whose [`SceneView::viewing_keys`] set adds keys to the
    /// always-on canvas set and never changes what a canvas key does. Without
    /// the viewing keys, keys a navigable object takes (plain arrows, Home,
    /// End, Enter, Space) never reach here; with them, this runs first.
    pub(super) fn handle_view_key(&self, key: &Key, modifiers: Modifiers) -> EventResult {
        let h = self.view_handle();
        let centre = self.view_centre();
        let plain = !modifiers.ctrl && !modifiers.cmd && !modifiers.alt && !modifiers.accelerator;
        let unit = |device: bool| {
            if device {
                ScenePixelUnit::Device
            } else {
                ScenePixelUnit::Logical
            }
        };
        if plain {
            let step = if modifiers.shift {
                KEY_PAN_STEP_LARGE
            } else {
                KEY_PAN_STEP
            };
            match key {
                // The content moves opposite to the key, so the view travels
                // in the key's direction.
                Key::ArrowLeft => self.pan_by(step, 0.0),
                Key::ArrowRight => self.pan_by(-step, 0.0),
                Key::ArrowUp => self.pan_by(0.0, step),
                Key::ArrowDown => self.pan_by(0.0, -step),
                Key::Character(c) => match c.as_str() {
                    "+" | "=" => self.zoom_at(centre, KEY_ZOOM_FACTOR),
                    "-" => self.zoom_at(centre, KEY_ZOOM_FACTOR.recip()),
                    "0" => {
                        h.actual_size(unit(modifiers.shift));
                    }
                    // `Shift+0` as a US keyboard types it.
                    ")" if modifiers.shift => {
                        h.actual_size(ScenePixelUnit::Device);
                    }
                    _ => return EventResult::Ignored,
                },
                Key::Home if self.control.viewing_keys.get() => {
                    h.fit_content(KEY_FIT_PADDING);
                }
                _ => return EventResult::Ignored,
            }
        } else if modifiers.accelerator && self.control.viewing_keys.get() {
            match key {
                Key::Character(c) => match c.as_str() {
                    "0" => {
                        h.fit_content(KEY_FIT_PADDING);
                    }
                    "1" => {
                        h.actual_size(unit(modifiers.alt));
                    }
                    "+" | "=" => self.zoom_at(centre, KEY_ZOOM_FACTOR),
                    "-" => self.zoom_at(centre, KEY_ZOOM_FACTOR.recip()),
                    "[" => h.rotate_at(centre, -std::f32::consts::FRAC_PI_2),
                    "]" => h.rotate_at(centre, std::f32::consts::FRAC_PI_2),
                    _ => return EventResult::Ignored,
                },
                Key::Backspace => h.reset_rotation(),
                _ => return EventResult::Ignored,
            }
        } else {
            return EventResult::Ignored;
        }
        EventResult::Handled
    }

    /// The centre of the view's allotted rect, in its local space (the
    /// origin before the view is laid out).
    fn view_centre(&self) -> Point<Local> {
        self.view_handle().viewport_center()
    }

    pub(super) fn graph_accessibility(&self) -> Option<AccessibilityNode> {
        if self.semantic_nodes().is_empty() {
            // A canvas without navigable objects is still a Tab stop: it
            // announces itself and its zoom, which the keys change.
            let percent = (self.control.viewport.get().zoom().get() * 100.0).round();
            return Some(
                AccessibilityNode::new(AxRole::Group)
                    .with_name(Some(openapp_i18n::tr!("scene-canvas-name").into_owned()))
                    .with_value(Some(ax_readout(openapp_i18n::tr!(
                        "scene-canvas-zoom",
                        percent = format!("{percent}")
                    )))),
            );
        }
        Some(
            AccessibilityNode::new(AxRole::Group)
                .with_name(Some(openapp_i18n::tr!("scene-graph-name").into_owned()))
                .with_value(Some(if self.control.viewing_keys.get() {
                    openapp_i18n::tr!("scene-view-hint").into_owned()
                } else {
                    openapp_i18n::tr!("scene-graph-hint").into_owned()
                })),
        )
    }

    pub(super) fn graph_accessibility_items(&self) -> Option<AxItemCollection> {
        let nodes = self.semantic_nodes();
        if nodes.is_empty() {
            return None;
        }
        let items = nodes
            .iter()
            .enumerate()
            .map(|(position, (node, s))| {
                let mut details = vec![s.description.clone()];
                let outgoing: Vec<_> = s
                    .connections
                    .iter()
                    .filter_map(|id| {
                        nodes
                            .iter()
                            .find(|(_, other)| other.id == *id)
                            .map(|(_, other)| other.name.as_str())
                    })
                    .collect();
                let incoming: Vec<_> = nodes
                    .iter()
                    .filter(|(_, other)| other.connections.contains(&s.id))
                    .map(|(_, other)| other.name.as_str())
                    .collect();
                if !incoming.is_empty() {
                    details.push(ax_readout(openapp_i18n::tr!(
                        "scene-connected-from",
                        nodes = incoming.join(", ")
                    )));
                }
                if !outgoing.is_empty() {
                    details.push(ax_readout(openapp_i18n::tr!(
                        "scene-connected-to",
                        nodes = outgoing.join(", ")
                    )));
                }
                let mut state = AxState::default();
                state.selected = s.selected;
                // No view rect (a transform that cannot be inverted, bounds
                // that are not finite): the object refuses focus, activation
                // and reveal, and the arrow keys skip it. That is what
                // "disabled" tells an assistive technology.
                state.disabled = self.node_view_rect(node).is_none();
                let ax = AccessibilityNode::new(AxRole::ListItem)
                    .with_name(Some(s.name.clone()))
                    .with_value(Some(
                        details
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" "),
                    ))
                    .with_state(state);
                let rect = self
                    .node_view_rect(node)
                    .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]);
                AxItem::new(s.id.0, position, ax).with_rect(rect)
            })
            .collect();
        // Publish offscreen objects too: native IDs are independent of paint culling.
        Some(
            AxItemCollection::new(nodes.len(), items).with_focus(
                self.active_node
                    .get()
                    .filter(|id| {
                        nodes
                            .iter()
                            .any(|(node, s)| s.id == *id && self.node_view_rect(node).is_some())
                    })
                    .map(|id| id.0),
            ),
        )
    }

    pub(super) fn graph_accessibility_actions(&self, target: AxActionTarget) -> AxActionTable<'_> {
        let AxActionTarget::Item(key) = target else {
            return AxActionTable::default();
        };
        let id = SceneNodeId(key);
        if !self.semantic_nodes().iter().any(|(_, s)| s.id == id) {
            return AxActionTable::default();
        }
        AxActionTable::default()
            .focus(move |ctx| {
                if self.focus_node(id) {
                    self.request_host_focus(ctx);
                }
            })
            .click(move |ctx| self.activate_node(id, ctx))
            .reveal(move |_| {
                self.reveal_node(id);
            })
    }

    pub(super) fn paint_active_ring(&self, ctx: &mut PaintCtx<'_>) {
        if !openapp_widget::PseudoStateRead::read(ctx).focus_ring()
            || ctx.target == openapp_widget::PaintTarget::Print
            || !self.control.geometry.is_bound()
        {
            return;
        }
        let Some(id) = self.active_node.get() else {
            return;
        };
        let Some((node, _)) = self.semantic_nodes().into_iter().find(|(_, s)| s.id == id) else {
            return;
        };
        let Some(rect) = self.node_view_rect(&node) else {
            return;
        };
        let bounds = self.control.geometry.require_prepared();
        let ring = openapp_style::defaults::focus_outline(ctx.app_theme()).resolve(ctx.app_theme());
        let outset = ring.offset + ring.width * 0.5;
        let rect = Rect::new(
            rect.origin.x - outset,
            rect.origin.y - outset,
            rect.size.width + outset * 2.0,
            rect.size.height + outset * 2.0,
        );
        ctx.with_local_ctx(&self.control.geometry, |local| {
            local
                .painter
                .clip_rect(Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height));
            local.painter.stroke_rect(
                rect,
                &openapp_paint::Paint::Solid(ring.color),
                &openapp_paint::Stroke::default().with_width(ring.width),
            );
        });
    }
}
