#[test]
fn devtools_current_bound_channels_are_not_written_by_paint() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner");
    let mut findings = vec![];
    for file in [
        "window_widget.rs",
        "panes_widget/flame_graph.rs",
        "panes_widget/environment.rs",
        "panes_widget/event_log.rs",
        "panes_widget/record_replay.rs",
        "panes_widget/repaint_chain.rs",
        "panes_widget/frame.rs",
        "panes_widget/accessibility.rs",
        "panes_widget/fault.rs",
        "panes_widget/dirty_diff.rs",
        "panes_widget/hit_test.rs",
    ] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        for (line, text) in source.lines().enumerate() {
            if text.contains("last_painted_bounds:")
                || text.contains("bounds: Cell<Rect>")
                || text.contains("set_last_painted_bounds(")
            {
                findings.push(format!("{file}:{} {}", line + 1, text.trim()));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "bind canonical current bounds: {findings:?}"
    );
}
#[test]
fn devtools_first_solve_uses_supplied_width() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner/window_widget.rs"),
    )
    .unwrap();
    assert!(
        source.contains("self.active_workspace_id(own_solved_size.width)"),
        "first solve cannot read last paint or an unbound owner"
    );
    assert!(
        !source.contains("self.active_workspace_id();"),
        "children subscribes selection without guessing width"
    );
}
#[test]
fn devtools_live_trace_hit_identity_is_not_a_painted_frame_snapshot() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner/panes_widget");
    let mut findings = vec![];
    for (file, read) in [
        (
            "flame_graph.rs",
            "let painted = self.painted_bars.borrow();",
        ),
        (
            "repaint_chain.rs",
            "let chain = self.last_chain_spans.borrow();",
        ),
    ] {
        if std::fs::read_to_string(root.join(file))
            .unwrap()
            .contains(read)
        {
            findings.push(format!("{file}: {read}"));
        }
    }
    assert!(
        findings.is_empty(),
        "derive current trace hit geometry/identity: {findings:?}"
    );
}
