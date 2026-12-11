//! **Property / fuzz harness for [`openapp_text::normalize_html`]** (Wave-2 F).
//!
//! `normalize_html` is a hand-rolled, allocation-bounded scanner over
//! ATTACKER-INFLUENCED clipboard HTML (paste from a hostile page). Its module
//! docs promise it is TOTAL (never panics), size-bounded, and produces a
//! well-formed [`StyledString`] whose runs partition the output. The corpus
//! (`behavioral_p6_html_normalizer_corpus.rs`) + hardening
//! (`behavioral_p6_html_normalizer_hardening.rs`) suites pin the KNOWN shapes;
//! this file adds the ADVERSARIAL breadth those cannot: several hundred
//! generated cases per arm asserting the total-function invariants on inputs no
//! human enumerated.
//!
//! ## Idiom (house)
//!
//! `proptest` is the workspace property-test harness (dev-dep in this crate's
//! `Cargo.toml`, already driving `harden_p6_styled_layout_proptest.rs` etc.), so
//! this file uses it rather than a hand-rolled PRNG — same shrinking + the
//! `proptest-regressions/` freeze the repo already conventions on. Cases are
//! bounded (`ProptestConfig::cases`) and input sizes are capped so the whole
//! file stays well under a second warm.
//!
//! ## Two generators (per the card)
//!
//! - **Raw soup** — arbitrary strings biased toward markup metacharacters
//!   (`< > / = " ' ; : & - ! space`), null bytes, and multi-byte Unicode, PLUS
//!   a byte-level arm run through `String::from_utf8_lossy` (mirroring the real
//!   clipboard boundary) so INVALID-UTF-8 → `U+FFFD` lossy artifacts are
//!   exercised. Lengths `0..~4KB`.
//! - **Structured fragments** — recursively composed from the real inline/block
//!   tag vocabulary, unknown tags, `style="…"` attributes drawing valid AND
//!   adversarial values (huge / negative / `NaN` / `inf` / `em` / `%` sizes,
//!   quoted/unquoted family lists, kilobyte tokens, unterminated quotes),
//!   HTML comments, and `StartFragment`/`EndFragment` envelopes (well-formed,
//!   unterminated, out-of-order, duplicated), with unbalanced/interleaved
//!   open-close and nesting AT/PAST the depth cap.
//!
//! ## Invariants (each a helper so a failure prints the offending input)
//!
//! 1. **No panic** — the harness IS the `catch_unwind`: a panicking
//!    `normalize_html` fails the test.
//! 2. **Well-formed output** — `&str` output is UTF-8 by type; the run spans
//!    are contiguous from 0, gap-free, non-overlapping, on char AND grapheme
//!    boundaries, cover EXACTLY `[0, len)`, and adjacent runs coalesce.
//! 3. **Bounded recovered attributes** — every `font_size` is finite ∈
//!    `1.0..=512.0`; every `font_family` is non-empty and `≤ 128` bytes;
//!    `superscript && subscript` is never both-set on one run.
//! 4. **Size-bounded output** — output byte length `≤` input byte length.
//!    VERIFIED non-growth: tags are consumed (emit 0 or 1 `\n`), whitespace
//!    controls collapse to one space, and every entity's source (`&…;`, `≥ 4`
//!    bytes for a `≤ 4`-byte scalar) is longer than its decode — so decoding
//!    SHRINKS. The assert is the falsifiable guard on that reasoning.
//! 5. **Determinism** — the same input yields byte-identical output (text +
//!    runs) on a second call.
//!
//! ## Regression corpus
//!
//! A frozen arm of NAMED literal cases documents the interesting shapes probed
//! during development (empty/abrupt comments, past-cap nesting, unterminated
//! envelope, `<sub><sup>` exclusivity, huge/negative/`NaN` sizes, kilobyte
//! family, unterminated quote). Each runs through the SAME invariant checker.
//!
//! ## DO NOT delete / `#[ignore]` / weaken any assertion.

use openapp_text::{normalize_html, BytePos, RichStyle, StyledString, StyledTextModel, TextModel};
use proptest::prelude::*;
use std::collections::HashSet;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

// These mirror the private constants in `normalize_html.rs`; if the production
// caps move, these gates must move with them (that is the point — they pin the
// PUBLIC contract the module docs promise).
const MAX_FONT_FAMILY_LEN: usize = 128;
const MIN_FONT_SIZE_PX: f32 = 1.0;
const MAX_FONT_SIZE_PX: f32 = 512.0;

// ─────────────────────────────────────────────────────────────────────────
// Shared observables — all read REAL model state off the produced StyledString.
// ─────────────────────────────────────────────────────────────────────────

/// The run list as `(byte-range, style)` over the WHOLE document.
fn runs(m: &StyledString) -> Vec<(Range<usize>, RichStyle)> {
    let len = <StyledString as TextModel>::len(m);
    m.runs_in(BytePos(0)..len)
        .map(|(r, s)| (r.start.0..r.end.0, s.clone()))
        .collect()
}

fn text(m: &StyledString) -> String {
    m.as_str().to_string()
}

/// The five invariants, asserted on ONE input. Every panic message includes the
/// offending input (escaped-debug) so a shrunk proptest failure is actionable.
fn check_invariants(input: &str) {
    // (1) No panic: reaching here past this call means it did not panic.
    let out = normalize_html(input);
    let t = text(&out);
    let rs = runs(&out);

    // (2) Well-formed run partition + grapheme-aligned boundaries.
    if t.is_empty() {
        assert!(
            rs.is_empty(),
            "empty output must have no runs; input={input:?} runs={rs:?}"
        );
    } else {
        assert!(
            !rs.is_empty(),
            "non-empty output must have runs; input={input:?} text={t:?}"
        );
        let mut cursor = 0usize;
        let mut total = 0usize;
        for (r, _) in &rs {
            assert_eq!(
                r.start, cursor,
                "run gap/overlap at {cursor}; input={input:?} text={t:?} runs={rs:?}"
            );
            assert!(
                r.end > r.start,
                "zero-length run {r:?}; input={input:?} text={t:?}"
            );
            cursor = r.end;
            total += r.end - r.start;
        }
        assert_eq!(
            cursor,
            t.len(),
            "runs must cover to text end; input={input:?} text={t:?} runs={rs:?}"
        );
        assert_eq!(
            total,
            t.len(),
            "Σ run len must equal text len; input={input:?} text={t:?}"
        );

        // Adjacent runs must be coalesced (no two equal neighbours).
        for w in rs.windows(2) {
            assert_ne!(
                w[0].1, w[1].1,
                "adjacent runs must coalesce; input={input:?} text={t:?} runs={rs:?}"
            );
        }

        // Every boundary is a char AND grapheme boundary (independent oracle).
        let bounds: HashSet<usize> = {
            let mut s: HashSet<usize> = t.grapheme_indices(true).map(|(i, _)| i).collect();
            s.insert(t.len());
            s
        };
        for (r, _) in &rs {
            for &b in &[r.start, r.end] {
                assert!(
                    t.is_char_boundary(b),
                    "run boundary {b} mid-char; input={input:?} text={t:?}"
                );
                assert!(
                    bounds.contains(&b),
                    "run boundary {b} splits a grapheme; input={input:?} text={t:?} bounds={bounds:?}"
                );
            }
        }
    }

    // (3) Bounded recovered attributes on every run.
    for (r, s) in &rs {
        if let Some(sz) = s.font_size {
            assert!(
                sz.is_finite(),
                "font_size must be finite, got {sz}; input={input:?} run={r:?}"
            );
            assert!(
                (MIN_FONT_SIZE_PX..=MAX_FONT_SIZE_PX).contains(&sz),
                "font_size {sz} out of [{MIN_FONT_SIZE_PX}, {MAX_FONT_SIZE_PX}]; input={input:?} run={r:?}"
            );
        }
        if let Some(fam) = &s.font_family {
            assert!(
                !fam.is_empty(),
                "stored font_family must be non-empty; input={input:?} run={r:?}"
            );
            assert!(
                fam.len() <= MAX_FONT_FAMILY_LEN,
                "font_family {} bytes exceeds cap {MAX_FONT_FAMILY_LEN}; input={input:?}",
                fam.len()
            );
        }
        assert!(
            !(s.superscript && s.subscript),
            "superscript & subscript both set; input={input:?} run={r:?} style={s:?}"
        );
    }

    // (4) Size-bounded: tag-stripping + entity-decoding + whitespace-collapse
    //     never GROW the byte length. (See the module-doc reasoning above.)
    assert!(
        t.len() <= input.len(),
        "output grew: {} out bytes > {} in bytes; input={input:?} text={t:?}",
        t.len(),
        input.len()
    );

    // (5) Determinism: a second call is byte-identical (text + runs).
    let out2 = normalize_html(input);
    assert_eq!(
        t,
        text(&out2),
        "non-deterministic TEXT on repeat call; input={input:?}"
    );
    assert_eq!(
        rs,
        runs(&out2),
        "non-deterministic RUNS on repeat call; input={input:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Generator (a): raw soup.
// ─────────────────────────────────────────────────────────────────────────

/// Characters over-represented in the raw-soup generator: every markup
/// metacharacter the scanner special-cases, plus NUL and a spread of Unicode
/// (2-/3-/4-byte scalars, combining marks, a ZWJ-family emoji cluster driver).
const SOUP_CHARS: &[char] = &[
    '<', '>', '/', '=', '"', '\'', ';', ':', '&', '-', '!', ' ', '\t', '\r', '\n', '\0', 'a', 'b',
    'p', 'i', 'u', 's', '#', 'x', '0', '9', 'é', 'ü', '—', '\u{00A0}', '\u{0301}', '中', '𝕏', '👍',
    '\u{200D}', '\u{FFFD}',
];

/// A single raw-soup token: a biased metachar/Unicode char, OR a raw byte
/// (0..=255) that may form INVALID UTF-8 (decoded lossily at flatten time).
#[derive(Clone, Debug)]
enum SoupTok {
    Ch(char),
    Byte(u8),
}

fn soup_tok() -> impl Strategy<Value = SoupTok> {
    prop_oneof![
        // Heavily weight the biased metachar/Unicode pool.
        8 => (0..SOUP_CHARS.len()).prop_map(|i| SoupTok::Ch(SOUP_CHARS[i])),
        // A smaller share of fully-arbitrary chars (any scalar value).
        2 => any::<char>().prop_map(SoupTok::Ch),
        // And raw bytes, incl. high bytes that break UTF-8 → lossy U+FFFD.
        3 => any::<u8>().prop_map(SoupTok::Byte),
    ]
}

/// Flatten tokens to bytes, then `from_utf8_lossy` — the EXACT boundary the
/// clipboard paste branch applies, so invalid sequences become `U+FFFD` rather
/// than reaching a `str` index (the module's stated totality contract).
fn soup_string(toks: &[SoupTok]) -> String {
    let mut bytes = Vec::with_capacity(toks.len() * 2);
    for t in toks {
        match t {
            SoupTok::Ch(c) => {
                let mut buf = [0u8; 4];
                bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            SoupTok::Byte(b) => bytes.push(*b),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

// ─────────────────────────────────────────────────────────────────────────
// Generator (b): structured fragments.
// ─────────────────────────────────────────────────────────────────────────

const KNOWN_TAGS: &[&str] = &[
    "b", "i", "u", "s", "strike", "em", "strong", "span", "sub", "sup", "mark", "a", "font", "div",
    "p", "br", "li", "del",
];
const UNKNOWN_TAGS: &[&str] = &["xyzzy", "o:p", "w:foo", "custom-el", "svg", "table"];
const STYLE_PROPS: &[&str] = &[
    "color",
    "background",
    "background-color",
    "vertical-align",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-decoration",
    "mso-ignore",
    "margin",
    "line-height",
    "junk-prop",
];
/// Value pool: valid editorial values interleaved with adversarial ones (huge /
/// negative / non-finite / wrong-unit numbers, quoted/unquoted family lists,
/// kilobyte token, unterminated quote).
const STYLE_VALUES: &[&str] = &[
    "#f00",
    "#ffff00",
    "red",
    "rgb(1,2,3)",
    "bold",
    "600",
    "italic",
    "underline",
    "line-through",
    "sub",
    "super",
    "baseline",
    "12px",
    "10pt",
    "-42px",
    "0px",
    "9999px",
    "1e40px",
    "NaN",
    "inf",
    "10em",
    "200%",
    "\"Times New Roman\", serif",
    "'Courier New'",
    "Arial",
    "serif",
    "\"unterminated",
];

fn tag_name() -> impl Strategy<Value = String> {
    prop_oneof![
        6 => (0..KNOWN_TAGS.len()).prop_map(|i| KNOWN_TAGS[i].to_string()),
        1 => (0..UNKNOWN_TAGS.len()).prop_map(|i| UNKNOWN_TAGS[i].to_string()),
    ]
}

/// A `style="…"` attribute string (may be empty → no attr), possibly with an
/// oversize (kilobyte) family token, and possibly with a stray unterminated
/// quote to stress the attribute scanner.
fn style_attr() -> impl Strategy<Value = String> {
    let decl = (0..STYLE_PROPS.len(), 0..STYLE_VALUES.len())
        .prop_map(|(p, v)| format!("{}:{}", STYLE_PROPS[p], STYLE_VALUES[v]));
    let decls = prop::collection::vec(decl, 0..4);
    (decls, any::<bool>(), 0usize..3).prop_map(|(ds, oversize, kmode)| {
        if ds.is_empty() && !oversize {
            return String::new();
        }
        let mut body = ds.join(";");
        if oversize {
            // A kilobyte "family" token — past MAX_FONT_FAMILY_LEN, must be
            // IGNORED (never truncated into a bogus stored name).
            if !body.is_empty() {
                body.push(';');
            }
            body.push_str("font-family:");
            body.push_str(&"Z".repeat(1500));
        }
        match kmode {
            // Well-formed quoted attribute.
            0 => format!(" style=\"{body}\""),
            // Single-quoted.
            1 => format!(" style='{body}'"),
            // Unterminated double-quote (hostile) — no closing quote or '>'.
            _ => format!(" style=\"{body}"),
        }
    })
}

/// Text leaf: short, biased toward entity/metachar shapes.
fn text_leaf() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("word".to_string()),
        Just("a&amp;b".to_string()),
        Just("x&lt;y&gt;z".to_string()),
        Just("&nbsp;&#10;&#x41;".to_string()),
        Just("é中👍".to_string()),
        Just("&notanentity;".to_string()),
        Just(String::new()),
        Just("  \t\r\n ".to_string()),
    ]
}

/// A recursively-composed structured HTML fragment. Leaves are text; branches
/// wrap children in an open/close tag pair (sometimes UNBALANCED — a missing or
/// mismatched close, an interleaved close, or a self-closing form) with an
/// optional (sometimes adversarial) style attribute.
fn structured_fragment() -> impl Strategy<Value = String> {
    let leaf = text_leaf();
    leaf.prop_recursive(
        6,  // up to 6 levels deep (the scanner's cap is 256 — see past_cap arm)
        64, // total nodes budget
        4,  // children per branch
        |inner| {
            (
                tag_name(),
                style_attr(),
                prop::collection::vec(inner, 0..4),
                0usize..6, // close-mode selector
            )
                .prop_map(|(name, style, kids, mode)| {
                    let body: String = kids.concat();
                    match mode {
                        // Balanced open/close.
                        0 | 1 => format!("<{name}{style}>{body}</{name}>"),
                        // Missing close (unbalanced open).
                        2 => format!("<{name}{style}>{body}"),
                        // Mismatched close (different tag).
                        3 => format!("<{name}{style}>{body}</span>"),
                        // Self-closing.
                        4 => format!("<{name}{style}/>{body}"),
                        // Stray close BEFORE open (interleave stressor).
                        _ => format!("</{name}>{body}<{name}{style}>"),
                    }
                })
        },
    )
}

/// Optionally wrap a fragment in comment cruft + a StartFragment/EndFragment
/// envelope — well-formed, unterminated, out-of-order, or duplicated.
fn enveloped_fragment() -> impl Strategy<Value = String> {
    (structured_fragment(), 0usize..6).prop_map(|(frag, mode)| match mode {
        0 => frag,
        // Well-formed envelope + a leading comment.
        1 => format!("<!--x--><!--StartFragment-->{frag}<!--EndFragment-->"),
        // Unterminated: start marker, no end.
        2 => format!("<!--StartFragment-->{frag}"),
        // Out-of-order: end before start.
        3 => format!("<!--EndFragment-->{frag}<!--StartFragment-->"),
        // Duplicated start markers.
        4 => format!("<!--StartFragment--><!--StartFragment-->{frag}<!--EndFragment-->"),
        // Embedded <style>/<script> blocks (must be dropped whole) + comments.
        _ => format!("<style>.x{{color:red}}</style>{frag}<script>evil()</script><!--tail"),
    })
}

/// Past-cap nesting: `<b>` repeated well beyond MAX_STYLE_DEPTH (256) around
/// text, then (some of) the closes — the depth-clamp + balance path.
fn past_cap_nesting() -> impl Strategy<Value = String> {
    (300usize..360, 0usize..360).prop_map(|(opens, closes)| {
        let mut s = String::with_capacity(opens * 3 + closes * 4 + 4);
        for _ in 0..opens {
            s.push_str("<b>");
        }
        s.push_str("deep");
        for _ in 0..closes {
            s.push_str("</b>");
        }
        s
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Property tests.
// ─────────────────────────────────────────────────────────────────────────

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, ..ProptestConfig::default() })]

    /// (a) Raw soup — arbitrary byte/char strings, up to ~4KB, through the
    /// lossy clipboard boundary.
    #[test]
    fn raw_soup_holds_all_invariants(toks in prop::collection::vec(soup_tok(), 0..1024)) {
        let input = soup_string(&toks);
        prop_assert!(input.len() <= 4200, "soup input exceeded ~4KB bound: {}", input.len());
        check_invariants(&input);
    }

    /// (b) Structured fragments — recursive real-tag markup + adversarial CSS +
    /// envelopes + unbalanced closes.
    #[test]
    fn structured_fragment_holds_all_invariants(frag in enveloped_fragment()) {
        check_invariants(&frag);
    }

    /// (b′) Past-cap nesting — the depth-clamp + close-balance path.
    #[test]
    fn past_cap_nesting_holds_all_invariants(frag in past_cap_nesting()) {
        check_invariants(&frag);
    }

    /// A tighter single-property arm: whatever comes out is byte-bounded by the
    /// input (isolates invariant 4 with its own shrink target on raw soup).
    #[test]
    fn output_never_grows(toks in prop::collection::vec(soup_tok(), 0..1024)) {
        let input = soup_string(&toks);
        let out = normalize_html(&input);
        prop_assert!(
            out.as_str().len() <= input.len(),
            "grew {} -> {}; input={input:?}",
            input.len(),
            out.as_str().len()
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Frozen regression corpus — named literal shapes probed during development.
// Each documents an interesting arm and runs the SAME invariant checker.
// ─────────────────────────────────────────────────────────────────────────

/// Every corpus entry: (name, input). The name is only for the failure message.
const REGRESSION_CORPUS: &[(&str, &str)] = &[
    ("empty", ""),
    ("lone_lt", "<"),
    ("lone_amp", "&"),
    ("bare_gt", "a>b"),
    ("empty_comment", "a<!-->b"),
    ("abrupt_comment", "a<!--->b"),
    ("unterminated_comment", "a<!-- never closes b"),
    ("nul_bytes", "a\0<b>\0c</b>\0"),
    ("envelope_unterminated", "<!--StartFragment-->keep only"),
    (
        "envelope_out_of_order",
        "<!--EndFragment-->x<!--StartFragment-->",
    ),
    (
        "envelope_dup_start",
        "<!--StartFragment--><!--StartFragment-->y<!--EndFragment-->",
    ),
    ("sub_sup_exclusive", "<sub><sup>x</sup></sub>"),
    ("sup_sub_exclusive", "<sup><sub>x</sub></sup>"),
    (
        "vertical_align_super",
        "<span style=\"vertical-align:super\">hi</span>",
    ),
    (
        "huge_font_size",
        "<span style=\"font-size:9999px\">big</span>",
    ),
    (
        "negative_font_size",
        "<span style=\"font-size:-42px\">neg</span>",
    ),
    ("nan_font_size", "<span style=\"font-size:NaN\">nan</span>"),
    (
        "inf_font_size",
        "<span style=\"font-size:1e40px\">inf</span>",
    ),
    ("em_font_size", "<span style=\"font-size:10em\">em</span>"),
    ("pt_font_size", "<span style=\"font-size:10pt\">pt</span>"),
    (
        "percent_font_size",
        "<span style=\"font-size:200%\">pct</span>",
    ),
    (
        "zero_font_size",
        "<span style=\"font-size:0px\">zero</span>",
    ),
    (
        "quoted_family_list",
        "<span style=\"font-family:'Times New Roman', serif\">f</span>",
    ),
    (
        "pure_generic_family",
        "<span style=\"font-family:serif\">g</span>",
    ),
    ("unterminated_style_quote", "<span style=\"color:red>tail"),
    ("interleaved_close", "<b>A<span>B</b>C</span>D"),
    ("stray_close", "</b>text"),
    ("mismatched_close", "<b>x</strong>y"),
    ("self_closing_br", "line1<br/>line2"),
    ("block_boundaries", "<div>a</div><p>b</p><br>c"),
    ("mark_default_yellow", "<mark>hl</mark>"),
    (
        "mark_bg_override",
        "<mark style=\"background:#00ff00\">hl</mark>",
    ),
    ("style_block_dropped", "<style>.x{color:red}</style>visible"),
    (
        "script_block_dropped",
        "before<script>alert(1)</script>after",
    ),
    (
        "entities_mixed",
        "a&amp;b&lt;c&gt;d&nbsp;e&#10;f&#x41;g&notreal;",
    ),
    ("crlf_collapse", "a\r\nb\r\n\r\nc"),
    ("multibyte_text", "<b>café — 中文 👍👨‍👩‍👧</b>"),
    ("office_ns_tags", "<o:p>x</o:p><w:foo>y</w:foo>keep"),
    (
        "nested_family_size",
        "<span style=\"font-family:Arial;font-size:14px\"><b>z</b></span>",
    ),
    (
        "kilobyte_family",
        "<span style=\"font-family:ZZZZ_way_too_long_to_be_real_repeated\">k</span>",
    ),
    ("empty_link", "<a href=\"\">no href</a>"),
    ("link_then_text", "<a href=\"https://x\">L</a>tail"),
    ("all_bools", "<b><i><u><s>all</s></u></i></b>"),
];

#[test]
fn regression_corpus_holds_all_invariants() {
    for (name, input) in REGRESSION_CORPUS {
        // Wrap so the offending NAME shows even though check_invariants prints
        // the input too.
        std::panic::catch_unwind(|| check_invariants(input)).unwrap_or_else(|_| {
            panic!("regression corpus case `{name}` violated an invariant (input={input:?})")
        });
    }
}

/// The kilobyte-family case specifically: a 1500-byte family token must be
/// IGNORED, never stored truncated. Pinned as a direct observable (not just via
/// the generic checker) because it is the sharpest edge of invariant 3.
#[test]
fn kilobyte_family_is_ignored_not_truncated() {
    let huge = "Q".repeat(1500);
    let input = format!("<span style=\"font-family:{huge}\">text</span>");
    let out = normalize_html(&input);
    for (_, s) in runs(&out) {
        assert!(
            s.font_family.is_none(),
            "oversize family must be ignored, got {:?}",
            s.font_family
        );
    }
    // And the visible text still survived.
    assert!(text(&out).contains("text"));
}
