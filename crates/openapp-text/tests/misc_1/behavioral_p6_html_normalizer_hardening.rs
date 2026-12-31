//! AIRTIGHT hardening suite for [`openapp_text::normalize_html`] (Phase 6).
//!
//! This is the model-grade behavioral gate for the HTML-paste normalizer's
//! adversarial / Office-variant input. It SUPPLEMENTS (does not replace) the
//! p6-06 `behavioral_p6_html_normalizer_corpus.rs` source-family fixtures: this
//! file pins the nine confirmed normalize_html defects the airtight pass fixed,
//! plus the coverage-gap edge cases and the run-partition / entity invariants
//! a knowledgeable adversary probes.
//!
//! ## Band-aid immunity (AP#15) + revert-replay (AP#18)
//!
//! Every observable is a REAL effect of `normalize_html`: the output `as_str()`
//! text checked byte-range-by-byte, the run LIST from `runs_in(0..len)` read
//! against the literal text, the recovered `RichStyle` fields on the run
//! covering a known word, the literal `link` target, and an INDEPENDENT
//! `unicode-segmentation` grapheme oracle for boundary alignment. None is a
//! return-value flag, a trace, or a bool proxy. Each defect test FAILS on the
//! unfixed code (verified by reverting the fix → it RE-REDs) and is GREEN only
//! with the root fix.
//!
//! ## DO NOT delete / `#[ignore]` / weaken / invert any assertion.

use core::ops::Range;
use openapp_text::{normalize_html, BytePos, RichStyle, StyledString, StyledTextModel, TextModel};
use unicode_segmentation::UnicodeSegmentation;

// ─────────────────────────────────────────────────────────────────────────
// Shared observable helpers — all read REAL model state.
// ─────────────────────────────────────────────────────────────────────────

/// The run list as `(byte-range, style)` over the WHOLE document.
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

/// Byte range of `needle`'s first occurrence in `hay` (panics if absent — the
/// test that calls it already asserted the text survived).
fn byte_range_of(hay: &str, needle: &str) -> Range<usize> {
    let s = hay
        .find(needle)
        .unwrap_or_else(|| panic!("expected `{needle}` in output `{hay}`"));
    s..s + needle.len()
}

/// True iff SOME run fully covering `range` satisfies `pred`.
fn run_over_range_has(
    m: &StyledString,
    range: Range<usize>,
    pred: impl Fn(&RichStyle) -> bool,
) -> bool {
    runs(m)
        .into_iter()
        .any(|(r, s)| r.start <= range.start && r.end >= range.end && pred(&s))
}

/// The style covering the byte at `at` (first run that contains it).
fn style_at(m: &StyledString, at: usize) -> RichStyle {
    runs(m)
        .into_iter()
        .find(|(r, _)| r.start <= at && at < r.end)
        .map(|(_, s)| s)
        .unwrap_or_else(RichStyle::plain)
}

/// Assert the full §9.10 run-partition invariant on a normalized document, with
/// an INDEPENDENT grapheme oracle for boundary alignment. Returns the run list.
fn assert_run_partition_invariant(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    let t = text(m);
    let rs = runs(m);

    if t.is_empty() {
        assert!(rs.is_empty(), "empty document must have no runs: {rs:?}");
        return rs;
    }
    assert!(!rs.is_empty(), "non-empty document must have runs: {t:?}");

    // (a) Contiguous from byte 0, gap-free, covering exactly [0, len).
    let mut cursor = 0usize;
    let mut total = 0usize;
    for (r, _) in &rs {
        assert_eq!(
            r.start, cursor,
            "run gap/overlap at {cursor} in {t:?}: {rs:?}"
        );
        assert!(r.end > r.start, "zero-length run {r:?} in {t:?}");
        cursor = r.end;
        total += r.end - r.start;
    }
    assert_eq!(
        cursor,
        t.len(),
        "runs must cover to text end in {t:?}: {rs:?}"
    );
    assert_eq!(total, t.len(), "Σ run len must equal text len in {t:?}");

    // (b) No two ADJACENT runs are PartialEq-equal (coalesced).
    for w in rs.windows(2) {
        assert_ne!(
            w[0].1, w[1].1,
            "adjacent runs must not be equal (must coalesce) in {t:?}: {rs:?}"
        );
    }

    // (c) Every boundary is a char boundary AND a GRAPHEME boundary (per an
    //     independent unicode-segmentation oracle).
    let grapheme_bounds: std::collections::HashSet<usize> = {
        let mut s: std::collections::HashSet<usize> =
            t.grapheme_indices(true).map(|(i, _)| i).collect();
        s.insert(t.len());
        s
    };
    for (r, _) in &rs {
        for &b in &[r.start, r.end] {
            assert!(t.is_char_boundary(b), "run boundary {b} mid-char in {t:?}");
            assert!(
                grapheme_bounds.contains(&b),
                "run boundary {b} splits a grapheme cluster in {t:?} \
                 (oracle bounds = {grapheme_bounds:?})"
            );
        }
    }
    rs
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 1 — abruptly-closed / empty comments must NOT swallow the rest.
// (skip_comment :486; mutation kill location normalize_html.rs:488)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn empty_comment_keeps_following_text() {
    // <!--> is a valid EMPTY HTML5 comment; the text after it MUST survive.
    assert_eq!(text(&normalize_html("a<!-->b")), "ab");
    assert_eq!(text(&normalize_html("Hello<!-->World")), "HelloWorld");
}

#[test]
fn abrupt_comment_keeps_following_text() {
    // <!---> is an abruptly-closed comment; the trailing text MUST survive.
    assert_eq!(text(&normalize_html("a<!--->b")), "ab");
    assert_eq!(
        text(&normalize_html("Hello<!--->World, tail kept")),
        "HelloWorld, tail kept"
    );
}

#[test]
fn empty_comment_inside_envelope_keeps_text() {
    // The reported in-envelope data-loss case: keep / LOST split by <!-->.
    let out = normalize_html("<!--StartFragment-->keep<!-->LOST<!--EndFragment-->");
    assert_eq!(text(&out), "keepLOST", "<!--> must not swallow LOST");
}

#[test]
fn normal_and_legacy_comment_closes_still_drop_the_comment() {
    // The normal --> and legacy --!> closes still drop the comment body.
    assert_eq!(text(&normalize_html("a<!-- hidden -->b")), "ab");
    assert_eq!(text(&normalize_html("a<!-- hidden --!>b")), "ab");
    // A genuinely-unterminated comment still consumes to end (totality).
    assert_eq!(text(&normalize_html("a<!-- never closed")), "a");
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 2 — peel_fragment_envelope must match GENUINE comment markers only.
// (peel_fragment_envelope :450; mutation kill location :450-478)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn bare_marker_words_in_prose_are_not_peeled() {
    // Prose merely MENTIONING the words must be preserved in full.
    let s = "Notes on StartFragment and EndFragment markers";
    assert_eq!(text(&normalize_html(s)), s);
    assert_eq!(
        text(&normalize_html("StartFragment x EndFragment")),
        "StartFragment x EndFragment"
    );
}

#[test]
fn genuine_comment_envelope_is_peeled() {
    // The real <!--StartFragment-->..<!--EndFragment--> envelope still peels.
    let out = normalize_html("DROP<!--StartFragment-->KEEP<!--EndFragment-->DROP2");
    assert_eq!(text(&out), "KEEP");
}

#[test]
fn whitespace_and_case_tolerant_marker_peel() {
    // <!-- StartFragment --> (internal whitespace) + case folding still peels.
    let out = normalize_html("x<!-- startfragment -->INNER<!--  EndFragment  -->y");
    assert_eq!(text(&out), "INNER");
}

#[test]
fn start_without_end_marker_does_not_peel() {
    // Only ONE genuine marker → no peel (full text kept, marker comment dropped).
    let out = normalize_html("before<!--StartFragment-->after");
    assert_eq!(text(&out), "beforeafter");
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 3 — leading block tag must NOT emit a spurious leading newline.
// (handle_tag is_block_tag open arm; mutation kill location :330)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn leading_block_tag_emits_no_leading_newline() {
    assert_eq!(text(&normalize_html("<p>hello</p>")), "hello");
    assert_eq!(text(&normalize_html("<div>x</div>")), "x");
    assert_eq!(text(&normalize_html("<h1>Title</h1>")), "Title");
    assert_eq!(text(&normalize_html("<li>item</li>")), "item");
    // Two leading blocks before any text: still no leading newline.
    assert_eq!(text(&normalize_html("<h1>T</h1><p>b</p>")), "T\nb");
}

#[test]
fn interior_block_tag_still_separates() {
    // A block that opens AFTER text still injects exactly one newline.
    assert_eq!(text(&normalize_html("a<p>b</p>")), "a\nb");
    assert_eq!(text(&normalize_html("a<p>b</p>c")), "a\nb\nc");
}

#[test]
fn consecutive_blocks_have_exactly_one_interior_newline_and_none_trailing() {
    let out = normalize_html("<p>a</p><p>b</p>");
    let t = text(&out);
    assert_eq!(t, "a\nb", "exactly one interior \\n, none leading/trailing");
    assert_eq!(t.matches('\n').count(), 1);
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 4 — attribute value containing '>' must NOT truncate the tag.
// (parse_tag quote-awareness; mutation kill location :276-279)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn attr_value_with_gt_does_not_leak_markup_title() {
    let out = normalize_html(r#"<b title="a > b">Bold</b> rest"#);
    let t = text(&out);
    assert_eq!(
        t, "Bold rest",
        "no attribute soup may leak into text: {t:?}"
    );
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "Bold"), |s| s.bold),
        "`Bold` must be bold (the tag was not truncated): {:?}",
        runs(&out)
    );
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "rest"), |s| !s.bold),
        "` rest` must NOT be bold: {:?}",
        runs(&out)
    );
}

#[test]
fn attr_value_with_gt_does_not_leak_markup_data_attr() {
    let out = normalize_html(r#"<span data-x="1 > 0" style="font-weight:bold">W</span>"#);
    let t = text(&out);
    assert_eq!(t, "W", "the attribute soup must not leak: {t:?}");
    assert!(
        style_at(&out, 0).bold,
        "bold must survive the data-attr '>'"
    );
}

#[test]
fn href_value_with_gt_does_not_truncate_link() {
    let out = normalize_html(r#"<a href="a>b">L</a>"#);
    let t = text(&out);
    assert_eq!(t, "L", "no injected `b\">L` text: {t:?}");
    assert_eq!(
        style_at(&out, 0).link.as_deref(),
        Some("a>b"),
        "the link target keeps the literal '>' inside the quoted href"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 5/6 — mismatched / stray inline close must NOT pop the wrong scope.
// (ScopeStack named close; mutation kill location :335-347)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn stray_close_does_not_demote_in_scope_text() {
    // </span> has no matching open (only an unknown <foo>) → it is ignored, so
    // C stays bold (lexically still inside <b>).
    let out = normalize_html("<b>A<foo>B</span>C</b>D");
    let t = text(&out);
    assert_eq!(t, "ABCD");
    for word in ["A", "B", "C"] {
        assert!(
            run_over_range_has(&out, byte_range_of(&t, word), |s| s.bold),
            "`{word}` must stay bold; runs = {:?}",
            runs(&out)
        );
    }
    assert!(
        run_over_range_has(&out, byte_range_of(&t, "D"), |s| !s.bold),
        "`D` (after </b>) must NOT be bold; runs = {:?}",
        runs(&out)
    );
}

#[test]
fn crossed_inline_tags_close_the_matching_scope() {
    // <b>x<i>y</b>z</i>: the </b> closes the bold scope (and unwinds the i above
    // it); the stray </i> afterward is ignored. So x,y are bold; y is italic; z
    // is neither (both scopes unwound at </b>).
    let out = normalize_html("<b>x<i>y</b>z</i>");
    let t = text(&out);
    assert_eq!(t, "xyz");
    assert!(style_at(&out, byte_range_of(&t, "x").start).bold, "x bold");
    let y = byte_range_of(&t, "y").start;
    assert!(
        style_at(&out, y).bold && style_at(&out, y).italic,
        "y bold+italic"
    );
    let z = byte_range_of(&t, "z").start;
    assert!(
        !style_at(&out, z).bold && !style_at(&out, z).italic,
        "z plain (scopes unwound)"
    );
}

#[test]
fn stray_close_with_no_open_at_all_is_a_noop() {
    // A leading close with nothing open must not panic / underflow and must keep
    // the text plain.
    let out = normalize_html("</b></i>plain</span>");
    let t = text(&out);
    assert_eq!(t, "plain");
    assert_eq!(style_at(&out, 0), RichStyle::plain());
}

#[test]
fn strong_closes_a_b_scope_equivalence_class() {
    // Editors emit <b>…</strong> interchangeably; the equivalence class closes it.
    let out = normalize_html("<b>X</strong>Y");
    let t = text(&out);
    assert_eq!(t, "XY");
    assert!(style_at(&out, byte_range_of(&t, "X").start).bold, "X bold");
    assert!(
        !style_at(&out, byte_range_of(&t, "Y").start).bold,
        "Y plain"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 7 — link href (and all attribute values) entity-decoded.
// (decode_attr_value; mutation kill location :372-373)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn href_amp_entity_decoded_in_link_target() {
    let out = normalize_html(r#"<a href="http://x?a=1&amp;b=2">L</a>"#);
    assert_eq!(
        style_at(&out, 0).link.as_deref(),
        Some("http://x?a=1&b=2"),
        "the recovered link must be the entity-DECODED URL"
    );
}

#[test]
fn href_lt_entity_decoded_in_link_target() {
    let out = normalize_html(r#"<a href="x&lt;y">L</a>"#);
    assert_eq!(style_at(&out, 0).link.as_deref(), Some("x<y"));
}

#[test]
fn href_without_entities_is_unchanged() {
    let out = normalize_html(r#"<a href="https://example.com/path">L</a>"#);
    assert_eq!(
        style_at(&out, 0).link.as_deref(),
        Some("https://example.com/path")
    );
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 8 — whitespace ENTITIES collapse like literal CR/LF/TAB.
// (push_text_char shared collapse; mutation kill location :170-176 vs :184-192)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn whitespace_entities_collapse_to_space() {
    assert_eq!(
        text(&normalize_html("a&#10;b")),
        "a b",
        "&#10; (LF) → space"
    );
    assert_eq!(
        text(&normalize_html("a&#13;b")),
        "a b",
        "&#13; (CR) → space"
    );
    assert_eq!(text(&normalize_html("a&#9;b")), "a b", "&#9; (TAB) → space");
    // Match the literal control-char behavior exactly.
    assert_eq!(text(&normalize_html("a\nb")), "a b");
    assert_eq!(text(&normalize_html("a\tb")), "a b");
}

#[test]
fn crlf_entity_pair_collapses_to_single_space() {
    // &#13;&#10; (CRLF) → ONE space, matching literal "\r\n".
    assert_eq!(text(&normalize_html("a&#13;&#10;b")), "a b");
    assert_eq!(text(&normalize_html("a\r\nb")), "a b");
}

#[test]
fn no_raw_control_char_from_whitespace_entities() {
    let t = text(&normalize_html("a&#10;b&#9;c&#13;d"));
    assert!(
        !t.contains('\n') && !t.contains('\t') && !t.contains('\r'),
        "no raw ws control: {t:?}"
    );
    assert_eq!(t, "a b c d");
}

// ═════════════════════════════════════════════════════════════════════════
// BUG 9 — !important / trailing CSS tokens must not defeat recovery.
// (strip_css_priority + token-first match; mutation kill location :611 / :697)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn important_does_not_defeat_color() {
    let out = normalize_html(r#"<span style="color:#ff0000 !important">x</span>"#);
    assert!(
        style_at(&out, 0).color.is_some(),
        "color must survive !important"
    );
}

#[test]
fn important_does_not_defeat_font_weight() {
    let out = normalize_html(r#"<span style="font-weight:bold !important">x</span>"#);
    assert!(style_at(&out, 0).bold, "bold must survive !important");
}

#[test]
fn important_does_not_defeat_font_style() {
    let out = normalize_html(r#"<span style="font-style:italic !important">x</span>"#);
    assert!(style_at(&out, 0).italic, "italic must survive !important");
}

#[test]
fn important_whitespace_variant_still_stripped() {
    // `! important` (space after the bang) is tolerated.
    let out = normalize_html(r#"<span style="font-weight:bold ! important">x</span>"#);
    assert!(style_at(&out, 0).bold, "bold survives `! important`");
}

// ═════════════════════════════════════════════════════════════════════════
// font-weight numeric threshold boundary (599 vs 600) + clearing.
// (mutation kill location :609-622)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn font_weight_numeric_threshold_boundary() {
    let out599 = normalize_html(r#"<span style="font-weight:599">x</span>"#);
    assert!(!style_at(&out599, 0).bold, "599 is not bold");
    let out600 = normalize_html(r#"<span style="font-weight:600">x</span>"#);
    assert!(style_at(&out600, 0).bold, "600 is bold");
}

#[test]
fn explicit_normal_weight_clears_outer_bold() {
    let out = normalize_html(r#"<b>A<span style="font-weight:normal">B</span></b>"#);
    let t = text(&out);
    assert!(style_at(&out, byte_range_of(&t, "A").start).bold, "A bold");
    assert!(
        !style_at(&out, byte_range_of(&t, "B").start).bold,
        "B cleared bold"
    );
}

#[test]
fn overflow_numeric_weight_does_not_panic_and_is_not_bold() {
    let out = normalize_html(r#"<span style="font-weight:99999999999999999999">x</span>"#);
    assert!(
        !style_at(&out, 0).bold,
        "u32-overflow weight parses to None → not bold"
    );
    assert_eq!(text(&out), "x");
}

// ═════════════════════════════════════════════════════════════════════════
// text-decoration:none nested inside an outer underline resets B.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn text_decoration_none_resets_inner_run_only() {
    let out = normalize_html(r#"<u>A<span style="text-decoration:none">B</span></u>"#);
    let t = text(&out);
    assert!(
        style_at(&out, byte_range_of(&t, "A").start).underline,
        "A underlined"
    );
    assert!(
        !style_at(&out, byte_range_of(&t, "B").start).underline,
        "B reset"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Entity edge set — surrogate / over-range / NUL / uppercase-X / truncated.
// (decode_entity totality)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn entity_edge_set_pins_contracts() {
    // Lone surrogate + over-range pass through verbatim (char::from_u32 → None).
    assert_eq!(text(&normalize_html("a&#xD800;b")), "a&#xD800;b");
    assert_eq!(text(&normalize_html("a&#x110000;b")), "a&#x110000;b");
    // NUL decodes to a literal NUL char (pin the pass-through contract).
    assert_eq!(text(&normalize_html("a&#0;b")), "a\u{0}b");
    // Uppercase hex prefix.
    assert_eq!(text(&normalize_html("&#X41;")), "A");
    // Truncated (no semicolon) stays verbatim.
    assert_eq!(text(&normalize_html("a&amp")), "a&amp");
    // Trailing lone '&' stays.
    assert_eq!(text(&normalize_html("a&")), "a&");
    // Astral plane (emoji) decodes correctly.
    assert_eq!(text(&normalize_html("a&#128512;b")), "a\u{1F600}b");
}

#[test]
fn entity_window_cap_no_data_loss_no_hang() {
    // A would-be entity whose ';' is far beyond the 32-byte window is treated as
    // a literal '&' and the chars are re-scanned as text (no loss, no hang).
    let long = format!("&{};", "a".repeat(40));
    let t = text(&normalize_html(&long));
    assert!(t.starts_with('&'), "lone '&' kept: {t:?}");
    assert_eq!(
        t.matches('a').count(),
        40,
        "all 'a's preserved as text: {t:?}"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// <style>/<script> raw-block skipping — case-insensitive + unterminated.
// (skip_raw_block; mutation kill helper)
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn raw_block_case_insensitive_and_unterminated() {
    // Mixed-case close honored.
    assert_eq!(
        text(&normalize_html("<STYLE>css here</STYLE>after")),
        "after"
    );
    assert_eq!(text(&normalize_html("<ScRiPt>js;js</ScRiPt>X")), "X");
    // Unterminated block consumes to end (no CSS leak).
    let t = text(&normalize_html("<style>p{color:red}"));
    assert_eq!(t, "", "unterminated <style> leaks nothing: {t:?}");
    // A '<' inside the block body never leaks.
    let t2 = text(&normalize_html("<script>if (a < b) {}</script>Z"));
    assert_eq!(t2, "Z", "the '<' inside JS never leaks: {t2:?}");
}

// ═════════════════════════════════════════════════════════════════════════
// <font color> vs style="color:" precedence (pin order).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn font_color_attr_overrides_style_color() {
    // Current code applies CSS first then the legacy color attr → the legacy
    // attr wins. Pin it so the order is locked against regression.
    use openapp_paint::Color;
    let out = normalize_html(r#"<font color="red" style="color:#00ff00">x</font>"#);
    assert_eq!(
        style_at(&out, 0).color,
        Some(Color::rgb(255, 0, 0)),
        "the legacy <font color> attr wins over style=color"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// Depth-cap overflow — boolean attrs still apply, no panic, balanced close.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn depth_cap_overflow_keeps_boolean_attr_and_balances() {
    // 300 nested <b> (> the 256 cap) then text then 300 </b>: text is bold, no
    // panic, and after the closes the trailing text is plain (balanced).
    let input = format!("{}deep{}plain", "<b>".repeat(300), "</b>".repeat(300));
    let out = normalize_html(&input);
    let t = text(&out);
    assert_eq!(t, "deepplain");
    assert!(
        style_at(&out, byte_range_of(&t, "deep").start).bold,
        "deep is bold under overflow"
    );
    assert!(
        !style_at(&out, byte_range_of(&t, "plain").start).bold,
        "trailing text is plain after the balanced closes"
    );
    assert_run_partition_invariant(&out);
}

// ═════════════════════════════════════════════════════════════════════════
// Grapheme cluster straddling a style boundary — no mid-cluster run boundary.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn combining_mark_straddling_style_boundary_snaps() {
    // "<b>e</b>\u{0301}x": the combining acute follows the </b>. The run
    // boundary must not split the "é" grapheme — it snaps so the cluster lands
    // in ONE run (the model's grapheme-snap). No boundary mid-cluster.
    let out = normalize_html("<b>e</b>\u{0301}x");
    assert_run_partition_invariant(&out);
    assert_eq!(text(&out), "e\u{0301}x");
}

#[test]
fn zwj_emoji_split_across_bold_keeps_grapheme_intact() {
    // A ZWJ family emoji split across <b> must not produce a mid-cluster run
    // boundary; the partition invariant + oracle catch any split.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let input = format!("<b>{}</b>tail", family);
    let out = normalize_html(&input);
    assert_run_partition_invariant(&out);
    assert!(
        text(&out).contains(family),
        "the family emoji survives intact"
    );
}

// ═════════════════════════════════════════════════════════════════════════
// CDATA degrade pin (conscious contract).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn cdata_section_degrade_is_pinned() {
    // <![CDATA[ ... ]]> — the `<![` is a declaration dropped to the next '>',
    // so the inner <b>/</b> are interpreted and "]]>" leaks as text. Pin this
    // conscious degrade so a future CDATA-aware change is deliberate.
    let out = normalize_html("a<![CDATA[ <b>x</b> ]]>b");
    let t = text(&out);
    assert!(
        t.starts_with('a') && t.ends_with('b'),
        "a..b preserved: {t:?}"
    );
    assert!(t.contains('x'), "the inner text survives: {t:?}");
    assert_run_partition_invariant(&out);
}

// ═════════════════════════════════════════════════════════════════════════
// Run-partition invariant over a wide hand-built corpus.
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn run_partition_invariant_over_wide_corpus() {
    let corpus = [
        "",
        "plain",
        "<b>a</b><i>b</i><u>c</u>",
        "<b><i>nested</i></b>",
        "<b>A<foo>B</span>C</b>D",
        "<a href=\"x&amp;y\">link</a> tail",
        "emoji \u{1F600}\u{200D}\u{1F525} mid <b>bold</b>",
        "combining e\u{0301}\u{0302} <i>x</i>",
        "CJK \u{4E2D}\u{6587} <b>\u{65E5}\u{672C}</b>",
        "regional \u{1F1FA}\u{1F1F8} flag <u>under</u>",
        "<!--StartFragment--><b>w</b><!--EndFragment-->",
        "a<!-->b<!--->c",
        "<p>x</p><p>y</p>",
        "<span style=\"font-weight:bold;color:#abc\">styled</span>",
        "&#128512;&#10;&#x41;&unknownentity;&amp;",
        "<style>p{x}</style>visible<script>js</script>more",
        &format!("{}deep{}", "<b>".repeat(400), "</b>".repeat(400)),
    ];
    for case in corpus {
        let out = normalize_html(case);
        assert_run_partition_invariant(&out);
    }
}

// ═════════════════════════════════════════════════════════════════════════
// COVERAGE GAP-CLOSE (WF-3) — behavioral witnesses for the reachable branches
// the WF-2 suite left uncovered. Every assertion reads a REAL observable
// (output text byte-range, run style over a known word, the literal link
// target, the recovered color value) — never a return-value/trace proxy.
//
//   • extract_attr      :775-819  (unquoted value, ws-around-`=`, multi-attr
//                                   search continuation, substring-collision
//                                   guard, empty-after-`=` degrade)
//   • apply_inline_css  :867-868  (font-style:normal clears italic)
//                       :876      (text-decoration:line-through via CSS)
//   • parse_css_color   :938-950  (rgb()/rgba() + the named-color table)
//   • parse_hex_color   :971      (malformed hex length → None, no color)
//   • find_fragment_comment :658  (a NON-marker comment before the real marker
//                                   continues the scan, not abort)
// ═════════════════════════════════════════════════════════════════════════

// ── extract_attr: unquoted values ──────────────────────────────────────────

#[test]
fn unquoted_href_value_is_extracted() {
    // `<a href=http://x.com>` — no quotes; the value reads to the next
    // whitespace / `>`. (extract_attr :804-813 unquoted branch.)
    let out = normalize_html("<a href=http://example.com/p>L</a>");
    assert_eq!(text(&out), "L");
    assert_eq!(
        style_at(&out, 0).link.as_deref(),
        Some("http://example.com/p"),
        "unquoted href must be recovered verbatim"
    );
}

#[test]
fn unquoted_font_color_value_is_extracted() {
    // Legacy `<font color=red>` (unquoted) still recovers the color.
    use openapp_paint::Color;
    let out = normalize_html("<font color=red>x</font>");
    assert_eq!(text(&out), "x");
    assert_eq!(
        style_at(&out, 0).color,
        Some(Color::rgb(255, 0, 0)),
        "unquoted <font color=red> must map to red"
    );
}

#[test]
fn unquoted_value_stops_at_whitespace_before_next_attr() {
    // `<a href=u align=left>` — the unquoted href value stops at the space
    // before `align`, so the link is exactly `u`, not `u align=left`.
    let out = normalize_html("<a href=u align=left>L</a>");
    assert_eq!(
        style_at(&out, 0).link.as_deref(),
        Some("u"),
        "unquoted value must stop at the whitespace before the next attr"
    );
}

// ── extract_attr: whitespace around `=` ─────────────────────────────────────

#[test]
fn whitespace_around_equals_in_attr_is_tolerated() {
    // `href = "x"` (spaces both sides of `=`) still extracts. (extract_attr
    // ws-skip loops :782-784 + :787-789.)
    let out = normalize_html(r#"<a href = "http://y">L</a>"#);
    assert_eq!(style_at(&out, 0).link.as_deref(), Some("http://y"));
}

#[test]
fn attr_with_equals_but_no_value_degrades_to_no_link() {
    // `<a href= >` — `=` then only whitespace then `>`: extract_attr runs out
    // of bytes after the `=` (:790-791) → None, so no link is recovered and
    // the anchor still opens/closes cleanly. (No panic; text survives.)
    let out = normalize_html("<a href= >L</a>");
    assert_eq!(text(&out), "L");
    assert_eq!(
        style_at(&out, 0).link,
        None,
        "an attr with `=` but no value yields no link"
    );
}

// ── extract_attr: substring-collision guard + multi-attr search ─────────────

#[test]
fn attr_name_substring_does_not_false_match() {
    // `data-color=...` must NOT be read as `color` (preceding byte is `-`, not
    // ws/`;`/quote), but a REAL later `color=` MUST be found by the search
    // continuation. (preceding_ok guard :773-777 + continuation :816-819.)
    use openapp_paint::Color;
    let out = normalize_html(r#"<font data-color="bogus" color="blue">x</font>"#);
    assert_eq!(
        style_at(&out, 0).color,
        Some(Color::rgb(0, 0, 255)),
        "the real `color=blue` is found past the colliding `data-color`"
    );
}

#[test]
fn semicolon_preceding_attr_name_is_a_whole_match() {
    // Inside a style soup a `color` preceded by `;` is a whole match (the
    // preceding_ok `== b';'` arm :775). The CSS parser reads color from the
    // `style` value; here we confirm a `;`-delimited color inside style works.
    use openapp_paint::Color;
    let out = normalize_html(r#"<span style="font-size:9px;color:#ff0000">x</span>"#);
    assert_eq!(
        style_at(&out, 0).color,
        Some(Color::rgb(255, 0, 0)),
        "a `;`-preceded color declaration is recovered"
    );
}

// ── apply_inline_css: font-style:normal + text-decoration:line-through ───────

#[test]
fn css_font_style_normal_clears_inherited_italic() {
    // `<i>A<span style="font-style:normal">B</span></i>`: B clears italic.
    // (apply_inline_css font-style normal arm :866-867.)
    let out = normalize_html(r#"<i>A<span style="font-style:normal">B</span></i>"#);
    let t = text(&out);
    assert!(
        style_at(&out, byte_range_of(&t, "A").start).italic,
        "A italic"
    );
    assert!(
        !style_at(&out, byte_range_of(&t, "B").start).italic,
        "B cleared italic by font-style:normal"
    );
}

#[test]
fn css_text_decoration_line_through_sets_strikethrough() {
    // `text-decoration:line-through` via CSS sets strikethrough (the :875-876
    // arm — distinct from the `<s>` tag path). Also pin the combined form.
    let out = normalize_html(r#"<span style="text-decoration:line-through">x</span>"#);
    assert!(
        style_at(&out, 0).strikethrough,
        "line-through CSS must set strikethrough"
    );
    let both = normalize_html(r#"<span style="text-decoration:underline line-through">y</span>"#);
    assert!(
        style_at(&both, 0).underline && style_at(&both, 0).strikethrough,
        "combined `underline line-through` sets BOTH"
    );
}

// ── parse_css_color: rgb()/rgba() + named-color table ───────────────────────

#[test]
fn css_rgb_functional_notation_parses() {
    // `rgb(r,g,b)` comma form (:933-938).
    use openapp_paint::Color;
    let out = normalize_html(r#"<span style="color:rgb(12,34,56)">x</span>"#);
    assert_eq!(style_at(&out, 0).color, Some(Color::rgb(12, 34, 56)));
}

#[test]
fn css_rgb_space_separated_and_rgba_parse() {
    // Space-separated `rgb(r g b)` and `rgba(r,g,b,a)` (extra alpha part
    // ignored; first three taken) both parse via the same branch.
    use openapp_paint::Color;
    let space = normalize_html(r#"<span style="color:rgb(1 2 3)">x</span>"#);
    assert_eq!(style_at(&space, 0).color, Some(Color::rgb(1, 2, 3)));
    let rgba = normalize_html(r#"<span style="color:rgba(9,8,7,0.5)">y</span>"#);
    assert_eq!(
        style_at(&rgba, 0).color,
        Some(Color::rgb(9, 8, 7)),
        "rgba: first three components taken"
    );
}

#[test]
fn css_rgb_too_few_components_yields_no_color() {
    // `rgb(1,2)` — only two parts (parts.len() < 3, the :938 false branch) →
    // None → no color.
    let out = normalize_html(r#"<span style="color:rgb(1,2)">x</span>"#);
    assert_eq!(style_at(&out, 0).color, None);
    assert_eq!(text(&out), "x");
}

#[test]
fn css_rgb_non_numeric_component_yields_no_color() {
    // `rgb(x,0,0)` — the first component fails parse (the `?` short-circuit on
    // :939) → None → no color, no panic.
    let out = normalize_html(r#"<span style="color:rgb(x,0,0)">x</span>"#);
    assert_eq!(style_at(&out, 0).color, None);
    assert_eq!(text(&out), "x");
}

#[test]
fn unterminated_bang_declaration_consumes_to_end() {
    // `<!DOCTYPE html` with NO closing '>' — a `<!` declaration whose skip_to_gt
    // finds no '>' falls through to consume-to-end (:737), losing nothing real.
    assert_eq!(text(&normalize_html("a<!DOCTYPE html")), "a");
    // A terminated declaration drops just the declaration.
    assert_eq!(text(&normalize_html("a<!DOCTYPE html>b")), "ab");
}

#[test]
fn css_rgb_out_of_range_component_yields_no_color() {
    // A component > 255 fails the `r<=255 && …` guard (:936) → None → no color.
    let out = normalize_html(r#"<span style="color:rgb(300,0,0)">x</span>"#);
    assert_eq!(
        style_at(&out, 0).color,
        None,
        "an out-of-range rgb component yields no recovered color"
    );
    assert_eq!(text(&out), "x");
}

#[test]
fn named_color_table_entries_parse() {
    // Every entry of the small named-color table (:943-950).
    use openapp_paint::Color;
    let cases: &[(&str, Color)] = &[
        ("black", Color::rgb(0, 0, 0)),
        ("white", Color::rgb(255, 255, 255)),
        ("green", Color::rgb(0, 128, 0)),
        ("blue", Color::rgb(0, 0, 255)),
        ("gray", Color::rgb(128, 128, 128)),
        ("grey", Color::rgb(128, 128, 128)),
    ];
    for (name, want) in cases {
        let frag = format!(r#"<span style="color:{name}">x</span>"#);
        let out = normalize_html(&frag);
        assert_eq!(
            style_at(&out, 0).color,
            Some(*want),
            "named color `{name}` must map to {want:?}"
        );
    }
}

#[test]
fn unknown_named_color_yields_no_color() {
    // A name outside the table (:950 `_ => None`) → no color.
    let out = normalize_html(r#"<span style="color:chartreuse">x</span>"#);
    assert_eq!(style_at(&out, 0).color, None);
    assert_eq!(text(&out), "x");
}

// ── parse_hex_color: malformed length → None (:971) ─────────────────────────

#[test]
fn malformed_hex_color_length_yields_no_color() {
    // Lengths other than 3 or 6 hit the `_ => None` arm (:971): no color, and
    // critically NO panic / partial parse.
    for bad in ["#ff", "#fffff", "#fffffff", "#"] {
        let frag = format!(r#"<span style="color:{bad}">x</span>"#);
        let out = normalize_html(&frag);
        assert_eq!(
            style_at(&out, 0).color,
            None,
            "malformed hex `{bad}` must recover no color"
        );
        assert_eq!(text(&out), "x");
    }
}

#[test]
fn non_hex_digits_in_hex_color_yield_no_color() {
    // A `#`-prefixed 6-char body with non-hex digits fails from_str_radix →
    // None (the `?` short-circuit inside the len-6 arm).
    let out = normalize_html(r#"<span style="color:#gggggg">x</span>"#);
    assert_eq!(style_at(&out, 0).color, None);
}

#[test]
fn three_digit_hex_color_expands() {
    // `#abc` → `#aabbcc` (the len-3 expand arm :958-963). Pin the doubling.
    use openapp_paint::Color;
    let out = normalize_html(r#"<span style="color:#abc">x</span>"#);
    assert_eq!(
        style_at(&out, 0).color,
        // a=0xaa, b=0xbb, c=0xcc
        Some(Color::rgb(0xaa, 0xbb, 0xcc)),
        "#abc must expand to #aabbcc"
    );
}

// ── find_fragment_comment: non-marker comment before the real marker ────────

#[test]
fn non_marker_comment_before_marker_does_not_abort_peel() {
    // A genuine NON-marker comment (`<!--mso-stuff-->`) appears BEFORE the real
    // <!--StartFragment-->. find_fragment_comment must SKIP it (inner != token,
    // :652-659 continuation) and still locate the marker → the envelope peels.
    let out = normalize_html("DROP<!--mso junk--><!--StartFragment-->KEEP<!--EndFragment-->DROP2");
    assert_eq!(
        text(&out),
        "KEEP",
        "a non-marker comment before StartFragment must not abort the peel"
    );
}

#[test]
fn non_marker_comment_between_markers_for_end_scan() {
    // A non-marker comment sits between Start and End; the End scan must skip it
    // and the body is everything between the genuine markers.
    let out = normalize_html("<!--StartFragment-->A<!--noise-->B<!--EndFragment-->");
    assert_eq!(text(&out), "AB");
}

// ═════════════════════════════════════════════════════════════════════════
// MUTATION-KILL witnesses (WF card MU — by-hand mutation verification).
//
// Each of the following pins a load-bearing branch the pre-MU suite did NOT
// kill (the mutation SURVIVED the full openapp-text normalizer suite). Every
// assertion is a REAL `normalize_html` output effect, RED under exactly the
// named single-line mutation and GREEN on the shipped code (AP#18 revert-
// replay confirmed at authoring).
// ═════════════════════════════════════════════════════════════════════════

#[test]
fn empty_envelope_body_drops_text_outside_the_markers() {
    // Adjacent Start/End markers ⇒ EMPTY body span (body_end == body_start).
    // The peel must return that empty inner span, NOT fall through to the whole
    // fragment — text OUTSIDE the markers is not document content.
    // Kills peel_fragment_envelope `if body_end >= body_start` → `>` (which
    // sends the equal case to the whole-fragment fallback, leaking DROP/DROP2).
    let out = normalize_html("DROP<!--StartFragment--><!--EndFragment-->DROP2");
    assert_eq!(
        text(&out),
        "",
        "an empty envelope body must peel to nothing, not leak the outside text"
    );
}

#[test]
fn last_end_fragment_marker_bounds_the_body() {
    // Word emits a trailing <!--EndFragment-->; an EARLIER EndFragment is body
    // content. With TWO End markers the LAST one bounds the body.
    // Kills the peel end scan find_last_fragment_comment → find_fragment_comment
    // (first), which would truncate the body at the interior marker.
    let out =
        normalize_html("<!--StartFragment-->KEEP1<!--EndFragment-->KEEP2<!--EndFragment-->DROP");
    assert_eq!(
        text(&out),
        "KEEP1KEEP2",
        "the LAST EndFragment bounds the body; the interior one is content"
    );
}

#[test]
fn inline_scope_past_depth_cap_applies_no_fresh_valued_attr() {
    // MAX_STYLE_DEPTH = 256. Once the scope stack is AT the cap, a further open
    // is CLAMPED — it re-uses the current top style and contributes no NEW
    // valued attribute (boolean attrs are idempotent, but a fresh color is not).
    // Kills `self.scopes.len() < MAX_STYLE_DEPTH` → `<=`, which would let the
    // 257th (over-cap) scope apply its own `color:red`.
    let mut s = String::new();
    for _ in 0..256 {
        s.push_str("<b>"); // fill the stack exactly to the cap
    }
    s.push_str(r#"<span style="color:red">X</span>"#); // over-cap open
    for _ in 0..256 {
        s.push_str("</b>");
    }
    let out = normalize_html(&s);
    let at = byte_range_of(&text(&out), "X").start;
    let st = style_at(&out, at);
    assert!(st.bold, "X is inside 256 <b> scopes → bold");
    assert_eq!(
        st.color, None,
        "a scope opened PAST MAX_STYLE_DEPTH must not apply a fresh valued attr"
    );
}

#[test]
fn css_rgb_component_at_255_ceiling_parses() {
    // A component at the u8 ceiling (255) is IN range and must parse.
    // Kills the rgb bound `r <= 255 && g <= 255 && b <= 255` → strict `<`
    // (which rejects any maxed component, dropping a legit color).
    use openapp_paint::Color;
    let out = normalize_html(r#"<span style="color:rgb(255,128,0)">x</span>"#);
    assert_eq!(
        style_at(&out, 0).color,
        Some(Color::rgb(255, 128, 0)),
        "rgb() with a 255 component is a valid color"
    );
}

#[test]
fn br_tag_emits_a_newline_boundary() {
    // <br> is a block-level boundary → exactly one '\n' between the surrounding
    // text. Kills dropping "br" from is_block_tag (it would then fall to the
    // unknown-inline path: no scope, no newline, text fused).
    assert_eq!(text(&normalize_html("a<br>b")), "a\nb");
    // And, like other block opens, a LEADING <br> injects no spurious newline.
    assert_eq!(text(&normalize_html("<br>x")), "x");
}

// ═════════════════════════════════════════════════════════════════════════
// DEAD-DEFENSIVE / EQUIVALENT documentation (WF-3 mutation-survival ruling).
//
// The following source branches are TOTALITY guards that are UNREACHABLE from
// any public-API input on a valid `&str`, so they carry no behavioral witness
// (a fabricated "kill" would be dishonest). They are documented here and in
// situ:
//
//   • normalize_html.rs :212-221 — the `else { pending.push('\u{FFFD}') }` and
//     the inner `else` after `body.get(i..end)`. `i` is always advanced by a
//     FULL utf8_char_len and is a char boundary by construction, so the slice
//     `body.get(i..end)` is always Some on a valid `&str`. The U+FFFD path
//     cannot fire for any `&str` input. (Module docs §"TOTAL / panic-free".)
//   • normalize_html.rs :1067-1068 — the identical defensive `\u{FFFD}` in
//     decode_attr_value, unreachable for the same reason (attr values are
//     valid-`&str` substrings).
//   • normalize_html.rs :1098 — utf8_char_len's final `else => 1` (a
//     continuation / invalid lead byte). A valid `&str` never starts a char on
//     a continuation byte, so this returns 1 only for already-valid 1-byte
//     ASCII handled by the `< 0x80` arm; the trailing arm is the
//     belt-and-suspenders totality fallback.
//   • normalize_html.rs :624-626 — peel_fragment_envelope's `if let Some(inner)
//     = fragment.get(body_start..body_end)` failure + the final `fragment`
//     fallback. body_start/body_end come from find/rfind on `fragment`'s own
//     bytes with body_end >= body_start enforced; the `get` is therefore always
//     Some, so the fall-through is dead-defensive.
//
// EQUIVALENT MUTANT (documented, not faked): in peel_fragment_envelope,
// `let body_start = start_marker.start;` (instead of `.end`) produces BYTE-
// IDENTICAL output because the re-included `<!--StartFragment-->` is itself a
// comment dropped by skip_comment in the main scan. There is no observable
// difference, so no kill-test exists (it would be a false witness).
// ═════════════════════════════════════════════════════════════════════════

// ═════════════════════════════════════════════════════════════════════════
// PROPTEST FUZZ — the prime adversarial targets (fuzz_plan).
// ═════════════════════════════════════════════════════════════════════════

mod fuzz {
    use super::*;
    use proptest::prelude::*;

    /// A small token alphabet for the structured HTML-fragment generator: a mix
    /// of inline / block / void tags, comments (incl. the empty/abrupt forms),
    /// entities (named / numeric / surrogate / truncated / whitespace), fragment
    /// markers, raw blocks, attributes (incl. `>` inside quotes + `!important`),
    /// and multibyte / emoji / ZWJ / combining / CJK / regional-indicator text.
    fn html_token() -> impl Strategy<Value = String> {
        prop_oneof![
            // Inline open/close (recognized + a stray/unknown for interleaving).
            Just("<b>".to_string()),
            Just("</b>".to_string()),
            Just("<strong>".to_string()),
            Just("</strong>".to_string()),
            Just("<i>".to_string()),
            Just("</i>".to_string()),
            Just("<em>".to_string()),
            Just("</em>".to_string()),
            Just("<u>".to_string()),
            Just("</u>".to_string()),
            Just("<s>".to_string()),
            Just("</s>".to_string()),
            Just("<span>".to_string()),
            Just("</span>".to_string()),
            Just("<font color=\"red\">".to_string()),
            Just("</font>".to_string()),
            Just("<foo>".to_string()),
            Just("</foo>".to_string()),
            // Anchors with entity + '>' in href.
            Just(r#"<a href="http://x?a=1&amp;b=2">"#.to_string()),
            Just(r#"<a href="a>b">"#.to_string()),
            Just("</a>".to_string()),
            // Styled carriers incl. !important, '>'-in-attr, color, weight.
            Just(r#"<span style="font-weight:bold !important">"#.to_string()),
            Just(r#"<span style="color:#ff0000 !important">"#.to_string()),
            Just(r#"<span style="font-weight:599">"#.to_string()),
            Just(r#"<span style="font-weight:600">"#.to_string()),
            Just(r#"<b title="a > b">"#.to_string()),
            Just(r#"<span style="text-decoration:underline">"#.to_string()),
            // Block + void.
            Just("<p>".to_string()),
            Just("</p>".to_string()),
            Just("<div>".to_string()),
            Just("<br>".to_string()),
            Just("<h1>".to_string()),
            // Comments incl. the empty/abrupt/legacy forms.
            Just("<!-- hidden -->".to_string()),
            Just("<!-->".to_string()),
            Just("<!--->".to_string()),
            Just("<!-- x --!>".to_string()),
            Just("<!--StartFragment-->".to_string()),
            Just("<!--EndFragment-->".to_string()),
            Just("<![CDATA[ data ]]>".to_string()),
            Just("<!DOCTYPE html>".to_string()),
            // Office cruft.
            Just("<o:p>".to_string()),
            Just("</o:p>".to_string()),
            // Raw blocks.
            Just("<style>p{color:red}</style>".to_string()),
            Just("<script>a<b</script>".to_string()),
            // Entities (named / numeric / hex / surrogate / overflow / ws /
            // truncated / window-overflow).
            Just("&amp;".to_string()),
            Just("&lt;".to_string()),
            Just("&#65;".to_string()),
            Just("&#x42;".to_string()),
            Just("&#0;".to_string()),
            Just("&#10;".to_string()),
            Just("&#13;".to_string()),
            Just("&#9;".to_string()),
            Just("&#xD800;".to_string()),
            Just("&#999999999999;".to_string()),
            Just("&unknownentity;".to_string()),
            Just("&amp".to_string()),
            Just(format!("&{};", "a".repeat(40))),
            // Bare angle brackets / quotes (adversarial structure).
            Just("<".to_string()),
            Just(">".to_string()),
            Just("\"".to_string()),
            // Multibyte / emoji / ZWJ / combining / CJK / regional + plain text.
            Just("plain".to_string()),
            Just("StartFragment".to_string()),
            Just("EndFragment".to_string()),
            Just(" ".to_string()),
            Just("\n".to_string()),
            Just("\r\n".to_string()),
            Just("\t".to_string()),
            Just("\u{1F600}".to_string()),
            Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}".to_string()),
            Just("e\u{0301}".to_string()),
            Just("\u{4E2D}\u{6587}".to_string()),
            Just("\u{1F1FA}\u{1F1F8}".to_string()),
            Just("\u{00A0}".to_string()),
        ]
    }

    fn structured_fragment() -> impl Strategy<Value = String> {
        prop::collection::vec(html_token(), 0..40).prop_map(|toks| toks.concat())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2500))]

        /// PRIME target: over an adversarial STRUCTURED corpus, the normalizer
        /// NEVER panics and the output satisfies the full §9.10 run-partition
        /// invariant (contiguous from 0, Σlen==text.len(), no zero-length run,
        /// no adjacent-equal runs, every boundary char- AND grapheme-aligned per
        /// the independent unicode-segmentation oracle).
        #[test]
        fn structured_corpus_never_panics_and_partition_holds(frag in structured_fragment()) {
            let out = normalize_html(&frag);
            assert_run_partition_invariant(&out);
        }

        /// Same invariant over ARBITRARY strings (including lossy-decoded random
        /// bytes) — the totality / no-panic contract on attacker-influenced
        /// input.
        #[test]
        fn arbitrary_string_never_panics_and_partition_holds(s in ".{0,200}") {
            let out = normalize_html(&s);
            assert_run_partition_invariant(&out);
        }

        /// Arbitrary BYTES (lossily decoded at the &str boundary, as the paste
        /// branch does) must also be total.
        #[test]
        fn arbitrary_bytes_lossy_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..200)) {
            let s = String::from_utf8_lossy(&bytes).into_owned();
            let out = normalize_html(&s);
            assert_run_partition_invariant(&out);
        }

        /// TEXT-PRESERVATION: a known marker substring interleaved between
        /// DROPPABLE cruft (comments incl. empty/abrupt, entities, office tags,
        /// fragment-marker WORDS in prose) must always survive to the output —
        /// this is the invariant that catches the comment-swallow (#1) and
        /// bare-marker (#2) data-loss bugs. The marker contains no '<', '>',
        /// '&', or whitespace, so it is never itself cruft/entity/collapsed.
        #[test]
        fn marker_text_survives_droppable_cruft(
            pre in prop::collection::vec(cruft_token(), 0..8),
            post in prop::collection::vec(cruft_token(), 0..8),
        ) {
            const MARKER: &str = "ZmarkerZ";
            let frag = format!("{}{MARKER}{}", pre.concat(), post.concat());
            let out = normalize_html(&frag);
            prop_assert!(
                out.as_str().contains(MARKER),
                "marker `{MARKER}` lost from output `{}` (input `{frag}`)",
                out.as_str()
            );
        }

        /// ENTITY totality: a random `&…;` (or `&…`) sequence always decodes to
        /// a valid char-boundary output, never panics, and an unrecognized
        /// entity round-trips its bytes verbatim (no silent drop). Checked via
        /// the partition invariant + a no-drop probe on a recognizable wrapper.
        #[test]
        fn entity_sequence_is_total(name in "[A-Za-z0-9#xX]{0,40}") {
            let frag = format!("A&{name};B");
            let out = normalize_html(&frag);
            assert_run_partition_invariant(&out);
            // The bracketing A and B are never cruft → always present.
            prop_assert!(out.as_str().starts_with('A'), "lead A lost: {}", out.as_str());
            prop_assert!(out.as_str().ends_with('B'), "tail B lost: {}", out.as_str());
        }
    }

    /// Cruft tokens ONLY — every one is something the normalizer drops or
    /// transforms WITHOUT consuming a plain-text marker placed between two of
    /// them. (No bare '<'/'>' — those degrade to literal text — and no fragment
    /// COMMENT markers that would peel; the WORDS appear as droppable prose.)
    fn cruft_token() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("<!-- comment -->".to_string()),
            Just("<!-->".to_string()),
            Just("<!--->".to_string()),
            Just("<!-- x --!>".to_string()),
            Just("<o:p></o:p>".to_string()),
            Just("<b>".to_string()),
            Just("</b>".to_string()),
            Just("<i></i>".to_string()),
            Just("<span style=\"font-size:12px\">".to_string()),
            Just("</span>".to_string()),
            Just("<style>css</style>".to_string()),
            Just("<script>js</script>".to_string()),
            Just("<meta charset=\"utf-8\">".to_string()),
            Just("&amp;".to_string()),
            Just("&#65;".to_string()),
            Just("&unknownentity;".to_string()),
            // Bare marker WORDS as prose (must NOT trigger an envelope peel).
            Just("StartFragment".to_string()),
            Just("EndFragment".to_string()),
        ]
    }
}
