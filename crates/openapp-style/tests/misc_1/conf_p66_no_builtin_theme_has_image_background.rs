//! Phase 6.6 — C-theme-eq COVERAGE SEAM: no built-in `Theme` carries a
//! `Paint::Image` background.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED banner — NOTE: this witness is a COVERAGE SEAM, not a
//! pre-landed RED gate, so it is GREEN today and STAYS GREEN. It carries the
//! banner's *contract* (DO-NOT-delete / DO-NOT-`#[ignore]` / Registry pointer)
//! even though `is_red = false`. There is NOTHING to "fix" here: a RED on this
//! file means a real design invariant broke.
//!
//! EXPECTED STATUS: GREEN until phase6.6 card C5 lands and forever after.
//!   (Coverage seam — `is_red = false`. It is GREEN on `main` at HEAD c6f915ba9.)
//!
//! Gap / design assumption it guards (the why):
//!   crate `openapp-style` — every built-in theme's sub-theme `Style.background`
//!   is a `Paint::Solid` (incl. `Paint::TRANSPARENT`); ZERO `Paint::Image`
//!   anywhere in `openapp-style/src` (verified by grep at authoring time). The
//!   C-theme-eq design hand-writes `impl PartialEq for Style` (card C1) with a
//!   conservative `paint_eq` helper whose `match` uses `_ => false` for the
//!   `Image` (and any future) variant. That `_ => false` arm is *dead for theme
//!   comparison* ONLY because no built-in theme ever stores a `Paint::Image`
//!   background — so two equal themes never hit it and never spuriously compare
//!   unequal. This seam pins that all-Solid assumption.
//!     - Paint def: crates/openapp-paint/src/paint.rs:11-22 (`#[non_exhaustive]`,
//!       `Image(ImagePaint)` at :21; `ImagePaint` at :66 does NOT derive
//!       `PartialEq`).
//!     - Style.background: crates/openapp-style/src/style.rs:64
//!       (`background: Option<Paint>`).
//!
//! Why it is a SEAM (not a behavioral RED): the invariant ("no Image bg") holds
//! NOW — a behavioral RED is infeasible because there is no gap to expose. The
//! seam is mutation-resistant: it walks EVERY built-in theme's EVERY sub-theme
//! `Style.background` and asserts `matches!(.., Paint::Image(_))` is false
//! everywhere.
//!
//! THE FLIPPING MUTATION (what turns this GREEN seam RED): any future built-in
//! theme constructor (`Theme::light/dark/system`, or any `ButtonTheme` /
//! `TextFieldTheme` / `DialogTheme` ctor it reaches, or the resolved
//! `ButtonThemeSet`) that introduces a `Paint::Image(_)` background. Example:
//! editing `DialogTheme::dark()` to set
//! `background: Some(Paint::Image(ImagePaint { .. }))` flips this RED. That is
//! the point: an Image background in a built-in theme is a CONSCIOUS-CHOICE gate
//! (it would make `paint_eq`'s `_ => false` arm reachable for theme comparison,
//! turning a benign no-op theme re-set into a spurious whole-window re-cascade),
//! NOT a silent perf cliff. This seam forces that choice to be deliberate.
//!
//! AP#18 (revert-replay): N/A in the usual RED→GREEN sense (the seam is GREEN
//! and stays GREEN with no wiring). The dual is the mutation above: introducing a
//! `Paint::Image` background in any built-in theme re-REDs this file; removing it
//! re-greens it. The seam is the executable guard, not a gate that flips on a
//! card landing.
//!
//! DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT weaken / invert its
//! assertions (e.g. narrowing the walk or relaxing `Paint::Image` to a broader
//! match). A RED here is a genuine design-invariant break, not a CI nuisance.
//!
//! Registry: docs/build/phase6.6/INDEX.md (C-theme-eq stream, card C5).
//!
//! Harness: plain `#[test]` fns — `Theme` construction is pure (no `Runtime`, no
//! painter, no signals), matching the sibling `conf_p57_authoritative_theme_mode.rs`
//! convention. `Theme::system()` falls back to `Theme::light()` off the main
//! thread per theme.rs's NSApp-not-yet-initialized fallback, so it is
//! deterministic in a cargo-test worker.

use openapp_paint::Paint;
use openapp_style::{defaults, ButtonVariantKind, Style, StyleSlots, Theme};

/// True iff this optional background is a `Paint::Image` fill.
///
/// `Paint` is `#[non_exhaustive]`, but matching a *known* variant
/// (`Paint::Image(_)`) is always permitted — the non-exhaustiveness only
/// forces a wildcard when you want exhaustive coverage, which we do not.
fn is_image_background(bg: &Option<openapp_style::Background>) -> bool {
    matches!(bg, Some(openapp_style::Background::Paint(Paint::Image(_))))
}

/// Assert one [`Style`]'s background is not an image; returns 1 (inspected).
fn assert_style_no_image_bg(s: &Style, label: &str) -> usize {
    assert!(
        !is_image_background(&s.background),
        "built-in default pack '{label}' background is a Paint::Image — the \
         C-theme-eq design assumes all built-in backgrounds are Solid so \
         paint_eq's `_ => false` arm is dead for theme comparison"
    );
    1
}

/// Walk every `Some` `Style` slot of a [`StyleSlots`] pack; returns the count.
fn assert_slots_no_image_bg(slots: &StyleSlots, label: &str) -> usize {
    let mut n = 0;
    for (slot, s) in [
        ("base", &slots.base),
        ("hover", &slots.hover),
        ("focus", &slots.focus),
        ("active", &slots.active),
        ("disabled", &slots.disabled),
    ] {
        if let Some(s) = s {
            n += assert_style_no_image_bg(s, &format!("{label}.{slot}"));
        }
    }
    n
}

/// Walk EVERY default-pack `Style.background` a [`Theme`]'s tokens resolve to
/// (CARD B1 — `openapp_style::defaults`) and assert none is a `Paint::Image`.
/// Returns the total number of backgrounds inspected.
///
/// Coverage: the four button packs (5 slots each) + the text-field pack
/// (base/focus/disabled Some) + the dialog pack + the four menu packs. The
/// editor color bundles are plain `Color`, not `Paint`, so cannot carry an image.
fn assert_theme_no_image_bg(theme: &Theme, label: &str) -> usize {
    let mut n = 0;
    for (name, kind) in [
        ("buttons.primary", ButtonVariantKind::Primary),
        ("buttons.secondary", ButtonVariantKind::Secondary),
        ("buttons.destructive", ButtonVariantKind::Destructive),
        ("buttons.toolbar", ButtonVariantKind::Toolbar),
    ] {
        n += assert_slots_no_image_bg(
            &defaults::button_slots(theme, kind),
            &format!("{label}.{name}"),
        );
    }
    n += assert_slots_no_image_bg(
        &defaults::text_field_slots(theme),
        &format!("{label}.text_field"),
    );
    n += assert_style_no_image_bg(&defaults::dialog_surface(theme), &format!("{label}.dialog"));
    n += assert_style_no_image_bg(
        &defaults::menu_row(theme, false),
        &format!("{label}.menu.item"),
    );
    n += assert_style_no_image_bg(
        &defaults::menu_row(theme, true),
        &format!("{label}.menu.item_highlighted"),
    );
    n += assert_style_no_image_bg(
        &defaults::menu_separator(theme),
        &format!("{label}.menu.separator"),
    );
    n += assert_style_no_image_bg(&defaults::menu_panel(theme), &format!("{label}.menu.panel"));
    n
}

/// The seam: walk `Theme::light()` / `dark()` / `system()` and assert NO
/// default-pack `Style.background` anywhere is a `Paint::Image`. GREEN today.
#[test]
fn no_builtin_theme_has_image_background() {
    let inspected = assert_theme_no_image_bg(&Theme::light(), "light")
        + assert_theme_no_image_bg(&Theme::dark(), "dark")
        + assert_theme_no_image_bg(&Theme::system(), "system");

    // No-vacuous-pass guard: each theme contributes 4×5 (button packs) + 3
    // (text_field base/focus/disabled) + 1 (dialog) + 4 (menu) = 28 backgrounds;
    // three themes = 84. If the walk silently stopped visiting slots, this count
    // would not match and the "all clear" above would be a false GREEN.
    const PER_THEME: usize = 20 + 3 + 1 + 4;
    const THEME_COUNT: usize = 3;
    assert_eq!(
        inspected,
        PER_THEME * THEME_COUNT,
        "the seam must inspect every default-pack Style.background of every \
         built-in theme ({PER_THEME} per theme × {THEME_COUNT} themes); a \
         mismatch means the walk regressed and the GREEN result is not \
         load-bearing"
    );
}

/// Belt-and-suspenders: prove the helper actually DETECTS an image background,
/// so the seam's "no image found" result is a real negative, not a matcher that
/// can never fire. (Anti-tautology anchor for the coverage seam.)
#[test]
fn helper_detects_an_image_background() {
    use openapp_paint::{Image, ImagePaint};

    // A synthetic image-fill paint — NOT from any built-in theme; constructed
    // here purely to confirm the matcher fires. `Image::new_empty()` is the
    // dependency-free placeholder ctor (no asset / decode path), which is all
    // the matcher needs.
    let image_bg: Option<openapp_style::Background> = Some(openapp_style::Background::Paint(
        Paint::Image(ImagePaint::new(Image::new_empty())),
    ));
    assert!(
        is_image_background(&image_bg),
        "is_image_background must return true for a genuine Paint::Image — \
         otherwise the seam's all-clear result is vacuous"
    );

    // And the converse: a Solid background is NOT flagged.
    assert!(
        !is_image_background(&Some(Paint::TRANSPARENT.into())),
        "is_image_background must return false for Paint::Solid/TRANSPARENT"
    );
    assert!(
        !is_image_background(&None),
        "is_image_background must return false for an absent background"
    );
}
