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

/// Rows are shown again on every frame, so their elided text is kept: the kept
/// answer is the one for this text at this size, weight and width.
#[test]
fn a_kept_elision_answers_only_its_own_look() {
    let text = "WWWWWWWWWWWWWWWWWWWW";
    let kept = || ELIDED.with_borrow(|kept| kept.texts);
    let looks = [
        (13.0, None, 100.0),
        (13.0, None, 60.0),
        (9.0, None, 60.0),
        (13.0, Some(FontWeight::Black), 100.0),
    ];
    let measured = |(size, weight, avail): (f32, Option<FontWeight>, f32)| {
        ELIDED.with_borrow_mut(|kept| *kept = Elided::default());
        elide_to_width_weighted(text, size, weight, avail)
    };
    let fresh = looks.map(measured);
    ELIDED.with_borrow_mut(|kept| *kept = Elided::default());
    for round in 0..2 {
        let shown =
            looks.map(|(size, weight, avail)| elide_to_width_weighted(text, size, weight, avail));
        assert_eq!(shown, fresh, "round {round}");
        assert_eq!(kept(), looks.len(), "round {round}: one answer per look");
    }
    assert_ne!(fresh[0], fresh[1]);
    assert_ne!(fresh[1], fresh[2]);

    for n in 0..ELIDED_LIMIT {
        elide_to_width(&n.to_string(), 13.0, 100.0);
    }
    assert!(kept() <= ELIDED_LIMIT, "the memo restarts at its limit");
    ELIDED.with_borrow_mut(|kept| kept.fonts = u64::MAX);
    elide_to_width(text, 13.0, 100.0);
    assert_eq!(kept(), 1, "other fonts, other widths: nothing old is kept");
}
