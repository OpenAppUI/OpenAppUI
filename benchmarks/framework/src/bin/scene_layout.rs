use openapp_geo::{
    space::{Committed, Local, Rect},
    Size,
};
use openapp_scene::{SceneNode, SceneNodeId, SceneNodeSemantics, SceneView};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use std::{hint::black_box, time::Instant};
struct Node {
    id: u64,
    label: String,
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
        Some(SceneNodeSemantics::new(
            SceneNodeId(self.id),
            self.label.clone(),
        ))
    }
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(
            (self.id % 10) as f32 * 60.,
            (self.id / 10) as f32 * 30.,
            50.,
            20.,
        )
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
struct Leaf;
impl Renderable for Leaf {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.,
            height: 20.,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
fn profile(runtime: &mut Runtime, size: Size) {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };
    #[derive(Default)]
    struct Stats {
        spans: HashMap<u64, &'static str>,
        totals: HashMap<&'static str, (u64, u64)>,
    }
    struct Collector(Arc<Mutex<Stats>>);
    impl openapp_trace::Subscriber for Collector {
        fn on_trace(&mut self, trace: openapp_trace::Trace<'_>) {
            match trace {
                openapp_trace::Trace::SpanEnter { id, name, .. } => {
                    self.0.lock().unwrap().spans.insert(id.as_u64(), name);
                }
                openapp_trace::Trace::SpanExit { id, duration_ns } => {
                    let mut stats = self.0.lock().unwrap();
                    if let Some(name) = stats.spans.remove(&id.as_u64()) {
                        let entry = stats.totals.entry(name).or_default();
                        entry.0 += 1;
                        entry.1 += duration_ns;
                    }
                }
                _ => {}
            }
        }
    }
    let stats = Arc::new(Mutex::new(Stats::default()));
    let prior = openapp_trace::set_subscriber(Box::new(Collector(stats.clone())));
    let start = Instant::now();
    runtime.layout(size);
    let elapsed = start.elapsed();
    openapp_trace::clear_subscriber();
    if let Some(prior) = prior {
        openapp_trace::set_subscriber(prior);
    }
    eprintln!(
        "profile width={} total_us={}",
        size.width,
        elapsed.as_micros()
    );
    let mut totals: Vec<_> = stats
        .lock()
        .unwrap()
        .totals
        .iter()
        .map(|(name, values)| (*name, *values))
        .collect();
    totals.sort_by_key(|(_, (_, ns))| std::cmp::Reverse(*ns));
    for (name, (count, ns)) in totals.into_iter().take(25) {
        eprintln!("{name}: calls={count} inclusive_us={}", ns / 1000);
    }
}

fn main() {
    println!("nodes,case,iterations,median_us,min_us,max_us");
    let profiling = std::env::args().any(|arg| arg == "--profile");
    for n in [10, 100, 500, 1000] {
        if profiling && n != 1000 {
            continue;
        }
        let scene = SceneView::with_nodes(
            (0..n)
                .map(|id| Node {
                    id,
                    label: format!("Node {id}"),
                })
                .collect(),
        )
        .with_widget_nodes(|_| Leaf);
        let mut runtime = Runtime::new(openapp_platform::WindowId::MAIN);
        let (id, _) = runtime.insert_dyn_scoped(Box::new(scene));
        runtime.set_root(id);
        for _ in 0..5 {
            runtime.layout(Size {
                width: 800.,
                height: 600.,
            });
        }
        assert!(
            runtime.arena().len() >= 1 + n as usize * 3,
            "native rows and their content must be mounted"
        );
        if profiling {
            profile(
                &mut runtime,
                Size {
                    width: 800.,
                    height: 600.,
                },
            );
            profile(
                &mut runtime,
                Size {
                    width: 801.,
                    height: 600.,
                },
            );
            continue;
        }
        for resize in [false, true] {
            let mut tick = 0;
            let mut run = || {
                tick += 1;
                runtime.layout(black_box(Size {
                    width: 800. + if resize { (tick % 2) as f32 } else { 0. },
                    height: 600.,
                }));
            };
            for _ in 0..5 {
                run();
            }
            let iterations = 10;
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
                "{n},{},{iterations},{:.3},{:.3},{:.3}",
                if resize { "resize" } else { "unchanged" },
                samples[3],
                samples[0],
                samples[6]
            );
        }
    }
}
