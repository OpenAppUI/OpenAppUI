//! The two intrinsic-width measures that honour paragraph options take the
//! options the same way: by reference, on the shaping engine and on its
//! shaper-less twin alike.

fn source(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The parameter list of `pub fn <name>(` in `text`, whitespace-collapsed.
fn params(text: &str, name: &str) -> String {
    let start = text
        .find(&format!("pub fn {name}("))
        .unwrap_or_else(|| panic!("`pub fn {name}` present"));
    let rest = &text[start..];
    let open = rest.find('(').unwrap();
    let close = rest.find(") -> ").unwrap();
    rest[open + 1..close]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn min_and_max_measures_take_paragraph_options_by_reference() {
    for file in ["layout.rs", "layout_stub.rs"] {
        let text = source(file);
        for name in [
            "measure_intrinsic_min_width_with_paragraph_options",
            "measure_intrinsic_max_width_with_paragraph_options",
        ] {
            let list = params(&text, name);
            assert!(
                list.ends_with(": &ParagraphOptions,") || list.ends_with(": &ParagraphOptions"),
                "{file}: `{name}` takes `&ParagraphOptions`; its parameters are `{list}`"
            );
        }
    }
}
