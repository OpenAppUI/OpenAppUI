//! Unit witnesses for the DISABLED producer (`runtime/disabled.rs`): own
//! input, inheritance, re-enable, dirty marking,
//! the tracked read's tag, detached roots and the removal skip.
use super::{tests_support::on_main, Runtime};
use crate::{pseudo, MaybeSignal, PaintCtx, Renderable, StyleProps, Widget, WidgetArena};
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;

/// A node with an optional disabled input and children — the shape every
/// disable-capable widget and layout container has, reduced to the hook.
struct Node {
    disabled: Option<MaybeSignal<bool>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for Node {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        self.disabled.clone()
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

fn node(disabled: Option<MaybeSignal<bool>>, kids: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
    Box::new(Node {
        disabled,
        inline: kids,
        ids: Vec::new(),
    })
}

fn on(value: bool) -> Option<MaybeSignal<bool>> {
    Some(value.into())
}

fn mount(build: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::MAIN);
    let root = runtime.scope_run(build);
    let (id, _) = runtime.arena_mut().insert_dyn(root);
    runtime.set_root(id);
    (runtime, id)
}

fn kids(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    rt.arena()
        .get(id)
        .expect("node in arena")
        .children(&mut out);
    out
}

/// `(DISABLED, DISABLED_INHERITED)` for `id`.
fn bits(rt: &Runtime, id: WidgetId) -> (bool, bool) {
    let b = rt.arena().pseudo_state_bits(id);
    (
        b & pseudo::DISABLED != 0,
        b & pseudo::DISABLED_INHERITED != 0,
    )
}

fn clear_dirty(rt: &Runtime, ids: &[WidgetId]) {
    for id in ids {
        rt.arena().with_dirty_bits(*id, |b| b.clear());
    }
}

fn paint_dirty(rt: &Runtime, id: WidgetId) -> bool {
    rt.arena()
        .dirty_bits_for(id)
        .is_some_and(|b| b.paint_dirty())
}

#[test]
fn own_input_disables_that_node_alone() {
    on_main(|| {
        let (rt, root) = mount(|| node(None, vec![node(on(true), vec![]), node(None, vec![])]));
        let k = kids(&rt, root);
        assert_eq!(
            bits(&rt, k[0]),
            (false, false),
            "precondition: inserting a node does not produce the bit — the pass does"
        );
        rt.produce_disabled_bits();
        assert_eq!(
            bits(&rt, k[0]),
            (true, false),
            "own input → DISABLED, not inherited"
        );
        assert_eq!(
            bits(&rt, k[1]),
            (false, false),
            "an enabled sibling stays enabled"
        );
        assert_eq!(bits(&rt, root), (false, false), "the parent stays enabled");
    });
}

#[test]
fn a_disabled_ancestor_disables_its_whole_subtree_as_inherited() {
    on_main(|| {
        let (rt, root) = mount(|| node(on(true), vec![node(None, vec![node(None, vec![])])]));
        let mid = kids(&rt, root)[0];
        let leaf = kids(&rt, mid)[0];
        rt.produce_disabled_bits();
        assert_eq!(
            bits(&rt, root),
            (true, false),
            "the subtree root: own, not inherited"
        );
        assert_eq!(
            bits(&rt, mid),
            (true, true),
            "a child: disabled by inheritance"
        );
        assert_eq!(
            bits(&rt, leaf),
            (true, true),
            "a grandchild: disabled by inheritance"
        );
    });
}

#[test]
fn an_own_input_under_a_disabled_ancestor_still_reads_as_inherited() {
    on_main(|| {
        let (rt, root) = mount(|| node(on(true), vec![node(on(true), vec![])]));
        let leaf = kids(&rt, root)[0];
        rt.produce_disabled_bits();
        assert_eq!(
            bits(&rt, leaf),
            (true, true),
            "`DISABLED_INHERITED` answers 'an ancestor is disabled' regardless of \
             the node's own input — the one-layer dim keys on it"
        );
    });
}

#[test]
fn re_enabling_clears_both_bits_and_marks_the_nodes_dirty() {
    on_main(|| {
        let off = Signal::new(true);
        let o = off.clone();
        let (rt, root) = mount(move || node(Some(o.into()), vec![node(None, vec![])]));
        let leaf = kids(&rt, root)[0];
        rt.produce_disabled_bits();
        assert_eq!(bits(&rt, leaf), (true, true));
        clear_dirty(&rt, &[root, leaf]);

        off.set(false);
        rt.produce_disabled_bits();
        assert_eq!(bits(&rt, root), (false, false), "re-enabled root");
        assert_eq!(bits(&rt, leaf), (false, false), "re-enabled descendant");
        for id in [root, leaf] {
            let d = rt.arena().dirty_bits_for(id).expect("dirty sidecar");
            assert!(d.paint_dirty(), "a changed bit repaints the node");
            assert!(
                d.accessibility_dirty(),
                "a changed bit republishes the node's AX"
            );
            assert!(!d.layout_dirty(), "disabling never relayouts");
        }
    });
}

#[test]
fn an_unchanged_pass_marks_nothing() {
    on_main(|| {
        let (rt, root) = mount(|| node(on(true), vec![node(None, vec![])]));
        let leaf = kids(&rt, root)[0];
        rt.produce_disabled_bits();
        clear_dirty(&rt, &[root, leaf]);
        rt.produce_disabled_bits();
        assert!(
            !paint_dirty(&rt, root) && !paint_dirty(&rt, leaf),
            "a pass that changes no bit must not repaint anything — it runs every frame"
        );
    });
}

#[test]
fn flipping_the_input_requests_paint_and_never_layout() {
    on_main(|| {
        let off = Signal::new(false);
        let o = off.clone();
        let (rt, root) = mount(move || node(Some(o.into()), vec![]));
        rt.produce_disabled_bits();
        clear_dirty(&rt, &[root]);

        off.set(true);
        rt.apply_pending_signal_dirty();
        let d = rt.arena().dirty_bits_for(root).expect("dirty sidecar");
        assert!(
            d.paint_dirty(),
            "the pass read the input under the node's tracking scope, so a flip \
             dirties the node and the next frame's pass picks it up"
        );
        assert!(
            !d.layout_dirty(),
            "the read is tagged `InteractionState` — paint + AX, never a relayout"
        );
    });
}

#[test]
fn a_scope_root_outside_the_window_tree_is_walked() {
    on_main(|| {
        let (mut rt, _root) = mount(|| node(None, vec![]));
        let detached = rt.scope_run(|| node(on(true), vec![node(None, vec![])]));
        let (detached, _) = rt.arena_mut().insert_dyn(detached);
        let inner = kids(&rt, detached)[0];
        rt.focus.push_scope(detached);
        rt.produce_disabled_bits();
        assert_eq!(
            bits(&rt, detached),
            (true, false),
            "a scope root off the main tree"
        );
        assert_eq!(bits(&rt, inner), (true, true), "and its subtree");
    });
}

#[test]
fn a_subtree_queued_for_removal_is_not_read() {
    on_main(|| {
        let (rt, root) = mount(|| node(None, vec![node(on(true), vec![])]));
        let doomed = kids(&rt, root)[0];
        rt.arena.borrow().enqueue_drop(doomed);
        rt.produce_disabled_bits();
        assert_eq!(
            bits(&rt, doomed),
            (false, false),
            "a node queued for removal is skipped (its build scope may be gone)"
        );
    });
}

/// A node that prepares geometry and reads `input` while doing so, so a write
/// to `input` bumps its invalidation revision — the shape of a field whose
/// geometry reads its promoted pseudo-state signal.
struct Prepared {
    input: Signal<u8>,
    bounds: crate::GeometryBounds,
}
impl Renderable for Prepared {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Prepared {
    fn taffy_style_contribution(&self) -> Option<crate::TaffyStyleContribution> {
        Some(crate::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn geometry(&self) -> Option<crate::GeometryMount> {
        Some(crate::GeometryMount::bounds(&self.bounds))
    }
    fn prepare_geometry(
        &self,
        _: &crate::GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.input.get();
    }
}

/// A prepared ROOT whose read input moved after its preparation; `remove`
/// then takes it out of the arena, keeping its committed bounds and its stale
/// preparation key (the seam_14 shape).
fn moved_prepared_root(remove: bool) -> bool {
    let input = Signal::new(0u8);
    let probe = input.clone();
    let (mut rt, root) = mount(move || {
        Box::new(Prepared {
            input: probe,
            bounds: crate::GeometryBounds::default(),
        })
    });
    rt.layout(Size {
        width: 100.0,
        height: 40.0,
    });
    let walked = rt.geometry_visited.borrow().clone();
    assert!(
        !rt.geometry_preparation_invalidated(&walked),
        "precondition: a freshly prepared tree is not invalidated"
    );
    input.set(1);
    if remove {
        rt.arena_mut().remove(root);
    }
    rt.geometry_preparation_invalidated(&walked)
}

/// Negative control for the removal hardening below: a node STILL in the arena
/// whose read input moved IS reported, so the removal rule cannot widen into
/// "ignore every stale key".
#[test]
fn a_live_prepared_node_whose_input_moved_invalidates_preparation() {
    on_main(|| {
        assert!(
            moved_prepared_root(false),
            "a live node whose geometry input moved must re-prepare"
        );
    });
}

/// Removal hardening: a node no longer in the arena can never be
/// re-prepared, so its stale key must not hold the convergence loop open.
#[test]
fn a_removed_node_never_holds_geometry_preparation_open() {
    on_main(|| {
        assert!(
            !moved_prepared_root(true),
            "a removed node's stale preparation key must not report invalidation"
        );
    });
}
