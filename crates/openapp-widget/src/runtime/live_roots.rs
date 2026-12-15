//! Owned, purpose-specific views of the existing window mount owners.
//! This module owns enumeration and origin policy, never mount lifetime.
use super::{Runtime, WidgetArena, WidgetId};
use crate::OverlayOrigin;
use openapp_signals::{FieldTag, SignalRuntime};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RootPurpose {
    State,
    Geometry,
    Paint,
    AxPublish,
    AxHits,
    FocusSupplement,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RootKind {
    Main,
    Modal,
    Popup,
    GridEditor,
    Presenter,
    FocusScope,
    FindBar,
    WindowChrome,
    #[cfg(any(test, feature = "__test-support"))]
    HookDialog,
}
#[derive(Clone, Copy, Debug)]
pub(super) struct LiveRoot {
    pub(super) id: WidgetId,
    pub(super) kind: RootKind,
    pub(super) origin: OverlayOrigin,
}

impl Runtime {
    /// Each call snapshots the current owners, with no borrow retained by its
    /// callers. The observed bottom-to-top order is modal, grid, popup, then
    /// ordinary presenter. Grid ties retain the owner HashMap's actual order.
    pub(super) fn live_roots(&self, purpose: RootPurpose) -> Vec<LiveRoot> {
        let _owner = SignalRuntime::push_subscription_owner(self.window_id.raw().get());
        let tag = match purpose {
            RootPurpose::Geometry => FieldTag::LayoutAffecting,
            RootPurpose::Paint => FieldTag::PaintOnly,
            RootPurpose::AxPublish | RootPurpose::AxHits => FieldTag::AccessibilityOnly,
            RootPurpose::State | RootPurpose::FocusSupplement => FieldTag::InteractionState,
        };
        // Diagnostic callbacks must not run while this function holds the arena.
        // Residency alone diagnoses a broken focus owner; pending retirement
        // and inactive presenters are normal lifecycle states, filtered below.
        let mut scopes = if purpose == RootPurpose::State {
            self.focus
                .validated_scope_roots(self.window_id, |id| self.arena.borrow().get(id).is_some())
        } else {
            Vec::new()
        };
        scopes.sort_by_key(|id| id.raw().get());
        let mut candidates = Vec::new();
        if purpose != RootPurpose::FocusSupplement {
            candidates.extend(self.root.map(|id| (id, RootKind::Main)));
            {
                let mounts = self.modal_mounts.borrow();
                candidates.extend(
                    self.overlay_stack
                        .view::<super::DialogStackEntry>()
                        .iter()
                        .map(|entry| entry.id.widget_id())
                        .filter(|id| mounts.contains_key(id))
                        .map(|id| (id, RootKind::Modal)),
                );
            }
            candidates.extend(
                self.grid_editor_mounts
                    .borrow()
                    .values()
                    .map(|mount| (mount.editor_id, RootKind::GridEditor)),
            );
            candidates.extend(
                self.overlay_stack
                    .view::<super::PopupStackEntry>()
                    .iter()
                    .map(|entry| (entry.id.widget_id(), RootKind::Popup)),
            );
        }
        candidates.extend(self.menu_bar_root.map(|id| (id, RootKind::WindowChrome)));
        candidates.extend(
            self.detached_mounts
                .iter()
                .map(|mount| (mount.root, RootKind::Presenter)),
        );
        candidates.extend(scopes.into_iter().map(|id| (id, RootKind::FocusScope)));
        // A mounted modal can itself be the connected root. Preserve its
        // concrete owner role (and owner order), or modal-only passes disappear.
        let owned: HashSet<_> = candidates
            .iter()
            .filter(|(_, kind)| !matches!(kind, RootKind::Main | RootKind::FocusScope))
            .map(|(id, _)| *id)
            .collect();
        let arena = self.arena.borrow();
        let mut seen = HashSet::new();
        let mut roots: Vec<_> = candidates
            .into_iter()
            .filter_map(|(id, kind)| {
                if kind == RootKind::Main && owned.contains(&id) {
                    return None;
                }
                if !seen.insert(id) {
                    return None;
                }
                // Keep the old declaring-origin reads attributed to the consuming
                // root after moving them out of individual paint/layout brackets.
                let _tracking = SignalRuntime::push_widget_tracking(id, tag);
                let origin = self.live_root_origin(&arena, id, kind)?;
                Some(LiveRoot { id, kind, origin })
            })
            .collect();
        if matches!(purpose, RootPurpose::AxPublish | RootPurpose::AxHits) {
            // A main-root modal keeps its concrete role but still seeds AX's
            // connected hierarchy before any independently owned root.
            if let Some(index) = roots.iter().position(|root| Some(root.id) == self.root) {
                let main = roots.remove(index);
                roots.insert(0, main);
            }
        }
        if purpose == RootPurpose::State {
            // Inheritance follows arena parents, not cascade origin or paint z.
            // Keep unrelated roots stable while producing covered ancestors first.
            let ids: HashSet<_> = roots.iter().map(|root| root.id).collect();
            roots.sort_by_key(|root| {
                let mut depth = 0;
                let mut parent = arena.parent_of(root.id);
                let mut visited = HashSet::new();
                while let Some(id) = parent {
                    if !visited.insert(id) {
                        break;
                    }
                    depth += usize::from(ids.contains(&id));
                    parent = arena.parent_of(id);
                }
                depth
            });
        }
        roots
    }

    /// The sole optional-origin fallback. An unanchored popup may outlive its
    /// declaring host; required anchors and presenter/grid owners never use it.
    fn optional_root_origin(&self, arena: &WidgetArena, origin: OverlayOrigin) -> OverlayOrigin {
        match origin {
            OverlayOrigin::Node(id) if !self.node_origin_is_live(arena, id) => {
                OverlayOrigin::Window
            }
            origin => origin,
        }
    }

    /// One classifier over the existing independent owner stores. The paint
    /// roster keeps its purpose-specific order; this identifies one ending/origin.
    pub(super) fn owned_root_kind(&self, id: WidgetId) -> Option<RootKind> {
        if self.menu_bar_root == Some(id) {
            return Some(RootKind::WindowChrome);
        }
        if self.find_bar.is_some_and(|bar| bar.widget_id() == id) {
            return Some(RootKind::FindBar);
        }
        if self
            .overlay_stack
            .view::<super::PopupStackEntry>()
            .iter()
            .any(|entry| entry.id.widget_id() == id)
        {
            return Some(RootKind::Popup);
        }
        if self.modal_mounts.borrow().contains_key(&id) {
            return Some(RootKind::Modal);
        }
        if self.host_of_grid_editor(id).is_some() {
            return Some(RootKind::GridEditor);
        }
        if self.detached_mounts.iter().any(|mount| mount.root == id) {
            return Some(RootKind::Presenter);
        }
        #[cfg(any(test, feature = "__test-support"))]
        if self.hook_dialog_mounts.borrow().contains_key(&id) {
            return Some(RootKind::HookDialog);
        }
        None
    }

    pub(super) fn host_of_grid_editor(&self, editor: WidgetId) -> Option<WidgetId> {
        self.editor_to_host.borrow().get(&editor).copied()
    }

    /// The required edge at a popup/grid root, shared by direct root eligibility
    /// and descendant liveness. Optional cascade hints never become edges here.
    pub(super) fn required_root_owner(
        &self,
        arena: &WidgetArena,
        id: WidgetId,
    ) -> Option<WidgetId> {
        match self.owned_root_kind(id)? {
            RootKind::GridEditor => return self.host_of_grid_editor(id),
            RootKind::Popup | RootKind::FindBar => {}
            _ => return None,
        }
        let declared_target = self
            .overlay_stack
            .view::<super::PopupStackEntry>()
            .iter()
            .find(|entry| entry.id.widget_id() == id)
            .map(|entry| entry.anchor_target)?;
        // The observer's stack mirror can lag a reactive anchor edit. Read the
        // current mounted Popup declaration without flushing or changing it.
        let current = arena
            .get(id)
            .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<crate::popup::Popup>())
            .map_or(
                declared_target,
                crate::popup::Popup::effective_anchor_target,
            );
        // A live replacement wins; a dead required edge stays so orphan
        // reconciliation can dismiss the popup, and clearing a source while its
        // former target is live is optional.
        current.or_else(|| declared_target.filter(|owner| arena.get(*owner).is_none()))
    }

    fn live_root_origin(
        &self,
        arena: &WidgetArena,
        id: WidgetId,
        kind: RootKind,
    ) -> Option<OverlayOrigin> {
        if !self.node_origin_is_live(arena, id) {
            return None;
        }
        match kind {
            RootKind::Main | RootKind::FocusScope | RootKind::WindowChrome => {
                Some(OverlayOrigin::Window)
            }
            RootKind::Modal => match arena.parent_of(id) {
                Some(parent) => self
                    .node_origin_is_live(arena, parent)
                    .then_some(OverlayOrigin::Node(parent)),
                None => Some(OverlayOrigin::Window),
            },
            RootKind::GridEditor => self.required_root_owner(arena, id).map(OverlayOrigin::Node),
            RootKind::Popup | RootKind::FindBar => {
                // Required ownership was already followed by the one liveness
                // walk above, including when this root was reached via a child.
                let origin = self
                    .overlay_stack
                    .view::<super::PopupStackEntry>()
                    .iter()
                    .find(|entry| entry.id.widget_id() == id)
                    .map(|entry| entry.origin)?;
                if self.find_bar.is_some_and(|bar| bar.widget_id() == id) {
                    // FindBar deliberately surfaces without a find target
                    // ("No matches"); its target is a cascade hint, not an anchor.
                    let origin = self
                        .find_target_id
                        .get()
                        .map_or(OverlayOrigin::Window, OverlayOrigin::Node);
                    return Some(self.optional_root_origin(arena, origin));
                }
                Some(self.optional_root_origin(arena, origin))
            }
            RootKind::Presenter => self
                .detached_mounts
                .iter()
                .find(|mount| mount.root == id)
                .and_then(|mount| self.detached_origin(arena, mount)),
            #[cfg(any(test, feature = "__test-support"))]
            RootKind::HookDialog => None,
        }
    }

    /// Declaring-chain lookup shares the snapshot's origin policy. The owner
    /// lookups identify one root; they do not construct another root roster.
    pub(super) fn overlay_origin_of(
        &self,
        arena: &WidgetArena,
        id: WidgetId,
    ) -> Option<OverlayOrigin> {
        let kind = self.owned_root_kind(id)?;
        if matches!(kind, RootKind::Main | RootKind::FocusScope) {
            return None;
        }
        self.live_root_origin(arena, id, kind)
    }
}
