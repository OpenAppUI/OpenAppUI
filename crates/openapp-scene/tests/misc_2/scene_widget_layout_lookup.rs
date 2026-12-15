use openapp_geo::{
    space::{Committed, Local, Rect},
    Size, WidgetId,
};
use openapp_scene::{SceneNode, SceneNodeId, SceneNodeSemantics, SceneView};
use openapp_widget::{MountCtx, PaintCtx, Renderable, Runtime, Widget};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

struct Node {
    id: u64,
    x: f32,
    reads: Rc<Cell<usize>>,
}
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for Node {
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        self.reads.set(self.reads.get() + 1);
        Some(SceneNodeSemantics::new(
            SceneNodeId(self.id),
            format!("Node {}", self.id),
        ))
    }
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(self.x, 10., 40., 20.)
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
struct Leaf {
    key: SceneNodeId,
    mounted: Rc<RefCell<HashMap<SceneNodeId, WidgetId>>>,
}
impl Renderable for Leaf {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Leaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.,
            height: 20.,
        }))
    }
    fn mount(&self, ctx: &MountCtx<'_>) {
        self.mounted.borrow_mut().insert(self.key, ctx.widget_id());
    }
}

#[test]
fn warmed_mounted_layout_has_linear_semantic_lookup_work() {
    crate::common::on_main(|| {
        const N: usize = 128;
        let reads = Rc::new(Cell::new(0));
        let mounted = Rc::new(RefCell::new(HashMap::new()));
        let recorded = mounted.clone();
        let scene = SceneView::with_nodes(
            (0..N)
                .map(|id| Node {
                    id: id as u64,
                    x: id as f32 * 50.,
                    reads: reads.clone(),
                })
                .collect(),
        )
        .with_widget_nodes(move |key| Leaf {
            key,
            mounted: recorded.clone(),
        });
        let mut runtime = Runtime::new(openapp_platform::WindowId::MAIN);
        let (root, _) = runtime.insert_dyn_scoped(Box::new(scene));
        runtime.set_root(root);
        for _ in 0..5 {
            runtime.layout(Size {
                width: 800.,
                height: 600.,
            });
        }
        assert_eq!(mounted.borrow().len(), N);
        reads.set(0);
        let trace = openapp_trace::TestSubscriber::install();
        runtime.layout(Size {
            width: 801.,
            height: 600.,
        });
        let solves = trace
            .subscriber()
            .records()
            .iter()
            .filter(|record| {
                record.kind == openapp_trace::TraceKind::SpanEnter
                    && record.name == "layout::taffy_compute"
            })
            .count();
        assert!(
            (1..=8).contains(&solves),
            "{solves} Taffy solves for {N} independent nodes; work must follow depth, not width"
        );
        let retention_scans: u64 = trace
            .subscriber()
            .records()
            .iter()
            .filter(|record| record.name == "layout::prescan_retention")
            .flat_map(|record| record.fields.iter())
            .filter_map(|(name, value)| match (name.as_str(), value) {
                ("entries_scanned", openapp_trace::OwnedFieldValue::U64(count)) => Some(*count),
                _ => None,
            })
            .sum();
        assert!(
            (1..=3 * N as u64).contains(&retention_scans),
            "{retention_scans} retained entries scanned for {N} nodes; retirement must be linear"
        );
        for (key, id) in mounted.borrow().iter() {
            let rect = runtime.bounds_for_test_support().get(*id).unwrap();
            assert_eq!(rect, Rect::new(key.0 as f32 * 50., 10., 40., 20.));
        }
        assert!(
            reads.get() <= 32 * N,
            "{} semantic reads for {N} nodes: repeated full-list searches returned",
            reads.get()
        );
    });
}

#[test]
fn mounted_content_tracks_reorder_replacement_and_removal_without_remounting() {
    crate::common::on_main(|| {
        let reads = Rc::new(Cell::new(0));
        let nodes = |spec: &[(u64, f32)]| {
            spec.iter()
                .map(|&(id, x)| Node {
                    id,
                    x,
                    reads: reads.clone(),
                })
                .collect()
        };
        let mounted = Rc::new(RefCell::new(HashMap::new()));
        let recorded = mounted.clone();
        let builds = Rc::new(Cell::new(0));
        let built = builds.clone();
        let scene =
            SceneView::with_nodes(nodes(&[(1, 10.), (2, 80.)])).with_widget_nodes(move |key| {
                built.set(built.get() + 1);
                Leaf {
                    key,
                    mounted: recorded.clone(),
                }
            });
        let mut runtime = Runtime::new(openapp_platform::WindowId::MAIN);
        let (root, _) = runtime.insert_dyn_scoped(Box::new(scene));
        runtime.set_root(root);
        let size = Size {
            width: 300.,
            height: 200.,
        };
        let mut painter = openapp_paint::test_support::MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], size, &mut painter);
        }
        let first = mounted.borrow()[&SceneNodeId(1)];
        let second = mounted.borrow()[&SceneNodeId(2)];
        assert_eq!(runtime.native_bounds_for_test(first).unwrap().origin.x, 10.);
        assert_eq!(
            runtime.native_bounds_for_test(second).unwrap().origin.x,
            80.
        );
        for (spec, x1, x2) in [
            (vec![(2, 120.), (1, 30.)], Some(30.), 120.),
            (vec![(2, 180.)], None, 180.),
            (vec![(2, 220.)], None, 220.),
        ] {
            {
                let arena = runtime.arena();
                let scene = (arena.get(root).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<SceneView<Node>>()
                    .unwrap();
                scene.set_nodes(nodes(&spec));
            }
            for _ in 0..2 {
                runtime.tick(&[], size, &mut painter);
            }
            if let Some(x) = x1 {
                assert_eq!(runtime.native_bounds_for_test(first).unwrap().origin.x, x);
            } else {
                assert!(runtime.arena().get(first).is_none());
            }
            assert_eq!(runtime.native_bounds_for_test(second).unwrap().origin.x, x2);
            assert_eq!(mounted.borrow()[&SceneNodeId(2)], second);
            assert_eq!(
                builds.get(),
                2,
                "surviving content must retain its widget identity"
            );
        }
    });
}
