//! The DevTools **Accessibility** workspace: the published AX tree +
//! a node inspector with live actions (Graphite Rail + Inspector).
//!
//! # What it answers
//!
//! "What did my UI publish to AccessKit, and do Press / Focus / Set-value
//! reach the widget?" — the question the harness answers in tests via
//! `HeadlessHarness::ax_hits` / `ax_press` / `ax_focus` / `ax_set_value`,
//! surfaced LIVE. The workspace is a `split_view(tree, inspector)`:
//!
//! - [`AxTreePane`] (LEFT): a reading-order outline of the inspected window's
//!   published AX tree, one [`pane_kit::tree_row`] per visible
//!   [`openapp_widget::devtools_bridge::ax_snapshot`] entry, nested by the
//!   published parent ([`openapp_platform::AxHit::parent`]): a node
//!   sits one level under the node that contains it (a synthetic collection
//!   item under its owner, a button under its group). A node with children
//!   shows a disclosure chevron and collapses / expands (a click on the
//!   chevron, Left / Right); a leaf shows none. The pane owns roving
//!   keyboard focus (Up/Down) and writes the shared selection.
//! - [`AxInspectorPane`] (RIGHT): the selected node's role / name / value /
//!   bounds / state as [`pane_kit::kv_row`]s, plus an "Actions" section with
//!   `[Focus] [Press] [Set value…]` chips (Set value opens an inline
//!   [`text_field`]; Return commits). Each action is ONE
//!   `request(AxPerform{ … })` — the inbound-AccessKit router path
//!   (`Runtime::ax_enqueue_action`), the same path VoiceOver / Voice Control
//!   takes.
//!
//! # No feedback loop
//!
//! Neither pane subscribes to an inspected-window signal. They READ the
//! bridge's published `ax_snapshot()` value (a clone) each paint and PUSH
//! bridge requests; the inspected window observes them on its next tick's
//! top-of-frame drain. The AX-snapshot demand that fills the snapshot is
//! turned ON while the Accessibility workspace is the active rail group and OFF
//! otherwise (driven by the tree pane's OWN `active_group` Signal via a
//! scope-local effect — never a subscription to inspected state; the "no cost
//! while hidden" contract).
//!
//! # Custom paint over a live-read snapshot (design note)
//!
//! The generic [`openapp_widgets::tree::Tree`] holds its model BY VALUE and
//! returns node data by reference (`node(id) -> &Self::Node`) — it is built for
//! a STABLE owned forest with lazy loading + drag-reorder, none of which fits a
//! read-only AX snapshot re-published every frame. So the tree is a custom-paint
//! leaf over the bridge's `Vec<AxHit>` (the `scroll_rows.rs` read-the-published-
//! value idiom, rendered through the `pane_kit::tree_row` helper built
//! for exactly this), NOT a `Tree<N>` instantiation.
//!
//! # One selection, keyed by the node
//!
//! The two panes share ONE `Signal<Selection<AxTarget>>` (a keyed
//! selection): the tree writes it on click / Up-Down, both panes read it. The
//! key is the node's [`AxTarget`] — the very target the inspector's actions
//! fire at — never its row: a node inserted above the selected one leaves the
//! selection on the same node, and a node the snapshot no longer has drops
//! out (the tree's vanished-key effect; the inspector then shows nothing
//! selected, never a stand-in). The writers are exactly the click, the
//! Up/Down keys and that drop.

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_model::{Selection, SelectionMode};
use openapp_platform::{
    AxGesture, AxHit, AxPublishedActions, AxTarget, Key, MouseButton, UiEvent, WindowId,
};
use openapp_signals::{EffectHandle, Signal};
use openapp_text::EditHistory;
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::Accessible as _;
use openapp_widget::{
    AccessibilityNode, AxRole, AxState, AxToggle, EventCtx, EventResult, PaintCtx, Renderable,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
    WidgetId,
};
use openapp_widgets::text_field;

use super::environment::{pane_extent, pane_offset, pane_viewport};
use crate::inner::pane_kit;

/// The rail group index of the Accessibility workspace (mirrors
/// `window_widget::GROUP_ACCESSIBILITY`; kept local so the pane does not depend
/// on the shell's private consts).
const GROUP_ACCESSIBILITY: usize = 4;

/// Header band pitch.
const HEADER_H: f32 = pane_kit::HEADER_HEIGHT;
/// Tree row pitch.
const TREE_ROW_H: f32 = pane_kit::TREE_ROW_HEIGHT;
/// Key/value row pitch (inspector).
const KV_ROW_H: f32 = pane_kit::KV_ROW_HEIGHT;
/// Section band pitch.
const SEC_H: f32 = pane_kit::SECTION_HEIGHT;
/// Left inset.
const INSET: f32 = pane_kit::INSET;

/// The lowercase role word an AT would announce (kept short for a row label).
fn role_str(role: AxRole) -> &'static str {
    // The role names itself at home (api-h2 lane E2).
    role.word()
}

/// A dot-joined summary of the set state flags (`—` when none).
fn state_str(state: &AxState) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if state.disabled {
        parts.push("disabled");
    }
    if state.focused {
        parts.push("focused");
    }
    if state.selected {
        parts.push("selected");
    }
    match state.checked {
        Some(AxToggle::On) => parts.push("checked"),
        Some(AxToggle::Off) => parts.push("unchecked"),
        Some(AxToggle::Mixed) => parts.push("mixed"),
        None => {}
    }
    match state.expanded {
        Some(true) => parts.push("expanded"),
        Some(false) => parts.push("collapsed"),
        None => {}
    }
    if parts.is_empty() {
        "—".to_string()
    } else {
        parts.join(" · ")
    }
}

/// Format bounds as `x,y  w×h` (or `—`).
fn bounds_str(bounds: Option<Rect<openapp_geo::space::Window>>) -> String {
    match bounds {
        Some(r) => format!(
            "{:.0},{:.0}  {:.0}×{:.0}",
            r.origin.x, r.origin.y, r.size.width, r.size.height
        ),
        None => "—".to_string(),
    }
}

// ─── Tree pane ────────────────────────────────────────────────────────────

/// One projected tree row (the pane's "row model") — the node, its depth,
/// its disclosure + role + label: the SAME projection the paint pass draws.
#[derive(Clone, Debug)]
pub struct AxRowData {
    /// The node the row shows (the selection's key).
    pub target: AxTarget,
    /// Indentation level: the node's depth in the published tree (`0` for a
    /// top-level node; one more than the node that contains it).
    pub level: u16,
    /// Whether the node has children in the published tree — only such a row
    /// paints a disclosure chevron.
    pub has_children: bool,
    /// Whether the row's children are shown (always `false` for a leaf).
    pub expanded: bool,
    /// The row's leading `role` word (e.g. `button`).
    pub role: String,
    /// The announced label (name), possibly empty.
    pub label: String,
}

/// One visible row of the outline: the snapshot hit it shows, at its depth,
/// with its disclosure.
#[derive(Clone, Copy, Debug)]
struct OutlineRow {
    hit: usize,
    level: u16,
    has_children: bool,
    expanded: bool,
}

/// **The published tree as an outline**: the snapshot's hits nested by
/// their published parent, in reading order (each node, then its children in
/// snapshot order), the children of a `collapsed` node left out. A hit whose
/// parent is not listed BEFORE it (a parent always precedes its children in
/// the pre-order snapshot) starts a top-level node, so the outline is a
/// forest whatever the snapshot holds.
fn outline(snapshot: &[AxHit], collapsed: &std::collections::HashSet<AxTarget>) -> Vec<OutlineRow> {
    let mut index: std::collections::HashMap<AxTarget, usize> =
        std::collections::HashMap::with_capacity(snapshot.len());
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); snapshot.len()];
    let mut roots: Vec<usize> = Vec::new();
    for (i, hit) in snapshot.iter().enumerate() {
        match hit.parent.and_then(|p| index.get(&p).copied()) {
            Some(p) => children[p].push(i),
            None => roots.push(i),
        }
        index.entry(hit.target).or_insert(i);
    }
    let mut rows = Vec::with_capacity(snapshot.len());
    let mut stack: Vec<(usize, u16)> = roots.into_iter().rev().map(|i| (i, 0)).collect();
    while let Some((i, level)) = stack.pop() {
        let has_children = !children[i].is_empty();
        let expanded = has_children && !collapsed.contains(&snapshot[i].target);
        rows.push(OutlineRow {
            hit: i,
            level,
            has_children,
            expanded,
        });
        if expanded {
            stack.extend(
                children[i]
                    .iter()
                    .rev()
                    .map(|&c| (c, level.saturating_add(1))),
            );
        }
    }
    rows
}

/// Whether `ancestor` contains `node` in the published tree (a strict
/// ancestor; the parent walk is bounded by the snapshot's length).
fn contains(snapshot: &[AxHit], ancestor: AxTarget, node: AxTarget) -> bool {
    let parent_of = |t: AxTarget| {
        snapshot
            .iter()
            .find(|h| h.target == t)
            .and_then(|h| h.parent)
    };
    let mut cur = parent_of(node);
    for _ in 0..snapshot.len() {
        match cur {
            Some(p) if p == ancestor => return true,
            Some(p) => cur = parent_of(p),
            None => return false,
        }
    }
    false
}

/// **The Accessibility workspace's two panes over ONE shared selection**:
/// the tree (LEFT) writes the selection, the inspector
/// (RIGHT) reads it. The shared state is the pair's own business — callers
/// get the two panes, never the signal between them. The tree gates its
/// AX-snapshot demand on `active_group`; both panes target `target_window`.
pub fn accessibility_panes(
    active_group: Signal<usize>,
    target_window: WindowId,
) -> (AxTreePane, AxInspectorPane) {
    accessibility_panes_sharing(&AxPaneState::new(), active_group, target_window)
}

/// What a pane pair shows of the published tree beyond the tree
/// itself: the selected node and the collapsed nodes. The DevTools window
/// builds a wide and a narrow Accessibility workspace and flips between them
/// as it is resized; both pairs share one state, so a resize across the
/// breakpoint keeps what the user selected and collapsed.
#[derive(Clone)]
pub(crate) struct AxPaneState {
    selected: Signal<Selection<AxTarget>>,
    collapsed: Signal<std::collections::HashSet<AxTarget>>,
}

impl AxPaneState {
    pub(crate) fn new() -> Self {
        Self {
            selected: Signal::new(Selection::new(SelectionMode::Single)),
            collapsed: Signal::new(Default::default()),
        }
    }
}

/// [`accessibility_panes`] over a `state` another pair shares.
pub(crate) fn accessibility_panes_sharing(
    state: &AxPaneState,
    active_group: Signal<usize>,
    target_window: WindowId,
) -> (AxTreePane, AxInspectorPane) {
    (
        AxTreePane::new(
            state.selected.clone(),
            state.collapsed.clone(),
            active_group,
            target_window,
        ),
        AxInspectorPane::new(state.selected.clone(), target_window),
    )
}

/// The selected node's target (single selection: at most one key).
fn selected_target(selected: &Signal<Selection<AxTarget>>) -> Option<AxTarget> {
    selected.get().first().copied()
}

/// DevTools Accessibility TREE pane (LEFT).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct AxTreePane {
    scroll: openapp_widgets::ScrollController,
    /// This pane's mounted node, the door its selection follow goes
    /// through (`reveal_content`); set in `mount`.
    mounted: std::cell::Cell<Option<openapp_widget::MountedNode>>,
    bar_parts: crate::inner::chrome_fallback::GraphiteBar,
    /// The shared selection, keyed by the node (this pane writes it; both
    /// panes read it).
    selected: Signal<Selection<AxTarget>>,
    /// The nodes whose children are hidden, keyed by the node (a
    /// collapsed node stays collapsed across republished snapshots).
    collapsed: Signal<std::collections::HashSet<AxTarget>>,
    /// Last-painted bounds (window-local logical px), for row hit-testing.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The scope-local AX-snapshot demand effect (dropping it disposes it).
    _demand_effect: EffectHandle,
    /// The vanished-key drop: a selected node the published snapshot no
    /// longer has leaves the selection (the keyed selection's retain, at the model's change).
    _vanished_effect: EffectHandle,
}

impl AxTreePane {
    /// Construct a tree pane writing the shared `selected`, gating AX-snapshot
    /// demand on `active_group`, targeting `target_window`.
    fn new(
        selected: Signal<Selection<AxTarget>>,
        collapsed: Signal<std::collections::HashSet<AxTarget>>,
        active_group: Signal<usize>,
        target_window: WindowId,
    ) -> Self {
        // Reactive-by-design (ARCH §15.5): the DevTools window's OWN
        // `active_group` Signal — never a subscription to inspected state —
        // becomes a bridge demand request. Demand is ON exactly while the
        // Accessibility workspace is the active rail group.
        let demand_effect = {
            let group = active_group;
            openapp_signals::guarded_root_effect(move || {
                let enabled = group.get() == GROUP_ACCESSIBILITY;
                devtools_bridge::request(InspectRequest::AxSnapshot {
                    window: target_window,
                    enabled,
                });
            })
        };
        // The vanished-key drop runs where the model changes: the snapshot is
        // read TRACKED, so this re-runs exactly when the published hits
        // change (the bridge's private snapshot revision behind `ax_snapshot()`), and drops through
        // THE one vanished-key drop, `Selection::retain_present`.
        let vanished_effect = {
            let selected = selected.clone();
            let collapsed = collapsed.clone();
            openapp_signals::guarded_root_effect(move || {
                let snapshot = devtools_bridge::ax_snapshot();
                Selection::retain_present(&selected, |key: &AxTarget| {
                    snapshot.iter().any(|hit| hit.target == *key)
                });
                // A collapsed node the snapshot no longer has is forgotten.
                if collapsed
                    .peek()
                    .iter()
                    .any(|key| !snapshot.iter().any(|hit| hit.target == *key))
                {
                    collapsed.update(|set| {
                        set.retain(|key| snapshot.iter().any(|hit| hit.target == *key))
                    });
                }
            })
        };
        let scroll = openapp_widgets::ScrollController::new();
        Self {
            scroll,
            mounted: std::cell::Cell::new(None),
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
            selected,
            collapsed,
            geometry_bounds: Default::default(),
            _demand_effect: demand_effect,
            _vanished_effect: vanished_effect,
        }
    }

    /// The current snapshot and its visible outline (reads both TRACKED).
    fn outline_now(&self) -> (Vec<AxHit>, Vec<OutlineRow>) {
        let snapshot = devtools_bridge::ax_snapshot();
        let rows = outline(&snapshot, &self.collapsed.get());
        (snapshot, rows)
    }

    /// The projected VISIBLE rows (the SAME projection the paint pass draws):
    /// the published tree in reading order, each node at its depth, the
    /// children of a collapsed node left out.
    #[must_use]
    pub fn rows(&self) -> Vec<AxRowData> {
        let (snapshot, rows) = self.outline_now();
        rows.into_iter()
            .map(|row| {
                let hit = &snapshot[row.hit];
                AxRowData {
                    target: hit.target,
                    level: row.level,
                    has_children: row.has_children,
                    expanded: row.expanded,
                    role: role_str(hit.node.role).to_string(),
                    label: hit.announced_label.clone().unwrap_or_default(),
                }
            })
            .collect()
    }

    /// The selected node — its AX target, the selection's key.
    #[must_use]
    pub fn selection(&self) -> Option<AxTarget> {
        selected_target(&self.selected)
    }

    /// The visible row the selected node sits on (a read-out of where the key
    /// is now, not selection state); `None` when it is not visible.
    #[must_use]
    pub fn selected_row(&self) -> Option<usize> {
        let key = self.selection()?;
        let (snapshot, rows) = self.outline_now();
        rows.iter().position(|row| snapshot[row.hit].target == key)
    }

    /// Select the node on visible row `i`: the selection holds that node's
    /// target.
    fn select(&self, i: usize) {
        let (snapshot, rows) = self.outline_now();
        let Some(row) = rows.get(i) else {
            return;
        };
        let key = snapshot[row.hit].target;
        self.selected.update_if_changed(|s| s.select_only(key));
        // w7-15b — through the engine: the row's band of the tree's content,
        // clamped, and every enclosing viewport follows.
        if let Some(node) = self.mounted.get() {
            let width = self.scroll.viewport_size_signal().peek().width;
            node.reveal_content(Rect::<openapp_geo::space::Content>::new(
                0.0,
                i as f32 * TREE_ROW_H,
                width,
                TREE_ROW_H,
            ));
        }
    }

    /// Move the selection by `delta` visible rows (Up/Down), seeding at the
    /// top row.
    fn move_selection(&self, delta: i32) {
        let len = self.outline_now().1.len();
        if len == 0 {
            return;
        }
        // Keyboard navigation: the node at the selected node's row ± 1.
        let next = match self.selected_row() {
            Some(s) => (s as i32 + delta).clamp(0, len as i32 - 1) as usize,
            None => 0,
        };
        self.select(next);
    }

    /// Show (`expand`) or hide the children of the node on visible row `i`;
    /// a leaf has none and nothing changes. Hiding the children of the
    /// selected node's ancestor moves the selection to that ancestor, so the
    /// selection never sits on a hidden row.
    fn set_expanded(&self, i: usize, expand: bool) {
        let (snapshot, rows) = self.outline_now();
        let Some(row) = rows.get(i).copied() else {
            return;
        };
        if !row.has_children || row.expanded == expand {
            return;
        }
        let key = snapshot[row.hit].target;
        self.collapsed.update(|set| {
            if expand {
                set.remove(&key);
            } else {
                set.insert(key);
            }
        });
        if !expand
            && self
                .selection()
                .is_some_and(|sel| contains(&snapshot, key, sel))
        {
            self.select(i);
        }
    }

    /// Left / Right on the selected row (the desktop outline keys): Right
    /// expands a collapsed parent, else steps to its first child; Left
    /// collapses an expanded parent, else steps to the node's parent.
    fn disclose_selected(&self, expand: bool) {
        let Some(i) = self.selected_row() else {
            return;
        };
        let (snapshot, rows) = self.outline_now();
        let row = rows[i];
        if row.has_children && row.expanded != expand {
            self.set_expanded(i, expand);
        } else if expand && row.has_children {
            self.select(i + 1);
        } else if !expand {
            let parent = snapshot[row.hit].parent;
            if let Some(p) = rows
                .iter()
                .position(|r| Some(snapshot[r.hit].target) == parent)
            {
                self.select(p);
            }
        }
    }

    /// The visible row's rect within `bounds` (window-local paint space):
    /// full width less the vertical scrollbar's trailing band (the
    /// row's columns end before the strip), scrolled.
    fn row_rect<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
        i: usize,
    ) -> openapp_geo::space::Rect<S> {
        openapp_geo::space::Rect::<S> {
            origin: openapp_geo::space::Point::<S>::new(
                bounds.origin.x,
                bounds.origin.y + HEADER_H + i as f32 * TREE_ROW_H - pane_offset(&self.scroll).y,
            ),
            size: Size {
                width: (bounds.size.width - self.scroll.vertical_bar_band()).max(0.0),
                height: TREE_ROW_H,
            },
        }
    }

    /// The row index under window-local `pos`, if any.
    fn row_at(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<usize> {
        let pos = self.geometry_bounds.to_local(pos);
        let bounds = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let len = self.outline_now().1.len();
        if bounds.size.width <= 0.0 || len == 0 {
            return None;
        }
        let top = bounds.origin.y + HEADER_H;
        if pos.y < top
            || pos.y >= bounds.origin.y + bounds.size.height
            || pos.x < bounds.origin.x
            || pos.x >= bounds.origin.x + bounds.size.width
        {
            return None;
        }
        let i = ((pos.y - top + pane_offset(&self.scroll).y) / TREE_ROW_H).floor() as usize;
        (i < len).then_some(i)
    }

    /// Project this pane's local interaction target through its actual mounted owner.
    /// Test fixtures use this before native event ingress; foreign/stale frames refuse.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn native_point_for_test(
        &self,
        frame: &openapp_widget::Frame<'_>,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.geometry_bounds.to_window(frame, point)
    }

    /// **Test-support — the pane-local centre of visible tree row `i`** (for a
    /// witness `dispatch_event(MouseDown)`). Single-sourced with the paint
    /// pass's row geometry; `None` when the row is not laid out.
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn row_center_for_test(
        &self,
        i: usize,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        let bounds = self.geometry_bounds.local()?;
        if bounds.size.width <= 0.0 || i >= self.outline_now().1.len() {
            return None;
        }
        Some(rect_center(self.row_rect(bounds, i)))
    }

    /// **Test-support — the pane-local rect of visible row `i`** as the paint
    /// pass lays it out (its columns end inside it).
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn row_rect_for_test(
        &self,
        i: usize,
    ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        let bounds = self.geometry_bounds.local()?;
        (bounds.size.width > 0.0 && i < self.outline_now().1.len())
            .then(|| self.row_rect(bounds, i))
    }

    /// **Test-support — the pane-local centre of visible row `i`'s disclosure
    /// chevron**, single-sourced with the paint pass and the click's hit zone
    /// ([`pane_kit::tree_disclosure_rect`]); `None` for a leaf row (it has
    /// none) or a row that is not laid out.
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn disclosure_center_for_test(
        &self,
        i: usize,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        let bounds = self.geometry_bounds.local()?;
        let row = *self.outline_now().1.get(i)?;
        row.has_children.then(|| {
            rect_center(pane_kit::tree_disclosure_rect(
                self.row_rect(bounds, i),
                row.level,
            ))
        })
    }
}

impl Renderable for AxTreePane {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        pane_kit::paint_pane_surface(ctx, bounds);

        let (snapshot, rows) = self.outline_now();
        let header = Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: HEADER_H,
            },
        };
        let subtitle = format!("{} nodes", snapshot.len());
        pane_kit::header(ctx, header, "Accessibility", Some(&subtitle));

        if snapshot.is_empty() {
            let body = Rect {
                origin: Point::new(bounds.origin.x, bounds.origin.y + HEADER_H),
                size: Size {
                    width: bounds.size.width,
                    height: (bounds.size.height - HEADER_H).max(0.0),
                },
            };
            pane_kit::empty_state(
                ctx,
                body,
                "Nothing published yet",
                "is the inspected window AX-active?",
            );
            return;
        }

        // w5-104 — the scrolled content paints cut to the declared body through
        // the one door.
        ctx.scrolled(&self.scroll, bounds, |ctx| {
            let selected = selected_target(&self.selected);
            let bottom = bounds.origin.y + bounds.size.height;
            // The rows scrolled above the body paint nothing: start at the
            // first one the body shows.
            let first = (pane_offset(&self.scroll).y / TREE_ROW_H).floor().max(0.0) as usize;
            for (i, outline_row) in rows.iter().enumerate().skip(first) {
                let row = self.row_rect(bounds, i);
                if row.origin.y >= bottom {
                    break;
                }
                let hit = &snapshot[outline_row.hit];
                let role = role_str(hit.node.role);
                let name = hit.announced_label.as_deref().unwrap_or("");
                let label = if name.is_empty() {
                    role.to_string()
                } else {
                    format!("{role}  {name}")
                };
                pane_kit::tree_row(
                    ctx,
                    row,
                    outline_row.level,
                    outline_row.has_children.then_some(outline_row.expanded),
                    &label,
                    Some(&bounds_str(hit.bounds)),
                    selected == Some(hit.target),
                    false,
                );
            }
        });
    }
}

/// The tree's scrolling body: the pane below its header, ending inside the
/// pane surface, so the next row's glyphs never show below its rounded
/// bottom border — the bottom the Event Log's
/// rows end at ([`crate::inner::chrome_fallback::pane_card_rows`]).
fn tree_viewport<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(bounds.origin.x, bounds.origin.y + HEADER_H),
        size: Size {
            height: crate::inner::chrome_fallback::pane_card_rows(bounds, HEADER_H)
                .size
                .height,
            ..bounds.size
        },
    }
}

impl Widget for AxTreePane {
    // U5-1 a3 — fills both axes, declared.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        super::size_door::fill()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_both()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(super::environment::pane_bar(
            pane_viewport(&self.scroll, openapp_widget::ScrollAxes::Vertical)
                .viewport(|_: &Self, _ctx, bounds| tree_viewport(bounds))
                .extent(|pane: &Self, _ctx, bounds| {
                    pane_extent(
                        tree_viewport(bounds),
                        pane.outline_now().1.len() as f32 * TREE_ROW_H,
                    )
                }),
            openapp_widget::ScrollbarMode::Always,
            |pane: &Self| &pane.bar_parts,
        ));
        self.mounted.set(Some(mount.mounted_node()));
    }

    fn type_name(&self) -> &'static str {
        "AxTreePane"
    }

    fn handle(&self, _ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        // w7-15b — PageUp / PageDown / Home / End are the declaration's
        // `keyboard()` (no `arrow_step`: the arrows stay the selection's).
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.row_at(*pos) {
                    // D-12 — a press on a parent's chevron shows / hides its
                    // children; anywhere else on the row selects the node.
                    let local = self.geometry_bounds.to_local(*pos);
                    let bounds = self
                        .geometry_bounds
                        .local()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
                    let on_chevron = self
                        .outline_now()
                        .1
                        .get(i)
                        .copied()
                        .filter(|row| row.has_children)
                        .filter(|row| {
                            (pane_kit::tree_disclosure_rect(self.row_rect(bounds, i), row.level))
                                .contains(local)
                        });
                    match on_chevron {
                        Some(row) => self.set_expanded(i, !row.expanded),
                        None => self.select(i),
                    }
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            UiEvent::KeyDown { key, .. } => match key {
                Key::ArrowDown => {
                    self.move_selection(1);
                    EventResult::Handled
                }
                Key::ArrowUp => {
                    self.move_selection(-1);
                    EventResult::Handled
                }
                Key::ArrowRight => {
                    self.disclose_selected(true);
                    EventResult::Handled
                }
                Key::ArrowLeft => {
                    self.disclose_selected(false);
                    EventResult::Handled
                }
                _ => EventResult::Ignored,
            },
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

// ─── Inspector pane ─────────────────────────────────────────────────────────

/// The inspector's projected node view (the SAME projection its `kv_row` paint
/// draws) — surfaced for the inspector witness.
#[derive(Clone, Debug)]
pub struct AxNodeView {
    /// The `role` kv value.
    pub role: String,
    /// The `name` kv value (announced label).
    pub name: String,
    /// The `value` kv value (empty when the node has none).
    pub value: String,
    /// The `bounds` the node published (window-local logical px).
    pub bounds: Option<Rect>,
    /// The `state` kv value (`focused · selected`, `—` when none).
    pub state: String,
}

/// The three action chips, left→right.
const CHIP_LABELS: [&str; 3] = ["Focus", "Press", "Set value…"];

/// One of the inspector's action chips (the order of [`CHIP_LABELS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chip {
    Focus,
    Press,
    SetValue,
}

impl Chip {
    const ALL: [Chip; 3] = [Chip::Focus, Chip::Press, Chip::SetValue];

    /// The chip's name in a refusal (`Press is not published by this node`).
    fn name(self) -> &'static str {
        match self {
            Chip::Focus => "Focus",
            Chip::Press => "Press",
            Chip::SetValue => "Set value",
        }
    }

    /// Whether the node publishes this chip's action.
    fn published(self, actions: AxPublishedActions) -> bool {
        match self {
            Chip::Focus => actions.focus,
            Chip::Press => actions.press,
            Chip::SetValue => actions.set_value,
        }
    }
}

/// What the inspector says instead of doing nothing, about one node.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Notice {
    /// The node does not publish this chip's action.
    NotPublished(Chip),
    /// The Set-value editor took something that is not a number.
    NotANumber,
}

impl Notice {
    fn text(self) -> String {
        match self {
            Notice::NotPublished(chip) => format!("{} is not published by this node", chip.name()),
            // In the caption's place, about as long as the caption.
            Notice::NotANumber => "A number, then Return:".to_string(),
        }
    }
}
/// Chip geometry.
const CHIP_H: f32 = 22.0;
const CHIP_W: f32 = 92.0;
const CHIP_GAP: f32 = 6.0;
/// The inline set-value field row height.
const FIELD_H: f32 = 26.0;
/// The band the field's `Set value to (Return):` caption takes between
/// the chips and the field (so the caption never sits ON the chips).
const CAPTION_H: f32 = 16.0;
/// Number of kv rows the inspector paints (role/name/value/bounds/state).
const KV_ROWS: f32 = 5.0;

/// DevTools Accessibility INSPECTOR pane (RIGHT).
pub struct AxInspectorPane {
    /// The shared selection, keyed by the node (read): the key is the target
    /// the actions fire at.
    selected: Signal<Selection<AxTarget>>,
    /// The inspected window the actions target.
    target_window: WindowId,
    /// Whether the inline Set-value field is revealed.
    set_value_open: Signal<bool>,
    /// The last refusal, and the node it was made on (shown only
    /// while that node stays selected).
    notice: Signal<Option<(AxTarget, Notice)>>,
    /// The chip the last left press landed on (`None`: none). While
    /// the pane holds that press (`ACTIVE`) the chip paints its pressed look —
    /// the press shows on the control, not on the whole pane.
    pressed_chip: Signal<Option<Chip>>,
    /// The inline field, before arena registration.
    pending: Option<Vec<Box<dyn Widget>>>,
    /// Registered child ids (the field).
    child_ids: Vec<WidgetId>,
    /// Last-painted bounds (window-local logical px), for chip hit-testing.
    geometry_bounds: openapp_widget::GeometryBounds,
}

impl AxInspectorPane {
    /// Construct an inspector pane reading the shared `selected`, firing
    /// actions at `target_window`.
    #[must_use]
    fn new(selected: Signal<Selection<AxTarget>>, target_window: WindowId) -> Self {
        let set_value_open = Signal::new(false);
        let notice: Signal<Option<(AxTarget, Notice)>> = Signal::new(None);

        // The inline set-value field. Return COMMITS: the field opts plain
        // Enter back in (`SubmitKey::Enter` — a single-line field submits on
        // Shift+Enter by default since 5265eac58, which left this field unable
        // to commit), so its own submit seam is the commit trigger; the value
        // still flows through the reactive bridge (one `AxPerform{SetValue}`
        // request against the selected node). Closing the field is reactive (`set_value_open`).
        let field = {
            let selected = selected.clone();
            let open = set_value_open.clone();
            let notice = notice.clone();
            let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .accessibility_label("Set value")
                .submit_key(openapp_widget::SubmitKey::Enter);
            field.submitted().listen(move |s| {
                let Some(target) = selected.peek().first().copied() else {
                    open.set(false);
                    return;
                };
                // D-13 — a value the node cannot take keeps the editor
                // open and says why (it closed with nothing done before).
                match s.trim().parse::<f64>() {
                    Ok(v) => {
                        devtools_bridge::request(InspectRequest::AxPerform {
                            window: target_window,
                            target,
                            action: AxGesture::SetValue(v),
                        });
                        notice.set(None);
                        open.set(false);
                    }
                    Err(_) => notice.set(Some((target, Notice::NotANumber))),
                }
            });
            field.build()
        };

        Self {
            selected,
            target_window,
            set_value_open,
            notice,
            pressed_chip: Signal::new(None),
            pending: Some(vec![Box::new(field)]),
            child_ids: Vec::new(),
            geometry_bounds: Default::default(),
        }
    }

    /// The actions the selected node publishes (none while nothing is
    /// selected or the node left the snapshot).
    fn current_actions(&self) -> AxPublishedActions {
        let Some(key) = selected_target(&self.selected) else {
            return AxPublishedActions::NONE;
        };
        devtools_bridge::ax_snapshot()
            .iter()
            .find(|hit| hit.target == key)
            .map_or(AxPublishedActions::NONE, |hit| hit.actions)
    }

    /// The refusal to show: the last one, while its node is selected.
    fn current_notice(&self) -> Option<Notice> {
        let key = selected_target(&self.selected)?;
        self.notice
            .get()
            .filter(|(target, _)| *target == key)
            .map(|(_, notice)| notice)
    }

    /// Whether the Set-value editor is open: asked for, on a selected
    /// node that publishes SetValue.
    fn editor_open(&self) -> bool {
        self.set_value_open.get() && self.current_actions().set_value
    }

    /// The editor's caption origin and field rect, and whether it took
    /// the chip row. The editor sits in its own band below the chips; when the
    /// pane is too short for that band (the narrow stack at 600x400 put the
    /// field below the window), it takes the chip row instead, the chips
    /// giving way while it is open.
    fn editor_layout<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
    ) -> (
        openapp_geo::space::Point<S>,
        openapp_geo::space::Rect<S>,
        bool,
    ) {
        let below = self.field_rect(bounds);
        let bottom = bounds.origin.y + bounds.size.height;
        if below.origin.y + below.size.height <= bottom - INSET {
            let caption =
                openapp_geo::space::Point::<S>::new(below.origin.x, below.origin.y - CAPTION_H);
            return (caption, below, false);
        }
        let row_y = bounds.origin.y + HEADER_H + KV_ROWS * KV_ROW_H + SEC_H;
        let caption_w = pane_kit::measured_width(FIELD_CAPTION, 11.0, None);
        let x = bounds.origin.x + INSET + caption_w + CHIP_GAP;
        let field = openapp_geo::space::Rect::<S> {
            origin: openapp_geo::space::Point::<S>::new(x, row_y + (CHIP_H - FIELD_H) * 0.5),
            size: Size {
                width: (bounds.origin.x + bounds.size.width - INSET - x).max(0.0),
                height: FIELD_H,
            },
        };
        let caption = openapp_geo::space::Point::<S>::new(
            bounds.origin.x + INSET,
            row_y + (CHIP_H - CAPTION_H) * 0.5,
        );
        (caption, field, true)
    }

    /// The selected node's projected view, or `None` when nothing is selected.
    fn current_view(&self) -> Option<AxNodeView> {
        let key = selected_target(&self.selected)?;
        let snapshot = devtools_bridge::ax_snapshot();
        let hit = snapshot.iter().find(|hit| hit.target == key)?;
        Some(AxNodeView {
            role: role_str(hit.node.role).to_string(),
            name: hit.announced_label.clone().unwrap_or_default(),
            value: hit.node.value.clone().unwrap_or_default(),
            bounds: hit.bounds,
            state: state_str(&hit.node.state),
        })
    }

    /// The three action-chip rects (Focus / Press / Set value), or `None` when
    /// nothing is selected (no actions painted).
    fn chip_rects<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
    ) -> Option<[openapp_geo::space::Rect<S>; 3]> {
        if bounds.size.width <= 0.0 || selected_target(&self.selected).is_none() {
            return None;
        }
        let y = bounds.origin.y + HEADER_H + KV_ROWS * KV_ROW_H + SEC_H;
        let mut x = bounds.origin.x + INSET;
        let mut rects = [openapp_geo::space::Rect::<S>::default(); 3];
        for r in rects.iter_mut() {
            *r = openapp_geo::space::Rect::<S> {
                origin: openapp_geo::space::Point::<S>::new(x, y),
                size: Size {
                    width: CHIP_W,
                    height: CHIP_H,
                },
            };
            x += CHIP_W + CHIP_GAP;
        }
        Some(rects)
    }

    /// The inline set-value field row rect: below the chips and the caption
    /// band.
    fn field_rect<S>(&self, bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
        let y =
            bounds.origin.y + HEADER_H + KV_ROWS * KV_ROW_H + SEC_H + CHIP_H + CHIP_GAP + CAPTION_H;
        openapp_geo::space::Rect::<S> {
            origin: openapp_geo::space::Point::<S>::new(bounds.origin.x + INSET, y),
            size: Size {
                width: (bounds.size.width - 2.0 * INSET).max(0.0),
                height: FIELD_H,
            },
        }
    }

    /// Fire one AX action against the selected node through the bridge.
    fn fire(&self, action: AxGesture) {
        if let Some(target) = self.selected.peek().first().copied() {
            devtools_bridge::request(InspectRequest::AxPerform {
                window: self.target_window,
                target,
                action,
            });
        }
    }

    /// Project this pane's local interaction target through its actual mounted owner.
    /// Test fixtures use this before native event ingress; foreign/stale frames refuse.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn native_point_for_test(
        &self,
        frame: &openapp_widget::Frame<'_>,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.geometry_bounds.to_window(frame, point)
    }

    /// **Test-support — pane-local centre of the `[Focus]` chip.**
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn focus_chip_center_for_test(
        &self,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        self.chip_rects(self.geometry_bounds.local()?)
            .map(|r| rect_center(r[0]))
    }

    /// **Test-support — pane-local centre of the `[Press]` chip.**
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn press_chip_center_for_test(
        &self,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        self.chip_rects(self.geometry_bounds.local()?)
            .map(|r| rect_center(r[1]))
    }

    /// **Test-support — pane-local centre of the `[Set value…]` chip.**
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn set_value_chip_center_for_test(
        &self,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Local>> {
        self.chip_rects(self.geometry_bounds.local()?)
            .map(|r| rect_center(r[2]))
    }

    /// **Test-support — the selected node's projected view.**
    #[cfg(any(test, feature = "__test-support"))]
    #[must_use]
    pub fn selected_view_for_test(&self) -> Option<AxNodeView> {
        self.current_view()
    }
}

impl Renderable for AxInspectorPane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        pane_kit::paint_pane_surface(ctx, bounds);

        let header = Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: HEADER_H,
            },
        };
        pane_kit::header(ctx, header, "Node", None);

        let Some(view) = self.current_view() else {
            let body = Rect {
                origin: Point::new(bounds.origin.x, bounds.origin.y + HEADER_H),
                size: Size {
                    width: bounds.size.width,
                    height: (bounds.size.height - HEADER_H).max(0.0),
                },
            };
            pane_kit::empty_state(ctx, body, "No node selected", "Select a node in the tree");
            return;
        };

        // kv rows: role / name / value / bounds / state.
        let kv = [
            ("role", view.role.as_str()),
            ("name", view.name.as_str()),
            ("value", view.value.as_str()),
            ("bounds", &bounds_str(view.bounds)),
            ("state", view.state.as_str()),
        ];
        let mut y = bounds.origin.y + HEADER_H;
        for (k, v) in kv {
            pane_kit::kv_row(
                ctx,
                Rect {
                    origin: Point::new(bounds.origin.x, y),
                    size: Size {
                        width: bounds.size.width,
                        height: KV_ROW_H,
                    },
                },
                k,
                if v.is_empty() { "—" } else { v },
            );
            y += KV_ROW_H;
        }

        // "Actions" section band + chips.
        pane_kit::section(
            ctx,
            Rect {
                origin: Point::new(bounds.origin.x, y),
                size: Size {
                    width: bounds.size.width,
                    height: SEC_H,
                },
            },
            "Actions",
        );
        let open = self.editor_open();
        let (caption, _, editor_on_chip_row) = self.editor_layout(bounds);
        if let Some(rects) = self
            .chip_rects(bounds)
            .filter(|_| !(open && editor_on_chip_row))
        {
            // D-06 — the held chip shows the press (the pane's own card
            // stays as it is).
            let held = ctx.arena.pseudo_state_bits(ctx.widget_id())
                & (openapp_widget::pseudo::ACTIVE | openapp_widget::pseudo::PRESSED)
                != 0;
            let pressed = self.pressed_chip.get().filter(|_| held);
            // D-13 — a chip whose action the node does not publish reads as
            // unavailable (no chip face, a muted label).
            let actions = self.current_actions();
            for ((r, label), chip) in rects.iter().zip(CHIP_LABELS).zip(Chip::ALL) {
                if chip.published(actions) {
                    pane_kit::paint_chip(ctx, *r, pressed == Some(chip));
                    crate::inner::pane_kit::chip_label(
                        ctx,
                        *r,
                        label,
                        crate::inner::devtools_palette::TEXT_PRIMARY,
                    );
                } else {
                    crate::inner::pane_kit::chip_label(
                        ctx,
                        *r,
                        label,
                        crate::inner::devtools_palette::TEXT_TERTIARY,
                    );
                }
            }
        }

        // The inline set-value field's caption; the real `text_field` child
        // is placed by `structural_placement`. A refusal takes the caption
        // band (the editor is closed then, or says why it cannot take a value).
        let notice = self.current_notice();
        match (open, notice) {
            (true, None) => draw_field_label(ctx, caption),
            (true, Some(notice)) => draw_notice(ctx, caption, &notice.text()),
            (false, Some(notice)) => {
                let below_chips = Point::new(
                    bounds.origin.x + INSET,
                    bounds.origin.y + HEADER_H + KV_ROWS * KV_ROW_H + SEC_H + CHIP_H + CHIP_GAP,
                );
                draw_notice(ctx, below_chips, &notice.text());
            }
            (false, None) => {}
        }
    }
}

impl Widget for AxInspectorPane {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "AxInspectorPane"
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            let local_pos = self.geometry_bounds.to_local(*pos);
            let pos = &local_pos;
            let chip = self
                .chip_rects(
                    self.geometry_bounds
                        .local()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                )
                .and_then(|rects| {
                    rects
                        .iter()
                        .zip(Chip::ALL)
                        .find_map(|(r, chip)| (*r).contains(*pos).then_some(chip))
                });
            // While the editor holds the chip row, the chips are not there.
            let bounds = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            let chip = chip.filter(|_| !(self.editor_open() && self.editor_layout(bounds).2));
            self.pressed_chip.update_if_changed(|p| *p = chip);
            // D-13 — an action the node does not publish is refused out loud.
            if let (Some(chip), Some(target)) = (chip, selected_target(&self.selected)) {
                if !chip.published(self.current_actions()) {
                    self.notice.set(Some((target, Notice::NotPublished(chip))));
                    self.set_value_open.set(false);
                    return EventResult::Handled;
                }
                self.notice.set(None);
            }
            match chip {
                Some(Chip::Focus) => self.fire(AxGesture::Focus),
                Some(Chip::Press) => self.fire(AxGesture::Press),
                Some(Chip::SetValue) => {
                    self.set_value_open.set(true);
                    // D-13 — the field takes the keyboard at once: typing
                    // after "Set value…" went to whatever held focus before,
                    // so Return set nothing.
                    if let Some(field) = self.child_ids.first() {
                        ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(
                            *field,
                        ));
                    }
                }
                None => return EventResult::Ignored,
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.child_ids);
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.child_ids.is_empty() {
            return None;
        }
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        if self.child_ids.is_empty() {
            return None;
        }
        // Place the inline field over its row ONLY while open + a node is
        // selected; otherwise park it at zero size (inert, not hittable).
        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0,
            0.0,
            own_solved_size.width,
            own_solved_size.height,
        );
        let open = self.editor_open();
        let rect = if open && bounds.size.width > 0.0 {
            // Field rect is window-local; the placement is relative to the
            // pane's own origin.
            let (_, fr, _) = self.editor_layout(bounds);
            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    fr.origin.x - bounds.origin.x,
                    fr.origin.y - bounds.origin.y,
                ),
                size: fr.size,
            }
        } else {
            openapp_geo::space::Rect::<openapp_geo::space::Local>::default()
        };
        // du-10 (V3) — defer OWN size to the parent SplitView's placement slot
        // (like SplitView itself) instead of pinning own_size to the full-window
        // layout result, so a narrow vertical split does not let this pane run
        // past the window bottom.
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::new(self.child_ids[0], rect),
        ]))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(pending) = self.pending.take() {
            for w in pending {
                let (id, _) = arena.insert_dyn(w);
                self.child_ids.push(id);
            }
        }
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// The Set-value editor's caption.
const FIELD_CAPTION: &str = "Set value to (Return):";

/// Draw the inline set-value field's caption in its `CAPTION_H` band at
/// `origin` (below the action chips, or on their row in a short pane),
/// in the DevTools chrome palette (theme-independent: the
/// inspector paints its own palette, never the inspected window's theme).
fn draw_field_label(ctx: &mut PaintCtx<'_>, origin: Point<Committed>) {
    draw_notice(ctx, origin, FIELD_CAPTION);
}

/// Draw an 11px secondary line in a `CAPTION_H` band at `origin` (the field
/// caption, or a refusal).
fn draw_notice(ctx: &mut PaintCtx<'_>, origin: Point<Committed>, text: &str) {
    let label = openapp_text::LaidOutParagraph::from_simple_string(
        text,
        11.0,
        crate::inner::devtools_palette::TEXT_SECONDARY,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter.draw_paragraph(
        &label,
        Point::new(
            origin.x,
            origin.y + (CAPTION_H - label.height()).max(0.0) * 0.5,
        ),
    );
}

#[cfg(any(test, feature = "__test-support"))]
fn rect_center<S>(r: openapp_geo::space::Rect<S>) -> openapp_geo::space::Point<S> {
    openapp_geo::space::Point::<S>::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}
