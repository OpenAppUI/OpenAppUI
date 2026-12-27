//! No native canvas is reachable; the replacement is construction-only known text;
//! native state fixtures stay test-only, with balance and unwind controls.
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
/// Whether `code` contains `needle`, token for token, whatever the layout:
/// no whitespace around punctuation and no trailing comma (rustfmt splits a
/// long signature one parameter per line, with a trailing comma).
fn has(code: &str, needle: &str) -> bool {
    squash(code).contains(&squash(needle))
}
fn squash(s: &str) -> String {
    let mut out = String::new();
    for word in s.split_whitespace() {
        let joins = |c: char| ",:;()<>&{}[]".contains(c);
        if !out.is_empty() && !out.ends_with(joins) && !word.starts_with(joins) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out.replace(",)", ")")
}
#[test]
fn the_live_native_escape_and_its_exported_type_are_deleted() {
    assert!(!code("src/painter.rs").contains("fn skia_scope("));
    assert!(!code("src/lib.rs").contains("skia_scope::SkiaScope"));
    assert!(!std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/skia_scope.rs")
        .exists());
}
#[test]
fn the_qualified_native_input_records_only_known_shaped_text() {
    // The input is crate-private and reached through the workspace-only
    // seam (A6).
    let recording = code("src/recorded_paragraph.rs");
    assert!(has(&recording, "pub(crate) fn native_text(&mut self,paragraph:&skia_safe::textlayout::Paragraph,origin:Point<Local>)"));
    assert!(!has(&recording, "pub fn native_text("));
    // The RDA per-line freeze (main → sniff merge): crate-private too, no
    // public sealed input.
    assert!(has(
        &recording,
        "pub(crate) fn native_text_lines(&mut self,paragraph:&skia_safe::textlayout::Paragraph,"
    ));
    assert!(!has(&recording, "pub fn native_text_lines("));
    assert!(!has(&recording, "trait NativeParagraphInput"));
    assert!(!has(&recording, "pub fn canvas("));
    assert!(!has(&recording, "pub fn new("));
    let seam = code("src/__private.rs");
    assert!(has(&seam, "pub fn record_native_text( recorder: &mut ParagraphRecorder, paragraph: &skia_safe::textlayout::Paragraph, origin: Point<Local>, )"));
    assert!(has(&seam, "pub fn record_native_text_lines( recorder: &mut ParagraphRecorder, paragraph: &skia_safe::textlayout::Paragraph, origin: Point<Local>, lines: std::ops::Range<usize>, )"));
}
#[cfg(all(feature = "skia", feature = "__test-support"))]
mod native_fixture_controls {
    use openapp_paint::{
        test_support::{build_test_painter, with_test_canvas},
        Painter as _,
    };
    fn backend() -> openapp_paint::SkiaPainter<'static> {
        build_test_painter(skia_safe::surfaces::raster_n32_premul((40, 40)).unwrap())
    }
    #[test]
    fn a_balanced_native_fixture_preserves_actual_save_depth() {
        let mut p = backend();
        let entry = p.native_geometry_for_test().unwrap().save_count;
        with_test_canvas(&mut p, |canvas| {
            canvas.save();
            assert_eq!(canvas.save_count(), entry + 1);
            canvas.restore();
        });
        assert_eq!(p.native_geometry_for_test().unwrap().save_count, entry);
    }
    #[test]
    fn native_fixture_unwind_repairs_depth_before_reraising_the_original_panic() {
        let mut p = backend();
        let entry = p.native_geometry_for_test().unwrap().save_count;
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_test_canvas(&mut p, |canvas| {
                canvas.save();
                panic!("fixture origin panic");
            })
        }))
        .unwrap_err();
        assert_eq!(
            panic.downcast_ref::<&str>().copied(),
            Some("fixture origin panic")
        );
        assert_eq!(p.native_geometry_for_test().unwrap().save_count, entry);
    }
    #[cfg(debug_assertions)]
    #[test]
    fn an_unbalanced_native_fixture_is_reported_after_repair() {
        let mut p = backend();
        let entry = p.native_geometry_for_test().unwrap().save_count;
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_test_canvas(&mut p, |canvas| {
                canvas.save();
            })
        }))
        .expect_err("imbalance must be named");
        let message = panic
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(message.contains("unbalanced save/restore"));
        assert_eq!(p.native_geometry_for_test().unwrap().save_count, entry);
    }
}
