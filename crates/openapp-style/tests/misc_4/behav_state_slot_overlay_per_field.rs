//! **state-slot-overlay — a user state slot overlays the stock slot PER FIELD.**
//!
//! One rule for every state slot (`base`, `hover`, `focus`, `active`,
//! `disabled`) and every [`Style`] field: a field the user slot sets wins; a
//! field it leaves `None` keeps the stock slot's value. So
//!
//! * setting ONE field of a state resolves exactly like a stock slot that
//!   carried that value itself (every other stock field of the state survives);
//! * a field's explicit "none" (`Paint::TRANSPARENT`, `Border::NONE`,
//!   `Outline::NONE`, …) removes the stock value the same way;
//! * `Some(Style::default())` sets nothing, so it resolves exactly like no
//!   user slot at all.
//!
//! The stock pack sets EVERY field of EVERY state to a sentinel, so a
//! whole-slot replace (the retired rule) loses the other fields and fails.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Point};
use openapp_paint::{Color, Paint, Shadow};
use openapp_style::{
    resolve_state_opacity, resolve_style_slots, AccessibilityPreferences, Border, BorderStyle,
    ComputedStyle, FontStyle, FontWeight, Outline, PseudoStates, Style, StyleSlots, TextAlign,
    TextDecoration, TextTransform,
};

/// One `Style` field: its name and how to set it to a value picked by `k`
/// (`0` = the field's explicit "none", where it has one; `2` = the user value;
/// odd `k` = a stock state's value). The user value differs from every stock
/// value, and the numeric fields differ between the stock states.
struct Field {
    name: &'static str,
    set: fn(&mut Style, u8),
    /// The field has an explicit "none" value (`k = 0`).
    has_none: bool,
}

fn c(k: u8, salt: u8) -> Color {
    Color::rgb(k.wrapping_mul(40).wrapping_add(salt), salt, 255 - salt)
}

fn fields() -> Vec<Field> {
    vec![
        Field {
            name: "color",
            set: |s, k| s.color = Some(c(k, 1).into()),
            has_none: false,
        },
        Field {
            name: "background",
            set: |s, k| {
                s.background = Some(if k == 0 {
                    Paint::TRANSPARENT.into()
                } else {
                    c(k, 2).into()
                })
            },
            has_none: true,
        },
        Field {
            name: "font_family",
            set: |s, k| s.font_family = Some(format!("Family{k}")),
            has_none: false,
        },
        Field {
            name: "font_size",
            set: |s, k| s.font_size = Some(openapp_style::FontSize::Px(10.0 + f32::from(k))),
            has_none: false,
        },
        Field {
            name: "font_weight",
            set: |s, k| {
                s.font_weight = Some(match k {
                    0 => FontWeight::Regular,
                    1 => FontWeight::Bold,
                    2 => FontWeight::Light,
                    3 => FontWeight::Medium,
                    5 => FontWeight::SemiBold,
                    7 => FontWeight::Thin,
                    _ => FontWeight::ExtraLight,
                })
            },
            has_none: true,
        },
        Field {
            name: "font_style",
            set: |s, k| {
                s.font_style = Some(if k % 2 == 1 {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                })
            },
            has_none: true,
        },
        Field {
            name: "text_align",
            set: |s, k| {
                s.text_align = Some(match k {
                    0 => TextAlign::Start,
                    2 => TextAlign::End,
                    _ => TextAlign::Center,
                })
            },
            has_none: true,
        },
        Field {
            name: "line_height",
            set: |s, k| s.line_height = Some(1.0 + f32::from(k) * 0.25),
            has_none: false,
        },
        Field {
            name: "letter_spacing",
            set: |s, k| s.letter_spacing = Some(f32::from(k)),
            has_none: true,
        },
        Field {
            name: "word_spacing",
            set: |s, k| s.word_spacing = Some(f32::from(k) * 2.0),
            has_none: true,
        },
        Field {
            name: "text_decoration",
            set: |s, k| {
                s.text_decoration = Some(match k {
                    0 => TextDecoration::None,
                    2 => TextDecoration::Strikethrough,
                    _ => TextDecoration::Underline,
                })
            },
            has_none: true,
        },
        Field {
            name: "text_transform",
            set: |s, k| {
                s.text_transform = Some(match k {
                    0 => TextTransform::None,
                    2 => TextTransform::Lowercase,
                    _ => TextTransform::Uppercase,
                })
            },
            has_none: true,
        },
        Field {
            name: "padding",
            set: |s, k| s.padding = Some(Insets::uniform(f32::from(k) * 3.0).into()),
            has_none: true,
        },
        Field {
            name: "border",
            set: |s, k| {
                s.border = Some(if k == 0 {
                    Border::NONE
                } else {
                    Border::new(f32::from(k), BorderStyle::Solid, c(k, 3))
                })
            },
            has_none: true,
        },
        Field {
            name: "corner_radius",
            set: |s, k| s.corner_radius = Some((f32::from(k) * 4.0).into()),
            has_none: true,
        },
        Field {
            name: "shadow",
            set: |s, k| {
                s.shadow = Some(openapp_style::ShadowStyle::from(if k == 0 {
                    Shadow::NONE
                } else {
                    Shadow::new(Point::new(0.0, f32::from(k)), f32::from(k) * 2.0, c(k, 4))
                }))
            },
            has_none: true,
        },
        Field {
            name: "outline",
            set: |s, k| {
                s.outline = Some(if k == 0 {
                    Outline::NONE
                } else {
                    Outline::new(f32::from(k), f32::from(k), c(k, 5))
                })
            },
            has_none: true,
        },
        Field {
            name: "opacity",
            set: |s, k| s.opacity = Some(1.0 - f32::from(k) * 0.1),
            has_none: true,
        },
    ]
}

/// A slot with every field at its `k` value.
fn full(k: u8) -> Style {
    let mut s = Style::default();
    for f in fields() {
        (f.set)(&mut s, k);
    }
    s
}

/// The stock pack: every state sets every field, each state to its own value
/// (so a state slot that loses its other fields falls back to DIFFERENT base
/// values and shows).
fn stock() -> StyleSlots {
    StyleSlots::default()
        .with_base(full(1))
        .with_hover(full(3))
        .with_focus(full(5))
        .with_active(full(7))
        .with_selected(full(11))
        .with_disabled(full(9))
}

const STATES: [&str; 6] = ["base", "hover", "focus", "active", "selected", "disabled"];

fn slot_mut<'a>(slots: &'a mut StyleSlots, state: &str) -> &'a mut Option<Style> {
    match state {
        "base" => &mut slots.base,
        "hover" => &mut slots.hover,
        "focus" => &mut slots.focus,
        "active" => &mut slots.active,
        "selected" => &mut slots.selected,
        _ => &mut slots.disabled,
    }
}

/// The pseudo-states under which `state`'s slot applies (focus is keyboard
/// focus, so the focus slot's outline applies too).
fn states_for(state: &str) -> PseudoStates {
    PseudoStates::new()
        .with_hover(state == "hover")
        .with_focus(state == "focus")
        .with_focus_visible(state == "focus")
        .with_active(state == "active")
        .with_selected(state == "selected")
        .with_disabled(state == "disabled")
}

/// The resolved look of `state`: the computed style AND the state layer's
/// opacity. Card `w3-03`: a rung's opacity is the runtime's state layer, read
/// by `resolve_state_opacity` over the same slots, never a `ComputedStyle`
/// field — so an opacity sentinel is checked there.
fn resolve(user: &StyleSlots, stock: &StyleSlots, state: &str) -> (ComputedStyle, Option<f32>) {
    // A widget declares `StyleSlots<StyleProps>`; a static slot set lifts into
    // one field for field (`From<Style> for StyleProps`).
    let user: StyleSlots<openapp_style::StyleProps> = user.clone().into();
    let computed = resolve_style_slots(
        &ComputedStyle::root_default(),
        &user,
        stock,
        AccessibilityPreferences::default(),
        states_for(state),
    );
    assert_eq!(
        computed.opacity, 1.0,
        "the resolver keeps every opacity out of ComputedStyle::opacity"
    );
    (
        computed,
        resolve_state_opacity(&user, stock, states_for(state)),
    )
}

/// Setting ONE field `k` of state `state` in a user slot resolves exactly like
/// a stock pack whose `state` slot carried that value itself.
///
/// `base.opacity` is the ONE exception, and it is not an overlay question: a
/// declared BASE opacity is the node's GROUP layer, composited by the runtime
/// over the whole subtree, so the resolver deliberately leaves it out of the
/// computed style (pinned by
/// [`a_declared_base_opacity_is_the_group_layer_not_the_computed_one`]).
fn one_field_offenders(k: u8) -> Vec<String> {
    let mut out = Vec::new();
    for state in STATES {
        for f in fields()
            .into_iter()
            .filter(|f| k != 0 || f.has_none)
            .filter(|f| !(state == "base" && f.name == "opacity"))
        {
            let mut user = StyleSlots::default();
            let mut slot = Style::default();
            (f.set)(&mut slot, k);
            *slot_mut(&mut user, state) = Some(slot);

            let mut expected_pack = stock();
            let stock_slot = slot_mut(&mut expected_pack, state)
                .as_mut()
                .expect("stock sets every state");
            (f.set)(stock_slot, k);

            let got = resolve(&user, &stock(), state);
            let want = resolve(&StyleSlots::default(), &expected_pack, state);
            if got != want {
                out.push(format!(
                    "{state}.{} = {} drops the other stock fields of `{state}` (or \
                     does not apply)",
                    f.name,
                    if k == 0 { "its none" } else { "a user value" }
                ));
            }
        }
    }
    out
}

#[test]
fn one_user_field_keeps_every_other_stock_field_of_its_state() {
    let offenders = one_field_offenders(2);
    assert!(
        offenders.is_empty(),
        "{} per-field overlay violation(s):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn a_fields_explicit_none_removes_the_stock_value() {
    let offenders = one_field_offenders(0);
    assert!(
        offenders.is_empty(),
        "{} explicit-none violation(s):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn an_empty_user_slot_is_a_no_op_overlay() {
    let mut offenders = Vec::new();
    for state in STATES {
        let mut user = StyleSlots::default();
        *slot_mut(&mut user, state) = Some(Style::default());
        if resolve(&user, &stock(), state) != resolve(&StyleSlots::default(), &stock(), state) {
            offenders.push(state);
        }
    }
    assert!(
        offenders.is_empty(),
        "`Some(Style::default())` must resolve like no user slot (it sets no \
         field); it blanked the stock slot of: {offenders:?}"
    );
}

/// Discriminator control: the sentinels are live — a user value differs from
/// the stock one in the resolved style, for every state and field.
#[test]
fn control_every_sentinel_reaches_the_resolved_style() {
    let mut dead = Vec::new();
    for state in STATES {
        for f in fields() {
            let mut pack = stock();
            let slot = slot_mut(&mut pack, state).as_mut().expect("stock");
            (f.set)(slot, 2);
            if resolve(&StyleSlots::default(), &pack, state)
                == resolve(&StyleSlots::default(), &stock(), state)
            {
                dead.push(format!("{state}.{}", f.name));
            }
        }
    }
    assert!(
        dead.is_empty(),
        "sentinels that do not reach the resolve: {dead:?}"
    );
}

/// The text family measures its typography from its resting slot resolved
/// against an EMPTY pack (the measure pass has no painting `Theme` to build
/// `defaults::text_field_slots` from). That equals the paint's resolve only
/// while the stock text pack sets no typography field in any state — pinned
/// here, so a pack change cannot silently split measure from paint.
#[test]
fn stock_text_pack_sets_no_typography() {
    use openapp_style::{defaults, Theme};
    for theme in [Theme::light(), Theme::dark()] {
        let pack = defaults::text_field_slots(&theme);
        for (state, slot) in [
            ("base", &pack.base),
            ("hover", &pack.hover),
            ("focus", &pack.focus),
            ("active", &pack.active),
            ("disabled", &pack.disabled),
        ] {
            let Some(s) = slot else { continue };
            let set: Vec<&str> = [
                ("font_family", s.font_family.is_some()),
                ("font_size", s.font_size.is_some()),
                ("font_weight", s.font_weight.is_some()),
                ("font_style", s.font_style.is_some()),
                ("text_align", s.text_align.is_some()),
                ("line_height", s.line_height.is_some()),
                ("letter_spacing", s.letter_spacing.is_some()),
                ("word_spacing", s.word_spacing.is_some()),
                ("text_decoration", s.text_decoration.is_some()),
                ("text_transform", s.text_transform.is_some()),
            ]
            .into_iter()
            .filter_map(|(name, on)| on.then_some(name))
            .collect();
            assert!(
                set.is_empty(),
                "defaults::text_field_slots sets typography in `{state}`: {set:?} — \
                 the text family's measure path cannot see the pack; resolve it \
                 there first"
            );
        }
    }
}

/// **The group-opacity exception, stated.** The declared BASE `opacity` is the
/// node's group layer — `openapp_widget`'s runtime composites the node's whole
/// subtree once at that alpha, reading it off the declaration
/// (`Widget::style_properties`) — so it is not a state rung. A state rung's
/// opacity (and a pack's resting base opacity) is the node's STATE layer
/// (`resolve_state_opacity`, card `w3-03`); the runtime multiplies the two
/// into ONE layer (a base `0.5` under a stock disabled `0.5` shows at `0.25`
/// — the `container-opacity` precedent, now uniform).
#[test]
fn a_declared_base_opacity_is_the_group_layer_not_the_computed_one() {
    let user = StyleSlots::default().with_base(Style::default().with_opacity(0.5));
    let empty = StyleSlots::default();
    assert_eq!(
        resolve(&user, &empty, "base").1,
        None,
        "a declared base opacity is the runtime's group layer, not a state rung"
    );
    // A stock pack's base opacity is NOT a declaration: it is the widget's own
    // resting dim and resolves as usual.
    let stock = StyleSlots::default().with_base(Style::default().with_opacity(0.5));
    assert_eq!(
        resolve(&StyleSlots::default(), &stock, "base").1,
        Some(0.5),
        "the stock pack's base opacity starts the state ladder (a resting dim)"
    );
    // A declared STATE opacity is the widget's own dim too, and applies while
    // that state is live.
    let hover = StyleSlots::default().with_hover(Style::default().with_opacity(0.25));
    assert_eq!(
        resolve(&hover, &empty, "hover").1,
        Some(0.25),
        "a declared hover opacity is the widget's own dim, inside the group layer"
    );
}
