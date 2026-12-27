//! INTENTIONAL RED — EXPECTED TO FAIL until phase6 p6 default `RichStyle` +
//! `StyledString` card (Phase 6 — Rich Text + Spell-Check; the §5 card-sequence
//! item #2 "Default `RichStyle` + `StyledString` model", which depends on
//! item #1 "StyledTextModel trait").
//!
//! # What this pins (D2b / D9 — the framework-default concrete styled model)
//! Phase 6 ships a framework-default concrete styled model in `openapp-text` so
//! `RichTextField`/`RichTextArea`, the HTML normalizer, and the bold/italic
//! keyboard shortcuts have a concrete target out of the box
//! (`docs/build/phase6-RichText/DECISIONS.md` D2b/D9; ARCHITECTURE.md §9.10
//! "StyledTextModel Trait", `docs/ARCHITECTURE.md:4334`). Concretely the crate
//! must expose, in `crates/openapp-text/src/`:
//!
//!   1. `pub struct RichStyle` — the default run-style payload — `derive`-ing
//!      both `Clone` and `PartialEq` (the §9.10 `type Style: Clone + PartialEq`
//!      bound; run-merging detects style equality by `PartialEq`), carrying the
//!      D9 default attribute set: **bold / italic / underline / strikethrough /
//!      text-color / link** (font family + size INHERIT from the widget base
//!      style in v1, so they are deliberately NOT per-run fields — D9). Field
//!      SPELLING is intentionally NOT over-pinned (an impl may store color as
//!      `Color`/`Option<Color>`, link as `Option<String>`/`Option<Url>`, the
//!      booleans as flags/bitset) — this witness only asserts the six attributes
//!      are REPRESENTABLE by name inside the struct body.
//!   2. `pub struct StyledString` — the default run-list-over-`String` model —
//!      with BOTH `impl StyledTextModel for StyledString { type Style = RichStyle; … }`
//!      (so it realizes the §9.10 styled surface with the default style) AND
//!      `impl TextModel for StyledString` (the §9.10 supertrait
//!      `StyledTextModel: TextModel`, ARCHITECTURE.md:4342 / `docs/ARCHITECTURE.md:4336`;
//!      the plain-text caret/IME/find pipeline keeps working).
//!
//! # The gap (ground-truth verified on this tree)
//! A comment-stripped grep over `crates/openapp-text/src/*.rs` for
//! `struct RichStyle` / `struct StyledString` / `impl StyledTextModel` returns
//! NOTHING today — the default styled model is greenfield (DECISIONS.md §4
//! "StyledTextModel: TextModel is a non-breaking ADDITIVE supertrait", §5
//! sequence items #1–#2). The `StyledTextModel` TRAIT itself is also greenfield
//! (lands in item #1); this witness's StyledString impl can only land once both
//! the trait (item #1) and the model (item #2) exist — its production wiring is
//! item #2's deliverable. `crates/openapp-text/src/model.rs:36-38` anticipates
//! the supertrait; `style.rs` exists but ships no `RichStyle`/`StyledString`.
//!
//! # Why a SOURCE-PRESENCE witness (not behavioral)
//! `RichStyle` / `StyledString` / `impl StyledTextModel` are an ABSENT-but-
//! specified API (greenfield primitive). A behavioral RED that CONSTRUCTS a
//! `StyledString` or NAMES `RichStyle` cannot COMPILE (the symbols do not
//! exist), so it could never run to assert a downstream observable. Per the
//! GREENFIELD source-presence idiom (`docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! "RED tests on `main` are the point"; precedents
//! `spec_red_arch-s3-interaction-primitives.rs` and the sibling
//! `crates/openapp-widgets/tests/spec_3/spec_red_p5_3_dynamic_api.rs`; the AP#15
//! source-presence idiom) this witness instead reads the crate SOURCE at runtime
//! via `std::fs::read_to_string`, STRIPS comments FIRST (so a `//`/`///`/`//!`/
//! `/* */` MENTION of `RichStyle`/`StyledString`/`StyledTextModel` — e.g. the
//! `model.rs:36-38` anticipatory doc-comment — cannot false-GREEN it), and
//! asserts the FULL spec'd symbols + the six representable attributes are
//! present. It references no crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`) so it COMPILES today, and it FAILS today at the
//! genuine presence assertion because the API is genuinely absent — NOT a
//! compile error, NOT a missing-file panic (the readers below are defensive:
//! they fold the whole `src/` tree into one comment-stripped string and an
//! empty tree just fails the assertion with a clear message, never an `unwrap`).
//!
//! # AP#18 revert-replay
//! When the item-#2 card lands `pub struct RichStyle` + `pub struct StyledString`
//! + both impls, these assertions flip GREEN. Reverting that production code
//! (deleting `RichStyle`/`StyledString`, removing `impl StyledTextModel for
//! StyledString` or `impl TextModel for StyledString`, or emptying the RichStyle
//! attribute set) must RE-RED this witness — that is the falsifiable acceptance
//! gate, the band-aid-immune part: the assertion tracks the genuine API
//! presence, not a return-value/trace/`NextWake` proxy. Comment-stripping ensures
//! it cannot be greened by a doc-comment mention alone.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring the item-#2 (default `RichStyle` + `StyledString`)
//! card specifies.
//!
//! # Registry
//! docs/build/phase6-RichText/INDEX.md

use std::fs;

/// Read a file; an ABSENT or unreadable file yields an EMPTY string (NOT a
/// panic) so a not-yet-created `src/<module>.rs` fails the downstream presence
/// assertion with a clear message rather than an `unwrap` panic (right-reason
/// RED discipline: fail at the assertion, never at setup).
fn read_source_or_empty(abs: &str) -> String {
    fs::read_to_string(abs).unwrap_or_default()
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of `RichStyle`/`StyledString`/`StyledTextModel`
/// (e.g. the anticipatory note in `model.rs:36-38`) cannot false-GREEN the
/// presence assertions. Simple two-state scanner — sufficient for signature
/// matching (it only over-strips inside string literals, of which the asserted
/// signatures contain none).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping (multi-line `derive` lists, `impl … for`
/// headers split across lines, etc.).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized concatenation of EVERY `*.rs` file
/// under this crate's `src/` tree. The default `RichStyle`/`StyledString` model
/// is greenfield, so its module LOCATION is the item-#2 card's choice (a new
/// `styled_string.rs`/`rich_style.rs`, or an addition to `style.rs`/`model.rs`)
/// — folding the whole tree avoids over-pinning the module path while staying
/// band-aid-immune (comments stripped first). An empty/unreadable tree folds to
/// an empty string → the assertions fail with a clear message, never a panic.
fn text_src_tree_norm() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut combined = String::new();
    if let Ok(entries) = fs::read_dir(&src_dir) {
        let mut paths: Vec<_> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "rs").unwrap_or(false))
            .collect();
        paths.sort(); // deterministic
        for p in paths {
            combined.push_str(&read_source_or_empty(&p.to_string_lossy()));
            combined.push('\n');
        }
    }
    normalize_ws(&strip_comments(&combined))
}

/// True iff `body` (a comment-stripped struct body) names `attr` as an
/// identifier (a field name / token), not merely as a substring of a longer
/// identifier. Matches `attr` when it is delimited by non-identifier chars
/// (so `link` matches `link:` / `link ` but NOT `linked` / `hyperlink_id`, and
/// `color` matches `color:` but NOT `colorful` / `text_color` boundary issues —
/// see the per-attribute spelling sets below which include the underscore
/// variants). Keeps the six-attribute check from over-pinning exact spelling
/// while refusing to be greened by an unrelated substring.
fn names_token(body: &str, attr: &str) -> bool {
    let bytes = body.as_bytes();
    let attr_b = attr.as_bytes();
    let is_ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i + attr_b.len() <= bytes.len() {
        if &bytes[i..i + attr_b.len()] == attr_b {
            let before_ok = i == 0 || !is_ident(bytes[i - 1]);
            let after_idx = i + attr_b.len();
            let after_ok = after_idx >= bytes.len() || !is_ident(bytes[after_idx]);
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Extract the brace-delimited body of `pub struct RichStyle { … }` from the
/// comment-stripped + ws-normalized source tree, if present. Returns `None` when
/// the struct is absent (greenfield) so the caller emits a clear "absent" message
/// rather than scanning the whole tree for the attribute tokens.
fn rich_style_body(norm: &str) -> Option<String> {
    let header = "pub struct RichStyle";
    let start = norm.find(header)?;
    // Find the opening brace after the header (skip an optional `< … >`-free
    // header — RichStyle is a plain struct per D9).
    let after = &norm[start + header.len()..];
    let open_rel = after.find('{')?;
    let body_start = start + header.len() + open_rel + 1;
    // Balanced-brace scan to the matching close.
    let rest = &norm.as_bytes()[body_start..];
    let mut depth = 1usize;
    let mut j = 0usize;
    while j < rest.len() {
        match rest[j] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(norm[body_start..body_start + j].to_string());
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────
// SPEC-RED(phase6 p6 item #2): `pub struct RichStyle` exists, derives
// Clone + PartialEq, and represents the six D9 default attributes —
// bold / italic / underline / strikethrough / text-color / link.
// (DECISIONS.md D2b/D9; ARCHITECTURE.md §9.10 `type Style: Clone + PartialEq`,
// docs/ARCHITECTURE.md:4346.) Absent today (greenfield); greens when item #2
// lands the struct.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_style_struct_present_clone_partialeq_six_attributes() {
    let norm = text_src_tree_norm();

    // Right-reason guard: distinguish "src tree unreadable / empty" from a
    // present-but-divergent definition, so a setup gap reads as a clear message
    // rather than a confusing substring miss.
    assert!(
        !norm.is_empty(),
        "phase6 p6: crates/openapp-text/src/ produced no readable Rust source — \
         expected the crate source to exist on this tree."
    );

    // (a) The struct itself must exist (a comment mention is stripped first).
    let body = rich_style_body(&norm).unwrap_or_else(|| {
        panic!(
            "phase6 p6 item #2 (DECISIONS.md D2b/D9; ARCH §9.10, \
             docs/ARCHITECTURE.md:4334): `pub struct RichStyle` is ABSENT from \
             crates/openapp-text/src/ (greenfield default styled-run payload). \
             The item-#2 card must ship it. Green ONLY by landing the real \
             struct; a doc-comment mention does not count (comments are stripped \
             before matching)."
        )
    });

    // (b) Clone + PartialEq must be derivable — the §9.10 `type Style: Clone +
    // PartialEq` bound (run-merging compares styles by PartialEq). Accept the
    // `#[derive(... Clone ... PartialEq ...)]` form (any order, possibly split
    // across the `derive(...)` list) immediately preceding the struct, OR an
    // explicit `impl Clone for RichStyle` / `impl PartialEq for RichStyle`.
    let header_idx = norm.find("pub struct RichStyle").expect("checked above");
    // The derive attribute, if present, sits in the ~200 chars before the header.
    let pre = &norm[header_idx.saturating_sub(256)..header_idx];
    let has_clone = (pre.contains("#[derive(") && names_token(pre, "Clone"))
        || norm.contains("impl Clone for RichStyle");
    let has_partial_eq = (pre.contains("#[derive(") && names_token(pre, "PartialEq"))
        || norm.contains("impl PartialEq for RichStyle");
    assert!(
        has_clone,
        "phase6 p6 item #2 (ARCH §9.10 `type Style: Clone`, \
         docs/ARCHITECTURE.md:4346): `RichStyle` must be `Clone` (derived in the \
         attribute immediately preceding the struct, or an explicit \
         `impl Clone for RichStyle`). Not found."
    );
    assert!(
        has_partial_eq,
        "phase6 p6 item #2 (ARCH §9.10 `type Style: … PartialEq`, \
         docs/ARCHITECTURE.md:4346): `RichStyle` must be `PartialEq` so style-run \
         merging detects style equality (DECISIONS.md D9 / run-merge contract \
         ARCH §9.10:4376). Not found (no `#[derive(… PartialEq …)]` and no \
         `impl PartialEq for RichStyle`)."
    );

    // (c) The six D9 default attributes must be REPRESENTABLE by name inside the
    // struct body. Field SPELLING is NOT over-pinned (DECISIONS.md D9 / task
    // brief) — each attribute is satisfied by ANY of a small set of accepted
    // token spellings, asserted as whole identifiers (not loose substrings) so a
    // bare empty `RichStyle {}` cannot false-GREEN, while an impl is free to
    // choose `bold: bool` vs a `weight`-style flag, `text_color` vs `color`, etc.
    let attr_groups: &[(&str, &[&str])] = &[
        ("bold", &["bold", "weight"]),
        ("italic", &["italic", "slant"]),
        ("underline", &["underline", "underlined"]),
        (
            "strikethrough",
            &["strikethrough", "strike", "strikeout", "line_through"],
        ),
        ("text-color", &["color", "text_color", "foreground", "fg"]),
        ("link", &["link", "href", "url", "hyperlink"]),
    ];
    for (label, spellings) in attr_groups {
        let present = spellings.iter().any(|s| names_token(&body, s));
        assert!(
            present,
            "phase6 p6 item #2 (DECISIONS.md D9: default RichStyle attribute set = \
             bold / italic / underline / strikethrough / text-color / link): the \
             `{label}` attribute is not representable in `pub struct RichStyle` — \
             none of the accepted field tokens {spellings:?} appear as an \
             identifier in the struct body. (Field SPELLING is not over-pinned, \
             but the attribute must be present in some form.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// SPEC-RED(phase6 p6 item #2): `pub struct StyledString` exists as the
// framework-default model — with BOTH `impl StyledTextModel for StyledString`
// (carrying `type Style = RichStyle`) AND `impl TextModel for StyledString`
// (the §9.10 supertrait). (DECISIONS.md D2b; ARCH §9.10
// `StyledTextModel: TextModel`, docs/ARCHITECTURE.md:4336/4342.) Absent today
// (greenfield); greens when item #2 lands the model + both impls.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn styled_string_model_present_with_both_impls() {
    let norm = text_src_tree_norm();

    assert!(
        !norm.is_empty(),
        "phase6 p6: crates/openapp-text/src/ produced no readable Rust source — \
         expected the crate source to exist on this tree."
    );

    // (a) The default model struct must exist.
    assert!(
        norm.contains("pub struct StyledString"),
        "phase6 p6 item #2 (DECISIONS.md D2b; ARCH §9.10, \
         docs/ARCHITECTURE.md:4334): `pub struct StyledString` (the framework-\
         default run-list-over-String styled model) is ABSENT from \
         crates/openapp-text/src/ (greenfield). The item-#2 card must ship it. \
         Green ONLY by landing the real struct; a doc-comment mention does not \
         count (comments are stripped before matching)."
    );

    // (b) `impl StyledTextModel for StyledString` with `type Style = RichStyle`.
    // The header and the `type Style = …` line may sit on separate source lines;
    // after ws-normalization they share one normalized string, so assert the
    // header AND the associated-type binding both appear.
    assert!(
        norm.contains("impl StyledTextModel for StyledString"),
        "phase6 p6 item #2 (DECISIONS.md D2b; ARCH §9.10 \
         `pub trait StyledTextModel: TextModel`, docs/ARCHITECTURE.md:4342): the \
         default model must `impl StyledTextModel for StyledString` so it \
         realizes the §9.10 styled-run surface. Impl header absent or divergent."
    );
    assert!(
        norm.contains("type Style = RichStyle"),
        "phase6 p6 item #2 (DECISIONS.md D2b/D9; ARCH §9.10 \
         `type Style: Clone + PartialEq`, docs/ARCHITECTURE.md:4346): the \
         `impl StyledTextModel for StyledString` must bind \
         `type Style = RichStyle` (the framework-default style is the model's \
         concrete `Style`). Binding absent or divergent."
    );

    // (c) `impl TextModel for StyledString` — the §9.10 supertrait
    // (`StyledTextModel: TextModel`); the plain-text caret/IME/find pipeline
    // keeps working over the default model. A `StyledTextModel` impl WITHOUT a
    // `TextModel` impl would not even compile, but pinning it explicitly makes
    // the supertrait obligation a falsifiable acceptance gate in source.
    assert!(
        norm.contains("impl TextModel for StyledString"),
        "phase6 p6 item #2 (DECISIONS.md §4 'non-breaking ADDITIVE supertrait'; \
         ARCH §9.10 `StyledTextModel: TextModel`, docs/ARCHITECTURE.md:4336): the \
         default model must `impl TextModel for StyledString` (the §9.10 \
         supertrait — the v0.1 plain-text caret/IME/find pipeline composes over \
         it). Impl header absent or divergent."
    );
}
