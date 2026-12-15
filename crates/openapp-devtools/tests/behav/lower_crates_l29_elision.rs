// Included by the owning private module to exercise the actual sink/helper.
use super::*;
#[test]
fn lower_crates_l29_longest_shaped_prefix_and_clusters() {
    let mixed = "iiiiiiiiiiWWWWWWWWWWWWWWWWWW";
    let width = measured_width("iiiiiiiiiiWW…", 13.0, None) + 0.01;
    assert_eq!(elide_to_width(mixed, 13.0, width), "iiiiiiiiiiWW…");
    let cluster = "👩‍👩‍👧‍👦";
    let text = format!("{cluster}{cluster}{cluster}WWWWWWWW");
    let width = measured_width(&format!("{cluster}…"), 13.0, None) + 0.01;
    assert_eq!(elide_to_width(&text, 13.0, width), format!("{cluster}…"));
    let combining = "e\u{301}";
    let text = combining.repeat(30);
    let width = measured_width(&format!("{combining}…"), 13.0, None) + 0.01;
    assert_eq!(elide_to_width(&text, 13.0, width), format!("{combining}…"));
    assert_eq!(elide_to_width("short", 13.0, 1000.0), "short");
    for separator in ['\n', '\r', '\u{2028}', '\u{2029}'] {
        assert_eq!(
            elide_to_width(&format!("a{separator}b"), 13.0, 1000.0),
            "a b"
        );
    }
    assert_eq!(
        elide_to_width("i   ", 13.0, measured_width("i", 13.0, None) + 0.01),
        ""
    );
    assert_eq!(elide_to_width("overflow", 13.0, 0.1), "");
    assert_eq!(elide_to_width("overflow", 13.0, f32::NAN), "");
}
