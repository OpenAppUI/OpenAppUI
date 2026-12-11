//! Source discriminator for one owned-root classifier and editor lookup.
fn editor_scans(src: &str) -> usize {
    strip_comments_and_strings(src)
        .matches("editor_id == id")
        .count()
}
#[test]
fn u4_16_source_controls() {
    assert_eq!(editor_scans("mount.editor_id == id"), 1);
    assert_eq!(
        editor_scans("// mount.editor_id == id\nlet text = \"editor_id == id\";"),
        0
    );
    assert_eq!(editor_scans("self.host_of_grid_editor(id)"), 0);
}
#[test]
fn u4_16_consumers_share_one_kind_and_one_editor_lookup() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let live = std::fs::read_to_string(root.join("runtime/live_roots.rs")).unwrap();
    let runtime = std::fs::read_to_string(root.join("runtime.rs")).unwrap();
    assert!(
        editor_scans(&(live.clone() + &runtime)) <= 1,
        "editor reverse scans survive in multiple consumers"
    );
    for signature in ["fn required_root_owner", "fn overlay_origin_of"] {
        let start = live.find(signature).unwrap();
        let body = &live[start..];
        assert!(
            body.split("\n    }")
                .next()
                .unwrap()
                .contains("owned_root_kind"),
            "{signature} must use the one classifier"
        );
    }
    let start = runtime.find("fn end_owned_root").unwrap();
    assert!(
        runtime[start..]
            .split("\n    }")
            .next()
            .unwrap()
            .contains("owned_root_kind"),
        "ending must use the one classifier"
    );
}
pub(crate) fn strip_comments_and_strings(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .code()
        .to_owned()
}
