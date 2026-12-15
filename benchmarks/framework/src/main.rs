use openapp_geo::{
    space::{Point, Rect},
    BoxConstraints, Measured, Size,
};
use openapp_scene::{SceneNode, SceneView};
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widget::{PaintCtx, Renderable, Widget};
use std::{hint::black_box, time::Instant};

fn bench(name: &str, iterations: usize, mut run: impl FnMut()) {
    if std::env::args()
        .nth(1)
        .is_some_and(|filter| !name.contains(&filter))
    {
        return;
    }
    for _ in 0..20 {
        run();
    }
    let mut samples = Vec::new();
    for _ in 0..7 {
        let start = Instant::now();
        for _ in 0..iterations {
            run();
        }
        samples.push(start.elapsed().as_secs_f64() * 1e6 / iterations as f64);
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name},{iterations},{:.3},{:.3},{:.3}",
        samples[3], samples[0], samples[6]
    );
}

struct Node(i32, u64);
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<openapp_geo::space::Committed>) {}
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for Node {
    fn scene_semantics(&self) -> Option<openapp_scene::SceneNodeSemantics> {
        Some(openapp_scene::SceneNodeSemantics::new(
            openapp_scene::SceneNodeId(self.1),
            "",
        ))
    }
    fn paint_scene(
        &self,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: Rect<openapp_geo::space::Local>,
    ) {
    }
    fn scene_bounds(&self) -> Rect<openapp_geo::space::Local> {
        black_box(Rect::new(0., 0., 10., 10.))
    }
    fn z_index(&self) -> i32 {
        black_box(self.0)
    }
}

fn main() {
    println!("case,iterations,median_us,min_us,max_us");
    for n in [100, 1000, 10000] {
        let source = Signal::new(0_u64);
        let consumers: Vec<_> = (0..n)
            .map(|i| {
                let source = source.clone();
                derived(move || source.get() + i as u64)
            })
            .collect();
        let mut tick = 0;
        bench(&format!("reactive_fanout_{n}"), 100, || {
            tick += 1;
            source.set(tick);
            SignalRuntime::flush();
            for consumer in &consumers {
                black_box(consumer.get());
            }
        });
    }
    bench("text_measure_taffy_callback", 10000, || {
        black_box(openapp_layout::measure_text(
            BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: 200.,
                    height: 600.,
                },
            },
            Box::new(|input| {
                Measured::new(Size {
                    width: input.width.unwrap_or(400.).min(400.),
                    height: 40.,
                })
            }),
        ));
    });
    for n in [10, 100, 1000] {
        let mut extents = vec![0.; n];
        let mins = vec![10.; n];
        let weights: Vec<_> = (0..n).map(|i| (i % 7 + 1) as f32).collect();
        bench(&format!("pane_layout_{n}"), 2000, || {
            openapp_layout::panes::resolve_pane_extents(
                &mut extents,
                black_box(n as f32 * 30.),
                &mins,
                &weights,
            );
            black_box(&extents);
        });
    }
    for n in [100, 1000, 10000] {
        for pattern in ["sorted", "layers", "shuffled"] {
            let view = SceneView::new();
            view.set_nodes(
                (0..n)
                    .map(|i| {
                        Node(
                            match pattern {
                                "sorted" => i,
                                "layers" => i % 5,
                                _ => (i * 7919) % n,
                            },
                            i as u64,
                        )
                    })
                    .collect(),
            );
            for (kind, point) in [("hit", Point::new(5., 5.)), ("miss", Point::new(20., 20.))] {
                assert_eq!(view.hit_test_scene_object(point).is_some(), kind == "hit");
                bench(&format!("scene_{pattern}_{kind}_{n}"), 200, || {
                    black_box(view.hit_test_scene_object(black_box(point)));
                });
            }
        }
    }
}
