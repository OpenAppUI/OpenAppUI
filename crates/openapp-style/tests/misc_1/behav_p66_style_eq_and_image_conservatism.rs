//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — source-presence witness for the Phase 6.6 (C-theme-eq)
//! `Style: PartialEq` + conservative `paint_eq` public surface.
//! ════════════════════════════════════════════════════════════════════════
//!
//! **EXPECTED TO FAIL until phase6.6 C1 (Style PartialEq + conservative
//! paint_eq).** This file lands on `main` UN-`#[ignore]`'d and STAYS RED until
//! the execution card wires the production API. RED is the entire mechanism
//! here — a falsifiable, executable acceptance gate that proves the documented
//! value-equality on `Style` (and its Image-conservative paint comparison)
//! genuinely does not exist yet. DO NOT add `#[ignore]`, delete this file,
//! comment it out, or weaken/invert any assertion. The ONLY sanctioned green is
//! the production code landing the spec'd `impl PartialEq for Style` with the
//! conservative `paint_eq` helper (see "How it GREENS" below).
//!
//! Registry: docs/build/phase6.6/INDEX.md (RED-test registry + the C1 card row).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The OBSERVABLE this witness gates (the behavioral target it greens into)
//! ────────────────────────────────────────────────────────────────────────
//!
//! When C1 lands `impl PartialEq for Style`, the band-aid-immune behavioral
//! observable becomes:
//!
//!   1. Two `Style` values built IDENTICALLY — every field equal, `background`
//!      = `Some(Paint::Solid(c))` for the SAME color `c` — compare EQUAL
//!      (`a == b`). This proves equality is a real structural compare, not a
//!      always-false stub.
//!   2. Two `Style` values IDENTICAL but for an Image background — one with
//!      `background = Some(Paint::Image(ImagePaint { .. }))`, the other with the
//!      same Image (even byte-identical) — compare UNEQUAL (`a != b`). This is
//!      the `paint_eq` `_ => false` conservatism: `openapp_paint::Image` does
//!      NOT derive `PartialEq` (crates/openapp-paint/src/image.rs:31 derives
//!      only `Clone, Debug, Default`), so two Image paints can NEVER be proven
//!      equal — the conservative arm reports them UNEQUAL, NEVER false-equal.
//!      "Never false-equal" is the load-bearing safety property: a theme dedup
//!      built on `Style==`/`Theme==` (C4) must err toward re-cascading, never
//!      toward silently dropping a real Image-background change.
//!
//! Both halves are reachable through PUBLIC API once `PartialEq` exists:
//! `Style { background: Some(Paint::Solid(..) | Paint::Image(ImagePaint{..})),
//! ..Default::default() }` + the derived/hand-written `==`. The execution card
//! REPLACES the two source-presence assertions below with those two `==` / `!=`
//! asserts (the comment-stripped src-presence form is the RED-NOW carrier; the
//! `==` form is its post-green successor — see "Why source-presence" below).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not a behavioral `==` test) TODAY
//! ────────────────────────────────────────────────────────────────────────
//!
//! `Style` does NOT implement `PartialEq` on HEAD
//! (crates/openapp-style/src/style.rs:50 derives only
//! `#[derive(Clone, Debug, Default)]`). A behavioral RED that writes
//! `assert_eq!(style_a, style_b)` or `assert!(style_a != style_b)` cannot
//! COMPILE — `==` on `Style` is `E0369` (binary operation `==` cannot be applied
//! to type `Style`), and a COMPILE error is the WRONG-reason RED (it never runs
//! to assert a downstream observable; it reads as broken-setup, not as a genuine
//! gap). Per the house source-presence idiom
//! (docs/build/WORKFLOW_PLANNING_GUIDE.md "RED tests on `main` are the point";
//! precedent `crates/openapp-style/tests/spec_red_p57_theme_buttons.rs`) this
//! witness instead reads the crate SOURCE at runtime via `std::fs`, STRIPS
//! comments first (so a doc-comment / `//` / `/* */` MENTION of the future
//! `PartialEq` impl cannot false-GREEN it), normalizes whitespace (so rustfmt
//! line-wrapping cannot break the match), and asserts the FULL spec'd C1
//! mechanism shape is present. It references NO `openapp-style` symbol (only
//! `std::fs` + `env!`), so it COMPILES and RUNS today, and FAILS today at the
//! genuine presence assertion because the equality surface is genuinely absent
//! — NOT a compile error, NOT a missing-file panic (the reader is defensive: an
//! absent file yields an empty string so the assertion fails with a clear
//! message, never an `unwrap` panic).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The C1 mechanism this pins (re-derived on this tree against HEAD c6f915ba9)
//! ────────────────────────────────────────────────────────────────────────
//!
//! C1's mechanism (planned): hand-write `impl PartialEq for Style` by
//! DESTRUCTURING the struct (no `..` rest pattern, so a new `Style` field must
//! be added to the compare — paired with the existing
//! `tests/field_tag_exhaustive.rs` exhaustiveness gate), comparing the
//! `background: Option<Paint>` field via a CONSERVATIVE `paint_eq` helper whose
//! `match` has:
//!   - `(Paint::Solid(a), Paint::Solid(b)) => a == b`  (Color derives PartialEq,
//!     crates/openapp-paint/src/color.rs:8), AND
//!   - a `_ => false` WILDCARD arm covering `Paint::Image` (no `PartialEq` on
//!     `Image`) AND any FUTURE `#[non_exhaustive]` `Paint` variant
//!     (crates/openapp-paint/src/paint.rs:11 — `Paint` is `#[non_exhaustive]`).
//! Wildcard-conservatism precedent: `computed.rs` matches `Paint::Solid` and
//! `panic!`s the `_` arm at :297-303 / :311-318.
//!
//! Gap, RE-DERIVED on HEAD c6f915ba9 (2026-06-27, branch umbrella-reach):
//!   - `crates/openapp-style/src/style.rs:50` — `#[derive(Clone, Debug,
//!     Default)]`. NO `PartialEq`. No `impl PartialEq for Style` anywhere in src.
//!   - A grep over `crates/openapp-style/src/` for `impl PartialEq for Style`
//!     or a `paint_eq` helper returns ZERO hits (the whole equality surface is
//!     absent; `theme.rs:291`/`:753` prose explicitly DEFERS the derive churn).
//!
//! ────────────────────────────────────────────────────────────────────────
//! # AP#18 revert-replay (the band-aid-immune part)
//! ────────────────────────────────────────────────────────────────────────
//!
//! When C1 lands `impl PartialEq for Style` + the conservative `paint_eq`,
//! these assertions flip GREEN. Reverting that production code — removing the
//! `impl PartialEq for Style` and the `paint_eq` helper — must RE-RED this
//! witness. That is the falsifiable acceptance gate: the assertions track the
//! genuine API-presence in source (and, post-green, the genuine `==`/`!=`
//! observable), not a return-value / trace / `NextWake` proxy. Comment-stripping
//! ensures a doc-comment mention of the future API alone cannot green it. The
//! `_ => false` pin specifically guards against a band-aid that derives
//! `PartialEq` on `Paint`/`Image` (which would either not compile — `Image` has
//! no `PartialEq` — or, if forced, risk a FALSE-equal Image compare): the
//! conservative wildcard is the only sanctioned shape, and this witness names it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring C1 specifies.
//! ════════════════════════════════════════════════════════════════════════

/// Read a file relative to a base dir; an ABSENT file yields an EMPTY string
/// (NOT a panic) so a moved/renamed `src/style.rs` fails the downstream presence
/// assertion with a clear message rather than an `unwrap` panic (right-reason
/// RED discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of the equality surface cannot false-GREEN the
/// presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd symbols contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so symbol matching is
/// robust to rustfmt line-wrapping / multi-line `match` arms in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of an openapp-style source file
/// (relative to this crate's manifest dir).
fn style_src_norm(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    normalize_ws(&strip_comments(&read_source_or_empty(abs.as_str())))
}

/// Whole comment-stripped + normalized `openapp-style/src/` tree, so the
/// `impl PartialEq for Style` + `paint_eq` helper are seen wherever the maker
/// puts them (a new `src/style_eq.rs`, or in `style.rs` itself). Walks the
/// `src/` dir one level deep AND its immediate subdirs one level (the crate is
/// nearly flat: only `src/hot_reload/` nests).
fn style_src_tree_norm() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut combined = String::new();
    if let Ok(entries) = std::fs::read_dir(&src_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Ok(sub) = std::fs::read_dir(&path) {
                    for s in sub.flatten() {
                        let sp = s.path();
                        if sp.extension().and_then(|e| e.to_str()) == Some("rs") {
                            if let Ok(contents) = std::fs::read_to_string(&sp) {
                                combined.push_str(&contents);
                                combined.push('\n');
                            }
                        }
                    }
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(contents) = std::fs::read_to_string(&path) {
                    combined.push_str(&contents);
                    combined.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&combined))
}

// ════════════════════════════════════════════════════════════════════════
// GREEN-now-must-stay-green GUARD (NOT under the RED banner above).
//
// This single guard is GREEN on HEAD today and MUST STAY green: it is the
// right-reason / infra floor for the two RED presence assertions below. If the
// `openapp-style/src` tree moves, is renamed, or the comment-stripping infra
// breaks, this guard goes RED with a clear infra message — distinguishing an
// infra failure from a genuine "equality surface still absent" RED. It does NOT
// assert the Phase-6.6 API; it asserts only that the source tree is readable and
// still contains the pre-existing `pub struct Style` anchor we key off.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn source_tree_readable_and_style_anchor_present_green_guard() {
    let style = style_src_norm("src/style.rs");
    assert!(
        !style.is_empty(),
        "INFRA (must stay green): crates/openapp-style/src/style.rs could not be \
         read (absent/moved) or stripped to empty — RE-DERIVE the path / fix \
         strip_comments before trusting the RED assertions below."
    );
    assert!(
        style.contains("pub struct Style"),
        "INFRA (must stay green): the `pub struct Style` anchor is gone from \
         style.rs — the PartialEq RED assertions key off this type, so RE-DERIVE \
         before treating their RED as a genuine gap."
    );
    let tree = style_src_tree_norm();
    assert!(
        !tree.is_empty(),
        "INFRA (must stay green): the openapp-style src tree walk produced an \
         empty string — the dir layout moved or the walker broke."
    );
}

// ════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (phase6.6 C1, UPGRADED from the src-presence carrier): `Style`
// implements value equality via the hand-written `impl PartialEq for Style`.
// The post-green observable is now LIVE — two all-`Paint::Solid` `Style` values
// built IDENTICALLY compare EQUAL (`a == b`). This is band-aid-immune: a stub
// impl that returned a constant `false` would FAIL this `==` assert, and a stub
// returning a constant `true` is caught by the Image `!=` assert below. The
// assert exercises real field-by-field structural equality through the
// destructured impl, NOT a return-shape.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn style_implements_partial_eq() {
    use openapp_paint::Color;
    use openapp_style::Style;

    let c = Color::from_rgba_u32(0x11_22_33_FF);

    // Two `Style` values built IDENTICALLY (every field equal; an all-`Solid`
    // background with the SAME color). They MUST compare EQUAL.
    let a = Style::default()
        .with_color(c)
        .with_background(c)
        .with_font_family("Inter".to_string())
        .with_font_size(openapp_style::FontSize::Px(14.0));
    let b = Style::default()
        .with_color(c)
        .with_background(c)
        .with_font_family("Inter".to_string())
        .with_font_size(openapp_style::FontSize::Px(14.0));
    assert_eq!(
        a, b,
        "phase6.6 C1: two `Style` values built identically (same `color`, same \
         `Paint::Solid` background, same typography) MUST compare EQUAL via \
         `impl PartialEq for Style`. They did not — the equality impl is not a \
         real structural compare (a constant-`false` / mis-wired field stub \
         cannot satisfy this)."
    );

    // And `Style::default() == Style::default()` (all-None) is EQUAL — the
    // `opt_paint_eq` None/None arm + every `==` field arm hold.
    assert_eq!(
        Style::default(),
        Style::default(),
        "phase6.6 C1: two default `Style` values (all fields `None`) MUST \
         compare EQUAL."
    );

    // A single differing field makes them UNEQUAL — proves the impl is not a
    // constant-`true` stub (the Image `!=` test below independently catches
    // that too).
    let mut d = a.clone();
    d.font_size = Some(openapp_style::FontSize::Px(15.0));
    assert_ne!(
        a, d,
        "phase6.6 C1: `Style` values differing in exactly one field \
         (`font_size`) MUST compare UNEQUAL — the impl compares every field, \
         not a constant."
    );
}

// ════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (phase6.6 C1, UPGRADED from the src-presence carrier): the `Style`
// equality impl compares `background: Option<Paint>` via a CONSERVATIVE paint
// comparison whose Image / future-variant arm reports UNEQUAL (`_ => false`),
// NEVER false-equal. This is the load-bearing safety property: a theme dedup
// built on `Style==` (C4) must err toward re-cascading on an un-comparable
// (Image) background, never toward silently dropping a real change.
//
// The post-green observable is now LIVE: two `Style` values IDENTICAL except
// for an `Image` background compare UNEQUAL (`a != b`), EVEN when both carry the
// "same" `Image` (Image has no `PartialEq`, so two Image paints can NEVER be
// proven equal — the conservative `_ => false` arm reports them UNEQUAL). This
// is band-aid-immune: a stub `impl PartialEq for Style` returning a constant
// `true` (or a `paint_eq` with a `_ => true` false-equal wildcard) FAILS this
// `!=` assert.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn paint_eq_is_image_conservative_wildcard_false() {
    use openapp_paint::{Color, Image, ImagePaint, Paint};
    use openapp_style::Style;

    let c = Color::from_rgba_u32(0x44_55_66_FF);

    let image_bg = || Some(Paint::Image(ImagePaint::new(Image::new_empty())));

    // Two `Style` values identical in EVERY field, both with an `Image`
    // background (built the same way). They MUST compare UNEQUAL — the
    // conservative `_ => false` arm: `Image` is not `PartialEq`, so two Image
    // paints can never be proven equal.
    let mut a = Style::default().with_color(c);
    a.background = image_bg().map(openapp_style::Background::Paint);
    let mut b = Style::default().with_color(c);
    b.background = image_bg().map(openapp_style::Background::Paint);
    assert_ne!(
        a, b,
        "phase6.6 C1: two `Style` values identical but for an `Image` background \
         (even built identically) MUST compare UNEQUAL via the conservative \
         `paint_eq` `_ => false` arm — `Image` has no `PartialEq`, so two Image \
         backgrounds can NEVER be proven equal; the C4 dedup must re-cascade on \
         an un-comparable background, never silently drop it. They compared \
         EQUAL — a `_ => true` false-equal band-aid or a constant-`true` stub."
    );

    // Cross-check the conservatism is LOCAL to the Image field, not a blanket
    // inequality: drop the Image backgrounds and the two are EQUAL again (proves
    // the `!=` above came specifically from the Image arm, not a constant stub).
    let a_solid = Style::default().with_color(c).with_background(c);
    let b_solid = Style::default().with_color(c).with_background(c);
    assert_eq!(
        a_solid, b_solid,
        "phase6.6 C1: with the Image backgrounds replaced by identical \
         `Paint::Solid` backgrounds the two `Style` values MUST compare EQUAL — \
         confirming the Image inequality above is the conservative `_ => false` \
         arm specifically, not a blanket / constant-`false` compare."
    );
}
