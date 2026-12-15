//! T5 — behavioral gate for the word-processor-parity attributes the HTML-paste
//! normalizer now recovers: highlight (`<mark>` + `background[-color]`),
//! super/subscript (`<sub>`/`<sup>` tags + `vertical-align`), font-family, and
//! font-size.
//!
//! ## Band-aid immunity (AP#15)
//!
//! Every observable is the REAL `StyledString` output of `normalize_html`, read
//! through `runs_in(0..len)` against the literal `as_str()` text — the recovered
//! `RichStyle` field on the run covering a known word. Never a return-value flag
//! or a trace. A "did it work" green is impossible from the return value alone
//! (the fn returns a `StyledString` regardless); the run's field VALUE is the
//! genuine downstream effect.
//!
//! ## AP#18 revert-replay
//!
//! Revert the new normalizer mappings (tag arms + CSS arms + the parse helpers)
//! and the style-preserved assertions re-RED (runs lose their new attrs). GREEN
//! ⇔ the live normalizer recovers highlight/script/family/size.
//!
//! ## DO NOT delete / `#[ignore]` / weaken / invert any assertion.

use core::ops::Range;
use openapp_paint::Color;
use openapp_text::{normalize_html, BytePos, RichStyle, StyledString, StyledTextModel, TextModel};

/// Standard browser `<mark>` highlight — yellow (`#ffff00`).
const MARK_YELLOW: Color = Color::rgb(255, 255, 0);

fn runs(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    let len = <StyledString as TextModel>::len(m);
    m.runs_in(BytePos(0)..len)
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

fn text(m: &StyledString) -> String {
    m.as_str().to_string()
}

fn byte_range_of(hay: &str, needle: &str) -> Range<usize> {
    let s = hay
        .find(needle)
        .unwrap_or_else(|| panic!("expected `{needle}` in output `{hay}`"));
    s..s + needle.len()
}

/// The style covering the first byte of `word` in the output.
fn style_of_word(m: &StyledString, word: &str) -> RichStyle {
    let t = text(m);
    let at = byte_range_of(&t, word).start;
    runs(m)
        .into_iter()
        .find(|(r, _)| r.start <= at && at < r.end)
        .map(|(_, s)| s)
        .unwrap_or_else(|| panic!("no run covers `{word}` in `{t}`; runs = {:?}", runs(m)))
}

// ─────────────────────────────────────────────────────────────────────────
// 1. <sub> / <sup> tags → subscript / superscript, mutually exclusive.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn sub_and_sup_tags_map_to_script() {
    let out = normalize_html("x<sub>lo</sub>y<sup>hi</sup>z");
    assert_eq!(text(&out), "xloyhiz");

    let lo = style_of_word(&out, "lo");
    assert!(
        lo.subscript && !lo.superscript,
        "`lo` is subscript only: {lo:?}"
    );
    let hi = style_of_word(&out, "hi");
    assert!(
        hi.superscript && !hi.subscript,
        "`hi` is superscript only: {hi:?}"
    );
    for w in ["x", "y", "z"] {
        let s = style_of_word(&out, w);
        assert!(
            !s.subscript && !s.superscript,
            "`{w}` carries no script: {s:?}"
        );
    }
}

#[test]
fn nested_sub_in_sup_innermost_wins() {
    // Innermost (the stack top) decides — exclusivity holds through nesting.
    let out = normalize_html("<sup>a<sub>b</sub>c</sup>");
    assert_eq!(text(&out), "abc");
    let a = style_of_word(&out, "a");
    assert!(a.superscript && !a.subscript, "a super: {a:?}");
    let b = style_of_word(&out, "b");
    assert!(
        b.subscript && !b.superscript,
        "b (innermost sub) wins: {b:?}"
    );
    let c = style_of_word(&out, "c");
    assert!(
        c.superscript && !c.subscript,
        "c restored to super after </sub>: {c:?}"
    );
}

#[test]
fn nested_sup_in_sub_innermost_wins() {
    let out = normalize_html("<sub>a<sup>b</sup>c</sub>");
    let a = style_of_word(&out, "a");
    assert!(a.subscript && !a.superscript, "a sub: {a:?}");
    let b = style_of_word(&out, "b");
    assert!(
        b.superscript && !b.subscript,
        "b (innermost sup) wins: {b:?}"
    );
    let c = style_of_word(&out, "c");
    assert!(c.subscript && !c.superscript, "c restored to sub: {c:?}");
}

// ─────────────────────────────────────────────────────────────────────────
// 2. <mark> → highlight (named default yellow), overridable by background CSS.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn mark_tag_maps_to_yellow_highlight() {
    let out = normalize_html("a<mark>hi</mark>b");
    assert_eq!(text(&out), "ahib");
    let hi = style_of_word(&out, "hi");
    assert_eq!(
        hi.highlight,
        Some(MARK_YELLOW),
        "mark default highlight is yellow"
    );
    // Surrounding text carries no highlight.
    assert_eq!(style_of_word(&out, "a").highlight, None);
    assert_eq!(style_of_word(&out, "b").highlight, None);
}

#[test]
fn mark_background_css_overrides_default() {
    let out = normalize_html(r#"<mark style="background-color:#00ff00">g</mark>"#);
    assert_eq!(
        style_of_word(&out, "g").highlight,
        Some(Color::rgb(0, 255, 0)),
        "an explicit background overrides the mark default"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// 3. background-color / background (bare color) → highlight.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn background_color_css_maps_to_highlight() {
    let out = normalize_html(r#"<span style="background-color:#ff0000">r</span>"#);
    assert_eq!(
        style_of_word(&out, "r").highlight,
        Some(Color::rgb(255, 0, 0))
    );
}

#[test]
fn background_shorthand_bare_color_maps_to_highlight() {
    let out = normalize_html(r#"<span style="background:#0000ff">b</span>"#);
    assert_eq!(
        style_of_word(&out, "b").highlight,
        Some(Color::rgb(0, 0, 255))
    );
    // rgb() functional form too.
    let out2 = normalize_html(r#"<span style="background:rgb(0,128,0)">g</span>"#);
    assert_eq!(
        style_of_word(&out2, "g").highlight,
        Some(Color::rgb(0, 128, 0))
    );
}

#[test]
fn background_shorthand_non_color_value_is_ignored() {
    // A `background` whose whole value is NOT a bare color (image/position soup)
    // recovers no highlight.
    let out = normalize_html(r#"<span style="background:url(x.png) no-repeat left">t</span>"#);
    assert_eq!(style_of_word(&out, "t").highlight, None);
    assert_eq!(text(&out), "t");
}

// ─────────────────────────────────────────────────────────────────────────
// 4. vertical-align: sub / super → script.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn vertical_align_super_and_sub_map_to_script() {
    let up = normalize_html(r#"<span style="vertical-align:super">s</span>"#);
    let su = style_of_word(&up, "s");
    assert!(
        su.superscript && !su.subscript,
        "vertical-align:super → superscript: {su:?}"
    );

    let down = normalize_html(r#"<span style="vertical-align:sub">s</span>"#);
    let sd = style_of_word(&down, "s");
    assert!(
        sd.subscript && !sd.superscript,
        "vertical-align:sub → subscript: {sd:?}"
    );
}

#[test]
fn vertical_align_other_values_ignored() {
    let out = normalize_html(r#"<span style="vertical-align:middle">m</span>"#);
    let s = style_of_word(&out, "m");
    assert!(
        !s.superscript && !s.subscript,
        "vertical-align:middle carries no script: {s:?}"
    );
}

#[test]
fn nested_vertical_align_innermost_wins() {
    let out = normalize_html(
        r#"<span style="vertical-align:sub">a<span style="vertical-align:super">b</span>c</span>"#,
    );
    let a = style_of_word(&out, "a");
    assert!(a.subscript && !a.superscript, "a sub: {a:?}");
    let b = style_of_word(&out, "b");
    assert!(
        b.superscript && !b.subscript,
        "b innermost super wins: {b:?}"
    );
    let c = style_of_word(&out, "c");
    assert!(c.subscript && !c.superscript, "c restored to sub: {c:?}");
}

// ─────────────────────────────────────────────────────────────────────────
// 5. font-family — first token, quotes stripped, generics ignored.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn font_family_first_token_recovered() {
    let out = normalize_html(r#"<span style="font-family:Helvetica Neue">t</span>"#);
    assert_eq!(
        style_of_word(&out, "t").font_family.as_deref(),
        Some("Helvetica Neue")
    );
}

#[test]
fn font_family_quotes_stripped_and_first_of_list() {
    let quoted = normalize_html(r#"<span style="font-family:'Menlo'">t</span>"#);
    assert_eq!(
        style_of_word(&quoted, "t").font_family.as_deref(),
        Some("Menlo")
    );

    let list = normalize_html(r#"<span style="font-family:Arial, Helvetica, sans-serif">t</span>"#);
    assert_eq!(
        style_of_word(&list, "t").font_family.as_deref(),
        Some("Arial"),
        "only the FIRST comma-separated family is taken"
    );
}

#[test]
fn font_family_pure_generic_is_ignored() {
    for generic in [
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
    ] {
        let frag = format!(r#"<span style="font-family:{generic}">t</span>"#);
        let out = normalize_html(&frag);
        assert_eq!(
            style_of_word(&out, "t").font_family,
            None,
            "pure generic `{generic}` is unresolvable → ignored"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 6. font-size — px verbatim, pt→px, clamp, reject relative/keyword/non-finite.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn font_size_px_recovered_verbatim() {
    let out = normalize_html(r#"<span style="font-size:12px">t</span>"#);
    assert_eq!(style_of_word(&out, "t").font_size, Some(12.0));
}

#[test]
fn font_size_pt_converted_to_px() {
    // 18pt * 96/72 = 24px.
    let out = normalize_html(r#"<span style="font-size:18pt">t</span>"#);
    assert_eq!(style_of_word(&out, "t").font_size, Some(24.0));
}

#[test]
fn font_size_clamped_into_range() {
    let low = normalize_html(r#"<span style="font-size:0.5px">t</span>"#);
    assert_eq!(
        style_of_word(&low, "t").font_size,
        Some(1.0),
        "clamped up to 1.0"
    );
    let high = normalize_html(r#"<span style="font-size:9999px">t</span>"#);
    assert_eq!(
        style_of_word(&high, "t").font_size,
        Some(512.0),
        "clamped down to 512.0"
    );
}

#[test]
fn font_size_relative_and_keyword_units_rejected() {
    for bad in ["2em", "1.5rem", "150%", "large", "x-small", "smaller"] {
        let frag = format!(r#"<span style="font-size:{bad}">t</span>"#);
        let out = normalize_html(&frag);
        assert_eq!(
            style_of_word(&out, "t").font_size,
            None,
            "base-relative / keyword size `{bad}` is unresolvable → rejected"
        );
    }
}

#[test]
fn font_size_non_finite_rejected() {
    for bad in ["infpx", "nanpx", "NaNpx", "1e40px", "1e40pt"] {
        let frag = format!(r#"<span style="font-size:{bad}">t</span>"#);
        let out = normalize_html(&frag);
        assert_eq!(
            style_of_word(&out, "t").font_size,
            None,
            "non-finite size `{bad}` must be rejected, nothing stored"
        );
        assert_eq!(text(&out), "t");
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 7. Combined attributes on ONE span, incl. inside a StartFragment envelope.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn combined_attributes_on_one_span() {
    let out = normalize_html(
        r#"<span style="font-family:Georgia;font-size:20px;background:#ffff00;vertical-align:super">c</span>"#,
    );
    let s = style_of_word(&out, "c");
    assert_eq!(s.font_family.as_deref(), Some("Georgia"));
    assert_eq!(s.font_size, Some(20.0));
    assert_eq!(s.highlight, Some(MARK_YELLOW));
    assert!(
        s.superscript && !s.subscript,
        "combined vertical-align:super: {s:?}"
    );
}

#[test]
fn script_paths_work_inside_start_fragment_envelope() {
    // Word/browser reality: sup/sub arrive as TAGS and as vertical-align SPANS,
    // both inside the StartFragment envelope.
    let out = normalize_html(
        "<!--StartFragment-->x<sup>hi</sup> and <span style=\"vertical-align:sub\">lo</span><!--EndFragment-->",
    );
    assert_eq!(text(&out), "xhi and lo");
    assert!(
        style_of_word(&out, "hi").superscript,
        "tag sup inside envelope"
    );
    assert!(
        style_of_word(&out, "lo").subscript,
        "vertical-align sub inside envelope"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// 8. Hostile input — no panic, safe degrade (extends the corpus patterns).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hostile_new_attribute_inputs_never_panic() {
    let kilobyte_family = format!(
        r#"<span style="font-family:{}">deep</span>"#,
        "A".repeat(4096)
    );
    let deep_scripts = format!(
        "{}{}core{}{}",
        "<sub>".repeat(2000),
        "<sup>".repeat(2000),
        "</sup>".repeat(2000),
        "</sub>".repeat(2000),
    );
    let cases: Vec<(&str, String)> = vec![
        (
            "absurd font-size inf",
            r#"<span style="font-size:1e400px">x</span>"#.to_string(),
        ),
        (
            "absurd font-size huge",
            r#"<span style="font-size:99999999999999999999px">x</span>"#.to_string(),
        ),
        (
            "negative font-size",
            r#"<span style="font-size:-42px">x</span>"#.to_string(),
        ),
        (
            "empty font-size",
            r#"<span style="font-size:">x</span>"#.to_string(),
        ),
        (
            "empty font-family",
            r#"<span style="font-family:">x</span>"#.to_string(),
        ),
        ("kilobyte font-family", kilobyte_family),
        ("deeply nested scripts (depth cap)", deep_scripts),
        (
            "unbalanced sub/sup/mark",
            "<sub><sup><mark>no close".to_string(),
        ),
        (
            "stray script closes",
            "</sub></sup></mark>plain".to_string(),
        ),
        (
            "background garbage",
            r#"<span style="background:!!!;vertical-align:@@@">x</span>"#.to_string(),
        ),
    ];
    for (label, input) in cases {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let out = normalize_html(&input);
            let _ = text(&out);
            let _ = runs(&out);
            out
        }));
        assert!(
            result.is_ok(),
            "normalize_html panicked on `{label}` (input={input:?})"
        );
    }

    // The kilobyte-family span still emits its inner text with NO family stored
    // (over the cap → ignored, not truncated).
    let big = normalize_html(&format!(
        r#"<span style="font-family:{}">deep</span>"#,
        "A".repeat(4096)
    ));
    assert!(
        text(&big).contains("deep"),
        "inner text survives the oversize family"
    );
    assert_eq!(
        style_of_word(&big, "deep").font_family,
        None,
        "an over-cap font-family is ignored, never a truncated garbage name"
    );

    // The deep-script probe still emits its inner text and is balanced back to
    // plain after the closes.
    let deep = normalize_html(&format!(
        "{}core{}plain",
        "<sub>".repeat(2000),
        "</sub>".repeat(2000)
    ));
    assert!(
        text(&deep).contains("core"),
        "depth-capped scanner emits inner text"
    );
    let tail = style_of_word(&deep, "plain");
    assert!(
        !tail.subscript && !tail.superscript,
        "trailing text plain after balanced closes: {tail:?}"
    );
}
