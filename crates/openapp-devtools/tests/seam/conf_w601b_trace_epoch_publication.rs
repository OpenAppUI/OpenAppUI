#[test]
fn trace_epoch_dependency_is_published_at_existing_guarded_wake_seam() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner");
    let source = std::fs::read_to_string(root.join("window.rs")).unwrap();
    assert!(
        source.contains("publish_trace_epoch(current);"),
        "existing wake seam must publish the real epoch"
    );
    let publication = source
        .split("fn publish_trace_epoch(epoch: u64)")
        .nth(1)
        .expect("one canonical publisher")
        .split("/// phase4.7c")
        .next()
        .unwrap();
    assert!(
        publication.contains("DevToolsScopeGuard::new()"),
        "never self-advance from signal::set"
    );
    assert!(
        publication.contains("weak.borrow().upgrade()"),
        "bridge may not own consumers"
    );
    for file in ["flame_graph.rs", "repaint_chain.rs"] {
        let pane = std::fs::read_to_string(root.join("panes_widget").join(file)).unwrap();
        assert!(
            pane.contains("trace_epoch: std::rc::Rc<crate::inner::window::TraceEpochPublication>"),
            "{file} owns the canonical dependency"
        );
    }
}
