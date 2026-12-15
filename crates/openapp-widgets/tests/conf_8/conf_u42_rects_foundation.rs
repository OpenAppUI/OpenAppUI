//! U4-2 a: strips must have a common two-dimensional item inverse.
#![forbid(unsafe_code)]

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-shape-arm; mechanism=ItemGeometry supplies Rects geometry and all three forward/exact/clamped operations, avoiding a private strip hit inverse
#[test]
fn item_geometry_has_the_rects_recipe() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = std::fs::read_to_string(root.join("crates/openapp-widget/src/items.rs")).unwrap();
    let lexed = xtask::walk::lex(&source).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        code.contains("Rects {"),
        "[U4-2 a] no shared Rects item geometry"
    );
    assert!(
        code.matches("Self::Rects { rects }").count() >= 3,
        "[U4-2 a] Rects does not supply all three geometry operations"
    );
}
