//! WF-3 airtight (mutation-coverage closure) — `cascade`'s RESET-mode
//! fields MUST reset to their EXACT documented per-widget default when
//! `local` supplies no value, NOT inherit the parent's value and NOT use
//! some other constant.
//!
//! ROOT GAP (worklist `mutation_plan` — cascade.rs:97-108): the existing
//! `cascade_resets_*` inline tests pin `padding` (Insets::default) and
//! `border` (Border::NONE). (Box-sizing `width`/`height` no longer cascade
//! — retired to `Widget::layout_style()`, refactor #24.)
//! But the reset-DEFAULT CONSTANTS for `background`, `corner_radius`,
//! `opacity`, and `shadow` were never asserted, so mutating the default
//! constant survived. Confirmed by-hand (suite stayed at the 2-Gap-RED
//! baseline) for:
//!   - `background: ...unwrap_or(Paint::TRANSPARENT)` → `Paint::Solid(...)`
//!   - `corner_radius: local.corner_radius.unwrap_or(0.0)` → `unwrap_or(1.0)`
//!   - `opacity: local.opacity.unwrap_or(1.0)` → `unwrap_or(0.5)`
//! All three values survive the SSOT `finitize()` tail (1.0 radius, 0.5
//! opacity, an opaque solid are all in-range), so finitize does NOT mask
//! the mutation — only an explicit value assert kills it.
//!
//! # Observable (AP#15 — real resolved field values)
//!
//! The PARENT carries non-default values for every reset field; the
//! `local` overlay is empty. The cascaded child's reset fields are read
//! DIRECTLY and asserted equal to the documented RESET DEFAULT (NOT the
//! parent value). This single witness pins both halves at once:
//!   (a) RESET (not inherited) — the child must NOT carry the parent's
//!       non-default value;
//!   (b) the EXACT default CONSTANT — `TRANSPARENT` / `0.0` / `1.0` /
//!       `Shadow::NONE` / `Insets::default()` (padding).

use openapp_geo::{Insets, Point};
use openapp_paint::{Color, Paint, Shadow};
use openapp_style::{cascade, Border, BorderStyle, ComputedStyle, ShadowStyle, Style, Theme};

/// Destructure a `Paint` to its `Solid` channel tuple (`Paint` has no
/// `PartialEq`). The TRANSPARENT reset default is `Solid(#00000000)`.
fn solid(p: &Paint) -> (u8, u8, u8, u8) {
    match p {
        Paint::Solid(c) => (c.r(), c.g(), c.b(), c.a()),
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

#[test]
fn cascade_resets_every_reset_field_to_its_exact_default_constant() {
    // Parent carries a NON-DEFAULT value for every reset field. If the
    // cascade wrongly inherited (instead of reset), the child would carry
    // these — the asserts below would then read the parent value and trip.
    // `background`, `border` and `shadow` are crate-private (they ride the cascade
    // UNRESOLVED), so the parent is seeded through the real door — a `Style`
    // overlay — instead of a field poke.
    let mut parent = cascade(
        &ComputedStyle::root_default(),
        &Style::default()
            .with_background(Color::rgb(0x40, 0x41, 0x42))
            .with_border(Border::new(
                5.0,
                BorderStyle::Dotted,
                Color::rgb(0x43, 0x44, 0x45),
            ))
            .with_shadow(
                Shadow::new(Point::new(3.0, 4.0), 5.0, Color::rgb(0x46, 0x47, 0x48))
                    .with_spread(6.0),
            ),
    );
    parent.padding = Insets {
        top: 9.0,
        right: 9.0,
        bottom: 9.0,
        left: 9.0,
    };
    parent.corner_radius = 7.0;
    parent.opacity = 0.42;

    let child = cascade(&parent, &Style::default());

    // ---- background → Paint::TRANSPARENT (Solid #00000000). NOT the
    //      parent's opaque #404142, NOT some other constant.
    assert_eq!(
        solid(&child.fill(&Theme::light())),
        (0, 0, 0, 0),
        "background must RESET to Paint::TRANSPARENT (Solid #00000000), \
         not inherit the parent's #404142 and not a different constant"
    );

    // ---- corner_radius → 0.0 (NOT parent's 7.0, NOT 1.0). The
    //      by-hand-confirmed unwrap_or(0.0)→unwrap_or(1.0) survivor.
    assert_eq!(
        child.corner_radius, 0.0,
        "corner_radius must RESET to the 0.0 default constant"
    );

    // ---- opacity → 1.0 (NOT parent's 0.42, NOT 0.5). The
    //      by-hand-confirmed unwrap_or(1.0)→unwrap_or(0.5) survivor.
    assert_eq!(
        child.opacity, 1.0,
        "opacity must RESET to the 1.0 default constant"
    );

    // ---- shadow → ShadowStyle::NONE.
    assert_eq!(
        child.declared_shadow(),
        &ShadowStyle::NONE,
        "shadow must RESET to ShadowStyle::NONE"
    );

    // ---- padding → Insets::default() (zero).
    assert_eq!(
        child.padding,
        Insets::default(),
        "padding must RESET to Insets::default()"
    );

    // ---- border → Border::NONE.
    assert_eq!(
        child.declared_border(),
        &Border::NONE,
        "border must RESET to Border::NONE"
    );
}
