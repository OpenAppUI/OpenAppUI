//! Embedded-widget re-homing witness — the two sides of the canvas
//! contract.
//!
//! HISTORY: this file was the Phase-4 "D1 BINDING" structural witness —
//! it pinned that `SceneView::register_children` drained scene nodes
//! into the `WidgetArena` so a widget embedded in a scene node became
//! arena-reachable. That drain shape was collapsed (the two-shape
//! design left post-registration `set_nodes`/`push` panicking while the
//! drained nodes were painted by the runtime's rect walk with no
//! viewport/z-order — see `behav_scene_view_post_registration_edit.rs`
//! for the collapse witnesses). `SceneView` is now a **leaf at the
//! arena layer** (the `ListView`/`Tree`/`VirtualList` idiom).
//!
//! The CAPABILITY the old witness cared about — "a widget embedded in a
//! custom container node is reachable via the same arena as every other
//! widget, so focus / IME / multi-cursor dispatch reach it" — is a
//! WIDGET-TREE fact and never needed a SceneView: the mount here uses
//! only generic `Widget` machinery (`register_children` +
//! `insert_dyn`), exactly the P3.2.1 Sidebar pattern. This file now
//! pins BOTH sides honestly:
//!
//! 1. `container_mounted_embedded_widget_is_arena_reachable` — the
//!    re-homed capability: mount the container node DIRECTLY (it is a
//!    `Widget`); its embedded leaf is arena-reachable and focusable.
//!    (The end-to-end dispatch/caret/multi-cursor witness lives in
//!    `openapp-widgets`' `scene_embedded_caret_dispatch_seam.rs`.)
//! 2. `scene_mounted_nodes_stay_out_of_the_arena` — the canvas leaf
//!    contract: mounting the SAME node type through a `SceneView`
//!    contributes ZERO arena nodes; scene nodes are canvas content.

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::Point;
use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::{EventResult, UiEvent};
use openapp_scene::{SceneNode, SceneView};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetArena};

/// A container node that embeds a child widget.
///
/// Mirrors the Container / Sidebar shape: the child lives inline at
/// construction time; `register_children` drains it into the arena
/// and stores the resulting `WidgetId`. Implements `SceneNode` so the
/// SAME type can be mounted both ways (canvas content vs widget tree).
struct ContainerNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
}

impl ContainerNode {
    fn new(
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        child: Box<dyn Widget>,
    ) -> Self {
        Self {
            bounds,
            child: Some(child),
            child_id: None,
        }
    }
}

impl Renderable for ContainerNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ContainerNode {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // P3.2.1 Sidebar arena-migration pattern. Same shape Sidebar
        // and Container use to register inline children.
        if self.child_id.is_some() {
            return;
        }
        if let Some(child) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id = Some(id);
        }
    }
}

impl SceneNode for ContainerNode {
    fn paint_scene(
        &self,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
}

/// A simple focusable leaf widget the ContainerNode embeds — the
/// "TextField-shaped" stand-in for any arena-resident widget.
struct LeafWidget {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
}

impl Renderable for LeafWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            self.bounds,
            &Paint::Solid(Color::rgba(0x00, 0xFF, 0x00, 0xFF)),
        );
    }
}

impl Widget for LeafWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _ev: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "LeafWidget"
    }
}

fn leaf() -> LeafWidget {
    LeafWidget {
        bounds: openapp_geo::space::Rect {
            origin: Point::new(0.0, 0.0),
            size: Size {
                width: 100.0,
                height: 30.0,
            },
        },
    }
}

fn container(child: Box<dyn Widget>) -> ContainerNode {
    ContainerNode::new(
        openapp_geo::space::Rect {
            origin: Point::new(5.0, 5.0),
            size: Size {
                width: 200.0,
                height: 200.0,
            },
        },
        child,
    )
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=container-mounted-embedded-widget-arena-reachability
#[test]
fn container_mounted_embedded_widget_is_arena_reachable() {
    on_main(|| {
        // Mount the container node DIRECTLY into the arena — it is a
        // plain Widget; no SceneView involved. This is the honest home
        // of the embedding capability: the recursion is
        //   arena.insert_dyn(ContainerNode)
        //     → ContainerNode::register_children
        //       → arena.insert_dyn(LeafWidget)
        let mut arena = WidgetArena::new();
        let (container_id, _) = arena.insert_dyn(Box::new(container(Box::new(leaf()))));

        assert!(
            arena.get(container_id).is_some(),
            "container node must be reachable in arena"
        );

        let mut kids: Vec<WidgetId> = Vec::new();
        arena.get(container_id).unwrap().children(&mut kids);
        assert_eq!(
            kids.len(),
            1,
            "ContainerNode must expose its embedded leaf via Widget::children"
        );
        let leaf_ref = arena.get(kids[0]).expect(
            "a widget embedded in a container node MUST be reachable via the \
             SAME arena every other widget lives in — the widget-tree \
             embedding contract",
        );
        assert_eq!(leaf_ref.type_name(), "LeafWidget");
        // The leaf's focusable bit reaches the framework-wide dispatcher
        // via arena.get() — identical to a top-level widget.
        assert!(
            leaf_ref.is_focusable(),
            "embedded leaf participates in the framework-wide focus \
             dispatch via the standard arena lookup"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=contract-pin; mechanism=scene-mounted-nodes-stay-out-of-the-arena
#[test]
fn scene_mounted_nodes_stay_out_of_the_arena() {
    on_main(|| {
        // Mount the SAME node type as canvas content instead: the
        // SceneView is a leaf at the arena layer, so registering it
        // contributes NOTHING below it — neither the container node nor
        // its embedded leaf enter the arena (they are painted/hit-tested
        // by the SceneView's own viewport-composed walks).
        let view: SceneView<ContainerNode> = SceneView::new();
        view.push(container(Box::new(leaf())));

        let mut arena = WidgetArena::new();
        let (sv_id, _) = arena.insert_dyn(Box::new(view));

        assert!(
            arena.get(sv_id).is_some(),
            "the SceneView itself is an ordinary arena widget"
        );
        let mut sv_children: Vec<WidgetId> = Vec::new();
        arena.get(sv_id).unwrap().children(&mut sv_children);
        assert!(
            sv_children.is_empty(),
            "canvas contract: a scene-mounted node contributes zero arena \
             children — SceneView is a leaf at the arena layer"
        );
        // Plain leaf scene nodes stay out of the arena too, and the
        // inline buffer survives registration (editable for life).
        let view2: SceneView<RectNode> = SceneView::new();
        view2.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
        view2.push(RectNode::rect(20.0, 0.0, 10.0, 10.0));
        let (sv2_id, _) = arena.insert_dyn(Box::new(view2));
        let mut ids: Vec<WidgetId> = Vec::new();
        arena.get(sv2_id).unwrap().children(&mut ids);
        assert!(
            ids.is_empty(),
            "leaf scene nodes never enter the arena (canvas contract)"
        );
    });
}
