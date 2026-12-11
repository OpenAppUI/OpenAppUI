//! The shadow / border / outline constructors share one argument order:
//! geometry first, colour last (`ShadowStyle::new(offset, blur, spread,
//! color)`, `Border::new(width, style, color)`, `Outline::new(width, offset,
//! color)`). The resolved paint shadow follows it.

#[test]
fn paint_shadow_new_takes_geometry_first_and_colour_last() {
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/shadow.rs"),
    )
    .unwrap();
    let at = source
        .find("pub const fn new(")
        .expect("`Shadow::new` present");
    let params: String = source[at + "pub const fn new(".len()..]
        .split_once(") -> ")
        .unwrap()
        .0
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let names: Vec<&str> = params
        .split(',')
        .filter_map(|p| p.split(':').next())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    assert_eq!(
        names,
        ["offset", "blur", "color"],
        "`Shadow::new` takes the offset first and the colour last: ({params})"
    );
}
