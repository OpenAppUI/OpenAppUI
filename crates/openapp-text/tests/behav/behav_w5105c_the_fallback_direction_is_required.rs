//! **The fast path's fallback direction is a required argument** (card
//! `w5-105c`).
//!
//! `LaidOutParagraph::from_simple_string` and its weighted / family twins take
//! a text's base direction from its first strong character. A text with NONE
//! ("1 – 2", "12:30 – 13:45", a lone symbol) has no direction of its own; this
//! crate knows no window, so the caller must say which direction such a text
//! takes. The constructors' LAST parameter is `fallback: LayoutDirection` — no
//! default, no shim, so no caller can forget it.
//!
//! The source arm (AP#15, source presence) reads the three signatures from
//! `src/paragraph.rs` and from its `not(skia)` twin `src/paragraph_stub.rs`
//! (a stub that kept the old arity broke `openapp --no-default-features`,
//! found by the train's feature matrix); the behaviour legs read the built
//! paragraphs.
//!
//! RED before the card: the constructors take no fallback.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::LayoutDirection;
use openapp_paint::{Color, Paragraph as _};
use openapp_text::{FontWeight, LaidOutParagraph};

/// The parameter list of `pub fn <name>(` in `src`, whitespace-normalised.
fn params(src: &str, name: &str) -> Option<String> {
    let head = format!("pub fn {name}(");
    let start = src.find(&head)? + head.len();
    let mut depth = 1usize;
    let mut end = start;
    for (i, c) in src[start..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    end = start + i;
                    break;
                }
            }
            _ => {}
        }
    }
    Some(
        src[start..end]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=the three public fast-path constructors of LaidOutParagraph end in a required `fallback: LayoutDirection` — the direction of a text with no strong character, which this crate cannot know
#[test]
fn the_fast_path_constructors_require_a_fallback_direction() {
    let mut failures = Vec::new();
    for (file, want) in [
        ("paragraph.rs", "fallback"),
        ("paragraph_stub.rs", "_fallback"),
    ] {
        let src = std::fs::read_to_string(format!("{}/src/{file}", env!("CARGO_MANIFEST_DIR")))
            .expect(file);
        for name in [
            "from_simple_string",
            "from_simple_string_weighted",
            "from_simple_string_in_family",
        ] {
            match params(&src, name) {
                Some(p) => {
                    let last = p
                        .trim_end_matches(',')
                        .rsplit(',')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_owned();
                    if !(last == format!("{want}: LayoutDirection")
                        || last == format!("{want}: crate::LayoutDirection"))
                    {
                        failures.push(format!(
                            "src/{file}: {name}({p}) — its last parameter is `{last}`, want `{want}: LayoutDirection`"
                        ));
                    }
                }
                None => failures.push(format!("{name}: no `pub fn {name}(` in src/{file}")),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-105c] a fast-path constructor takes no fallback direction — a text with no strong character \
         silently reads left to right\n{}",
        failures.join("\n")
    );
}

const SIZE: f32 = 14.0;

fn ink() -> Color {
    Color::rgba(0, 0, 0, 255)
}

/// The three constructors, each at `fallback`.
fn built(text: &str, fallback: LayoutDirection) -> [(&'static str, LaidOutParagraph); 3] {
    [
        (
            "from_simple_string",
            LaidOutParagraph::from_simple_string(text, SIZE, ink(), fallback),
        ),
        (
            "from_simple_string_weighted",
            LaidOutParagraph::from_simple_string_weighted(
                text,
                SIZE,
                ink(),
                FontWeight::Medium,
                fallback,
            ),
        ),
        (
            "from_simple_string_in_family",
            LaidOutParagraph::from_simple_string_in_family(
                text,
                SIZE,
                ink(),
                "Helvetica",
                fallback,
            ),
        ),
    ]
}

/// The (left, right) extent of each whitespace-separated item of `text`, in
/// logical order.
fn items(p: &LaidOutParagraph, text: &str) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(
                    p.glyph_boxes_for_test(s, i)
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(l, r), b| (l.min(b.0), r.max(b.2))),
                );
                start = None;
            }
            _ => {}
        }
    }
    out
}

fn reads(p: &LaidOutParagraph, text: &str) -> &'static str {
    let it = items(p, text);
    if it.len() >= 2 && it.windows(2).all(|w| w[0].0 >= w[1].1 - 0.5) {
        "right-to-left"
    } else if it.len() >= 2 && it.windows(2).all(|w| w[1].0 >= w[0].1 - 0.5) {
        "left-to-right"
    } else {
        "neither"
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a text with no strong character built by each fast-path constructor stands in its fallback's direction ("1 – 2", "12:30 – 13:45": right-to-left under Rtl, left-to-right under Ltr), and a strong character wins over the fallback (Arabic under Ltr, Latin under Rtl)
#[test]
fn a_text_with_no_strong_character_takes_the_fallback_and_a_strong_one_wins() {
    let mut failures = Vec::new();
    for (text, fallback, want) in [
        ("1 \u{2013} 2", LayoutDirection::Rtl, "right-to-left"),
        ("1 \u{2013} 2", LayoutDirection::Ltr, "left-to-right"),
        ("12:30 \u{2013} 13:45", LayoutDirection::Rtl, "right-to-left"),
        ("12:30 \u{2013} 13:45", LayoutDirection::Ltr, "left-to-right"),
        ("\u{062D}\u{0641}\u{0638} \u{0627}\u{0644}\u{062A}\u{063A}\u{064A}\u{064A}\u{0631}\u{0627}\u{062A}", LayoutDirection::Ltr, "right-to-left"),
        ("Save changes", LayoutDirection::Rtl, "left-to-right"),
    ] {
        for (ctor, p) in built(text, fallback) {
            let got = reads(&p, text);
            if got != want {
                failures.push(format!("{ctor}({text:?}, fallback {fallback:?}) reads {got}, want {want} — items {:?}", items(&p, text)));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-105c fallback]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the fast path's paint-cache key: a left-to-right paragraph's key is unchanged by the fallback argument (a Latin text under Ltr and Rtl, a neutral text under Ltr — all the key the constructor stamped before the card), and a right-to-left paragraph's key carries its direction (a neutral text under Rtl and under Ltr are two keys)
#[test]
fn a_left_to_right_key_is_unchanged_by_the_argument_and_a_right_to_left_key_carries_it() {
    let key = |text: &str, fallback| {
        LaidOutParagraph::from_simple_string(text, SIZE, ink(), fallback)
            .cache_key()
            .expect("key")
    };
    let before = |text: &str| {
        openapp_text::ShapingKey::new(
            &openapp_text::TextStyle::plain(SIZE, ink()),
            &openapp_text::ParagraphOptions::default(),
            LayoutDirection::Ltr,
        )
        .paint_cache_key(text, f32::INFINITY)
    };
    let neutral = "1 \u{2013} 2";
    let mut failures = Vec::new();
    for (what, got, want) in [
        (
            "Latin under Ltr",
            key("Save", LayoutDirection::Ltr),
            before("Save"),
        ),
        (
            "Latin under Rtl",
            key("Save", LayoutDirection::Rtl),
            before("Save"),
        ),
        (
            "neutral under Ltr",
            key(neutral, LayoutDirection::Ltr),
            before(neutral),
        ),
    ] {
        if got != want {
            failures.push(format!(
                "{what}: key {got:?}, want the pre-card key {want:?}"
            ));
        }
    }
    if key(neutral, LayoutDirection::Rtl) == key(neutral, LayoutDirection::Ltr) {
        failures.push("a neutral text under Rtl and under Ltr share one cache key — the painter's LRU would serve one for the other".to_owned());
    }
    assert!(
        failures.is_empty(),
        "[w5-105c key]\n{}",
        failures.join("\n")
    );
}
