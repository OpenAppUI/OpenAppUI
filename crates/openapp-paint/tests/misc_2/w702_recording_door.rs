//! Source-first retirement controls compile before the replacement API exists.
#![forbid(unsafe_code)]
fn code(path: &str) -> String {
    openapp_test_source::walk::lex(
        &std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap(),
    )
    .expect("source-presence input must lex")
    .without_comments()
    .lines()
    .collect::<Vec<_>>()
    .join(" ")
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ")
}
// SEAM-TEST-TAXONOMY: cell=PARAGRAPH × RECORDING; kind=retirement; mechanism=there is no live native-canvas door on the public Painter trait
#[test]
fn the_live_painter_has_no_native_canvas_door() {
    let painter = code("src/painter.rs");
    assert!(
        !painter.contains("fn skia_scope("),
        "w7-02c: Painter::skia_scope still exposes the receiving frame"
    );
}
// SEAM-TEST-TAXONOMY: cell=PARAGRAPH × RECORDING; kind=retirement; mechanism=paragraph implementations receive a construction recorder instead of a live painter
#[test]
fn a_paragraph_declares_construction_recording_instead_of_live_paint() {
    let paragraph = code("src/paragraph.rs");
    assert!(
        !paragraph.contains("fn paint("),
        "w7-02c: Paragraph::paint still receives a live painter"
    );
    assert!(
        paragraph.contains("fn record("),
        "w7-02c: the replacement recording contract is missing"
    );
}
