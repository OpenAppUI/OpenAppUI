//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.6 C1+C2
//! (Theme value-equality: `impl PartialEq for Style` (C1) + `#[derive(PartialEq)]`
//! on the sub-theme / `Theme` tree incl. `ButtonThemeSet` (C2); see
//! `docs/build/phase6.6/INDEX.md`, Stream C — theme-eq).
//!
//! # What this pins (the band-aid-immune observable)
//!
//! Stream C-theme-eq's load-bearing property is `Theme: PartialEq` — a real,
//! per-field structural value equality over the WHOLE `Theme` tree, including
//! the resolved `buttons: ButtonThemeSet` field. The production payoff is C4's
//! set-site dedup in `Runtime::subscribe_theme`
//! (`crates/openapp-widget/src/runtime.rs:3891-3992`), which today
//! UNCONDITIONALLY re-cascades + repaints the whole window on every
//! `signal.set(theme)` because there is no `Theme==` to compare the incoming
//! theme against a last-applied one. `Theme: PartialEq` is the prerequisite for
//! that compare; THIS witness pins that the equality is correct **and complete**
//! — it does not silently drop the `buttons` field (the missed-buttons bug).
//!
//! The observable is the REAL produced `bool` of `Theme == Theme` /
//! `Theme != Theme` on genuine, constructed `Theme` values — not a return-value
//! proxy, trace, or `NextWake`. The single-field inequality arms drive ONE
//! difference per equality class (a role `Color`, a scalar `f32`, a
//! `text_field` sub-theme override, a `dialog` sub-theme override) and assert
//! the whole-`Theme` comparison observes it. The headline BUTTON-OVERRIDE
//! REGRESSION GUARD asserts
//! `ThemeSpec::light().with_button_override(Secondary, green).resolve()
//!  != ThemeSpec::light().resolve()`: the override lands in
//! `theme.buttons: ButtonThemeSet` (theme_spec.rs:265, NOT `theme.button`), so a
//! `Theme==` that DROPS the `buttons` field — the exact band-aid the
//! missed-buttons bug would ship — returns `true` here and FAILS the `!=`
//! assertion. That arm is the band-aid-immune core: it cannot be greened by a
//! `Theme==` that compares only the roles + the three single override carriers
//! and forgets the resolved set.
//!
//! This file carries the standard WORKFLOW_PLANNING_GUIDE pairing for a
//! NEW/greenfield trait surface — a LIVE source-presence twin that runs RED
//! today + a `#[cfg(any())]`-gated BEHAVIORAL acceptance gate:
//!
//!   1. `theme_eq_impls_present_in_source` (LIVE, runs today) — the AP#15
//!      source-presence twin. A behavioral test that writes `Theme == Theme`
//!      would NOT COMPILE at HEAD (`Theme` does not implement `PartialEq`),
//!      which is an INVALID "RED" (a compile error, not a right-reason
//!      assertion failure). So the live gate reads the crate's OWN source text
//!      and asserts: `impl PartialEq for Style` is present in
//!      `src/style.rs` (the C1 hand-written, paint-conservative impl) AND the
//!      `derive` attribute that DIRECTLY precedes `pub struct Theme`,
//!      `pub struct ButtonTheme`, `pub struct TextFieldTheme`,
//!      `pub struct DialogTheme` (in `src/theme.rs`) and `pub struct
//!      ButtonThemeSet` (in `src/button_theme_set.rs`) each name `PartialEq`
//!      (the C2 derives). RED today because NONE of those exist; greens the
//!      instant C1+C2 land them.
//!
//!   2. `theme_value_equality_observes_every_class` (the BEHAVIORAL ACCEPTANCE
//!      GATE) — drives the real `Theme`/`ThemeSpec` production path and asserts
//!      the genuine `==`/`!=` observable. It CANNOT COMPILE until C1+C2 land
//!      `PartialEq`, so it is gated `#[cfg(any())]` (always-false — the whole
//!      FILE still compiles today so the source-presence twin can run RED).
//!      >>> C2's maker flips the ONE token `#[cfg(any())]` -> `#[cfg(test)]` as
//!      the final step of landing the derives; that turns this arm into the
//!      live behavioral acceptance gate. Do NOT delete the gated arm and do NOT
//!      leave it `#[cfg(any())]` after C2 — flipping it on is part of the
//!      card's definition-of-done.
//!
//! # Why it is RED today (the gap)
//!
//! Verified at HEAD `c6f915ba9`:
//!   - `crates/openapp-style/src/style.rs:50-104` — `pub struct Style` derives
//!     only `Clone, Debug, Default`; NO `PartialEq`, and NO hand-written
//!     `impl PartialEq for Style` anywhere (`grep -n "impl PartialEq" src/`
//!     returns nothing). Its `background: Option<Paint>` field blocks a naive
//!     derive because `Paint` (paint.rs:11-22, `#[non_exhaustive]`) does not
//!     derive `PartialEq` (its `Image` variant carries a non-`PartialEq`
//!     `ImagePaint`), so C1 is a destructured hand impl with a conservative
//!     `paint_eq` helper (`_ => false` for `Image`/future variants).
//!   - `crates/openapp-style/src/theme.rs` — `pub struct Theme` (:44-104),
//!     `ButtonTheme` (:344), `TextFieldTheme` (:613), `DialogTheme` (:662) all
//!     derive only `Clone, Debug`; none derive `PartialEq`.
//!   - `crates/openapp-style/src/button_theme_set.rs:92-102` —
//!     `pub struct ButtonThemeSet` derives only `Clone, Debug`; no `PartialEq`.
//! So the source-presence twin's five presence assertions all fail today.
//!
//! # How it greens (production mechanism)
//!
//!   - C1 — `crates/openapp-style/src/style.rs`: hand-write
//!     `impl PartialEq for Style` by destructuring every field (NO `..`, so a
//!     new `Style` field breaks the build — paired with the existing
//!     `field_tag_exhaustive.rs` 16-variant exhaustiveness pin) with a
//!     conservative `paint_eq` helper whose `match` uses `_ => false` for
//!     `Paint::Image` + future `#[non_exhaustive]` variants (wildcard-match
//!     precedent: `computed.rs:297-303` / `:311-318`).
//!   - C2 — add `PartialEq` to the `#[derive(..)]` on `ButtonTheme`,
//!     `TextFieldTheme`, `DialogTheme` (theme.rs), `ButtonThemeSet`
//!     (button_theme_set.rs) and `Theme` (theme.rs). `Theme.buttons:
//!     ButtonThemeSet` is then compared by the derive — load-bearing for the
//!     button-override regression guard (overrides land in `theme.buttons`,
//!     theme_spec.rs:265, NOT `theme.button`).
//!
//! Then flip arm 2's `#[cfg(any())]` -> `#[cfg(test)]` (C2 definition-of-done).
//!
//! # AP#18 revert-replay
//!
//! After C1+C2 land + arm 2 is enabled: removing `PartialEq` from the
//! `#[derive(..)]` on `Theme` re-REDs the source-presence twin's `Theme`
//! assertion AND fails compilation of every `==`/`!=` line in the behavioral
//! arm. Surgically: derive `Theme` WITHOUT the `buttons` field participating
//! (e.g. revert `ButtonThemeSet` to non-`PartialEq` and skip it) breaks the
//! build — but the more telling revert is a HAND impl of `Theme==` that
//! compares roles + scalars + the three single sub-theme override carriers and
//! FORGETS `buttons`: that recompiles and re-REDs ONLY the button-override
//! regression guard (`!=` becomes `==`), proving that arm independently pins the
//! `buttons` field. Removing the C1 `impl PartialEq for Style` re-REDs the
//! source-presence `Style` assertion AND fails compilation of the sub-theme
//! derives (they require `Style: PartialEq`).
//!
//! # DO NOT delete / DO NOT #[ignore] this test
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point"): this is a committed, un-`#[ignore]`'d acceptance gate. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions. The
//! live source-presence twin flips GREEN ONLY when the real C1 `impl PartialEq
//! for Style` + the C2 `PartialEq` derives land; the behavioral gate flips
//! GREEN ONLY when those land AND its `#[cfg(any())]` is flipped to
//! `#[cfg(test)]` by the C2 maker.
//!
//! # Registry
//!
//! Tracked in `docs/build/phase6.6/INDEX.md` (Stream C — theme-eq, cards C1+C2).

// Heat 3 / U5-4: `strip_line_comment` (a per-line `//` cutter) is retired — the
// guards read the one lexer's comment-blanked view (`openapp_test_source::walk`), so neither a
// doc example nor a block comment can false-green them.

/// Collapse all ASCII whitespace runs to a single space so presence assertions
/// are insensitive to the exact formatting the production source uses.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Read a crate source file relative to THIS crate's manifest dir (so the guard
/// reads production source regardless of the cwd the test binary launches in),
/// blank its comments (the one lexer), and return the whitespace-normalized text.
fn read_stripped_normalized(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("could not read {path}: {e}"));
    let lexed = openapp_test_source::walk::lex(&source).expect("source-presence input must lex");
    normalize_ws(lexed.without_comments())
}

/// Assert that the `#[derive(..)]` attribute that DIRECTLY applies to
/// `pub struct <name>` (i.e. the LAST derive before the decl, with no
/// intervening item boundary) names `PartialEq`.
///
/// This is deliberately tight: a naive "any `PartialEq` within N chars before
/// the struct" window FALSE-GREENS because a comment-stripped file collapses
/// the gap between a preceding `PartialEq`-deriving item (e.g. the
/// `ButtonVariantKind` enum just above `ButtonThemeSet`) and the target struct
/// down to nothing. So we find the NEAREST preceding `#[derive(` and require
/// that the text from that derive up to the struct decl (a) names `PartialEq`
/// and (b) contains NO intervening item boundary (`struct `, `enum `, `fn `,
/// `} `, `;`) — which would mean that derive belongs to a DIFFERENT item.
fn derive_on_struct_has_partial_eq(normalized: &str, struct_decl: &str) -> bool {
    let Some(decl_at) = normalized.find(struct_decl) else {
        return false;
    };
    let before = &normalized[..decl_at];
    // Nearest preceding derive opener (either spacing the normalizer may emit).
    let derive_at = match (before.rfind("# [derive ("), before.rfind("#[derive(")) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    let Some(derive_at) = derive_at else {
        return false;
    };
    // The span from the applying derive to the struct decl. If it crosses an
    // item boundary, this derive does NOT apply to the target struct.
    let span = &normalized[derive_at..decl_at];
    let crosses_item_boundary = span.contains("struct ")
        || span.contains("enum ")
        || span.contains("fn ")
        || span.contains("} ")
        || span.contains(';');
    !crosses_item_boundary && span.contains("PartialEq")
}

/// LIVE source-presence twin.
///
/// Reads the crate's own production sources and asserts the surviving equality
/// surface (comment-stripped): the hand-written `impl PartialEq for Style` (C1)
/// and the `PartialEq` derive on the `Theme` root (C2). CARD B1 removed the
/// per-widget-kind sub-theme structs (`ButtonTheme` / `TextFieldTheme` /
/// `DialogTheme` / `ButtonThemeSet`); `Theme` is TOKENS ONLY, and its `PartialEq`
/// derive over the token fields (each `PartialEq`) is what C4's subscribe_theme
/// dedup compares.
#[test]
fn theme_eq_impls_present_in_source() {
    let style_src = read_stripped_normalized("src/style.rs");
    // Card w3-26: `Theme` is declared by its token table — the attributes on
    // the table's `pub struct Theme;` line are the generated struct's. Read
    // from the table INVOCATION (the macro's own grammar names the struct
    // too, with no attributes).
    let tokens_src = read_stripped_normalized("src/theme_tokens.rs");
    let invocation = ["theme_tokens! {", "theme_tokens ! {"]
        .iter()
        .filter_map(|needle| tokens_src.find(needle))
        .min()
        .expect("the theme_tokens! table invocation");
    let theme_src = &tokens_src[invocation..];

    // C1: the hand-written, paint-conservative `impl PartialEq for Style`.
    assert!(
        style_src.contains("impl PartialEq for Style"),
        "phase6.6 C1 GAP: `impl PartialEq for Style` is absent from \
         crates/openapp-style/src/style.rs. `Style` derives only \
         Clone/Debug/Default and its `background: Option<Paint>` field blocks a \
         naive `#[derive(PartialEq)]` (Paint::Image is not PartialEq), so C1 \
         hand-writes a destructured impl with a conservative paint_eq helper."
    );

    // C2: PartialEq derive on the Theme (token) root.
    assert!(
        derive_on_struct_has_partial_eq(theme_src, "pub struct Theme"),
        "phase6.6 C2 GAP: the `#[derive(..)]` on `pub struct Theme` does not name \
         `PartialEq`. `Theme` is the equality root C4's subscribe_theme dedup \
         compares; it must derive PartialEq (which transitively requires every \
         token field to be PartialEq)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL ACCEPTANCE GATE — gated OFF (`#[cfg(any())]`) until C1+C2 land
// `Theme: PartialEq`, at which point the C2 maker flips this ONE token to
// `#[cfg(test)]` (see the file banner, arm 2). It drives the REAL
// `Theme`/`ThemeSpec` production path and asserts the produced `bool` of
// `==`/`!=` — the genuine value-equality observable. This arm CANNOT compile
// pre-C2 (no `PartialEq` on `Theme`); the `#[cfg(any())]` gate keeps the FILE
// compiling so the live source-presence twin above can run RED today.
// ════════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod behavioral {
    use openapp_paint::Color;
    use openapp_style::{Theme, ThemeSpec};

    /// Pure green `#00FF00` — distinct from every baked/derived default fill.
    const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00);

    /// The value-equality acceptance gate: reflexivity, class inequality, and
    /// single-field (role / scalar) inequality. CARD B1: a `Theme` is TOKENS
    /// ONLY, so value-equality is over the token fields; the former per-widget
    /// sub-theme / button-override legs are gone (a widget's appearance is a pure
    /// function of the tokens, so a token difference is the ONLY observable — and
    /// it is exercised by the role/scalar legs).
    #[test]
    fn theme_value_equality_observes_every_class() {
        // (1) Reflexivity — two independently constructed light themes are
        //     value-equal (proves the impl is real structural equality, not an
        //     identity/`ptr::eq` band-aid).
        assert_eq!(
            Theme::light(),
            Theme::light(),
            "Theme::light() must value-equal a freshly-constructed Theme::light() \
             (structural PartialEq, not identity)."
        );

        // (2) Cross-class inequality — light != dark (the whole-theme compare
        //     observes the many role/scalar/sub-theme/buttons differences).
        assert_ne!(
            Theme::light(),
            Theme::dark(),
            "Theme::light() must NOT value-equal Theme::dark()."
        );

        // (3a) Single-field inequality — a ROLE Color (`primary`). One field
        //      differs; the whole-Theme compare must observe it.
        let role_diff = ThemeSpec::light().with_primary(GREEN).resolve();
        assert_ne!(
            role_diff,
            Theme::light(),
            "a single differing `primary` ROLE must make the whole Theme unequal \
             (the role field participates in Theme==)."
        );

        // (3b) Single-field inequality — a SCALAR (`font_size_body`).
        let mut scalar_diff = Theme::light();
        scalar_diff.type_scale.body += 1.0;
        assert_ne!(
            scalar_diff,
            Theme::light(),
            "a single differing `font_size_body` SCALAR must make the whole Theme \
             unequal (the scalar field participates in Theme==)."
        );

        // (3c) Single-field inequality — a token RAMP field (`radius`). CARD B1:
        //      the radius ramp is a `Theme` token that every widget's default
        //      corner-radius derives from; a change must make the whole Theme
        //      unequal (the ramp participates in Theme==).
        let mut radius_diff = Theme::light();
        radius_diff.radius.lg += 3.0;
        assert_ne!(
            radius_diff,
            Theme::light(),
            "a single differing `radius` token ramp must make the whole Theme \
             unequal (the ramp participates in Theme==)."
        );

        // (4) Determinism / reflexivity of resolve() — two no-override
        //     ThemeSpec::light().resolve() are value-equal, so the inequality
        //     legs above are detecting the real difference, not resolve
        //     non-determinism.
        assert_eq!(
            ThemeSpec::light().resolve(),
            ThemeSpec::light().resolve(),
            "two ThemeSpec::light().resolve() must be value-equal (deterministic)."
        );
        // Sanity: GREEN is genuinely off-default so the role leg above is real.
        assert_ne!(GREEN, Theme::light().primary);
    }
}
