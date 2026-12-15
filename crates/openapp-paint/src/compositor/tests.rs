use super::*;
use crate::{BackdropMaterial, Color, CompositionIsolation};
use openapp_geo::Affine;

fn id(slot: u64) -> NodeId {
    NodeId {
        slot,
        generation: 1,
    }
}
fn resource(slot: u64) -> ResourceId {
    ResourceId {
        slot,
        generation: 1,
        device_generation: 7,
    }
}
fn shape() -> Shape {
    Shape::rect(0., 0., 16., 16.)
}
fn node(slot: u64, viewport: bool) -> Node {
    Node::new(
        id(slot),
        shape(),
        if viewport {
            NodeKind::Viewport(resource(slot))
        } else {
            NodeKind::Segment(resource(slot))
        },
    )
}
fn scene(nodes: Vec<Node>, roots: &[u64]) -> Scene {
    Scene {
        width: 16,
        height: 16,
        scale: 1.,
        device_generation: 7,
        roots: roots.iter().map(|&s| id(s)).collect(),
        nodes,
    }
}
fn resources(colors: &[(u64, Color)]) -> Resources {
    colors
        .iter()
        .map(|&(s, c)| (resource(s), Raster::solid(1, 1, c).unwrap()))
        .collect()
}
fn render(scene: &Scene, resources: &Resources) -> Frame {
    execute(&plan(scene, resources).unwrap(), Default::default()).unwrap()
}
fn close(actual: LinearRgba, expected: LinearRgba) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert!((a - e).abs() < 1e-5, "{actual:?} != {expected:?}");
    }
}

#[test]
fn interleaved_trace_is_deterministic_and_storage_order_independent() {
    let mut group = Node::new(id(2), shape(), NodeKind::Group(vec![id(3), id(4)]));
    group.opacity = 0.5;
    let mut s = scene(
        vec![
            node(1, false),
            group,
            node(3, true),
            node(4, false),
            node(5, false),
        ],
        &[1, 2, 5],
    );
    let r = resources(&[
        (1, Color::rgb(255, 0, 0)),
        (3, Color::rgb(0, 0, 255)),
        (4, Color::rgb(0, 255, 0)),
        (5, Color::rgba(0, 0, 0, 0)),
    ]);
    let a = plan(&s, &r).unwrap();
    assert_eq!(
        a.trace(),
        &[
            TraceEvent::Segment(id(1)),
            TraceEvent::BeginGroup(id(2)),
            TraceEvent::Viewport(id(3)),
            TraceEvent::Segment(id(4)),
            TraceEvent::EndGroup(id(2)),
            TraceEvent::Segment(id(5))
        ]
    );
    s.nodes.reverse();
    let b = plan(&s, &r).unwrap();
    assert_eq!(a.trace(), b.trace());
    // A 50 % group of green over red composes in the encoded space, like Skia.
    let half = color::decode(0.5);
    close(render(&s, &r).pixel(8, 8).unwrap(), [half, half, 0., 1.]);
}

#[test]
fn nested_opacity_applies_once_to_combined_ui_and_viewport() {
    let mut outer = Node::new(id(1), shape(), NodeKind::Group(vec![id(2)]));
    outer.opacity = 0.5;
    let mut inner = Node::new(id(2), shape(), NodeKind::Group(vec![id(3), id(4)]));
    inner.opacity = 0.5;
    let s = scene(vec![outer, inner, node(3, false), node(4, true)], &[1]);
    let r = resources(&[(3, Color::rgb(255, 0, 0)), (4, Color::rgb(0, 0, 255))]);
    let p = plan(&s, &r).unwrap();
    assert_eq!(p.max_isolated_depth(), 2);
    close(
        execute(&p, Default::default())
            .unwrap()
            .pixel(8, 8)
            .unwrap(),
        [0., 0., 0.25, 0.25],
    );
}

#[test]
fn compatible_groups_do_not_allocate_offscreen_layers() {
    let s = scene(
        vec![
            Node::new(id(1), shape(), NodeKind::Group(vec![id(2)])),
            node(2, false),
        ],
        &[1],
    );
    let p = plan(&s, &resources(&[(2, Color::rgb(255, 0, 0))])).unwrap();
    assert_eq!(p.max_isolated_depth(), 0);
    assert_eq!(p.trace(), &[TraceEvent::Segment(id(2))]);
}

#[test]
fn material_samples_earlier_viewport_but_not_own_or_later_foreground() {
    let mut panel = Node::new(id(2), shape(), NodeKind::Group(vec![id(3)]));
    panel.material = BackdropMaterial::new(0., 0., Color::rgba(0, 0, 0, 0), Color::rgb(1, 2, 3));
    let mut text = node(3, false);
    text.shape = Shape::rect(0., 0., 4., 4.);
    let mut later = node(4, false);
    later.shape = Shape::rect(12., 12., 4., 4.);
    let s = scene(vec![node(1, true), panel, text, later], &[1, 2, 4]);
    let r = resources(&[
        (1, Color::rgb(255, 0, 0)),
        (3, Color::rgb(0, 255, 0)),
        (4, Color::rgb(0, 0, 255)),
    ]);
    let frame = render(&s, &r);
    close(frame.pixel(8, 8).unwrap(), [0.2126, 0.2126, 0.2126, 1.]);
    close(frame.pixel(1, 1).unwrap(), [0., 1., 0., 1.]);
    close(frame.pixel(14, 14).unwrap(), [0., 0., 1., 1.]);
}

#[test]
fn explicit_isolation_hides_parent_backdrop_from_descendants() {
    let mut group = Node::new(id(2), shape(), NodeKind::Group(vec![id(3)]));
    group.isolation = CompositionIsolation::Isolate;
    let mut panel = Node::new(id(3), shape(), NodeKind::Group(vec![]));
    panel.material = BackdropMaterial::new(0., 0., Color::rgba(0, 0, 0, 0), Color::rgb(0, 0, 0));
    let s = scene(vec![node(1, false), group, panel], &[1, 2]);
    let r = resources(&[(1, Color::rgb(255, 0, 0))]);
    assert!(plan(&s, &r)
        .unwrap()
        .trace()
        .contains(&TraceEvent::Backdrop {
            node: id(3),
            scope: Some(id(2))
        }));
    close(render(&s, &r).pixel(8, 8).unwrap(), [1., 0., 0., 1.]);
}

#[test]
fn material_on_isolated_group_root_samples_parent_before_group_opacity() {
    let mut group = Node::new(id(2), shape(), NodeKind::Group(vec![]));
    group.opacity = 0.5;
    group.material = BackdropMaterial::new(0., 0., Color::rgba(0, 0, 0, 0), Color::rgb(0, 0, 0));
    let s = scene(vec![node(1, true), group], &[1, 2]);
    let r = resources(&[(1, Color::rgb(255, 0, 0))]);
    let p = plan(&s, &r).unwrap();
    assert_eq!(
        &p.trace()[1..],
        &[
            TraceEvent::Backdrop {
                node: id(2),
                scope: None
            },
            TraceEvent::BeginGroup(id(2)),
            TraceEvent::EndGroup(id(2))
        ]
    );
    // The material's gray (luminance of red) mixes with red at 50 % in the
    // encoded space, like a Skia layer.
    let gray = color::encode(0.2126);
    close(
        render(&s, &r).pixel(8, 8).unwrap(),
        [
            color::decode(0.5 + 0.5 * gray),
            color::decode(0.5 * gray),
            color::decode(0.5 * gray),
            1.,
        ],
    );
}

#[test]
fn blur_samples_beyond_output_clip_and_never_blurs_foreground() {
    let mut source = node(1, true);
    source.shape = Shape::rect(0., 0., 8., 16.);
    let mut panel = Node::new(
        id(2),
        Shape::rect(8., 0., 8., 16.),
        NodeKind::Group(vec![id(3)]),
    );
    panel.material = BackdropMaterial::new(1., 1., Color::rgba(0, 0, 0, 0), Color::rgb(0, 0, 0));
    let mut foreground = node(3, false);
    foreground.shape = Shape::rect(9., 6., 1., 1.);
    let s = scene(vec![source, panel, foreground], &[1, 2]);
    let r = resources(&[(1, Color::rgb(255, 0, 0)), (3, Color::rgb(0, 255, 0))]);
    let f = render(&s, &r);
    // Analytic normalized sigma=1, radius=3 Gaussian half-plane edge.
    close(f.pixel(8, 8).unwrap(), [0.30047486, 0., 0., 0.30047486]);
    close(f.pixel(9, 6).unwrap(), [0., 1., 0., 1.]);
    close(f.pixel(7, 8).unwrap(), [1., 0., 0., 1.]);
    close(f.pixel(11, 8).unwrap(), [0.; 4]);
}

#[test]
fn shared_clip_and_transform_survive_ui_viewport_boundaries() {
    let mut group = Node::new(
        id(1),
        Shape::rect(0., 0., 8., 8.),
        NodeKind::Group(vec![id(2), id(3)]),
    );
    group.transform = Affine::translate(4., 4.);
    group.clip = Some(Shape::rect(0., 0., 4., 8.));
    group.opacity = 0.5;
    let s = scene(vec![group, node(2, false), node(3, true)], &[1]);
    let f = render(
        &s,
        &resources(&[(2, Color::rgb(255, 0, 0)), (3, Color::rgb(0, 0, 255))]),
    );
    close(f.pixel(5, 5).unwrap(), [0., 0., 0.5, 0.5]);
    close(f.pixel(9, 5).unwrap(), [0.; 4]);
    close(f.pixel(2, 2).unwrap(), [0.; 4]);
}

#[test]
fn plan_snapshots_resources_and_full_repaint_erases_removed_nodes() {
    let mut s = scene(vec![node(1, false)], &[1]);
    let mut r = resources(&[(1, Color::rgb(255, 0, 0))]);
    let p = plan(&s, &r).unwrap();
    r.insert(
        resource(1),
        Raster::solid(1, 1, Color::rgb(0, 0, 255)).unwrap(),
    );
    close(
        execute(&p, Default::default())
            .unwrap()
            .pixel(8, 8)
            .unwrap(),
        [1., 0., 0., 1.],
    );
    s.nodes.clear();
    s.roots.clear();
    close(render(&s, &r).pixel(8, 8).unwrap(), [0.; 4]);
}

#[test]
fn invalid_graphs_and_stale_generations_fail_deterministically() {
    let r = resources(&[(1, Color::rgb(0, 0, 0))]);
    assert_eq!(
        plan(&scene(vec![node(1, false), node(1, false)], &[1]), &r).unwrap_err(),
        SceneError::DuplicateNode(id(1))
    );
    assert_eq!(
        plan(
            &scene(
                vec![Node::new(id(1), shape(), NodeKind::Group(vec![id(1)]))],
                &[1]
            ),
            &r
        )
        .unwrap_err(),
        SceneError::ReusedNode(id(1))
    );
    assert_eq!(
        plan(&scene(vec![node(1, false)], &[2]), &r).unwrap_err(),
        SceneError::MissingNode(id(2))
    );
    assert_eq!(
        plan(&scene(vec![node(1, false)], &[1, 1]), &r).unwrap_err(),
        SceneError::ReusedNode(id(1))
    );
    assert_eq!(
        plan(&scene(vec![node(1, false)], &[]), &r).unwrap_err(),
        SceneError::UnreachableNode(id(1))
    );
    let mut s = scene(vec![node(1, false)], &[1]);
    s.device_generation = 8;
    assert_eq!(
        plan(&s, &r).unwrap_err(),
        SceneError::StaleDevice(resource(1))
    );
    s.device_generation = 7;
    s.roots[0].generation = 2;
    assert_eq!(
        plan(&s, &r).unwrap_err(),
        SceneError::MissingNode(NodeId {
            slot: 1,
            generation: 2
        })
    );
    assert_eq!(
        plan(
            &scene(vec![node(1, false)], &[1]),
            &Resources::<Raster>::new()
        )
        .unwrap_err(),
        SceneError::MissingResource(resource(1))
    );
}

#[test]
fn invalid_transforms_fail_before_reference_allocation() {
    for transform in [
        Affine::scale(0., 1.),
        Affine::translate(f32::NAN, 0.),
        Affine::scale(f32::INFINITY, 1.),
        Affine::scale(1e30, 1e30),
    ] {
        let mut n = node(1, false);
        n.transform = transform;
        assert_eq!(
            plan(&scene(vec![n], &[1]), &resources(&[(1, Color::default())])).unwrap_err(),
            SceneError::InvalidTransform(id(1))
        );
    }
}

#[test]
fn fallback_is_opaque_and_memory_limits_fail_before_rendering() {
    let mut n = Node::new(id(1), shape(), NodeKind::Group(vec![]));
    n.material = BackdropMaterial::new(64., 1., Color::rgba(0, 0, 0, 0), Color::rgba(0, 255, 0, 3));
    let p = plan(&scene(vec![n], &[1]), &Resources::<Raster>::new()).unwrap();
    let options = ReferenceOptions {
        opaque_materials: true,
        max_blur_radius: 0,
        ..Default::default()
    };
    close(
        execute(&p, options).unwrap().pixel(8, 8).unwrap(),
        [0., 1., 0., 1.],
    );
    assert_eq!(
        execute(
            &p,
            ReferenceOptions {
                max_live_bytes: 0,
                ..Default::default()
            }
        )
        .unwrap_err(),
        SceneError::ResourceLimit
    );
    assert_eq!(
        execute(
            &p,
            ReferenceOptions {
                max_blur_radius: 0,
                ..Default::default()
            }
        )
        .unwrap_err(),
        SceneError::ResourceLimit
    );
}

#[test]
fn encoded_premultiplied_color_is_unpremultiplied_before_decoding() {
    let half = 128. / 255.;
    close(
        super::color::from_encoded([128, 0, 0, 128]),
        [half, 0., 0., half],
    );
    close(
        super::color::from_encoded([64, 0, 0, 128]),
        [0.21404114 * half, 0., 0., half],
    );
    close(super::color::from_encoded([0, 0, 0, 0]), [0.; 4]);
    assert_eq!(
        Raster::from_encoded_premultiplied(1, 1, &[[255, 0, 0, 0]]).unwrap_err(),
        SceneError::InvalidRaster
    );
}

#[test]
fn external_submissions_survive_abandon_until_retirement() {
    let mut state = FrameLifecycle::new(7);
    assert!(state.present().is_err());
    assert!(state.acquire(6).is_err());
    state.acquire(7).unwrap();
    state.submit().unwrap();
    state.abandon().unwrap();
    assert!(state.needs_retirement());
    assert!(state.acquire(7).is_err());
    state.complete().unwrap();
    state.acquire(7).unwrap();
    state.submit().unwrap();
    state.present().unwrap();
    assert!(state.acquire(7).is_err());
    state.complete().unwrap();
    state.acquire(7).unwrap();
    state.abandon().unwrap();
    assert!(!state.needs_retirement());
    state.acquire(7).unwrap();
}

#[test]
fn identity_material_does_not_composite_transparent_backdrop_twice() {
    for opacity in [1., 0.5] {
        let mut material = Node::new(id(2), shape(), NodeKind::Group(vec![]));
        material.opacity = opacity;
        material.material =
            BackdropMaterial::new(0., 1., Color::rgba(0, 0, 0, 0), Color::rgb(0, 0, 0));
        let s = scene(vec![node(1, true), material], &[1, 2]);
        let r = resources(&[(1, Color::rgba(255, 0, 0, 128))]);
        close(
            render(&s, &r).pixel(8, 8).unwrap(),
            [128. / 255., 0., 0., 128. / 255.],
        );
    }
}

#[test]
fn blur_support_uses_window_scale_not_node_scale() {
    let mut material = Node::new(id(1), shape(), NodeKind::Group(vec![]));
    material.transform = Affine::scale(2., 2.);
    material.material = BackdropMaterial::new(1., 1., Color::default(), Color::default());
    let mut s = scene(vec![material], &[1]);
    let options = ReferenceOptions {
        max_blur_radius: 3,
        ..Default::default()
    };
    assert!(execute(&plan(&s, &Resources::<Raster>::new()).unwrap(), options).is_ok());
    s.scale = 2.;
    assert_eq!(
        execute(&plan(&s, &Resources::<Raster>::new()).unwrap(), options).unwrap_err(),
        SceneError::ResourceLimit
    );
}

#[test]
fn rounded_output_and_nested_depth_limits_are_enforced() {
    let mut n = node(1, false);
    n.shape.radius = 8.;
    let f = render(
        &scene(vec![n], &[1]),
        &resources(&[(1, Color::rgb(255, 0, 0))]),
    );
    close(f.pixel(0, 0).unwrap(), [0.; 4]);
    close(f.pixel(8, 8).unwrap(), [1., 0., 0., 1.]);
    let nodes = (0..=130)
        .map(|slot| {
            Node::new(
                id(slot),
                shape(),
                NodeKind::Group(if slot < 130 {
                    vec![id(slot + 1)]
                } else {
                    vec![]
                }),
            )
        })
        .collect();
    assert_eq!(
        plan(&scene(nodes, &[0]), &Resources::<Raster>::new()).unwrap_err(),
        SceneError::ResourceLimit
    );
}
