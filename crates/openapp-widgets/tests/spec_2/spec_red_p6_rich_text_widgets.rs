//! INTENTIONAL RED — source-presence witness for the Phase 6 `RichTextField` /
//! `RichTextArea` widget surface (phase6 p6 RichTextField/RichTextArea widgets card).
//!
//! EXPECTED TO FAIL until phase6 p6 RichTextField/RichTextArea widgets card lands.
//!
//! ## The gap
//!
//! The Phase 6 rich-text widgets are ABSENT. ARCHITECTURE.md §9.10–§9.11
//! (`docs/ARCHITECTURE.md:4334` StyledTextModel, `:4385` BlockRenderer, `:4421`
//! "`RichTextArea<M, B>` is generic over both `M: StyledTextModel` and
//! `B: BlockRenderer<Block = M::Block>`") + the Phase 6 decision brief
//! (`docs/build/phase6-RichText/DECISIONS.md` D7) mandate two new widgets in
//! `openapp-widgets`:
//!   - `RichTextField` — single-line styled, generic over `M: StyledTextModel`,
//!     NO block param (D7: "`RichTextField` is single-line and does NOT take blocks");
//!   - `RichTextArea<M, B = NoBlockRenderer>` — multi-line, with the block-renderer
//!     param `B` DEFAULTED to `NoBlockRenderer` (D7: plain styled text "just works"
//!     without forcing a block renderer).
//! Both ship builder constructors mirroring the shipped `text_field` /
//! `text_area` (free fn returning a builder), and both reach the umbrella
//! prelude. As of HEAD `crates/openapp-widgets/src/` declares NEITHER type — a
//! `grep -rn "RichTextField\|RichTextArea" crates/openapp-widgets/src` over
//! `origin/main @ 650cf07f` is empty.
//!
//! ## Why a source-presence witness (greenfield, NOT a behavioral RED)
//!
//! `RichTextField` / `RichTextArea` are an ABSENT-but-specified API — a
//! BEHAVIORAL RED that constructs them cannot COMPILE (the symbols do not
//! exist), so it would fail at link/compile, NOT at a genuine downstream
//! assertion. Per the GREENFIELD spec_red idiom (WORKFLOW_PLANNING_GUIDE.md
//! "RED tests on main are the point"), this witness instead reads the
//! `openapp-widgets` SOURCE at runtime (`std::fs::read_to_string` of the live
//! `src/`), STRIPS comments, and asserts the FULL spec'd type definitions +
//! umbrella re-exports are present in live (comment-stripped) code. It
//! references NO crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`),
//! so it COMPILES regardless and fails STRUCTURALLY at the presence assertion —
//! NOT a compile error, NOT a missing-file panic dressed up as the assertion
//! (an absent file => the assertion fails with a clear RED message, never an
//! `unwrap` panic). It mirrors the established same-crate idiom
//! (`spec_red_p5_3_list_view_api.rs`, `spec_red_p5_3_table_view_api.rs`).
//!
//! The load-bearing acceptance for behaviour (styled paste/undo/IME run
//! preservation, the bold/italic/underline/color shortcuts targeting
//! `RichStyle`) is the behavioral suite the execution card authors
//! (`tests/v02_rich_text_e2e.rs` per DECISIONS §Exit gate); this guard pins the
//! PUBLIC SURFACE so a band-aid behavioral pass cannot ship without the
//! spec'd types + re-exports.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment, a `//!` module-doc mention, or a commented-out stub cannot
//! false-GREEN it. The spec'd signature fragments are pinned individually
//! (the type defs AND each re-export), not as a loose substring. The
//! `RichTextArea<M, B = NoBlockRenderer>` assertion pins the D7 DEFAULTED `B`
//! verbatim — a bare `RichTextArea<M, B>` (no default) does NOT satisfy it.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because the symbols are GENUINELY ABSENT (the presence assertion
//! fails). GREEN on the SAME commit the `RichTextField` / `RichTextArea`
//! surface + its umbrella re-exports land.
//!
//! ## AP#18 revert-replay
//!
//! Deleting the landed `pub struct RichTextField`, the
//! `pub struct RichTextArea<M, B = NoBlockRenderer>`, either free constructor
//! (`rich_text_field` / `rich_text_area`), OR either umbrella re-export
//! (`openapp-widgets/src/lib.rs` or the top-level `openapp/src/lib.rs` prelude)
//! must RE-RED this witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It STAYS RED until the execution card
//! wires the production surface (per WORKFLOW_PLANNING_GUIDE.md: a RED witness
//! on `main` is the executable acceptance gate, not a CI failure to "fix").
//!
//! ## Registry
//! docs/build/phase6-RichText/INDEX.md

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the two
/// widgets in one `rich_text.rs` module or split them into
/// `rich_text_field.rs` / `rich_text_area.rs`; concatenating the whole `src/`
/// tree pins the TYPE DEFINITIONS without false-REDing on a filename choice.
/// (The umbrella RE-EXPORT guards below DO pin the exact `lib.rs` files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![std::path::PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — `RichTextField` (single-line, generic over `M: StyledTextModel`,
//           NO block param — D7) + its free builder constructor land in
//           crates/openapp-widgets/src/.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_text_field_type_and_constructor_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6-RichText/INDEX.md)"
    );

    // The single-line styled field, generic ONLY over the styled model `M`
    // (D7: RichTextField does NOT take a block param). Accept the bound inline
    // (`<M: StyledTextModel ...>`) or via a where-clause (`<M>` + a separate
    // `M: StyledTextModel` bound asserted below) — robust to rustfmt / the
    // maker's bound-placement choice, mirroring TextField's
    // `pub struct TextField<M: TextModel + 'static>`.
    assert!(
        norm.contains("pub struct RichTextField<M: StyledTextModel")
            || norm.contains("pub struct RichTextField<M>"),
        "phase6 p6: crates/openapp-widgets/src/ must declare a single-line \
         `pub struct RichTextField<M>` generic over the styled model \
         `M: StyledTextModel` (D7: NO block param), mirroring \
         `pub struct TextField<M: TextModel + 'static>`, but it is absent in live \
         (comment-stripped) code. (gap: docs/ARCHITECTURE.md:4421 + DECISIONS D7)"
    );
    assert!(
        norm.contains("RichTextField<M>") && norm.contains("M: StyledTextModel"),
        "phase6 p6: RichTextField must be bounded `M: StyledTextModel` (the §9.10 \
         styled-model supertrait of `TextModel`), but that bound is absent in live code."
    );
    // RichTextField must NOT have leaked a block param — D7 single-line has none.
    assert!(
        !norm.contains("pub struct RichTextField<M, B"),
        "phase6 p6 (D7 violated): RichTextField is SINGLE-LINE and must NOT take a \
         block-renderer param `B` — found a two-param `RichTextField<M, B ...>` \
         declaration; the block param belongs on RichTextArea only."
    );
    // The free builder constructor, mirroring `pub fn text_field<M: TextModel +
    // 'static>(model: M) -> TextFieldBuilder<M>`.
    assert!(
        norm.contains("pub fn rich_text_field<M: StyledTextModel")
            || norm.contains("pub fn rich_text_field<M>("),
        "phase6 p6: crates/openapp-widgets/src/ must declare the free constructor \
         `pub fn rich_text_field<M: StyledTextModel ...>(model: M) -> RichTextFieldBuilder<M>` \
         (mirroring the shipped `pub fn text_field<M: TextModel + 'static>(model: M) -> \
         TextFieldBuilder<M>`), but it is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `RichTextArea<M, B = NoBlockRenderer>` (multi-line, block param
//           DEFAULTED per D7) + `NoBlockRenderer` + its free builder
//           constructor land in crates/openapp-widgets/src/.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_text_area_type_default_block_and_constructor_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6-RichText/INDEX.md)"
    );

    // Phase 8 / IE3 (S4): the never-consumed inline-block renderer param `B`
    // (`RichTextArea<M, B = NoBlockRenderer>`) is RETIRED — superseded by the
    // model-carried inline-object path (S1-S4 `DocObjectRenderer`), framework
    // unreleased. Pin the SINGLE-param signature: the struct is generic over
    // `M: StyledTextModel` only, and no `B = NoBlockRenderer` default remains.
    assert!(
        norm.contains("pub struct RichTextArea<M: StyledTextModel")
            || norm.contains("pub struct RichTextArea<M,")
            || norm.contains("pub struct RichTextArea<M>"),
        "phase6 p6: crates/openapp-widgets/src/ must declare the multi-line \
         `pub struct RichTextArea<M: StyledTextModel ...>`, generic over \
         `M: StyledTextModel`, but it is absent in live (comment-stripped) code."
    );
    assert!(
        norm.contains("RichTextArea<") && norm.contains("M: StyledTextModel"),
        "phase6 p6: RichTextArea must be bounded `M: StyledTextModel` (§9.10), but that \
         bound is absent in live code."
    );
    // The retired `B` seam must be GONE: no `B = NoBlockRenderer` default token
    // survives in the widget source (Phase 8 / IE3 S4 retirement).
    assert!(
        !norm.contains("B = NoBlockRenderer"),
        "phase8 IE3 (S4): the never-consumed `B = NoBlockRenderer` block-renderer param \
         must be RETIRED from crates/openapp-widgets/src/, but a `B = NoBlockRenderer` \
         default token is still present in live code."
    );
    // The free builder constructor, mirroring `pub fn text_area<M: TextModel +
    // 'static>(model: M) -> TextAreaBuilder<M>`.
    assert!(
        norm.contains("pub fn rich_text_area<M: StyledTextModel")
            || norm.contains("pub fn rich_text_area<M>("),
        "phase6 p6: crates/openapp-widgets/src/ must declare the free constructor \
         `pub fn rich_text_area<M: StyledTextModel ...>(model: M) -> RichTextAreaBuilder<M>` \
         (mirroring the shipped `pub fn text_area<M: TextModel + 'static>(model: M) -> \
         TextAreaBuilder<M>`), but it is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — both widgets + constructors are re-exported from the
//           openapp-widgets crate umbrella (crates/openapp-widgets/src/lib.rs)
//           — the same-crate idiom of the p5_3 exemplars.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_text_widgets_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX docs/build/phase6-RichText/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Each rich-text symbol must appear as a whole item in SOME
    // `pub use <mod>::{ ... };` block (word-boundary safe — `RichTextField`
    // does not satisfy `RichTextArea`'s check, and a constructor does not
    // satisfy its type's check). The maker may group them with the existing
    // text re-export or add a fresh `pub use rich_text::{...};` line; we scan
    // every `pub use` re-export block.
    let reexported = |item: &str| -> bool {
        norm.split("pub use ").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            // Only count items inside a `{ ... }` group (a brace-list re-export).
            match block.find('{') {
                Some(open) => block[open + 1..]
                    .split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item),
                None => false,
            }
        })
    };

    // `NoBlockRenderer` is intentionally NOT here — the block-renderer seam is
    // retired (Phase 8 / IE3 S4).
    for item in [
        "rich_text_field",
        "RichTextField",
        "rich_text_area",
        "RichTextArea",
    ] {
        assert!(
            reexported(item),
            "phase6 p6: the openapp-widgets umbrella (crates/openapp-widgets/src/lib.rs) \
             must re-export `{item}` via a `pub use <mod>::{{ ... {item} ... }};` block, but \
             it is absent in live (comment-stripped) code. (AP#18: deleting this re-export \
             must re-RED this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — both widgets + constructors reach the TOP-LEVEL `openapp`
//           umbrella PRELUDE (crates/openapp/src/lib.rs) — the literal
//           "umbrella prelude" the DECISIONS brief names, the surface where
//           `text_field` / `text_area` reach app code today (lib.rs:695–706).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn rich_text_widgets_reexported_from_top_level_umbrella_prelude() {
    // Read the SIBLING umbrella crate relative to openapp-widgets'
    // CARGO_MANIFEST_DIR (..= crates/, then openapp/src/lib.rs). Absent file =>
    // a clear RED setup message, NOT an unwrap panic.
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella \
             prelude, sibling of openapp-widgets) — re-anchor this witness if the layout \
             moved. (INDEX docs/build/phase6-RichText/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The umbrella surfaces widgets via `pub use openapp_widgets::{ ... };`
    // (lib.rs:695). Require each rich-text symbol as a whole item inside SOME
    // `pub use openapp_widgets::{ ... };` block.
    let reexported = |item: &str| -> bool {
        norm.split("pub use openapp_widgets::{").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item)
        })
    };

    // `NoBlockRenderer` is intentionally NOT here — the block-renderer seam is
    // retired (Phase 8 / IE3 S4).
    for item in [
        "rich_text_field",
        "RichTextField",
        "rich_text_area",
        "RichTextArea",
    ] {
        assert!(
            reexported(item),
            "phase6 p6: the top-level `openapp` umbrella PRELUDE \
             (crates/openapp/src/lib.rs) must re-export `{item}` via \
             `pub use openapp_widgets::{{ ... {item} ... }};` (the surface where \
             `text_field` / `text_area` reach app code today, lib.rs:695–706), but it is \
             absent in live (comment-stripped) code. (DECISIONS: \"re-exported from the \
             umbrella prelude\"; AP#18: deleting this re-export must re-RED this guard.)"
        );
    }
}
