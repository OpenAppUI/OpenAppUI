//! **a11y-airtight Wave 3 — THE EQUIVALENCE SEAM (the campaign's biggest
//! residual).**
//!
//! The two AccessKit tree builders share their leaf helpers but assemble
//! DIFFERENTLY:
//!
//!  * [`build_full_ax_tree_with_lookup_and_text`] — the ACTIVATION snapshot
//!    `request_initial_tree` hands VoiceOver: a self-contained `tree: Some(..)`
//!    walked recursively from the root, floating publishing descendants up
//!    through transparent (non-publishing) wrappers, under a synthesized
//!    `Role::Window` root.
//!  * [`publish_ax_incremental_with_lookup_and_text`] — the per-frame
//!    INCREMENTAL forward (`tree: None`): a flat walk of the dirty set, each
//!    publishing widget's node carrying its float-through children list, with
//!    relations attached in a deferred pass gated on the live published set.
//!
//! If those two assemblies ever disagree on a node's ROLE / LABEL / VALUE /
//! STATE / ACTIONS / CHILDREN-ORDER / BOUNDS / RELATIONS / TEXT-RUN structure,
//! a VoiceOver session that activates against the full snapshot and then
//! receives incremental updates sees a tree that drifts from what any single
//! builder produced — silent AT corruption at best, an
//! `accesskit_consumer` parenting panic (process crash) at worst.
//!
//! This proptest generates arbitrary widget forests (roles × states × relations
//! × text runs × transparent wrappers × cumulative dirty subsets), seeds a REAL
//! `accesskit_consumer` tree (via the landed [`ConsumerHarness`]) from the full
//! build, drives the incremental publisher over cumulative dirty frames into the
//! SAME live consumer, and asserts the consumer's final resolved node set is
//! FIELD-IDENTICAL (raw `accesskit::Node` `PartialEq`) to the full build over
//! the root-reachable set. Routing BOTH sides through the consumer means any
//! `tree:None` / orphan / dangling-parent divergence surfaces as a caught panic,
//! not just a field mismatch.
//!
//! Pinned deterministic shapes (overlay + relation + text-run combined) always
//! run; the random forest is `PROPTEST_CASES`-scalable.
//!
//! # An allowed, DOCUMENTED difference (pinned, not a bug)
//!
//! A cross-frame relation whose target is dirtied in a LATER frame than its
//! source is deliberately NOT retro-attached by the incremental publisher (see
//! `publish_ax_incremental_with_lookup_and_text`'s rustdoc: "No source-republish
//! retry is wired … by design"). The equivalence therefore compares after a
//! FINAL settle frame that marks every publishing widget dirty together — the
//! realistic co-dirty case in which all relations attach. The intermediate
//! partial frames are still applied through the consumer to prove crash-freedom
//! under arbitrary dirty partitions; only the post-settle tree is asserted
//! field-identical.
#![forbid(unsafe_code)]

use openapp_widget::AxTextRunDirection as _;
use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;

use openapp_geo::WidgetId;
use openapp_widget::{
    build_full_ax_tree_with_lookup_and_text, publish_ax_incremental_with_lookup_and_text,
    AxRelations, WindowAxState,
};
use openapp_widget::{
    AccessibilityNode, AxItem, AxItemCollection, AxRole, AxState, AxTextContent, AxTextPosition,
    AxTextRun,
};
use proptest::prelude::*;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;

// ─────────────────────────────────────────────────────────────────────────
// Model forest
// ─────────────────────────────────────────────────────────────────────────

/// One widget in the generated forest. `WidgetId` == `index + 1` (so
/// `node_id_for` = `NodeId(index + 1)`, always ≥ 1 — disjoint from the window
/// root `NodeId(0)`, the TextRun base `2^62`, and the overlay base `2^63`).
#[derive(Clone, Debug)]
struct WNode {
    publishes: bool,
    role: AxRole,
    name: Option<String>,
    value: Option<String>,
    state: AxState,
    /// Index of a `labelled_by` target (resolved to `WidgetId` at publish); the
    /// builders both gate it on the target actually being emitted/live.
    labelled_by: Option<usize>,
    described_by: Option<usize>,
    text: Option<AxTextContent>,
    /// Synthetic per-item collection payload (consulted only when `publishes`).
    items: Option<AxItemCollection>,
    children: Vec<usize>,
    /// True ⇒ this publishing widget is in the FIRST (partial) dirty frame; the
    /// final settle frame always marks every publisher dirty.
    early_dirty: bool,
}

#[derive(Clone, Debug)]
struct Model {
    nodes: Vec<WNode>,
}

impl Model {
    fn wid(i: usize) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(i as u64 + 1).unwrap())
    }
    fn index_of(id: WidgetId) -> usize {
        (id.raw().get() - 1) as usize
    }

    fn lookup(&self, id: WidgetId) -> Option<AccessibilityNode> {
        let n = self.nodes.get(Self::index_of(id))?;
        n.publishes.then(|| {
            AccessibilityNode::new(n.role)
                .with_name(n.name.clone())
                .with_value(n.value.clone())
                .with_state(n.state.clone())
        })
    }

    /// UNFILTERED arena children (the full-tree builder descends THROUGH
    /// transparent wrappers itself). Mirrors production `publish_full_ax_tree`.
    fn children_full(&self, id: WidgetId) -> Vec<WidgetId> {
        self.nodes
            .get(Self::index_of(id))
            .map(|n| n.children.iter().map(|&i| Self::wid(i)).collect())
            .unwrap_or_default()
    }

    /// Float-through publishing children (a transparent child is expanded in
    /// place into its publishing descendants). Mirrors production `publish_ax`'s
    /// `float_publishing_children` walker.
    fn children_float(&self, id: WidgetId) -> Vec<WidgetId> {
        fn walk(model: &Model, i: usize, out: &mut Vec<WidgetId>) {
            let Some(n) = model.nodes.get(i) else { return };
            for &c in &n.children {
                if model.nodes.get(c).is_some_and(|cn| cn.publishes) {
                    out.push(Model::wid(c));
                } else {
                    walk(model, c, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(self, Self::index_of(id), &mut out);
        out
    }

    /// Deterministic committed bounds (identical for both builders, so any
    /// geometry difference is the builder's, not the input's).
    fn bounds(id: WidgetId) -> Option<accesskit::Rect> {
        let i = Self::index_of(id) as f64;
        Some(accesskit::Rect {
            x0: i * 7.0,
            y0: i * 3.0,
            x1: i * 7.0 + 40.0,
            y1: i * 3.0 + 18.0,
        })
    }

    fn relations(&self, id: WidgetId) -> AxRelations {
        let mut r = AxRelations::default();
        if let Some(n) = self.nodes.get(Self::index_of(id)) {
            if let Some(t) = n.labelled_by {
                r = r.with_labelled_by(Self::wid(t));
            }
            if let Some(t) = n.described_by {
                r = r.with_described_by(Self::wid(t));
            }
        }
        r
    }

    fn text(&self, id: WidgetId) -> Option<AxTextContent> {
        self.nodes
            .get(Self::index_of(id))
            .and_then(|n| n.text.clone())
    }

    fn items(&self, id: WidgetId) -> Option<AxItemCollection> {
        self.nodes
            .get(Self::index_of(id))
            .and_then(|n| n.items.clone())
    }

    /// Publishing widgets, in index order (all reachable — the forest is a tree
    /// rooted at index 0).
    fn publishers(&self) -> Vec<WidgetId> {
        (0..self.nodes.len())
            .filter(|&i| self.nodes[i].publishes)
            .map(Self::wid)
            .collect()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Builder drivers (mirroring the production runtime wiring EXACTLY)
// ─────────────────────────────────────────────────────────────────────────

const SCALE: f64 = 2.0;

/// The full-tree activation snapshot (UNFILTERED children walker + the shared
/// stable run-id allocator). Ordinary detached roots are covered separately
/// through the actual Runtime below, not a second allocator/graft.
fn full_snapshot(
    model: &Model,
    state: &mut WindowAxState,
    focused: Option<WidgetId>,
) -> accesskit::TreeUpdate {
    let (__ax_runs, __ax_items, _) = state.allocators_for_test();
    build_full_ax_tree_with_lookup_and_text(
        &[Model::wid(0)],
        |id| model.lookup(id),
        |id| model.children_full(id),
        Model::bounds,
        |id| model.relations(id),
        |id| model.text(id),
        Some(__ax_runs),
        |id| model.items(id),
        Some(__ax_items),
        SCALE,
        focused,
    )
    .into_accesskit()
}

/// One incremental frame with `dirty` marked (FLOAT-THROUGH children walker).
fn incremental_frame(
    model: &Model,
    state: &mut WindowAxState,
    dirty: &[WidgetId],
    focused: Option<WidgetId>,
) -> accesskit::TreeUpdate {
    for &id in dirty {
        state.ax_dirty_set_mut().insert(id);
    }
    publish_ax_incremental_with_lookup_and_text(
        state,
        |id| model.lookup(id),
        |id| model.children_float(id),
        Model::bounds,
        |id| model.relations(id),
        |id| model.text(id),
        |id| model.items(id),
        SCALE,
        focused,
    )
    .into_accesskit()
}

/// Node ids reachable from `root` by following `children()` in `map`.
fn reachable(
    map: &HashMap<accesskit::NodeId, accesskit::Node>,
    root: accesskit::NodeId,
) -> HashSet<accesskit::NodeId> {
    let mut seen = HashSet::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(node) = map.get(&id) {
            for c in node.children() {
                stack.push(*c);
            }
        }
    }
    seen
}

/// Drive full-vs-incremental equivalence for `model` and assert field-identity.
/// Returns nothing; panics (fails the test) on any divergence or consumer crash.
fn assert_full_incremental_equivalent(model: &Model, focused: Option<WidgetId>) {
    // ── Reference: the full activation snapshot. ────────────────────────────
    let mut ref_state = WindowAxState::new();
    let full = full_snapshot(model, &mut ref_state, focused);
    let ref_map: HashMap<accesskit::NodeId, accesskit::Node> = full.nodes.iter().cloned().collect();
    let root = full
        .tree
        .as_ref()
        .expect("full build is a self-contained tree")
        .root;
    let ref_reachable = reachable(&ref_map, root);

    // ── Incremental: seed the live consumer from an IDENTICAL full snapshot,
    // then drive incremental frames into it. A fresh state mints the SAME run
    // ids (deterministic allocator) so the two snapshots are byte-equal. ─────
    let mut inc_state = WindowAxState::new();
    let seed = full_snapshot(model, &mut inc_state, focused);
    let mut folded: HashMap<accesskit::NodeId, accesskit::Node> =
        seed.nodes.iter().cloned().collect();
    let mut harness = ConsumerHarness::seed(seed);

    let publishers = model.publishers();
    // Frame 1 (partial): only the "early" publishers. Proves crash-freedom under
    // an arbitrary dirty partition (relations to not-yet-dirty targets omit).
    let early: Vec<WidgetId> = publishers
        .iter()
        .copied()
        .filter(|id| model.nodes[Model::index_of(*id)].early_dirty)
        .collect();
    if !early.is_empty() {
        let u = incremental_frame(model, &mut inc_state, &early, focused);
        for (id, node) in &u.nodes {
            folded.insert(*id, node.clone());
        }
        harness
            .apply(u)
            .expect("partial incremental frame must not crash the consumer");
    }
    // Frame 2 (settle): every publisher dirty together — all relations attach.
    let settle = incremental_frame(model, &mut inc_state, &publishers, focused);
    let settle_focus = settle.focus;
    for (id, node) in &settle.nodes {
        folded.insert(*id, node.clone());
    }
    harness
        .apply(settle)
        .expect("settle incremental frame must not crash the consumer");

    // ── Field-identity over the root-reachable set. ─────────────────────────
    let inc_reachable = reachable(&folded, root);
    assert_eq!(
        ref_reachable, inc_reachable,
        "full build and incremental-driven consumer must resolve the SAME node set \
         reachable from the window root"
    );
    for id in &ref_reachable {
        let rn = ref_map.get(id).expect("reachable ⇒ present in full map");
        let inc = folded.get(id).expect("reachable ⇒ present in folded map");
        assert!(
            rn == inc,
            "node {id:?} diverges between the full builder and the incremental \
             publisher.\n full = {rn:?}\n incr = {inc:?}"
        );
    }

    // Focus agreement: incremental settle focus == the full build's focus.
    assert_eq!(
        settle_focus, full.focus,
        "the incremental settle frame's focus must equal the full build's focus"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Strategy
// ─────────────────────────────────────────────────────────────────────────

fn role_of(idx: u8) -> AxRole {
    match idx % 9 {
        0 => AxRole::Button,
        1 => AxRole::Checkbox,
        2 => AxRole::Slider,
        3 => AxRole::MultilineTextField,
        4 => AxRole::Heading,
        5 => AxRole::ListItem,
        6 => AxRole::Switch,
        7 => AxRole::Dialog,
        _ => AxRole::Generic,
    }
}

/// A per-node attribute bundle (grouped into ≤4-tuples so the proptest tuple
/// impls apply).
type SpecTuple = (
    (bool, u8, bool, bool),   // publishes, role, has_name, has_value
    (bool, bool, u8, u8),     // selected, disabled, checked(0..3), expanded(0..3)
    (bool, bool, bool, bool), // numeric, has_text, has_selection, has_items
    (bool, u16, u16),         // early_dirty, label_target_raw, desc_target_raw
);

fn tristate(raw: u8) -> Option<bool> {
    match raw % 3 {
        0 => None,
        1 => Some(false),
        _ => Some(true),
    }
}

/// Heat 1 / U6-2: the `checked` carry (`None` = not checkable).
fn toggle_of(raw: u8) -> Option<openapp_widget::AxToggle> {
    match raw % 3 {
        0 => None,
        1 => Some(openapp_widget::AxToggle::Off),
        _ => Some(openapp_widget::AxToggle::On),
    }
}

prop_compose! {
    fn model_strategy()(n in 1usize..=7)(
        n in Just(n),
        parents_raw in prop::collection::vec(0usize..64, 7),
        specs in prop::collection::vec(
            (
                (any::<bool>(), any::<u8>(), any::<bool>(), any::<bool>()),
                (any::<bool>(), any::<bool>(), 0u8..3, 0u8..3),
                (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()),
                (any::<bool>(), any::<u16>(), any::<u16>()),
            ),
            7,
        ),
    ) -> Model {
        let mut nodes: Vec<WNode> = Vec::with_capacity(n);
        for (i, &spec) in specs.iter().enumerate().take(n) {
            let ((publishes, role_idx, has_name, has_value),
                 (selected, disabled, checked_raw, expanded_raw),
                 (numeric, has_text, has_selection, has_items),
                 (early_dirty, label_raw, desc_raw)): SpecTuple = spec;
            let role = role_of(role_idx);
            let mut state = AxState::default()
                .with_selected(selected)
                .with_disabled(disabled)
                .with_checked(toggle_of(checked_raw))
                .with_expanded(tristate(expanded_raw));
            if numeric {
                state.numeric = Some(openapp_widget::AxNumeric::default()
                    .with_value(Some(3.0))
                    .with_min(Some(0.0))
                    .with_max(Some(10.0))
                    .with_step(Some(1.0)));
            }
            let text = has_text.then(|| {
                let run = AxTextRun::new("abc", vec![1, 1, 1])
                    .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
                    .with_word_starts(vec![0])
                    .with_bounds(Some([1.0, 2.0, 6.0, 4.0]))
                    .with_character_positions(Some(vec![0.0, 2.0, 4.0]))
                    .with_character_widths(Some(vec![2.0, 2.0, 2.0]));
                let selection = has_selection.then(|| {
                    let p = AxTextPosition::new(0, 1);
                    (p, p)
                });
                AxTextContent::new(vec![run]).with_selection(selection)
            });
            // Synthetic per-item collection: a virtualized window of 2
            // materialized items out of a larger `total`, with STABLE keys
            // derived from the widget index (disjoint per widget). The item
            // node is a ListItem (activatable ⇒ Click declared). Absolute
            // positions 3 and 4 exercise the "N of M" stamp for a window that
            // is NOT at model index 0.
            let items = has_items.then(|| {
                let mk = |k: u64, pos: usize, nm: &str| AxItem::new(
                    (i as u64) * 1000 + k,
                    pos,
                    AccessibilityNode::new(AxRole::ListItem)
                        .with_name(Some(nm.into())),
                )
                    // WIDGET-LOCAL item rect — carried so the two builders'
                    // GEOMETRY composition is compared too (a one-sided
                    // `attach_items` bounds graft diverges the item node's
                    // `bounds` and REDs the field-identity assert). Distinct
                    // per item so a row/column mix-up shows up.
                    .with_rect(Some([2.0, 4.0 + 11.0 * k as f32, 30.0, 11.0]));
                AxItemCollection::new(30, vec![mk(1, 3, "row-a"), mk(2, 4, "row-b")])
            });
            // Relation targets: a different in-range index, or None.
            let pick = |flag_raw: u16| -> Option<usize> {
                if n <= 1 { return None; }
                let t = (flag_raw as usize) % n;
                // use the low bit of the raw to decide presence; skip self-target
                if flag_raw & 1 == 1 && t != i { Some(t) } else { None }
            };
            nodes.push(WNode {
                publishes,
                role,
                name: has_name.then(|| format!("n{i}")),
                value: has_value.then(|| format!("v{i}")),
                state,
                labelled_by: pick(label_raw),
                described_by: pick(desc_raw),
                text,
                items,
                children: Vec::new(),
                early_dirty,
            });
        }
        // Wire the tree: node i (>0) is a child of `parents_raw[i] % i`.
        for (i, &praw) in parents_raw.iter().enumerate().take(n).skip(1) {
            let p = praw % i;
            nodes[p].children.push(i);
        }
        Model { nodes }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]

    /// Full-tree activation snapshot ≡ incremental-driven consumer, over
    /// arbitrary forests. Any field/parenting divergence fails here.
    #[test]
    fn full_build_equals_incremental_driven_consumer(model in model_strategy()) {
        // Focus the first publisher (if any) to exercise the focus leg on both
        // sides; else no focus.
        let focused = model.publishers().first().copied();
        assert_full_incremental_equivalent(&model, focused);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Pinned deterministic shapes (always run) — overlay + relation + text-run
// ─────────────────────────────────────────────────────────────────────────

/// A fixed forest: a transparent wrapper (index 1, non-publishing) between the
/// root (index 0) and a labelled text editor (index 2) whose label is a Heading
/// (index 3). Exercises float-through, a live relation, and text runs together.
fn pinned_relation_text_model() -> Model {
    let state_field = AxState::default().with_focused(true);
    let editor_text = AxTextContent::new(vec![AxTextRun::new("hi", vec![1, 1])
        .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
        .with_word_starts(vec![0])
        .with_bounds(Some([0.0, 0.0, 8.0, 4.0]))
        .with_character_positions(Some(vec![0.0, 4.0]))
        .with_character_widths(Some(vec![4.0, 4.0]))])
    .with_selection(Some((AxTextPosition::new(0, 0), AxTextPosition::new(0, 1))));
    Model {
        nodes: vec![
            // 0: publishing generic root
            WNode {
                publishes: true,
                role: AxRole::Generic,
                name: Some("root".into()),
                value: None,
                state: AxState::default(),
                labelled_by: None,
                described_by: None,
                text: None,
                items: None,
                children: vec![1, 3],
                early_dirty: true,
            },
            // 1: TRANSPARENT wrapper (not published) holding the editor
            WNode {
                publishes: false,
                role: AxRole::Generic,
                name: None,
                value: None,
                state: AxState::default(),
                labelled_by: None,
                described_by: None,
                text: None,
                items: None,
                children: vec![2],
                early_dirty: false,
            },
            // 2: the editor, labelled_by the heading (index 3), with text runs
            WNode {
                publishes: true,
                role: AxRole::MultilineTextField,
                name: None,
                value: Some("hi".into()),
                state: state_field,
                labelled_by: Some(3),
                described_by: None,
                text: Some(editor_text),
                items: None,
                children: Vec::new(),
                early_dirty: false,
            },
            // 3: the label heading
            WNode {
                publishes: true,
                role: AxRole::Heading,
                name: Some("Your note".into()),
                value: None,
                state: AxState::default(),
                labelled_by: None,
                described_by: None,
                text: None,
                items: None,
                children: Vec::new(),
                early_dirty: true,
            },
        ],
    }
}

#[test]
fn pinned_transparent_wrapper_relation_and_text_agree() {
    let model = pinned_relation_text_model();
    // The editor (index 2) is focused.
    assert_full_incremental_equivalent(&model, Some(Model::wid(2)));
}

/// Mount the pinned four-node model as real widgets, preserving its transparent
/// wrapper, focused editor, label relation and literal text-run payload.
struct PinnedWidget {
    node: WNode,
    is_root: bool,
    id: openapp_widget::IdPublication,
    children: Vec<openapp_widget::ChildSlot<PinnedWidget>>,
}
impl PinnedWidget {
    fn from_model(model: &Model, index: usize, ids: &[openapp_widget::IdPublication]) -> Self {
        Self {
            node: model.nodes[index].clone(),
            is_root: index == 0,
            id: ids[index].clone(),
            children: model.nodes[index]
                .children
                .iter()
                .map(|&child| {
                    openapp_widget::ChildSlot::deferred(Self::from_model(model, child, ids))
                })
                .collect(),
        }
    }
    fn alert(label: &str) -> Self {
        Self {
            node: WNode {
                publishes: true,
                role: AxRole::Alert,
                name: Some(label.into()),
                value: None,
                state: AxState::default(),
                labelled_by: None,
                described_by: None,
                text: None,
                items: None,
                children: Vec::new(),
                early_dirty: false,
            },
            is_root: false,
            id: openapp_widget::IdPublication::new(),
            children: Vec::new(),
        }
    }
}
impl openapp_widget::Renderable for PinnedWidget {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PinnedWidget {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        if self.is_root {
            openapp_widget::LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Percent(1.0))
                .with_height(openapp_widget::Dimension::Percent(1.0))
        } else {
            openapp_widget::LayoutStyle::default()
        }
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.children.is_empty().then(|| {
            openapp_widget::IntrinsicSize::rigid(openapp_geo::Size {
                width: 100.0,
                height: 40.0,
            })
        })
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        (!self.children.is_empty()).then_some(
            openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }

    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        for child in &mut self.children {
            child.realize(arena);
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.iter().filter_map(|child| child.id()));
    }
    fn forget_child(&mut self, id: WidgetId) {
        for child in &mut self.children {
            child.forget(id);
        }
    }
    fn is_focusable(&self) -> bool {
        self.node.text.is_some()
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.node.publishes.then(|| {
            AccessibilityNode::new(self.node.role)
                .with_name(self.node.name.clone())
                .with_value(self.node.value.clone())
                .with_state(self.node.state.clone())
        })
    }
    fn accessibility_text(&self) -> Option<AxTextContent> {
        self.node.text.clone()
    }
    fn accessibility_items(&self) -> Option<AxItemCollection> {
        self.node.items.clone()
    }
}

/// The same relation+text combination with two ordinary detached Alert widgets.
/// The real adapter's activation and incremental frames feed the live consumer;
/// an independent full snapshot is only a reference and never repairs it.
#[test]
fn pinned_overlay_plus_relation_plus_text_agree() {
    common::on_main(|| {
        use openapp_platform::{App as _, WindowId};
        use openapp_widget::{OverlayOrigin, Sizable as _, WidgetApp};
        let model = pinned_relation_text_model();
        let ids: Vec<_> = (0..model.nodes.len())
            .map(|_| openapp_widget::IdPublication::new())
            .collect();
        let capture = ids.clone();
        let mut app = {
            let detached_app = WidgetApp::new(move || {
                WidgetApp::root(PinnedWidget::from_model(&model, 0, &capture))
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, || {
                openapp_widgets::column()
                    .width(200.0)
                    .height(80.0)
                    .child(PinnedWidget::alert("Saved"))
                    .child(PinnedWidget::alert("Disk full"))
            })
        };
        app.set_headless_scale_factor(WindowId::MAIN, SCALE as f32)
            .expect_facility("set_headless_scale_factor");
        let editor = ids[2].read_only().peek().expect("actual mounted editor");
        let label = ids[3].read_only().peek().expect("actual mounted heading");
        let runtime = app.runtime_mut(WindowId::MAIN).unwrap();
        runtime
            .arena_mut()
            .set_accessibility_labelled_by(editor, label);
        runtime.set_focus(Some(editor));
        let mut driver = toast_fixture::AxDriver::new(
            app,
            openapp_geo::Size {
                width: 640.0,
                height: 480.0,
            },
        );
        let seed = driver.activate();
        let mut folded: HashMap<accesskit::NodeId, accesskit::Node> =
            seed.nodes.iter().cloned().collect();
        let mut harness = ConsumerHarness::seed(seed);
        // Co-dirty every actual publishing widget, including the detached roots,
        // so this frame must exercise relation/text/alert publication together.
        let runtime = driver.app.runtime(WindowId::MAIN).unwrap();
        let publishers: Vec<_> = runtime
            .ax_hits()
            .into_iter()
            .filter_map(|hit| hit.widget_id())
            .collect();
        {
            let mut state = runtime.ax_state_for_test();
            for id in &publishers {
                state.ax_dirty_set_mut().insert(*id);
            }
        }
        let settle = driver.incremental();
        let emitted: HashSet<_> = settle.nodes.iter().map(|(id, _)| *id).collect();
        for id in &publishers {
            assert!(emitted.contains(&accesskit::NodeId(id.raw().get())),
                "co-dirtied ordinary widget {id:?} must actually be emitted, not hidden by the seeded full tree");
        }
        let settle_focus = settle.focus;
        for (id, node) in &settle.nodes {
            folded.insert(*id, node.clone());
        }
        harness
            .apply(settle)
            .expect("overlay+relation+text settle frame must not crash the consumer");
        // Build the reference only after the real candidate reached the consumer;
        // full publication may touch text/item allocator caches.
        let full = driver.snapshot();
        let ref_map: HashMap<accesskit::NodeId, accesskit::Node> =
            full.nodes.iter().cloned().collect();
        let root = full
            .tree
            .as_ref()
            .expect("self-contained production snapshot")
            .root;
        let ref_reachable = reachable(&ref_map, root);
        let overlay_labels: HashSet<String> = ref_reachable
            .iter()
            .filter_map(|id| ref_map.get(id))
            .filter(|node| node.role() == accesskit::Role::Alert)
            .filter_map(|node| node.label().map(str::to_owned))
            .collect();
        assert!(
            overlay_labels.contains("Saved") && overlay_labels.contains("Disk full"),
            "fixture: both ordinary detached alerts must be reachable in the full snapshot"
        );
        let (editor_ax, editor_node) = ref_map
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::MultilineTextInput)
            .expect("real text editor publishes");
        let heading_ax = ref_map
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Heading)
            .map(|(id, _)| *id)
            .expect("real heading publishes");
        assert_eq!(
            editor_node.labelled_by(),
            &[heading_ax],
            "the original live label relation must be present"
        );
        assert_eq!(editor_node.value(), Some("hi"));
        assert!(
            !editor_node.children().is_empty(),
            "the original text run must be published"
        );
        assert!(
            editor_node
                .children()
                .iter()
                .any(|id| ref_map
                    .get(id)
                    .is_some_and(|node| node.role() == accesskit::Role::TextRun
                        && node.value() == Some("hi"))),
            "the original hi run must be an actual child of the editor"
        );
        assert_eq!(
            full.focus, *editor_ax,
            "the original editor focus must be preserved"
        );

        let editor_bounds = editor_node
            .bounds()
            .expect("editor has real committed bounds");
        assert_eq!(
            editor_bounds.x1 - editor_bounds.x0,
            100.0 * SCALE,
            "declared editor width reaches AX at the receiving window's actual scale"
        );
        assert_eq!(editor_bounds.y1 - editor_bounds.y0, 40.0 * SCALE);
        let run = editor_node
            .children()
            .iter()
            .filter_map(|id| ref_map.get(id))
            .find(|node| node.role() == accesskit::Role::TextRun)
            .expect("actual editor run");
        let run_bounds = run.bounds().expect("text run has composed nonempty bounds");
        assert_eq!(
            run_bounds,
            accesskit::Rect {
                x0: editor_bounds.x0,
                y0: editor_bounds.y0,
                x1: editor_bounds.x0 + 8.0 * SCALE,
                y1: editor_bounds.y0 + 4.0 * SCALE,
            },
            "original local8×4 run composes with the actual editor origin at2×"
        );
        assert!(
            editor_node.children().iter().all(|id| emitted.contains(id)),
            "settle must actually emit the text run"
        );
        let inc_reachable = reachable(&folded, root);
        assert_eq!(
            ref_reachable, inc_reachable,
            "overlay+relation+text: full and incremental resolve the same node set"
        );
        for id in &ref_reachable {
            assert!(
                ref_map.get(id) == folded.get(id),
                "overlay+relation+text: node {id:?} diverges\n full={:?}\n incr={:?}",
                ref_map.get(id),
                folded.get(id)
            );
        }
        assert_eq!(
            settle_focus, full.focus,
            "full and incremental editor focus agree"
        );
    });
}
