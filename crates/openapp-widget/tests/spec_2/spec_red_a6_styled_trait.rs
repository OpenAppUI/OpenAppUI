//! CARD A6 — COMPILE-CLEAN source-presence RED for the PROPERTIES-axis surface.
//!
//! The A6 surface (`Styled` / `StyleProps` / `resolve_reset` /
//! `resolve_inherited` + the re-exports) is an ABSENT-but-specified API on the
//! pre-A6 tree, so a witness that NAMES those symbols cannot COMPILE there
//! (`behav_a6_styled_resolution.rs` is exactly that behavioural RED). Per the
//! greenfield source-presence idiom (`spec_red_p66_sizable_trait.rs`
//! precedent), THIS witness references no crate symbols — only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")` — so it COMPILES at HEAD and FAILS at the
//! presence assertions because `styled.rs` does not exist. It stays a live
//! post-A6 gate for the load-bearing SHAPE, most importantly THE SUB-THEME
//! RULE: `resolve_inherited` must take NO `slot` parameter (an inherited
//! property can never be routed through a sub-theme slot), which a source
//! assertion pins in a way a behavioural test cannot.
//!
//! Comments are STRIPPED before every assertion so a `//`/`///` mention of a
//! symbol (or of the word "slot") cannot false-GREEN it.

use std::path::PathBuf;

/// Read a crate source file and strip line + block comments so only real code
/// tokens remain. Missing file → empty string (so the presence assertion FAILS
/// legibly on the pre-A6 tree rather than panicking on a read error).
fn stripped(rel: &str) -> String {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push(rel);
    let raw = std::fs::read_to_string(&p).unwrap_or_default();

    // Heat 3 / U5-4: comments (block, line, doc — nested blocks too) are
    // blanked by the one lexer (`xtask::walk`); was a hand-rolled byte walker.
    xtask::walk::lex(&raw)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

#[test]
fn styled_module_authors_the_property_vocabulary_over_the_one_storage() {
    let src = stripped("src/styled.rs");
    // Card `style-one-storage`: the carrier and the resolvers moved into
    // openapp-style (ONE storage, ONE resolver); what `styled.rs` still owns is
    // the property-builder vocabulary, as a blanket over `Styleable` writing
    // that one storage's declared base.
    for needle in [
        "pub trait Styled: Styleable",
        "impl<T: Styleable + ?Sized> Styled for T",
        "fn base<W: Styleable + ?Sized>",
        "require_style_target(&self, StyleTarget::Background)",
    ] {
        assert!(
            src.contains(needle),
            "CARD A6: `src/styled.rs` must contain `{needle}` (the PROPERTIES-axis \
             carrier/trait/resolver surface) — ABSENT on the pre-A6 tree"
        );
    }
}

#[test]
fn styled_trait_carries_the_whole_property_vocabulary() {
    let src = stripped("src/styled.rs");
    // All 18 standardized builders (6 RESET + 12 INHERITED) must be authored
    // ONCE as trait methods over the carrier.
    for builder in [
        "fn background(",
        "fn padding(",
        "fn border(",
        "fn corner_radius(",
        "fn shadow(",
        "fn opacity(",
        "fn color(",
        "fn font_family(",
        "fn font_size(",
        "fn font_weight(",
        "fn font_style(",
        "fn text_align(",
        "fn line_height(",
        "fn letter_spacing(",
        "fn word_spacing(",
        "fn text_decoration(",
        "fn text_transform(",
        "fn cursor(",
        "fn outline(",
    ] {
        assert!(
            src.contains(builder),
            "CARD A6: the `Styled` trait must author `{builder}` — the vocabulary is \
             REPLACED by ONE trait, not left as per-widget copies"
        );
    }
    // The reactive bound is standardized on every builder.
    assert!(
        src.contains("impl Into<MaybeSignal"),
        "CARD A6: builders must take `impl Into<MaybeSignal<T>>` (no reactive-capability \
         regression from the ad-hoc builders)"
    );
    // The carrier stores per-property reactive cells (not a plain `Style`) —
    // in openapp-style since the card `style-one-storage`.
    let carrier = stripped("../openapp-style/src/style_props.rs");
    assert!(
        carrier.contains("pub struct StyleProps") && carrier.contains("Option<MaybeSignal<"),
        "CARD A6: `StyleProps` must store `Option<MaybeSignal<T>>` per property"
    );
}

#[test]
fn one_resolver_no_second_property_path() {
    // Card `style-one-storage` retired THE SUB-THEME RULE's two resolvers: an
    // inherited field and a reset field now come out of the SAME
    // `resolve_style_slots` call (behaviourally pinned by
    // `behav_10::behav_a6_styled_resolution`). What stays structural is that
    // there is no SECOND path: the property builders store into the one
    // storage, and `styled.rs` resolves nothing itself.
    let src = stripped("src/styled.rs");
    for gone in [
        "pub fn resolve_reset",
        "pub fn resolve_inherited",
        "pub fn resolve_styled_slots",
        "pub struct StyleProps",
    ] {
        assert!(
            !src.contains(gone),
            "`style-one-storage`: `src/styled.rs` must NOT define `{gone}` — the \
             declaration and the resolver live in openapp-style, and every \
             property is read back through `resolve_style_slots`"
        );
    }
    assert!(
        src.contains("openapp_style::"),
        "`styled.rs` writes the one storage it imports from openapp-style"
    );
}

#[test]
fn surface_is_reexported_from_crate_root() {
    let lib = stripped("src/lib.rs");
    assert!(
        lib.contains("mod styled;"),
        "CARD A6: `src/lib.rs` must declare `mod styled;`"
    );
    for reexport in ["StyleProps", "Styled"] {
        assert!(
            lib.contains(reexport),
            "CARD A6: `src/lib.rs` must re-export `{reexport}` so the PROPERTIES surface \
             reaches the widgets prelude + umbrella"
        );
    }
}
