//! Required scene draw boundary; no runtime test can make a Local payload
//! satisfy a Committed contract merely because its numbers coincide.
#[test]
fn scene_canvas_has_a_typed_entry_and_canonical_owner() {
    let node = include_str!("../../src/scene_node.rs");
    let view = include_str!("../../src/scene_view.rs");
    assert!(
        node.contains("fn paint_scene("),
        "SceneNode lacks its actual Local drawing entry"
    );
    assert!(node.contains("bounds: Rect<Local>"));
    assert!(view.contains("ctx.with_local_ctx(&self.control.geometry"));
    let control = include_str!("../../src/scene_controls.rs");
    assert!(control.contains("geometry: openapp_widget::GeometryBounds"));
    assert!(view.contains("node.paint_scene(local, node_bounds)"));
    assert!(
        !view.contains("node.paint(ctx, node_bounds)"),
        "scene coordinates crossed the committed Renderable door"
    );
    assert!(
        !view.contains("last_painted_bounds:"),
        "input must read the same canonical owner allocation"
    );
}
