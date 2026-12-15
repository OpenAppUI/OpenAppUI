//! WF-3 airtight (mutation-coverage closure) — `merge_overlay` (reached
//! via [`apply_pseudo_states`]) MUST map EVERY overlay field to the
//! SAME-NAMED output field with override-or-preserve semantics.
//!
//! ROOT GAP (worklist `mutation_plan` — cascade.rs:267-294, "~20 arms
//! currently survive"): the pre-existing pseudo-state tests only assert
//! `opacity` / `corner_radius` / `background` flowing through
//! `apply_pseudo_states`. The other `merge_overlay` arms
//! (`color` / `font_family` / `font_size` / `font_weight` / `font_style` /
//! `text_align` / `line_height` / `letter_spacing` / `word_spacing` /
//! `text_decoration` / `text_transform` / `padding` / `border` /
//! `shadow`) were never observed, so two
//! whole mutant families survived:
//!
//!   (1) ARM-SWAP — `color: overlay.background...` (a symmetric same-type
//!       field perturbation);
//!   (2) DROP-OVERRIDE — `color: base.color` (ignore the overlay, always
//!       preserve base).
//!
//! These two witnesses close the hole. (Box-sizing `width`/`height` no
//! longer flow through `merge_overlay` — retired to
//! `Widget::layout_style()`, refactor #24.)
//!
//! # Observable (AP#15 — real resolved field values, not a proxy)
//!
//! Each output field of the merged `ComputedStyle` is read DIRECTLY and
//! compared to a per-field DISTINCT expected value. Distinctness is the
//! load-bearing property: every `Insets` / `f32` / enum is
//! a value no OTHER field carries, so any arm-swap surfaces as a wrong
//! value on BOTH swapped fields, and any drop-override surfaces as the
//! base value where the overlay value was expected.
//!
//! All numeric values are chosen to survive the SSOT `finitize()` tail
//! (font_size > 0, opacity ∈ [0,1], corner_radius ≥ 0, line_height ≥ 0)
//! so the witness pins the ARM MAPPING, not the finitizer.

use openapp_geo::{Insets, Point};
use openapp_paint::{Color, Paint, Shadow};
use openapp_style::{
    apply_pseudo_states, Border, BorderStyle, ComputedStyle, FontStyle, FontWeight, Outline,
    PseudoStates, ResolvedBorder, ResolvedOutline, Style, TextAlign, TextDecoration, TextTransform,
    Theme,
};

/// Destructure a `Paint::Solid` to its color channel tuple (`Paint` has
/// no `PartialEq`).
fn solid(p: &Paint) -> (u8, u8, u8, u8) {
    match p {
        Paint::Solid(c) => (c.r(), c.g(), c.b(), c.a()),
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

/// EVERY overlay arm OVERRIDES — when the overlay sets a field to a
/// distinct `Some(_)`, the merged output MUST carry that exact value in
/// the SAME-NAMED field. Kills both the arm-swap family (a swapped field
/// shows the wrong distinct value) and the drop-override family (a
/// preserved-from-base field shows the base value).
#[test]
fn merge_overlay_every_arm_overrides_with_same_named_value() {
    // ---- BASE: every field a recognizable value-A, all DISTINCT from
    //            the overlay's value-B below. A drop-override mutant
    //            (output = base) surfaces these.
    // `background`, `border`, `shadow` and `outline` are RESET fields and crate-private (they
    // ride the cascade unresolved), so they are seeded through `cascade` on the
    // parent node rather than poked in; `cascade_inherited` then preserves
    // them, which is the property the arms below are about.
    let mut base = openapp_style::cascade_inherited(
        &openapp_style::cascade(
            &ComputedStyle::root_default(),
            &Style::default()
                .with_background(Color::rgb(0x13, 0x14, 0x15))
                .with_border(Border::new(
                    1.0,
                    BorderStyle::Solid,
                    Color::rgb(0x16, 0x17, 0x18),
                ))
                .with_shadow(
                    Shadow::new(Point::new(1.0, 1.0), 1.0, Color::rgb(0x19, 0x1A, 0x1B))
                        .with_spread(1.0),
                )
                .with_outline(Outline::new(1.0, 1.0, Color::rgb(0x1C, 0x1D, 0x1E))),
        ),
        &Style::default().with_color(Color::rgb(0x10, 0x11, 0x12)),
    );
    base.font_family = "BaseFamily".to_string();
    base.font_size = 11.0;
    base.font_weight = FontWeight::Thin;
    base.font_style = FontStyle::Normal;
    base.text_align = TextAlign::Start;
    base.line_height = 1.1;
    base.letter_spacing = 1.5;
    base.word_spacing = 1.7;
    base.text_decoration = TextDecoration::Underline;
    base.text_transform = TextTransform::Uppercase;
    base.padding = Insets {
        top: 1.0,
        right: 2.0,
        bottom: 3.0,
        left: 4.0,
    };
    base.corner_radius = 1.0;
    base.opacity = 0.11;

    // ---- OVERLAY: every field a DISTINCT value-B. After the merge,
    //               EVERY output field must equal these (override).
    //
    // The enums (font_weight/font_style/text_align) are distinct
    // from base AND from each other where the types differ.
    let overlay = Style::default()
        .with_color(Color::rgb(0x20, 0x21, 0x22))
        .with_background(Color::rgb(0x23, 0x24, 0x25))
        .with_font_family("OverlayFamily".to_string())
        .with_font_size(openapp_style::FontSize::Px(22.0))
        .with_font_weight(FontWeight::Black)
        .with_font_style(FontStyle::Italic)
        .with_text_align(TextAlign::Center)
        .with_line_height(2.2)
        .with_letter_spacing(2.5)
        .with_word_spacing(2.7)
        .with_text_decoration(TextDecoration::Strikethrough)
        .with_text_transform(TextTransform::Lowercase)
        .with_text_kind(openapp_paint::TextKind::Content)
        .with_padding(Insets {
            top: 21.0,
            right: 22.0,
            bottom: 23.0,
            left: 24.0,
        })
        .with_border(Border::new(
            2.0,
            BorderStyle::Dashed,
            Color::rgb(0x26, 0x27, 0x28),
        ))
        .with_corner_radius(2.0)
        .with_wash(Color::rgba(0x2C, 0x2D, 0x2E, 0x40))
        .with_shadow(
            Shadow::new(Point::new(2.0, 2.0), 2.0, Color::rgb(0x29, 0x2A, 0x2B)).with_spread(2.0),
        )
        .with_outline(Outline::new(2.0, 2.0, Color::rgb(0x2C, 0x2D, 0x2E)))
        .with_opacity(0.22);

    // Apply via the `:active` overlay using `pressed: true` (also pins
    // the `active || pressed` operand — see harden_pseudo_states_pressed_only).
    let out = apply_pseudo_states(
        &base,
        None,
        None,
        Some(&overlay),
        None,
        None,
        PseudoStates::new().with_pressed(true),
    );

    // Every output field equals the OVERLAY value (override), per the
    // SAME-NAMED arm. Any swap or drop-override trips the matching line.
    assert_eq!(
        out.ink(&Theme::light()),
        Color::rgb(0x20, 0x21, 0x22),
        "color arm"
    );
    assert_eq!(
        solid(&out.fill(&Theme::light())),
        (0x23, 0x24, 0x25, 0xFF),
        "background arm"
    );
    assert_eq!(out.font_family, "OverlayFamily", "font_family arm");
    assert_eq!(out.font_size, 22.0, "font_size arm");
    assert_eq!(out.font_weight, FontWeight::Black, "font_weight arm");
    assert_eq!(out.font_style, FontStyle::Italic, "font_style arm");
    assert_eq!(out.text_align, TextAlign::Center, "text_align arm");
    assert_eq!(out.line_height, 2.2, "line_height arm");
    assert_eq!(out.letter_spacing, 2.5, "letter_spacing arm");
    assert_eq!(out.word_spacing, 2.7, "word_spacing arm");
    assert_eq!(
        out.text_decoration,
        TextDecoration::Strikethrough,
        "text_decoration arm"
    );
    assert_eq!(
        out.text_transform,
        TextTransform::Lowercase,
        "text_transform arm"
    );
    assert_eq!(
        out.text_kind,
        openapp_paint::TextKind::Content,
        "text_kind arm"
    );
    assert_eq!(
        out.padding,
        Insets {
            top: 21.0,
            right: 22.0,
            bottom: 23.0,
            left: 24.0,
        },
        "padding arm"
    );
    assert_eq!(
        out.border(&Theme::light()),
        ResolvedBorder::new(2.0, BorderStyle::Dashed, Color::rgb(0x26, 0x27, 0x28)),
        "border arm"
    );
    assert_eq!(out.corner_radius, 2.0, "corner_radius arm");
    assert_eq!(
        out.shadow(&Theme::light()),
        Shadow::new(Point::new(2.0, 2.0), 2.0, Color::rgb(0x29, 0x2A, 0x2B)).with_spread(2.0),
        "shadow arm"
    );
    assert_eq!(
        out.outline(&Theme::light()),
        ResolvedOutline::new(2.0, 2.0, Color::rgb(0x2C, 0x2D, 0x2E)),
        "outline arm"
    );
    assert_eq!(out.opacity, 0.22, "opacity arm");
}

/// EVERY overlay arm PRESERVES base when the overlay omits it (`None`).
/// This is the override-or-preserve other half: a mutant that swaps the
/// preserve side (e.g. `color: base.font...` on the `None` branch) or
/// resets a field surfaces here. Every base field is distinct so any
/// cross-field preserve surfaces.
#[test]
fn merge_overlay_every_arm_preserves_base_when_overlay_omits() {
    // `background`, `border`, `shadow` and `outline` are RESET fields and crate-private (they
    // ride the cascade unresolved), so they are seeded through `cascade` on the
    // parent node rather than poked in; `cascade_inherited` then preserves
    // them, which is the property the arms below are about.
    let mut base = openapp_style::cascade_inherited(
        &openapp_style::cascade(
            &ComputedStyle::root_default(),
            &Style::default()
                .with_background(Color::rgb(0x33, 0x34, 0x35))
                .with_border(Border::new(
                    3.0,
                    BorderStyle::Dashed,
                    Color::rgb(0x36, 0x37, 0x38),
                ))
                .with_shadow(
                    Shadow::new(Point::new(3.0, 4.0), 3.0, Color::rgb(0x39, 0x3A, 0x3B))
                        .with_spread(3.0),
                )
                .with_outline(Outline::new(3.0, 3.0, Color::rgb(0x3C, 0x3D, 0x3E))),
        ),
        &Style::default().with_color(Color::rgb(0x30, 0x31, 0x32)),
    );
    base.font_family = "PreservedFamily".to_string();
    base.font_size = 33.0;
    base.font_weight = FontWeight::SemiBold;
    base.font_style = FontStyle::Italic;
    base.text_align = TextAlign::End;
    base.line_height = 3.3;
    base.letter_spacing = 3.5;
    base.word_spacing = 3.7;
    base.text_decoration = TextDecoration::Strikethrough;
    base.text_transform = TextTransform::Capitalize;
    base.padding = Insets {
        top: 31.0,
        right: 32.0,
        bottom: 33.0,
        left: 34.0,
    };
    base.corner_radius = 3.0;
    base.opacity = 0.33;

    // Overlay omits EVERYTHING — every arm takes the preserve branch.
    let overlay = Style::default();

    let out = apply_pseudo_states(
        &base,
        None,
        None,
        Some(&overlay),
        None,
        None,
        PseudoStates::new().with_active(true),
    );

    assert_eq!(
        out.ink(&Theme::light()),
        Color::rgb(0x30, 0x31, 0x32),
        "color preserve"
    );
    assert_eq!(
        solid(&out.fill(&Theme::light())),
        (0x33, 0x34, 0x35, 0xFF),
        "background preserve"
    );
    assert_eq!(out.font_family, "PreservedFamily", "font_family preserve");
    assert_eq!(out.font_size, 33.0, "font_size preserve");
    assert_eq!(
        out.font_weight,
        FontWeight::SemiBold,
        "font_weight preserve"
    );
    assert_eq!(out.font_style, FontStyle::Italic, "font_style preserve");
    assert_eq!(out.text_align, TextAlign::End, "text_align preserve");
    assert_eq!(out.line_height, 3.3, "line_height preserve");
    assert_eq!(out.letter_spacing, 3.5, "letter_spacing preserve");
    assert_eq!(out.word_spacing, 3.7, "word_spacing preserve");
    assert_eq!(
        out.text_decoration,
        TextDecoration::Strikethrough,
        "text_decoration preserve"
    );
    assert_eq!(
        out.text_transform,
        TextTransform::Capitalize,
        "text_transform preserve"
    );
    assert_eq!(
        out.padding,
        Insets {
            top: 31.0,
            right: 32.0,
            bottom: 33.0,
            left: 34.0,
        },
        "padding preserve"
    );
    assert_eq!(
        out.border(&Theme::light()),
        ResolvedBorder::new(3.0, BorderStyle::Dashed, Color::rgb(0x36, 0x37, 0x38)),
        "border preserve"
    );
    assert_eq!(out.corner_radius, 3.0, "corner_radius preserve");
    assert_eq!(
        out.shadow(&Theme::light()),
        Shadow::new(Point::new(3.0, 4.0), 3.0, Color::rgb(0x39, 0x3A, 0x3B)).with_spread(3.0),
        "shadow preserve"
    );
    assert_eq!(
        out.outline(&Theme::light()),
        ResolvedOutline::new(3.0, 3.0, Color::rgb(0x3C, 0x3D, 0x3E)),
        "outline preserve"
    );
    assert_eq!(out.opacity, 0.33, "opacity preserve");
}
