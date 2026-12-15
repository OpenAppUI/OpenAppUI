//! **THE SUB-THEME RULE — the standing shape gate (retargeted to the default
//! packs, CARD B1).**
//!
//! A widget's token-driven DEFAULT pack ([`openapp_style::defaults`]) carries
//! **RESET** properties (`background`, `padding`, `border`, `corner_radius`,
//! `shadow`, `opacity`) — the ones the cascade never delivers, so the pack is
//! their only theme path. It does NOT carry **INHERITED** ones (`font_size`,
//! `color`, `line_height`, …), because those already reach the widget through
//! the cascade, whose ROOT is built from the very same [`Theme`]
//! ([`ComputedStyle::from_theme`]). A pack slot for an inherited property would
//! be a SECOND, competing path, and the only thing it can do that the cascade
//! cannot is reach past an ancestor that deliberately restyled its subtree.
//!
//! Where a widget's ramp genuinely differs from body text, that is expressed as
//! a NAMED type-scale step read off the cascade (the menu row's `small`), never
//! as an absolute pack slot — see the rule on [`Theme`] and
//! `openapp_widgets::menu_chrome`.
//!
//! # The one carve-out: ON-companions
//!
//! A slot MAY carry `color` when it is the ink that sits on a RESET fill the
//! SAME slot owns — the `on_*` pairing (white label on a blue button). The
//! correct value is determined by the fill, not by the cascade, so it can be
//! neither derived nor ratioed. This gate encodes that as a CONDITION, not an
//! exemption: a slot may set `color` only if it also sets `background`.
//!
//! # What changed at CARD B1
//!
//! The per-widget-kind sub-theme STRUCTS are gone; a `Theme` is tokens only.
//! Each widget's default appearance is now a pure function of those tokens,
//! resolved on read by [`openapp_style::defaults`]. This gate therefore
//! enumerates the DEFAULT PACKS (the exact `Style` slots the packs return)
//! rather than stored sub-theme fields — the invariant it enforces is unchanged.
//! (The slider's default colors are widget-owned inline constants, not a theme
//! `Style` slot, so they are not part of this inventory.)
//!
//! # Assertion discipline
//!
//! Pure SHAPE assertions over the built-in packs — no geometry, no colour
//! values, no resolved sizes. The behavioural half (that no menu surface reads
//! a type size off a pack, and that every surface tracks the cascade
//! proportionally) lives in
//! `openapp-widgets/tests/behav_subtheme_rule_inherited_type_is_a_cascade_ratio.rs`.

#![forbid(unsafe_code)]

use openapp_style::{defaults, ButtonVariantKind, Style, StyleField, Theme};

/// Every `Style`-typed default-pack slot the built-in themes ship, named.
fn every_slot(t: &Theme) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();

    macro_rules! button_slots {
        ($prefix:literal, $kind:expr) => {{
            let b = defaults::button_slots(t, $kind);
            if let Some(s) = b.base {
                out.push((concat!($prefix, ".base").to_string(), s));
            }
            if let Some(s) = b.hover {
                out.push((concat!($prefix, ".hover").to_string(), s));
            }
            if let Some(s) = b.active {
                out.push((concat!($prefix, ".active").to_string(), s));
            }
            if let Some(s) = b.focus {
                out.push((concat!($prefix, ".focus").to_string(), s));
            }
            if let Some(s) = b.disabled {
                out.push((concat!($prefix, ".disabled").to_string(), s));
            }
        }};
    }
    button_slots!("buttons.primary", ButtonVariantKind::Primary);
    button_slots!("buttons.secondary", ButtonVariantKind::Secondary);
    button_slots!("buttons.destructive", ButtonVariantKind::Destructive);
    button_slots!("buttons.toolbar", ButtonVariantKind::Toolbar);

    let tf = defaults::text_field_slots(t);
    if let Some(s) = tf.base {
        out.push(("text_field.base".into(), s));
    }
    if let Some(s) = tf.focus {
        out.push(("text_field.focus".into(), s));
    }
    if let Some(s) = tf.disabled {
        out.push(("text_field.disabled".into(), s));
    }

    out.push(("dialog.base".into(), defaults::dialog_surface(t)));

    out.push(("menu.item".into(), defaults::menu_row(t, false)));
    out.push(("menu.item_highlighted".into(), defaults::menu_row(t, true)));
    out.push(("menu.separator".into(), defaults::menu_separator(t)));
    out.push(("menu.panel".into(), defaults::menu_panel(t)));

    out
}

/// **No default-pack slot carries an INHERITED property**, except the documented
/// ON-companion `color` — and that only where the SAME slot owns the fill the
/// ink sits on.
#[test]
fn no_built_in_default_pack_slot_carries_an_inherited_property() {
    for (mode, t) in [("light", Theme::light()), ("dark", Theme::dark())] {
        for (name, s) in every_slot(&t) {
            // `Style` is `#[non_exhaustive]` (API policy P1), so this pattern
            // needs `..`. The gate is the exhaustive `StyleField` match just
            // below: every `Style` field has a `StyleField` variant (the
            // FIELD-TAG INVARIANT), so a new field is a compile error there
            // and cannot slip past this gate unclassified.
            let _classified = |field: StyleField| match field {
                StyleField::Color
                | StyleField::Background
                | StyleField::FontFamily
                | StyleField::FontSize
                | StyleField::FontWeight
                | StyleField::FontStyle
                | StyleField::TextAlign
                | StyleField::LineHeight
                | StyleField::LetterSpacing
                | StyleField::WordSpacing
                | StyleField::TextDecoration
                | StyleField::TextTransform
                | StyleField::TextKind
                | StyleField::Padding
                | StyleField::Border
                | StyleField::CornerRadius
                | StyleField::Shadow
                | StyleField::Outline
                | StyleField::Wash
                | StyleField::Opacity
                | StyleField::BackdropMaterial
                | StyleField::CompositionIsolation => (),
            };
            let Style {
                // ── INHERITED — none of these may appear.
                color,
                font_family,
                font_size,
                font_weight,
                font_style,
                text_align,
                line_height,
                letter_spacing,
                word_spacing,
                text_decoration,
                text_transform,
                text_kind,
                // ── RESET — a pack's whole job; not inspected here.
                background,
                padding: _,
                border: _,
                corner_radius: _,
                outline: _,
                shadow: _,
                wash: _,
                opacity: _,
                ..
            } = &s;

            assert!(
                font_size.is_none(),
                "{mode}/{name} carries an absolute `font_size`. Type size is \
                 INHERITED — it already reaches the widget through the \
                 theme-rooted cascade, so a slot here is a second path whose \
                 only distinct power is to override an ancestor. Express a \
                 widget-intrinsic ramp as a NAMED type-scale step off the \
                 cascade instead (see THE SUB-THEME RULE on `Theme`)."
            );
            for (prop, present) in [
                ("font_family", font_family.is_some()),
                ("font_weight", font_weight.is_some()),
                ("font_style", font_style.is_some()),
                ("text_align", text_align.is_some()),
                ("line_height", line_height.is_some()),
                ("letter_spacing", letter_spacing.is_some()),
                ("word_spacing", word_spacing.is_some()),
                ("text_decoration", text_decoration.is_some()),
                ("text_transform", text_transform.is_some()),
                ("text_kind", text_kind.is_some()),
            ] {
                assert!(
                    !present,
                    "{mode}/{name} carries an INHERITED `{prop}` — that \
                     property already arrives through the cascade"
                );
            }

            // The ON-companion carve-out, as a condition.
            if color.is_some() {
                assert!(
                    background.is_some(),
                    "{mode}/{name} sets `color` without a `background`. The \
                     only inherited property a slot may carry is the INK for a \
                     RESET fill the same slot owns; a bare `color` is a \
                     cascade-overriding rule wearing an ON-companion's clothes."
                );
            }
        }
    }
}

/// The gate must actually be able to FAIL — a calibration arm, so a future
/// refactor that silently stops inspecting anything is caught.
#[test]
fn the_gate_is_not_vacuous() {
    let t = Theme::light();
    let slots = every_slot(&t);
    assert!(
        slots.len() >= 25,
        "the slot inventory must cover every built-in default pack, saw {}",
        slots.len()
    );
    assert!(
        slots.iter().any(|(_, s)| s.background.is_some()),
        "at least one slot must carry a RESET `background`, else the gate is \
         inspecting empty structs"
    );
    assert!(
        slots.iter().any(|(_, s)| s.color.is_some()),
        "at least one slot must exercise the ON-companion carve-out"
    );
}
