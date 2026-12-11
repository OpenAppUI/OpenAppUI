#[test]
fn native_overlay_callback_is_a_restricted_window_program() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src");
    let runtime = std::fs::read_to_string(root.join("runtime.rs")).unwrap();
    let declaration = runtime
        .split("pub fn set_devtools_overlay_paint_callback(")
        .nth(1)
        .unwrap()
        .split('{')
        .next()
        .unwrap();
    assert!(
        declaration.contains("NativeOverlayCtx") && !declaration.contains("PaintCtx"),
        "native stage must not expose a raw widget paint context"
    );
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner/overlays.rs"),
    )
    .unwrap();
    for kind in [
        "FpsOverlay",
        "HitTestOverlay",
        "BoundsOverlay",
        "DirtyRegionOverlay",
    ] {
        assert!(
            !source.contains(&format!("impl Renderable for {kind}")),
            "{kind} is a native overlay program, not a committed widget"
        );
    }
    assert!(
        source.contains("let viewport = ctx.viewport();"),
        "native viewport is supplied, never root-bound fallback"
    );
}
