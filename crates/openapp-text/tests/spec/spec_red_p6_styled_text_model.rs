//! INTENTIONAL RED — source-presence spec_red witness for Phase 6 (Rich Text).
//!
//! EXPECTED TO FAIL until phase6 p6 StyledTextModel trait card greens it.
//!
//! ── What this pins ──────────────────────────────────────────────────────
//! The Phase 6 `StyledTextModel` trait surface (ARCHITECTURE.md §9.10,
//! `docs/ARCHITECTURE.md` L4334–4374) as RECONCILED by the Phase 6 decision
//! brief (`docs/build/phase6-RichText/DECISIONS.md` §2 D1 + §3 delta #1):
//!
//!   pub trait StyledTextModel: TextModel {
//!       type Style: Clone + PartialEq + 'static;
//!       fn runs_in(&self, range: Range<BytePos>)
//!           -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_>;
//!       fn replace_styled(&mut self, range: Range<BytePos>, text: &str,
//!                         style: Self::Style) -> BytePos;
//!       fn set_style(&mut self, range: Range<BytePos>, style: Self::Style);
//!       fn style_at(&self, pos: BytePos) -> &Self::Style;
//!       fn boundary_insertion_style(&self, pos: BytePos,
//!                                   mode: BoundaryInsertionStyle) -> Self::Style;
//!   }
//!   pub enum BoundaryInsertionStyle { LeftRun, RightRun, Active }
//!   pub trait DynStyledTextModel  // the Style = Box<dyn Any> escape hatch
//!
//! NOTE — D1 / §3 delta #1: positions are CONCRETE `BytePos`, NOT the raw
//! `Range<usize>` / `usize` that ARCH §9.10 currently shows, and there is NO
//! associated `type Pos` (an associated-type *default* `type Pos = BytePos`
//! is unstable on stable Rust, E0658 #29661). The supertrait MUST be
//! `TextModel` (additive, non-breaking; `src/model.rs:36–46` anticipates it).
//! This witness deliberately asserts the BytePos shape, so it stays RED if the
//! trait lands with the stale `usize` shape from the (yet-unreconciled) ARCH
//! prose.
//!
//! ── The gap (why this is RED NOW) ───────────────────────────────────────
//! As of `origin/main @ 650cf07f`, `StyledTextModel` exists ONLY in
//! doc-comment prose inside `crates/openapp-text/src/` (e.g. layout.rs:471,
//! style.rs:19/34, model.rs:37) — there is NO `pub trait StyledTextModel`,
//! no `BoundaryInsertionStyle` enum, no `DynStyledTextModel`. Those
//! doc-comment mentions are exactly why this witness STRIPS `//` and `/* */`
//! comments from the source before matching: a loose substring match would
//! false-GREEN on a doc-comment. After stripping, the symbols are genuinely
//! absent → the presence assertions fail. This is a SOURCE-PRESENCE RED
//! (not a behavioral one) because the API is greenfield/ABSENT: a behavioral
//! witness cannot even COMPILE against a trait that does not exist yet
//! (per WORKFLOW_PLANNING_GUIDE.md, the greenfield spec_red idiom).
//!
//! ── Right-reason guarantee ──────────────────────────────────────────────
//! This test always COMPILES (it only does `std::fs` + string work; it never
//! names the absent trait in Rust code) and always RUNS. Every source file is
//! read DEFENSIVELY (a missing/unreadable file contributes empty text, never
//! an `unwrap` panic), so the failure surfaces at the genuine presence
//! `assert!` with a descriptive spec message — never as a compile error, a
//! missing-file panic, or a setup error dressed up as the assertion.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────
//! Once the StyledTextModel trait card lands, this goes GREEN. Deleting /
//! reverting the landed trait (or downgrading its positions back to `usize`,
//! or dropping the `: TextModel` supertrait / the `DynStyledTextModel`
//! escape hatch) MUST flip it back RED — that is the acceptance gate.
//!
//! ── DO NOT delete. DO NOT `#[ignore]`. ─────────────────────────────────
//! This witness lands UN-`#[ignore]`'d and STAYS RED until execution wires the
//! production trait. Do NOT add `#[ignore]`, delete it, comment it out, or
//! weaken/invert the assertions. The ONLY correct way to green it is to land
//! the real `StyledTextModel` trait the Phase 6 card specifies.
//!
//! Registry: docs/build/phase6-RichText/INDEX.md

use std::fs;

/// Concatenate the comment-stripped source of every `*.rs` file under
/// `crates/openapp-text/src/` (recursively). Reading the WHOLE src tree makes
/// the witness robust to wherever the production author chooses to home the
/// trait (a new `styled_model.rs` module, an addition to `model.rs`, etc.).
fn all_src_comment_stripped() -> String {
    let src_root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    collect_rs(std::path::Path::new(&src_root), &mut out);
    strip_comments(&out)
}

fn collect_rs(dir: &std::path::Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        // Missing/unreadable src dir → empty contribution (defensive; the
        // presence assertions then fail for the RIGHT reason).
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push_str(&fs::read_to_string(&path).unwrap_or_default());
            out.push('\n');
        }
    }
}

/// Strip `//` line comments (incl. `///` and `//!` doc-comments) and `/* */`
/// block comments (incl. `/** */` / `/*! */` doc-comments, with nesting) from
/// Rust source, so a doc-comment MENTION of a symbol can never false-GREEN a
/// presence check. String/char-literal awareness is intentionally minimal —
/// the asserted signatures are real code, not strings, so a conservative strip
/// is sufficient and cannot mask a genuine declaration.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse every run of ASCII whitespace to a single space so the presence
/// checks match the SIGNATURE regardless of how the author line-wraps it. This
/// does not weaken the assertion: each probe string is the full spec'd
/// signature (supertrait, parameter types, return type), not a loose token.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Assert the (whitespace-normalized) `needle` is present in the
/// (whitespace-normalized, comment-stripped) source, with a spec message.
fn assert_present(src_norm: &str, needle: &str, what: &str) {
    let needle_norm = normalize_ws(needle);
    assert!(
        src_norm.contains(&needle_norm),
        "Phase 6 (ARCH §9.10, DECISIONS.md D1) requires {what}, but no \
         comment-stripped source under crates/openapp-text/src/ contains \
         `{needle_norm}`. The `StyledTextModel` trait is ABSENT (RED is \
         expected until the Phase 6 StyledTextModel trait card lands). \
         See docs/build/phase6-RichText/INDEX.md.",
    );
}

// ─────────────────────────────────────────────────────────────────────────
// §9.10 StyledTextModel — trait decl + supertrait (D1: BytePos, no `type Pos`)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn styled_text_model_trait_declared_with_textmodel_supertrait() {
    let src = normalize_ws(&all_src_comment_stripped());
    // The `: TextModel` supertrait is load-bearing (D1 rationale: the subtrait
    // inherits the BytePos-locked positional surface). Assert the exact decl.
    assert_present(
        &src,
        "pub trait StyledTextModel: TextModel {",
        "a `pub trait StyledTextModel: TextModel` declaration (TextModel \
         supertrait is mandatory per the additive-extension contract)",
    );
}

#[test]
fn styled_text_model_has_style_associated_type_with_bounds() {
    let src = normalize_ws(&all_src_comment_stripped());
    // The ONLY associated type is `Style` (NO `type Pos` per D1).
    assert_present(
        &src,
        "type Style: Clone + PartialEq + 'static;",
        "the associated `type Style: Clone + PartialEq + 'static;`",
    );
}

#[test]
fn styled_text_model_has_no_associated_pos_type() {
    // D1 (negative assertion): there must be NO associated `type Pos` on the
    // trait — positions are concrete BytePos. An associated-type default
    // `type Pos = BytePos` is unstable (E0658 #29661); a non-defaulted
    // `type Pos` would force every impl + caller to spell it. This guard goes
    // RED if a `type Pos` resurfaces (re-introducing the stale ARCH shape).
    let src = normalize_ws(&all_src_comment_stripped());
    assert!(
        !src.contains("type Pos"),
        "Phase 6 D1 forbids an associated `type Pos` on StyledTextModel \
         (positions are concrete BytePos), but a `type Pos` was found in the \
         comment-stripped openapp-text source. See \
         docs/build/phase6-RichText/INDEX.md.",
    );
}

// ─────────────────────────────────────────────────────────────────────────
// §9.10 method surface — all over BytePos / Range<BytePos> (D1)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn styled_text_model_runs_in_returns_byteposed_run_iterator() {
    let src = normalize_ws(&all_src_comment_stripped());
    assert_present(
        &src,
        "fn runs_in(&self, range: Range<BytePos>) -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_>;",
        "`fn runs_in(&self, range: Range<BytePos>) -> Box<dyn Iterator<Item = \
         (Range<BytePos>, &Self::Style)> + '_>` (BytePos run ranges, NOT \
         Range<usize>)",
    );
}

#[test]
fn styled_text_model_replace_styled_takes_and_returns_bytepos() {
    let src = normalize_ws(&all_src_comment_stripped());
    assert_present(
        &src,
        "fn replace_styled(&mut self, range: Range<BytePos>, text: &str, style: Self::Style) -> BytePos;",
        "`fn replace_styled(&mut self, range: Range<BytePos>, text: &str, \
         style: Self::Style) -> BytePos` (returns the new BytePos cursor, NOT \
         usize)",
    );
}

#[test]
fn styled_text_model_set_style_takes_byteposed_range() {
    let src = normalize_ws(&all_src_comment_stripped());
    assert_present(
        &src,
        "fn set_style(&mut self, range: Range<BytePos>, style: Self::Style);",
        "`fn set_style(&mut self, range: Range<BytePos>, style: Self::Style)`",
    );
}

#[test]
fn styled_text_model_style_at_takes_bytepos() {
    let src = normalize_ws(&all_src_comment_stripped());
    assert_present(
        &src,
        "fn style_at(&self, pos: BytePos) -> &Self::Style;",
        "`fn style_at(&self, pos: BytePos) -> &Self::Style` (BytePos position, \
         NOT usize)",
    );
}

#[test]
fn styled_text_model_boundary_insertion_style_takes_bytepos_and_mode() {
    let src = normalize_ws(&all_src_comment_stripped());
    assert_present(
        &src,
        "fn boundary_insertion_style(&self, pos: BytePos, mode: BoundaryInsertionStyle) -> Self::Style",
        "`fn boundary_insertion_style(&self, pos: BytePos, mode: \
         BoundaryInsertionStyle) -> Self::Style` (BytePos position + the \
         BoundaryInsertionStyle mode enum)",
    );
}

// ─────────────────────────────────────────────────────────────────────────
// §9.10 supporting types — BoundaryInsertionStyle enum + DynStyledTextModel
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn boundary_insertion_style_enum_declared_with_three_variants() {
    let src = normalize_ws(&all_src_comment_stripped());
    // Assert the public enum decl AND each variant (band-aid-immune: a bare
    // empty `pub enum BoundaryInsertionStyle {}` cannot satisfy this).
    assert_present(
        &src,
        "pub enum BoundaryInsertionStyle {",
        "a `pub enum BoundaryInsertionStyle` declaration",
    );
    for variant in ["LeftRun", "RightRun", "Active"] {
        assert!(
            src.contains(variant),
            "Phase 6 §9.10 requires the BoundaryInsertionStyle variant \
             `{variant}` (LeftRun / RightRun / Active), but it is absent from \
             the comment-stripped openapp-text source. See \
             docs/build/phase6-RichText/INDEX.md.",
        );
    }
}

#[test]
fn dyn_styled_text_model_escape_hatch_trait_declared() {
    let src = normalize_ws(&all_src_comment_stripped());
    // The escape-hatch trait whose Style is `Box<dyn Any>` (ARCH §9.10
    // "DynStyledTextModel escape hatch", DECISIONS §4). Assert the trait decl;
    // it does not have to spell the supertrait the same way, so match the
    // `pub trait DynStyledTextModel` prefix only — but the `Box<dyn Any>`
    // Style binding must appear somewhere in src (asserted separately).
    assert_present(
        &src,
        "pub trait DynStyledTextModel",
        "a `pub trait DynStyledTextModel` escape-hatch trait declaration",
    );
    assert!(
        src.contains("Box<dyn Any>") || src.contains("Box < dyn Any >"),
        "Phase 6 §9.10 requires the DynStyledTextModel escape hatch to bind \
         its dynamic style as `Box<dyn Any>`, but no `Box<dyn Any>` appears in \
         the comment-stripped openapp-text source. See \
         docs/build/phase6-RichText/INDEX.md.",
    );
}
