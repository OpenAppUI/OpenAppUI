//! Publication invariants pinned before replacing the full mapping snapshot.
use super::tests_support::on_main;
use super::*;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_geo::Affine;
type ScrollPoint = openapp_geo::space::Point<openapp_geo::space::Content>;
use openapp_platform::Modifiers;
struct Inputs {
    transform: Signal<Affine>,
    scroll: Signal<ScrollPoint>,
    clip: Signal<f32>,
    skip: Signal<bool>,
    sticky: Signal<bool>,
}
impl Inputs {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            transform: Signal::new(Affine::IDENTITY),
            scroll: Signal::new(ScrollPoint::ZERO),
            clip: Signal::new(100.0),
            skip: Signal::new(false),
            sticky: Signal::new(false),
        })
    }
}
struct Node(Rc<Inputs>);
impl crate::Renderable for Node {
    fn paint(
        &self,
        _: &mut crate::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl crate::Widget for Node {
    fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
        Some(crate::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn mapping(&self) -> crate::Mapping {
        use crate::MappingValue;
        crate::Mapping::new()
            .transform(self.0.transform.clone())
            .child_scroll(MappingValue::<ScrollPoint>::from(self.0.scroll.clone()).map(Some))
            .clip(
                MappingValue::<f32>::from(self.0.clip.clone()).with_bounds(|height, b| {
                    Some(crate::ChildClip::square(Rect::new(
                        b.origin.x,
                        b.origin.y,
                        b.size.width,
                        height,
                    )))
                }),
            )
            .skip_hits(self.0.skip.clone())
            .sticky(
                MappingValue::<bool>::from(self.0.sticky.clone())
                    .map(|sticky| sticky.then_some(crate::StickyEdge::Top)),
            )
    }
}
fn setup() -> (Runtime, Rc<Inputs>, WidgetId) {
    let mut rt = Runtime::new(WindowId::MAIN);
    let inputs = Inputs::new();
    let id = rt.arena_mut().insert_dyn(Box::new(Node(inputs.clone()))).0;
    rt.set_root(id);
    rt.bounds.insert(id, Rect::new(10.0, 20.0, 100.0, 100.0));
    rt.commit_mapping_geometry_generation();
    (rt, inputs, id)
}
macro_rules! change_test {
    ($name:ident,$change:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                let (mut rt, inputs, _) = setup();
                let before = rt.bounds.generation();
                ($change)(&inputs);
                rt.commit_mapping_geometry_generation();
                assert!(rt.bounds.generation() > before);
                let after = rt.bounds.generation();
                rt.commit_mapping_geometry_generation();
                assert_eq!(
                    rt.bounds.generation(),
                    after,
                    "unchanged publication must stabilize"
                );
            });
        }
    };
}
change_test!(transform_change_without_mouse, |i: &Inputs| i
    .transform
    .set(Affine::translate(7.0, 13.0)));
change_test!(scroll_change_without_mouse, |i: &Inputs| i
    .scroll
    .set(ScrollPoint::new(3.0, 11.0)));
change_test!(clip_change_without_mouse, |i: &Inputs| i.clip.set(50.0));
change_test!(visibility_change_without_mouse, |i: &Inputs| i
    .skip
    .set(true));
change_test!(sticky_change_without_mouse, |i: &Inputs| i.sticky.set(true));
#[test]
fn equal_signal_write_does_not_advance_mapping() {
    on_main(|| {
        let (mut rt, i, _) = setup();
        let before = rt.bounds.generation();
        i.scroll.set(ScrollPoint::ZERO);
        rt.commit_mapping_geometry_generation();
        assert_eq!(before, rt.bounds.generation());
    });
}
#[test]
fn unrelated_signal_does_not_advance_mapping() {
    on_main(|| {
        let (mut rt, _, _) = setup();
        let before = rt.bounds.generation();
        Signal::new(0).set(1);
        rt.commit_mapping_geometry_generation();
        assert_eq!(before, rt.bounds.generation());
    });
}
#[test]
fn excluded_node_no_longer_contributes_mapping() {
    on_main(|| {
        let (mut rt, i, id) = setup();
        rt.arena.borrow().enqueue_drop(id);
        rt.commit_mapping_geometry_generation();
        let before = rt.bounds.generation();
        i.skip.set(true);
        rt.commit_mapping_geometry_generation();
        assert_eq!(before, rt.bounds.generation());
        // The drain empties the pending set (the test keeps the node mounted).
        assert_eq!(rt.arena.borrow().take_dropping(), vec![id]);
        rt.commit_mapping_geometry_generation();
        assert!(rt.bounds.generation() > before);
    });
}
#[test]
fn absent_bounds_no_longer_contribute_mapping() {
    on_main(|| {
        let (mut rt, i, id) = setup();
        rt.bounds.remove(id);
        rt.commit_mapping_geometry_generation();
        let before = rt.bounds.generation();
        i.clip.set(1.0);
        rt.commit_mapping_geometry_generation();
        assert_eq!(before, rt.bounds.generation());
    });
}
#[test]
fn mapping_reads_do_not_flush_user_deriveds() {
    on_main(|| {
        let (mut rt, i, _) = setup();
        let calls = Rc::new(Cell::new(0));
        let out = calls.clone();
        let signal = i.skip.clone();
        let _derived = openapp_signals::derived(move || {
            out.set(out.get() + 1);
            signal.get()
        });
        SignalRuntime::flush();
        let before = calls.get();
        i.skip.set(true);
        rt.commit_mapping_geometry_generation();
        assert_eq!(before, calls.get());
    });
}

#[test]
fn repeated_dispatch_with_active_pointer_reuses_mapping() {
    on_main(|| {
        let (mut rt, _, _) = setup();
        let _ = rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(30.0, 40.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let before = rt.arena.borrow().mappings.evaluations.get();
        for _ in 0..32 {
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(30.0, 40.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        }
        assert_eq!(rt.arena.borrow().mappings.evaluations.get(), before);
    });
}
#[test]
fn runtime_drop_retires_mapping_even_with_retained_arena() {
    on_main(|| {
        let (rt, inputs, id) = setup();
        let arena = rt.arena.clone();
        drop(rt);
        inputs.skip.set(true);
        assert_eq!(
            arena.borrow().mapping_for(id, Rect::default()),
            crate::ResolvedMapping::default()
        );
    });
}
