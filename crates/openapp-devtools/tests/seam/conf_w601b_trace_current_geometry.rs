#[test]
fn current_trace_hit_consumers_use_the_live_derived_result() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/inner/panes_widget");
    // Whitespace-free, so a needle reads the same whatever rustfmt's spacing.
    let squash = |s: &str| s.split_whitespace().collect::<String>();
    let flame = squash(&std::fs::read_to_string(root.join("flame_graph.rs")).unwrap());
    let chain = squash(&std::fs::read_to_string(root.join("repaint_chain.rs")).unwrap());
    assert!(
        !flame.contains(&squash("let painted = self.painted_bars.borrow();")),
        "current hits cannot depend on prior paint"
    );
    assert!(
        !flame.contains(&squash(
            "let detailed = self.painted_bars_detailed.borrow();"
        )),
        "current frame-parent resolution cannot depend on prior paint"
    );
    assert!(
        !chain.contains(&squash("last_chain_spans:")),
        "row identity is part of the shared current result"
    );
    for (name, source) in [("Flame", flame), ("Repaint", chain)] {
        assert!(
            source.contains(&squash("GeometryMount::derived(")),
            "{name} binds the real derived output"
        );
        assert!(
            source.contains(&squash("let _=epoch.get();")),
            "{name} reads the canonical epoch dependency"
        );
    }
}
#[test]
fn pure_flame_query_does_not_write_controller_or_paint() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/inner/panes_widget/flame_graph_paint.rs"),
    )
    .unwrap();
    let start = source
        .find("pub(super) fn current_flame_geometry(")
        .expect("pure current producer");
    let end = source[start..]
        .find("const LABEL_MIN_WIDTH")
        .expect("the label-width const follows the producer")
        + start;
    let query = &source[start..end];
    for forbidden in [".set(", "scroll_to(", "ctx.painter", "prepare_geometry("] {
        assert!(
            !query.contains(forbidden),
            "derive must not perform {forbidden}"
        );
    }
}
