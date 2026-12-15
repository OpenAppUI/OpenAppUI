//! INTENTIONAL RED — p6-06 behavioral cruft corpus for `normalize_html`.
//!
//! Authored AT EXECUTION (a behavioral RED cannot pre-compile against the
//! absent `normalize_html`), so it lands GREEN on the same commit as the
//! production normalizer. The source-presence sibling
//! (`spec_red_p6_html_normalizer.rs`) only pins the SIGNATURE; THIS file is the
//! band-aid-immune behavioral gate the card OWNS (CRATES.md:1118-1122 #18-20
//! "HTML clipboard round-trip from Safari / Word / Chrome-Brave-Firefox" +
//! :1124 #22; ARCH §11.4 cruft taxonomy).
//!
//! ## Band-aid immunity (AP#15)
//!
//! Every observable is the REAL `StyledString` output of `normalize_html` read
//! through `runs_in(0..len)` (the p6-02 model-state run iterator) + the
//! `as_str()` text — NEVER a return-value flag, a trace, or a `NextWake` proxy.
//! `normalize_html` returns a `StyledString` regardless of whether it actually
//! recovered any style or stripped any cruft, so a "did it work" green is
//! impossible from the return value alone; the run LIST + the output TEXT are
//! the genuine spec-mandated downstream effect.
//!
//! ## AP#18 revert-replay
//!
//! Revert the normalizer body to a passthrough
//! (`StyledString::with_text(fragment, RichStyle::plain())` — no cruft strip,
//! no style recovery) → the style-preserved assertions re-RED (runs lose their
//! attrs) AND the cruft-stripped assertions re-RED (the `mso-*` / `<o:p>` /
//! `StartFragment` bytes reappear in `as_str()`). GREEN ⇔ the live normalizer
//! strips Office / browser cruft and recovers the D9 run attributes.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

use core::ops::Range;
use openapp_text::{normalize_html, BytePos, RichStyle, StyledString, StyledTextModel, TextModel};

/// Collect the real run list of a `StyledString` as `(byte-range, style)`.
fn runs(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    let len = <StyledString as TextModel>::len(m);
    m.runs_in(BytePos(0)..len)
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

/// The output document text.
fn text(m: &StyledString) -> String {
    m.as_str().to_string()
}

/// Find the byte range of `needle` in `haystack` (first occurrence).
fn byte_range_of(haystack: &str, needle: &str) -> Range<usize> {
    let start = haystack
        .find(needle)
        .unwrap_or_else(|| panic!("expected `{needle}` in output text `{haystack}`"));
    start..start + needle.len()
}

/// True iff some run fully covering `range` carries `pred`.
fn run_over_range_has(
    m: &StyledString,
    range: Range<usize>,
    pred: impl Fn(&RichStyle) -> bool,
) -> bool {
    runs(m)
        .into_iter()
        .any(|(r, s)| r.start <= range.start && r.end >= range.end && pred(&s))
}

// ─────────────────────────────────────────────────────────────────────────
// Real clipboard HTML fixtures (one per source family).
// ─────────────────────────────────────────────────────────────────────────

/// Microsoft Word for Mac — the worst-case cruft producer: the
/// `<!--StartFragment-->` content-marker envelope, `<o:p>` Office paragraph
/// tags, `mso-*` private CSS, an Office conditional comment, a `<style>` block,
/// and bold / italic styling carried as `<b>` / `<i>` + `font-weight`/
/// `font-style` CSS.
const WORD_FIXTURE: &str = r#"<html xmlns:o="urn:schemas-microsoft-com:office:office"
xmlns:w="urn:schemas-microsoft-com:office:word">
<head>
<meta http-equiv="Content-Type" content="text/html; charset=utf-8">
<!--[if gte mso 9]><xml><o:OfficeDocumentSettings/></xml><![endif]-->
<style><!-- p.MsoNormal {mso-style-parent:""; margin:0in; font-family:"Calibri";} --></style>
</head>
<body>
<!--StartFragment-->
<p class=MsoNormal style='mso-margin-top-alt:auto;background:yellow'>
<b style='mso-bidi-font-weight:normal'>Bold</b>
<o:p></o:p>
<i>Italic</i> plain
</p>
<!--EndFragment-->
</body>
</html>"#;

/// Apple Pages / TextEdit — Cocoa HTML export: a `<meta>` generator, a
/// `<style>` block with `.s1`-style font classes, a `<span style="...">`
/// carrying `text-decoration: underline` + `font-family`/`font-size` noise.
const PAGES_FIXTURE: &str = r#"<meta charset="UTF-8">
<meta name="Generator" content="Cocoa HTML Writer">
<style type="text/css">
p.p1 {margin: 0.0px 0.0px 0.0px 0.0px; font: 12.0px Helvetica}
span.s1 {text-decoration: underline}
</style>
<p class="p1"><span class="s1" style="font-family: 'Helvetica'; font-size: 12px; text-decoration: underline">Linked</span> note</p>"#;

/// Safari (WebKit) — a styled `<span style="font-weight: bold; color: #ff0000">`
/// plus an `<a href>` link, the typical contenteditable copy shape.
const SAFARI_FIXTURE: &str = r#"<span style="font-weight: bold; color: #ff0000;">Red</span> and <a href="https://example.com/x">site</a>"#;

/// Chrome / Brave (Blink) — the `<meta charset>` preamble + the
/// `<!--StartFragment-->` markers Blink injects, with a `<b>`-wrapped word and
/// an `rgb()` colored span.
const CHROME_FIXTURE: &str = r#"<meta charset='utf-8'><!--StartFragment--><b>Strong</b> <span style="color: rgb(0, 128, 0)">green</span> word<!--EndFragment-->"#;

/// Firefox (Gecko) — a `<strike>` strikethrough run + a `&amp;`-encoded
/// ampersand and a numeric entity, no envelope.
const FIREFOX_FIXTURE: &str = r#"<strike>gone</strike> Tom &amp; Jerry &#38; co &#x21;"#;

// ─────────────────────────────────────────────────────────────────────────
// 1. Style preserved — bold / italic / underline / link / color / strike runs.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn word_recovers_bold_and_italic_runs() {
    let out = normalize_html(WORD_FIXTURE);
    let t = text(&out);
    assert!(t.contains("Bold"), "Bold text survived: {t:?}");
    assert!(t.contains("Italic"), "Italic text survived: {t:?}");
    assert!(t.contains("plain"), "plain text survived: {t:?}");

    // The "Bold" word lands in a bold run.
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "Bold"), |s| s.bold),
        "the `Bold` word must be carried by a bold run; runs = {:?}",
        runs(&out)
    );
    // The "Italic" word lands in an italic run (and is NOT bold).
    let italic_range = byte_range_of(&t, "Italic");
    assert!(
        run_over_range_has(&out, italic_range.clone(), |s| s.italic),
        "the `Italic` word must be carried by an italic run; runs = {:?}",
        runs(&out)
    );
    assert!(
        run_over_range_has(&out, italic_range, |s| !s.bold),
        "the `Italic` word must NOT be bold (the `<b>` closed before it); \
         runs = {:?}",
        runs(&out)
    );
}

#[test]
fn pages_recovers_underline_run() {
    let out = normalize_html(PAGES_FIXTURE);
    let t = text(&out);
    assert!(t.contains("Linked"), "Linked text survived: {t:?}");
    assert!(t.contains("note"), "trailing text survived: {t:?}");
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "Linked"), |s| s.underline),
        "the `Linked` word must be carried by an underline run (text-decoration: \
         underline); runs = {:?}",
        runs(&out)
    );
}

#[test]
fn safari_recovers_bold_color_and_link_runs() {
    let out = normalize_html(SAFARI_FIXTURE);
    let t = text(&out);
    assert!(t.contains("Red"), "Red text survived: {t:?}");
    assert!(t.contains("site"), "link text survived: {t:?}");

    // "Red" is bold AND colored.
    let red = byte_range_of(&t, "Red");
    assert!(
        run_over_range_has(&out, red.clone(), |s| s.bold),
        "the `Red` word must be bold (font-weight: bold); runs = {:?}",
        runs(&out)
    );
    assert!(
        run_over_range_has(&out, red, |s| s.color.is_some()),
        "the `Red` word must carry a text-color (color: #ff0000); runs = {:?}",
        runs(&out)
    );
    // "site" is a link whose target is the href.
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "site"), |s| s.link.as_deref()
            == Some("https://example.com/x")),
        "the `site` word must be a link to the href; runs = {:?}",
        runs(&out)
    );
}

#[test]
fn chrome_recovers_bold_and_rgb_color() {
    let out = normalize_html(CHROME_FIXTURE);
    let t = text(&out);
    assert!(t.contains("Strong"), "Strong survived: {t:?}");
    assert!(t.contains("green"), "green survived: {t:?}");
    assert!(t.contains("word"), "word survived: {t:?}");
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "Strong"), |s| s.bold),
        "`Strong` must be bold (<b>); runs = {:?}",
        runs(&out)
    );
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "green"), |s| s.color.is_some()),
        "`green` must carry the rgb() color; runs = {:?}",
        runs(&out)
    );
}

#[test]
fn firefox_recovers_strikethrough_and_decodes_entities() {
    let out = normalize_html(FIREFOX_FIXTURE);
    let t = text(&out);
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "gone"), |s| s.strikethrough),
        "`gone` must be strikethrough (<strike>); runs = {:?}",
        runs(&out)
    );
    // Entity decoding: &amp; and &#38; both decode to a literal '&'; &#x21; to '!'.
    assert!(
        t.contains("Tom & Jerry"),
        "`&amp;` must decode to a literal `&`: {t:?}"
    );
    assert!(t.contains("& co"), "`&#38;` must decode to `&`: {t:?}");
    assert!(
        t.contains("co !") || t.contains("co!"),
        "`&#x21;` → `!`: {t:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// 2. Cruft stripped — assert ABSENCE in the output text + the recovered attrs.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn all_fixtures_strip_office_and_browser_cruft_from_text() {
    for (label, fixture) in [
        ("word", WORD_FIXTURE),
        ("pages", PAGES_FIXTURE),
        ("safari", SAFARI_FIXTURE),
        ("chrome", CHROME_FIXTURE),
        ("firefox", FIREFOX_FIXTURE),
    ] {
        let out = normalize_html(fixture);
        let t = text(&out);
        for needle in [
            "mso-",
            "<o:p",
            "o:p>",
            "StartFragment",
            "EndFragment",
            "<!--[if",
            "<![endif",
            "<style",
            "<meta",
            "MsoNormal",
            "font-family",
            "font-size",
            "background",
            "schemas-microsoft",
        ] {
            assert!(
                !t.contains(needle),
                "[{label}] cruft `{needle}` must be ABSENT from the normalized \
                 output text, but it survived: {t:?}"
            );
        }
        // No raw angle brackets from surviving markup (entities aside — none of
        // these fixtures contain literal `&lt;`).
        assert!(
            !t.contains("<p") && !t.contains("<span") && !t.contains("<b>"),
            "[{label}] no raw tag bytes may survive into the output text: {t:?}"
        );
    }
}

#[test]
fn no_run_recovers_a_non_d9_attribute() {
    // D9: the recoverable attribute set is EXACTLY bold / italic / underline /
    // strikethrough / color / link. `RichStyle` has no font-family / font-size
    // field at all, so this is a structural guarantee — the assertion here pins
    // that the recovered runs only ever differ from plain in the D9 fields.
    // (A run is "D9-only" by construction because `RichStyle` carries nothing
    // else; we assert the model is well-formed and every run is a valid
    // `RichStyle` — i.e. the normalizer never smuggled CSS noise into the
    // model in some other channel.)
    let out = normalize_html(WORD_FIXTURE);
    for (_r, s) in runs(&out) {
        // Each recovered style carries ONLY the original six normalizer-read
        // attributes (bold/italic/underline/strikethrough/color/link): the
        // word-processor-parity additions (highlight/family/size/script) are
        // not yet read from HTML (a later card), so they stay at their inherit
        // defaults. Rebuilding from those six + defaults must round-trip.
        let rebuilt = RichStyle::default()
            .with_bold(s.bold)
            .with_italic(s.italic)
            .with_underline(s.underline)
            .with_strikethrough(s.strikethrough)
            .with_color(s.color)
            .with_link(s.link.clone());
        assert_eq!(
            s, rebuilt,
            "a recovered run carries only the six normalizer-read attributes; \
             the word-processor additions stay at defaults"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 3. Idempotent round-trip — re-normalizing the framework-rendered text is
//    stable for the plain-text projection (CRATES #18 idempotency).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn idempotent_on_already_clean_text() {
    // The normalizer's own OUTPUT text (cruft already stripped, no tags) must
    // pass through a second normalize unchanged — feeding clean text back in is
    // a fixpoint. (Re-normalizing the raw fixture's *output text* — which is
    // plain, tag-free — yields the same text + a single plain run.)
    let first = normalize_html(SAFARI_FIXTURE);
    let projected = text(&first); // plain projection: "Red and site"
    let second = normalize_html(&projected);
    assert_eq!(
        text(&second),
        projected,
        "re-normalizing the clean text projection is a fixpoint"
    );
    // Clean text carries no recovered style → one plain run.
    let r = runs(&second);
    assert_eq!(r.len(), 1, "clean text is one run: {r:?}");
    assert_eq!(r[0].1, RichStyle::plain(), "clean text is plain-styled");
}

// ─────────────────────────────────────────────────────────────────────────
// 4. No panic on hostile input (the hard gate — catch_unwind).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hostile_input_never_panics() {
    // A `from_utf8_lossy`-style malformed input (the paste branch applies
    // from_utf8_lossy at the &str boundary, so the normalizer sees a valid &str
    // that MAY contain U+FFFD replacement chars + lone surrogates-as-FFFD).
    let lossy_bytes = b"<b>\xff\xfe broken \xc3\x28 utf <i>".to_vec();
    let malformed_utf8 = String::from_utf8_lossy(&lossy_bytes).into_owned();

    let cases: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("malformed-utf8 (lossy)", malformed_utf8),
        ("unbalanced open tags", "<b><i><u>no close here".to_string()),
        (
            "unbalanced close tags",
            "</b></i></u></a></span>".to_string(),
        ),
        ("lone angle bracket", "a < b > c < d".to_string()),
        (
            "unterminated comment",
            "<!--StartFragment--><b>x".to_string(),
        ),
        (
            "unterminated style block",
            "<style>p{color:red}".to_string(),
        ),
        (
            "unterminated attr quote",
            r#"<a href="never closed>text"#.to_string(),
        ),
        ("lone ampersand", "Tom & Jerry & ".to_string()),
        ("truncated entity", "a &amp".to_string()),
        ("nan-numeric entity", "a &#999999999999; b".to_string()),
        (
            "deeply nested (depth-cap probe)",
            format!("{}deep{}", "<b>".repeat(5000), "</b>".repeat(5000)),
        ),
        (
            "office cruft only",
            "<!--[if gte mso 9]><o:p></o:p><![endif]-->".to_string(),
        ),
        (
            "just markers",
            "<!--StartFragment--><!--EndFragment-->".to_string(),
        ),
        ("nul + control bytes", "a\0b\u{0007}c".to_string()),
    ];

    for (label, input) in cases {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let out = normalize_html(&input);
            // Touch the output so a lazy/empty result still exercises the path.
            let _ = text(&out);
            let _ = runs(&out);
            out
        }));
        assert!(
            result.is_ok(),
            "normalize_html must NOT panic on hostile input case `{label}` \
             (input = {input:?})"
        );
        // The deep-nest probe must still produce the inner text best-effort.
        if label == "deeply nested (depth-cap probe)" {
            let out = result.expect("no panic");
            assert!(
                text(&out).contains("deep"),
                "the depth-capped scanner still emits the inner text"
            );
        }
    }
}

#[test]
fn empty_and_whitespace_fragments_yield_best_effort() {
    let empty = normalize_html("");
    assert_eq!(text(&empty), "", "empty fragment → empty document");
    assert!(runs(&empty).is_empty(), "empty fragment → no runs");

    // A fragment that is ALL cruft (no text) normalizes to an empty document
    // (best-effort, no panic, no stray runs).
    let all_cruft = normalize_html("<!--StartFragment--><o:p></o:p><!--EndFragment-->");
    assert_eq!(
        text(&all_cruft),
        "",
        "an all-cruft fragment normalizes to empty text"
    );
}
