//! [`defaults`](self) — the token-driven **default packs** every widget's
//! stock (unadapted, unoverridden) appearance resolves to (CARD B1).
//!
//! # Why this module exists
//!
//! Before B1, a widget's default look lived in a per-widget-kind SUB-THEME
//! struct STORED on [`Theme`] (`ButtonTheme` / `TextFieldTheme` / `DialogTheme`
//! / `SliderTheme` / `MenuTheme` + the resolved `ButtonThemeSet`) and in the
//! `CodeAreaTheme` / `RichDocAreaTheme` color bundles. That put TWO homes for
//! every default — a token layer AND a struct layer — and a second, competing
//! override path (`ThemeSpec::with_*_override`) that outranked the cascade. B1
//! dissolves the struct layer: [`Theme`] carries TOKENS ONLY, and each widget's
//! default is a pure FUNCTION of those tokens, computed here on read.
//!
//! # The overlay-pack shape (owner decision, 2026-09-03)
//!
//! Each default function returns whatever shape ITS widget's resolution
//! consumes — the SAME shape a per-instance [`crate::Styleable`] override
//! carries, so resolution is ONE rule (default pack, instance pack overlaid,
//! composed live against the pseudo-states by [`crate::resolve_style_slots`]):
//!
//! - [`button_slots`](crate::defaults::button_slots) → a five-slot [`StyleSlots`] pack (folds the old
//!   `derive_from_roles` + `StyleSlots::from_palette` into ONE token→slots
//!   function). Primary / Destructive derive their accent fill from the
//!   `primary` / `error` roles, Secondary from the `secondary` role (THE
//!   neutral control fill) with the `on_secondary` ink; Toolbar is baked
//!   neutral washes.
//! - [`text_field_slots`](crate::defaults::text_field_slots) → a three-slot [`StyleSlots`] pack (`base` / `focus` /
//!   `disabled` present; `hover` / `active` `None` — the text family never
//!   responds to pointer hover / mouse-active).
//! - [`chip_slots`](crate::defaults::chip_slots) → the six-slot pack for one chip variant.
//! - [`radio_slots`](crate::defaults::radio_slots) → the six-slot pack for one `RadioGroup` option: the cell
//!   wash, the dot's ring (`border`) and the picked option's accent mark (the
//!   `selected` slot).
//! - [`segmented_control_slots`](crate::defaults::segmented_control_slots) → the six-slot pack for the whole control —
//!   the track (`base`), the per-segment washes and the selected segment's
//!   PILL (the `selected` slot), which retired the two kind-typed parts.
//! - [`dialog_surface`](crate::defaults::dialog_surface) → a single [`Style`] (the dialog surface + its elevation
//!   shadow, read from the `elevation.dialog` TOKEN so a themed elevation is
//!   live).
//! - [`code_area`](crate::defaults::code_area) / [`rich_doc_area`](crate::defaults::rich_doc_area) → the surviving plain color-bundle
//!   structs (only their STORAGE on [`Theme`] died; the TYPES remain as return
//!   values).
//! - [`menu_row`](crate::defaults::menu_row) / [`menu_separator`](crate::defaults::menu_separator) / [`menu_panel`](crate::defaults::menu_panel) → single [`Style`]s the
//!   menu-chrome resolution layers over the cascade.
//! - [`focus_outline`](crate::defaults::focus_outline) → the ONE focus ring every stock `focus` slot carries.
//!
//! Every value here is byte-identical to what the deleted sub-theme constructor
//! carried at the stock light / dark token sets — the resolution-identity
//! witnesses pin that, generated from the pre-teardown table.

use openapp_paint::{Color, Paint};

use crate::background::Background;
use crate::border::{Border, BorderStyle};
use crate::outline::Outline;
use crate::palette;
use crate::style::Style;
use crate::style_slots::StyleSlots;
use crate::theme::{CodeAreaTheme, RichDocAreaTheme, SpacingScale, Theme, TypeScale};
use crate::theme_color::{ColorRole, GroundRole, ThemeColor};
use openapp_geo::Insets;
// api-tuning-consts: the stock pack's literal knobs live beside this module, off the umbrella.
use crate::stock_literals::*;

/// Semantic button variant shared by style packs and widget builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ButtonVariant {
    /// Filled brand accent.
    #[default]
    Primary,
    /// Neutral fill.
    Secondary,
    /// Destructive action fill.
    Destructive,
    /// Borderless toolbar action.
    Toolbar,
    /// Link ink and semantics.
    Link,
}
/// Compatibility name for style pack callers; the same semantic type.
pub use ButtonVariant as ButtonVariantKind;

// ─── Button ──────────────────────────────────────────────────────────────

/// The token-driven default five-slot [`StyleSlots`] pack for one button
/// variant — the fallback pack `Button::paint` / `ToggleButton::paint` compose a
/// widget's own slots over.
///
/// Primary / Destructive derive their accent fill from the `primary` / `error`
/// roles, each inked with its own pair (`on_primary` / `on_error`); Secondary
/// is the `secondary` role + `on_secondary`; Toolbar emits baked washes
/// selected by `is_dark`. Every slot is `Some` so the fallback
/// is total (an unset widget slot always resolves to a concrete overlay). At the
/// stock light / dark token sets this reproduces the retired `ButtonTheme` ctors
/// slot-for-slot (the resolution-identity + variant witnesses pin it).
pub fn button_slots(theme: &Theme, variant: ButtonVariantKind) -> StyleSlots {
    match variant {
        ButtonVariantKind::Primary => {
            accent_slots(theme, GroundRole::Primary, theme.primary, theme.on_primary)
        }
        ButtonVariantKind::Destructive => {
            accent_slots(theme, GroundRole::Error, theme.error, theme.on_error)
        }
        ButtonVariantKind::Secondary => secondary_slots(theme),
        ButtonVariantKind::Toolbar => toolbar_slots(theme),
        ButtonVariantKind::Link => link_slots(theme),
    }
}

/// **The ground a button variant paints its content on** — the
/// same ground its pointer washes use: `primary` / `error` for the accent
/// variants, the neutral `secondary` fill, the page for a toolbar button. A
/// secondary ink inside the button (the shortcut hint) is [`muted_ink`] on it.
pub fn button_ground(variant: ButtonVariantKind) -> GroundRole {
    match variant {
        ButtonVariantKind::Primary => GroundRole::Primary,
        ButtonVariantKind::Destructive => GroundRole::Error,
        ButtonVariantKind::Secondary => GroundRole::Secondary,
        ButtonVariantKind::Toolbar | ButtonVariantKind::Link => GroundRole::Background,
    }
}

/// The accent (Primary / Destructive) pack: role fill + on-accent ink, 6px
/// radius, the verbatim 0.85 / 0.7 / 0.4 opacity overlays.
fn accent_slots(theme: &Theme, ground: GroundRole, fill: Color, on_accent: Color) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(fill.into()),
            color: Some(on_accent.into()),
            corner_radius: Some(theme.radius.lg.into()),
            ..Style::default()
        }),
        // The pointer rungs carry their WASH and nothing else (card `w3-13`).
        // They used to be opacity dims — which let the page bleed through a
        // button instead of shading it, and, fatally for the new ladder,
        // collided with the `selected` rung's own opacity: a latched button
        // would have lost its latch the moment a pointer crossed it.
        hover: Some(wash_slot(theme, ground, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, ground, WashState::Pressed)),
        // The stock SELECTED look — a LATCHED ToggleButton, an OPEN
        // MenuButton. It is the accent fill with the PRESS layer baked in, so
        // a latched control reads as "pushed in" at rest and still answers the
        // pointer, because the live wash composes ON TOP of this fill instead
        // of being hidden by it.
        selected: Some(Style {
            background: Some(
                (wash_color(theme, ground, WashState::Pressed))
                    .over(fill)
                    .into(),
            ),
            color: Some(on_accent.into()),
            ..Style::default()
        }),
        disabled: Some(disabled_slot(theme)),
    }
}

/// The Secondary pack: the `secondary` role (THE neutral control fill) with its
/// `on_secondary` ink, and the `secondary`-grounded pointer layers.
fn secondary_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(neutral_fill(theme).into()),
            color: Some(theme.on_secondary.into()),
            corner_radius: Some(theme.radius.lg.into()),
            ..Style::default()
        }),
        // A LAYER over the neutral fill, not an opacity dim — the Support-Desk
        // ⌘K finding was against an OPACITY hover (it let the backdrop bleed
        // through and read as a smudge); a wash over an opaque fill does not
        // bleed, so that finding is not reopened. It replaces the bespoke
        // `neutral_fill_hover` step, which was this pack's private answer to a
        // question every pack now answers the same way (card `w3-13`).
        hover: Some(wash_slot(theme, GroundRole::Secondary, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Secondary, WashState::Pressed)),
        // The stock SELECTED look — a LATCHED ToggleButton, an OPEN
        // MenuButton: the neutral fill with the PRESS layer baked in, so the
        // latch is a FILL that the live wash composes over instead of an
        // opacity that the pointer rungs would overwrite.
        selected: Some(Style {
            background: Some(
                (wash_color(theme, GroundRole::Secondary, WashState::Pressed))
                    .over(neutral_fill(theme))
                    .into(),
            ),
            ..Style::default()
        }),
        disabled: Some(disabled_slot(theme)),
    }
}

/// The baked Toolbar pack (transparent base + neutral washes, 4px radius).
/// Byte-identical to the retired `ButtonTheme::toolbar_{light,dark}`.
fn toolbar_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(palette::TOOLBAR_FILL_TRANSPARENT.into()),
            color: Some(theme.on_background.into()),
            corner_radius: Some(theme.radius.md.into()),
            ..Style::default()
        }),
        // The toolbar button sits ON THE PAGE (its base is transparent), so
        // its ground is `background` and its wash is the page ink — which is
        // what the four baked `TOOLBAR_*_WASH_*` constants spelled by hand,
        // one pair per mode. The token replaces all four (card `w3-13`).
        hover: Some(wash_slot(theme, GroundRole::Background, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Background, WashState::Pressed)),
        // A latched toolbar toggle wears the press layer as a real FILL, so
        // the live wash composes on top of it instead of replacing it. Before
        // this card `hover` and `selected` both declared `background`, which
        // under the new ladder would have made a hovered latched toggle drop
        // its latch.
        selected: Some(Style {
            background: Some(wash_color(theme, GroundRole::Background, WashState::Pressed).into()),
            ..Style::default()
        }),
        disabled: Some(disabled_slot(theme)),
    }
}

/// The Link pack (launch lane C): the toolbar's transparent base and page
/// washes, with the label in [`link_ink`] — a link-looking button keeps the
/// button's padded hit target and its pointer states, and reads as a link.
fn link_slots(theme: &Theme) -> StyleSlots {
    let mut slots = toolbar_slots(theme);
    if let Some(base) = slots.base.as_mut() {
        base.color = Some(link_ink(theme).into());
    }
    slots
}

// ─── Chip ──────────────────────────────────────────────────────────────────

/// Style-local discriminator for the three chip variants (badge-chip-styled).
///
/// `ChipVariant` itself lives in `openapp-widgets` (above `openapp-style` in
/// the dependency graph), so this module cannot import it; the widget maps
/// onto this kind at its paint read site, exactly as the buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ChipVariantKind {
    /// Solid fill — the neutral control fill (`secondary`), high weight.
    Filled,
    /// Outlined — transparent fill, the silhouette ink as its border.
    Outlined,
    /// Soft — the neutral fill at [`CHIP_SOFT_ALPHA`], no border.
    Soft,
}

/// The GROUND a chip of `variant` is painted on when it is not selected — the
/// material its pointer layer lands on.
///
/// A selected chip wears the `primary` identity instead, so the WIDGET passes
/// [`GroundRole::Primary`] then: a pointer layer takes the ink of the ground it
/// lands on, and a pack cannot know which of its own rungs is live. Without
/// this the selected chip washed with the neutral ink and DARKENED, while the
/// identically-blue Primary button beside it lightened — measured, not
/// supposed.
pub fn chip_ground(variant: ChipVariantKind) -> GroundRole {
    match variant {
        ChipVariantKind::Filled | ChipVariantKind::Soft => GroundRole::Secondary,
        ChipVariantKind::Outlined => GroundRole::Background,
    }
}

/// The token-driven default five-slot [`StyleSlots`] pack for one chip
/// variant — the fallback pack `Chip::paint` composes a chip's own slots over.
///
/// Every value is a ROLE: the Filled fill is [`neutral_fill`] inked with
/// `on_secondary`; Outlined keeps the cascaded ink and takes [`border`] (a
/// chip's only silhouette, so ≥ 3:1) as its frame; Soft is the neutral fill at
/// [`CHIP_SOFT_ALPHA`] with the cascaded ink. The hover / active slots carry
/// ONLY the state [`wash`] for `ground` — the ground the chip is painting on
/// right now, which only the chip knows ([`chip_ground`] at rest, `Primary`
/// when selected) — so the layer composes over whatever fill is live; `focus`
/// is the stock ring and `disabled` the one 0.5 dim.
pub fn chip_slots(theme: &Theme, variant: ChipVariantKind, ground: GroundRole) -> StyleSlots {
    let fill = match variant {
        ChipVariantKind::Filled => Some(neutral_fill(theme)),
        ChipVariantKind::Outlined => None,
        ChipVariantKind::Soft => Some(neutral_fill(theme).with_alpha(CHIP_SOFT_ALPHA)),
    };
    StyleSlots {
        base: Some(Style {
            background: Some(fill.map_or(Background::TRANSPARENT, Background::from)),
            // Filled sits ON the neutral fill, so it takes that fill's own ink;
            // the other two let the cascaded text ink through.
            color: match variant {
                ChipVariantKind::Filled => Some(theme.on_secondary.into()),
                _ => None,
            },
            border: match variant {
                ChipVariantKind::Outlined => Some(Border {
                    color: border(theme).into(),
                    width: 1.0,
                    style: BorderStyle::Solid,
                }),
                _ => None,
            },
            ..Style::default()
        }),
        // The pointer rungs are LAYERS now. Card `styleable-adoption` had to
        // composite the live wash into this pack per paint — the `wash`
        // parameter this card deleted — because `selected` resolved above the
        // pointer states and its fill would otherwise have hidden them. The
        // resolved colours are the same ones, so no chip pixel moves; what
        // changes is that a CALLER's own `.selected_style(..)` now gets the
        // same behaviour, which it could not reproduce before.
        hover: Some(wash_slot(theme, ground, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, ground, WashState::Pressed)),
        // The stock SELECTED look of a chip — the `primary` identity, plain.
        selected: Some(chip_selected_style(theme)),
        disabled: Some(disabled_slot(theme)),
    }
}

/// **A selected chip's engaged look** — the `primary` role inked with
/// `on_primary` (the selection identity CalendarView's selected day already
/// takes).
///
/// The stock content of the `selected` SLOT: a
/// chip's own `.selected_style(..)` overlays it per field, like every state.
/// It takes no pointer wash: the pointer rungs are layers that compose over
/// this fill, so a caller's own selected fill behaves the same way this one
/// does.
pub fn chip_selected_style(theme: &Theme) -> Style {
    Style {
        background: Some(theme.primary.into()),
        color: Some(theme.on_primary.into()),
        ..Style::default()
    }
}

// ─── Text field family ─────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for the text family
/// (`TextField` / `TextArea` / `RichTextField` / `RichTextArea` / `Combobox`).
///
/// Three slots present — `base` (surface + ink + 4px radius + resting hairline
/// border), `focus` (the text family's ONE focus visual — the stock ring over
/// the unchanged resting border, see the slot), `disabled` (THE token, `disabled_opacity`)
/// — with `hover`
/// / `active` `None` because the text family never responds visually to pointer
/// hover or mouse-active.
///
/// The resting `background` reads the `surface` token and the ink reads the
/// `on_background` token — byte-identical to the retired `TextFieldTheme::{light,
/// dark}` at the stock token sets (`surface == NEUTRAL_SURFACE_WHITE/DARK`,
/// `on_background == NEUTRAL_TEXT_BLACK / WHITE`), and, because the accessibility
/// transform snaps those roles to the WCAG poles at the ingestion edge, the
/// field reaches the high-contrast poles automatically (no prefs argument
/// needed — the `text_field_editor_parity` witness pins that). The frame is the
/// [`border`] ink (the field's only silhouette on a same-colored surface, so it
/// clears 3:1), and follows the same pole snap.
pub fn text_field_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(theme.surface.into()),
            color: Some(theme.on_background.into()),
            corner_radius: Some(theme.radius.md.into()),
            border: Some(Border {
                color: border(theme).into(),
                width: TEXT_FIELD_BORDER_WIDTH,
                style: BorderStyle::Solid,
            }),
            ..Style::default()
        }),
        hover: None,
        // focus-outline F3 — variant D, the OWNER'S FINAL PICK (2026-09-21, of
        // A caret only / B border → primary / C B + ring / D): the resting
        // border unchanged + the stock ring OUTSIDE it on ANY focus (the text
        // family's focus_visible is plain focus). THE one place the whole
        // text family reads its focus visual — TextField, TextArea,
        // RichTextField, RichTextArea, Combobox, NumberField, CommandPalette,
        // Date/Time/DateTimePicker — so B (border → ring color) or C (B + ring)
        // is a change to this slot only.
        focus: Some(focus_slot(theme)),
        active: None,
        // No stock SELECTED look: this control has no persistent ON
        // state (card `styleable-adoption`).
        selected: None,
        disabled: Some(disabled_slot(theme)),
    }
}

/// **The FILLED text-field pack** — [`text_field_slots`] with
/// a filled well: the base's `background` is [`quiet_fill`] (THE quiet resting
/// fill, a fill whose only separation from its ground is the fill itself)
/// instead of the `surface` role, so a field drawn ON a surface — the FindBar's
/// search and replace wells on its pane — still reads as a well. Every other
/// slot, the always-on resting [`border`] frame included, is the text family's.
pub fn filled_text_field_slots(theme: &Theme) -> StyleSlots {
    let mut slots = text_field_slots(theme);
    if let Some(base) = slots.base.as_mut() {
        base.background = Some(quiet_fill(theme).into());
    }
    slots
}

// ─── Popup trigger ─────────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for a POPUP TRIGGER — the one
/// closed-trigger chrome every picker of the field family resolves:
/// `Dropdown`, `DatePicker`, `TimePicker` and `ColorWell`. (`Combobox`, and
/// `FontPicker` through it, do not use this pack: its trigger IS an
/// editable text field, so it resolves the text family's
/// [`text_field_slots`], with no pointer rungs.)
///
/// Before this pack the five painted five hand-rolled triggers that disagreed:
/// the Dropdown and the Combobox washed on hover, the DatePicker, TimePicker
/// and ColorWell did not; the Dropdown and the ColorWell stroked a SQUARE
/// border under a ROUNDED fill.
///
/// * `base` — the field-family box: the `surface` fill (the label inherits
///   the cascaded ink), `radius.md`, and THE derived border ink ([`border`], ≥ 3:1 on every
///   ground) as a [`TEXT_FIELD_BORDER_WIDTH`] band. The border follows the
///   fill's radius (it is painted by the one resolved-surface sequence).
/// * `hover` / `active` — the stock state layer on the `surface` ground
///   ([`wash_slot`]), one field per rung.
/// * `focus` — the ONE focus outline ([`focus_slot`]). Whether it shows on
///   any focus (the text family: Combobox, DatePicker, TimePicker) or on
///   keyboard focus only (Dropdown, ColorWell) is the widget's
///   `focus_visible`, not the pack's.
/// * `disabled` — THE disabled dim ([`disabled_slot`]).
pub fn trigger_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(theme.surface.into()),
            // No `color`: the label INHERITS the cascaded ink, as every
            // trigger's label did (a trigger inside a tinted band follows it).
            corner_radius: Some(theme.radius.md.into()),
            border: Some(Border {
                color: border(theme).into(),
                width: TEXT_FIELD_BORDER_WIDTH,
                style: BorderStyle::Solid,
            }),
            ..Style::default()
        }),
        hover: Some(wash_slot(theme, GroundRole::Surface, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Surface, WashState::Pressed)),
        // A trigger has no persistent ON state (its OPEN popup is focus
        // inside, not a latch).
        selected: None,
        disabled: Some(disabled_slot(theme)),
    }
}

// ─── Number-field stepper ──────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for `NumberField`'s STEPPER
/// capsule — a PART of the field (its
/// `stepper_style` override layers over this pack), not its primary surface.
///
/// * `base` — the neutral control fill ([`neutral_fill`], the `secondary`
///   role) at `radius.md`, no border (a hairline rule splits the halves).
/// * `hover` / `active` — the stock state layer on that `secondary` ground
///   ([`wash_slot`]); the field paints it on the HOVERED HALF only (hovering
///   the stepper must not shade the whole capsule).
/// * `disabled` — THE disabled dim ([`disabled_slot`]).
pub fn stepper_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(neutral_fill(theme).into()),
            corner_radius: Some(theme.radius.md.into()),
            ..Style::default()
        }),
        hover: Some(wash_slot(theme, GroundRole::Secondary, WashState::Hover)),
        focus: None,
        active: Some(wash_slot(theme, GroundRole::Secondary, WashState::Pressed)),
        selected: None,
        disabled: Some(disabled_slot(theme)),
    }
}

// ─── Radio ─────────────────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for one `RadioGroup` option.
///
/// The pack below is the group's stock look for its ring, its hollow and its
/// lit dot, resolved through the ONE resolver like every other control, so
/// what a caller writes reaches those pixels.
///
/// # What each field paints
///
/// The three surfaces of an option map onto three fields, and the widget reads
/// them in exactly that order:
///
/// * `background` — the WASH behind the option cell (the hovered / pressed
///   state). Resting it is unset, so an idle option paints no cell surface at
///   all, exactly as before.
/// * `border.color` — the dot's RING, and, once the option is selected, its
///   filled inner mark. The `selected` slot below is what turns it into the
///   brand accent.
/// * `color` — the label ink.
///
/// # The ring and the hollow are ROLES, not the text ink
///
/// Neither is derived from the cascaded text ink: a ring in the text's ink
/// would take a coloured paragraph's colour, and on the dark theme the hollow
/// of an unselected dot would come out pure BLACK (the contrast of white text)
/// instead of a surface. Chrome is not text:
/// the ring is [`border`] — the framework's ≥ 3:1 silhouette ink, the same one
/// an outlined chip and a field frame take — and the hollow is the `surface`
/// role the dot actually sits on. `selection_ink_does_not_ride_the_inherited_text_ink`
/// is the arm that named it.
///
/// The LABEL keeps taking the cascaded ink, because a label IS text.
pub fn radio_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            // The hollow interior of an unselected dot.
            background: Some(theme.surface.into()),
            // The quiet ring around it. `selected` below replaces this ink
            // with the brand accent and fills the interior with it.
            border: Some(Border {
                color: border(theme).into(),
                width: 1.0,
                style: BorderStyle::Solid,
            }),
            corner_radius: Some(theme.radius.md.into()),
            ..Style::default()
        }),
        // The option under the pointer washes — the same neutral wash pair the
        // chips and the segmented control use, so the whole controls family
        // reacts to a pointer with one vocabulary. NEW pixels: before this card
        // a radio group did not react to hover at all.
        // The option CELL sits on the page, so its wash is the page ink. It
        // is the `wash` FIELD now, not a `background`: before this card the
        // same field meant the dot's HOLLOW in the base slot and the CELL
        // WASH in the pointer slots — one field, two meanings, told apart by
        // which slot you were reading. Now the hollow is `background` and the
        // cell is `wash`, one meaning each (card `w3-13`).
        hover: Some(wash_slot(theme, GroundRole::Background, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Background, WashState::Pressed)),
        // The PICKED option's mark: the brand accent — the same `primary` role
        // the paint body reached for directly before this card, so a selected
        // dot keeps its pixels. `Checkbox` and `Switch` light up with the same
        // role through the same slot.
        selected: Some(Style {
            border: Some(Border {
                color: theme.primary.into(),
                width: 1.0,
                style: BorderStyle::Solid,
            }),
            ..Style::default()
        }),
        // The factor the pre-card body dimmed by (`opacity = if disabled { 0.5 }`),
        // and the one `chip_slots` / `text_field_slots` already spell. Card
        // `w3-03` unifies the two surviving factors (0.4 in the button packs,
        // 0.5 here) behind one named token; this card does not pick.
        disabled: Some(disabled_slot(theme)),
    }
}

// ─── Breadcrumb ────────────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for `Breadcrumb`: the
/// base slot is the bar's own box —
/// transparent (the chips carry the fill, through the `segment_style` part)
/// at `radius.lg`, the silhouette a whole-bar wash takes — and the pointer
/// rungs wash the ONE chip under the pointer on the page the bar sits on. A
/// breadcrumb is not focusable and has no ON segment, so it has neither rung.
pub fn breadcrumb_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            corner_radius: Some(theme.radius.lg.into()),
            ..Style::default()
        }),
        hover: Some(wash_slot(theme, GroundRole::Background, WashState::Hover)),
        active: Some(wash_slot(theme, GroundRole::Background, WashState::Pressed)),
        disabled: Some(disabled_slot(theme)),
        ..StyleSlots::default()
    }
}

// ─── TabPanel ──────────────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for `TabPanel`'s tab BAR
/// — the SegmentedControl split for tabs: the
/// base slot is the bar (the neutral track) with the idle labels' ink, the
/// pointer rungs wash the ONE tab under the pointer, `selected` is the active
/// tab (THE raised surface — "the current one of N", not a selection — inked
/// with the page ink), `focus` rings the active tab, `disabled` is the one dim.
pub fn tab_panel_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(neutral_fill(theme).into()),
            color: Some(muted_ink(theme, GroundRole::Secondary)),
            ..Style::default()
        }),
        hover: Some(wash_slot(theme, GroundRole::Secondary, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Secondary, WashState::Pressed)),
        selected: Some(Style {
            background: Some(raised_surface(theme).into()),
            color: Some(ColorRole::OnBackground.into()),
            ..Style::default()
        }),
        disabled: Some(disabled_slot(theme)),
    }
}

// ─── Sidebar ───────────────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for `Sidebar`: the pane
/// NAMES its ground — the page
/// ([`GroundRole::Background`]) — and dims by the one disabled token. It has
/// no pointer, focus or ON state of its own; its rows do.
pub fn sidebar_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(ColorRole::from(GroundRole::Background).into()),
            ..Style::default()
        }),
        disabled: Some(disabled_slot(theme)),
        ..StyleSlots::default()
    }
}

// ─── DisclosureGroup ───────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for `DisclosureGroup`'s HEADER.
///
/// The header band paints no resting fill and takes the cascaded text ink, so
/// the base slot is empty. The pointer rungs are the wash the header always
/// painted on the page it sits on, the focus rung the stock ring, and the
/// disabled rung the one dim — the runtime's layer over header AND body.
pub fn disclosure_group_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: None,
        hover: Some(wash_slot(theme, GroundRole::Background, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Background, WashState::Pressed)),
        selected: None,
        disabled: Some(disabled_slot(theme)),
    }
}

// ─── SegmentedControl ──────────────────────────────────────────────────────

/// The token-driven default [`StyleSlots`] pack for `SegmentedControl` — the
/// TRACK, the per-segment washes and the
/// selected segment's pill, in one pack.
///
/// The pill is simply the `selected` slot, and the non-selected label ink is
/// simply the base slot's `color`, so `.selected_style(..)` and `.style(..)`
/// reach both — no kind-typed part is involved.
///
/// The washes ride in the state slots as OPAQUE-over-track colours rather than
/// as a separately-painted overlay, so a caller's own `.hover_style(..)`
/// REPLACES the stock wash instead of painting beneath it.
pub fn segmented_control_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(neutral_fill(theme).into()),
            // The labels sit on the neutral TRACK, so they take that role's ink.
            color: Some(theme.on_secondary.into()),
            corner_radius: Some(theme.radius.lg.into()),
            ..Style::default()
        }),
        // The band the pointer is over washes; its ground is the TRACK, so the
        // ink is `on_secondary`. As a layer it now also reaches the SELECTED
        // segment: before this card the wash was painted UNDER the pill and
        // was therefore invisible exactly where a user was pointing.
        hover: Some(wash_slot(theme, GroundRole::Secondary, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Secondary, WashState::Pressed)),
        // The selected segment's PILL — THE raised surface (card `w3-03`: the
        // current one of N, not a selection), inked by the pill's OWN surface
        // instead of the track's (see `segmented_control_indicator_ink`).
        selected: Some(Style {
            background: Some(raised_surface(theme).into()),
            color: Some(segmented_control_indicator_ink(theme).into()),
            corner_radius: Some(theme.radius.md.into()),
            ..Style::default()
        }),
        // Pre-card the disabled control dimmed its TRACK only, leaving the pill
        // and every label at full strength; resolving the dim as the control's
        // group opacity dims all three together (the `:disabled` rung applies
        // LAST, ARCH §8.4). The track's own pixels are unchanged — halving an
        // opaque fill's alpha and compositing it through a 0.5 layer land on
        // the same colour.
        disabled: Some(disabled_slot(theme)),
    }
}

/// The ink of the SELECTED segment — the `on_*` pair of the surface the
/// indicator PILL paints, never a free-standing white.
///
/// The pill is a raised neutral SURFACE: in light mode it is exactly
/// `theme.surface`, in dark mode a deliberate lift above it. Its ink is
/// therefore the theme's neutral-surface ink, `on_background` — NOT
/// `on_secondary`, which is the ink of the TRACK the pill sits on.
///
/// The distinction is invisible in the stock themes (both roles resolve to
/// `NEUTRAL_TEXT_BLACK` / `NEUTRAL_SURFACE_WHITE`, so no stock pixel moves) and
/// load-bearing in a custom one: a theme with a coloured `secondary` track and
/// a white `on_secondary` used to paint the selected label white ON the white
/// pill — an unreadable selection nobody could override, because the ink was
/// not a slot.
pub fn segmented_control_indicator_ink(theme: &Theme) -> Color {
    theme.on_background
}

// ─── Dialog ────────────────────────────────────────────────────────────────

/// The token-driven default dialog [`Style`]: the elevated surface fill (the
/// `surface` role), the `radius.xl` corner and the drop shadow of the
/// `elevation.dialog` token. A custom `surface` role, corner scale or themed
/// elevation flows through by construction: the surface comes from the role,
/// not from a constant chosen by light or dark mode.
pub fn dialog_surface(theme: &Theme) -> Style {
    Style {
        background: Some(theme.surface.into()),
        corner_radius: Some(theme.radius.xl.into()),
        shadow: Some(theme.elevation.dialog.into()),
        ..Style::default()
    }
}

/// **THE modal scrim** — the dimming layer a `ModalDialog` / `FormDialog` and
/// the `CommandPalette` lay across the window beneath them: the HUE of the
/// `elevation.dialog` shadow tone (black at stock) at [`SCRIM_ALPHA`]. The
/// scrim is the shadow a modal casts over the whole window, so a theme that
/// tints its elevation tints its scrim with it.
///
/// Every modal — a dialog and the command palette alike — dims with this one
/// token.
pub fn scrim(theme: &Theme) -> Color {
    theme.elevation.dialog.color.with_alpha(SCRIM_ALPHA)
}

// ─── Editor palettes (resolved return types, every field a role) ───────────

/// The two WCAG forced-color poles for a mode: `(surface_pole, ink_pole)` —
/// light → (white, black); dark → (black, white). The value the accessibility
/// `increase_contrast` transform snaps the `surface` / `on_background` roles to.
fn poles(is_dark: bool) -> (Color, Color) {
    // PALETTE-EXEMPT: WCAG forced-color poles — spec-fixed pure black/white.
    if is_dark {
        (Color::rgb(0x00, 0x00, 0x00), Color::rgb(0xFF, 0xFF, 0xFF))
    } else {
        (Color::rgb(0xFF, 0xFF, 0xFF), Color::rgb(0x00, 0x00, 0x00))
    }
}

/// **THE find band** — the CURRENT find-match band (⌘F) an editor paints under
/// its glyphs: the `warning` role (the "look here" hue) at
/// [`FIND_HIGHLIGHT_ALPHA`]. Follows a brand's `warning`, a `with_theme` scope
/// and increase-contrast (which strengthens `warning`).
pub fn find_highlight(theme: &Theme) -> Color {
    theme.warning.with_alpha(FIND_HIGHLIGHT_ALPHA)
}

/// **The `CodeArea`'s resolved palette** — every field a role or a `defaults`
/// helper over the roles, so a brand, a `with_theme` scope and
/// the accessibility adaptation reach the code editor exactly as they reach
/// the other editors:
///
/// | field | from |
/// |---|---|
/// | `background` | `surface` — the ground TextField / TextArea / RichTextArea read |
/// | `foreground`, `caret` | `on_background` — the text ink; the caret is the ink, as in every editor |
/// | `gutter_background` | `background` |
/// | `gutter_foreground` | `on_background_muted` |
/// | `find_highlight` | [`find_highlight`] |
/// | `selection` | [`text_selection`] — the `selection` role at its alpha |
///
/// No `AccessibilityPreferences` parameter: increase-contrast snaps `surface`
/// / `on_background` to the WCAG poles in `Theme::adapted_for_accessibility`
/// (at the runtime's ingestion edge and in every `with_theme` scope), so the
/// editor reaches the poles by construction, without a private pole
/// override. Syntax colour is not here: it is per span,
/// from the app's `CodeArea::highlighter`.
pub fn code_area(theme: &Theme) -> CodeAreaTheme {
    CodeAreaTheme {
        background: theme.surface,
        foreground: theme.on_background,
        selection: text_selection(theme),
        find_highlight: find_highlight(theme),
        gutter_background: theme.background,
        gutter_foreground: theme.on_background_muted,
        caret: theme.on_background,
    }
}

/// **The `RichDocArea`'s resolved palette** — the [`code_area`] rule one tier
/// up: `surface` ground, `on_background` ink and caret, [`rule`] for a
/// horizontal rule, [`neutral_fill`] for an embed with no renderer, the find
/// helper, and the selected-block outline in the app's accent (opaque
/// `primary`, so a `with_theme` scope or a brand retints it the
/// way it retints the selection). `selection` is [`text_selection`].
/// No `AccessibilityPreferences` parameter — see [`code_area`].
pub fn rich_doc_area(theme: &Theme) -> RichDocAreaTheme {
    let block_outline = {
        let p = theme.primary;
        Color::rgba(p.r(), p.g(), p.b(), 0xFF)
    };
    RichDocAreaTheme {
        background: theme.surface,
        foreground: theme.on_background,
        selection: text_selection(theme),
        caret: theme.on_background,
        block_outline,
        rule: rule(theme),
        table_rule: rule(theme),
        embed_placeholder: neutral_fill(theme),
        find_highlight: find_highlight(theme),
    }
}

// ─── Menu ───────────────────────────────────────────────────────────────────

/// The token-driven default menu-row [`Style`] — the resting row (`highlighted =
/// false`) carries NO explicit chrome (`color`/`background` `None`, so the row
/// inherits the cascaded foreground and draws no resting fill); the highlighted
/// row (`highlighted = true`) is the SELECTION pair (the accent
/// row inked `on_selection`, the macOS menu highlight — [`selected_row`] with
/// focus, since an open menu's highlight is always the live keyboard / pointer
/// target). `font_size` is deliberately absent — an INHERITED property is
/// resolved as a named type-scale step off the cascade, never off a slot (THE
/// SUB-THEME RULE).
pub fn menu_row(theme: &Theme, highlighted: bool) -> Style {
    if !highlighted {
        // The resting item slot is empty on every built-in theme.
        Style::default()
    } else {
        selected_row(theme, true)
    }
}

/// Stock alpha of THE derived rule ink — the `rule` token of
/// [`crate::LineScale::baseline`]; [`rule`] reads the PAINTING theme's token,
/// never this.
pub(crate) const RULE_ALPHA: u8 = 0x40;

/// **THE derived rule color** — the stock ink of every hairline RULE part
/// (`HairlineStyle`): a `Divider`, a `SplitView` / `Splitter` gutter, a menu
/// separator, a `Toolbar`'s edge rule and group separators — and of every
/// decorative frame: a `GroupBox`, a menu panel, a popup list panel.
/// `theme.on_background` at the theme's rule token (`Theme::lines.rule`, stock
/// `0x40`), so it follows the text ROLE (and a `with_theme` scope) rather than a
/// mode constant, and reads as a translucent
/// wash over whatever surface it sits on. At the stock light / dark tokens it
/// is byte-identical to the retired `MENU_SEPARATOR_RULE_{LIGHT,DARK}` and
/// `MENU_PANEL_HAIRLINE_{LIGHT,DARK}` (`#000000` / `#FFFFFF` at `0x40`).
///
/// **Which ink:** a line BETWEEN things, or a decorative / shadowed frame,
/// reads `rule`; a line that is a control's ONLY visible silhouette reads
/// [`border`] (WCAG 1.4.11: it must clear 3:1 against its ground, which `rule`
/// does not — 1.8–2.3:1 at stock).
pub fn rule(theme: &Theme) -> Color {
    theme.on_background.with_alpha(theme.lines.rule)
}

/// Stock alpha of THE derived border ink — the `border` token of
/// [`crate::LineScale::baseline`]; [`border`] reads the painting theme's
/// token. **Do not lighten it:** it is the WCAG 1.4.11 floor for a control's
/// silhouette. Rendered contrast (sRGB-composited onto the ground) against
/// background / surface / secondary at the stock themes:
///
/// | alpha | light | dark | devtools_graphite |
/// |---|---|---|---|
/// | `0x40` (the stock rule token) | 1.82 / 1.84 / 1.82 | 2.27 / 2.25 / 2.13 | 2.02 / 2.19 / 2.07 |
/// | `0x6C` | 3.05 / 3.07 / 3.00 | 4.05 / 3.78 / 3.43 | 3.81 / 3.82 / 3.24 |
/// | **`0x73`** | **3.30 / 3.36 / 3.30** | **4.40 / 4.09 / 3.70** | **4.16 / 4.16 / 3.46** |
///
/// `0x6C` is the floor (the lowest alpha that clears 3:1 on every ground of
/// every stock theme), `0x73` the margin (pixel rounding, a nudged ground).
/// Pinned by `conf_stock_theme_role_contrast`.
pub(crate) const BORDER_ALPHA: u8 = 0x73;

/// **THE derived border color** — the stock ink of a line that is a control's
/// ONLY visible silhouette: the text-family field frame, the `NumberField`
/// outline, the `Switch` track, the `SplitButton` pill, the `Dropdown`,
/// `MenuButton` and `DatePicker` triggers. `theme.on_background` at
/// the theme's border token (`Theme::lines.border`, stock `0x73`), so it follows
/// the text ROLE (and a `with_theme` scope, and
/// the high-contrast pole snap) — never the inherited text ink.
///
/// **Which ink:** a line that is a control's ONLY visible silhouette reads
/// `border` (WCAG 1.4.11: ≥ 3:1 against its ground in every stock theme); a
/// line BETWEEN things, or a decorative / shadowed frame, reads [`rule`].
pub fn border(theme: &Theme) -> Color {
    theme.on_background.with_alpha(theme.lines.border)
}

/// **THE derived handle color** — the ink of a line that is a
/// PART of a control the user GRABS, not decoration between things: a gutter
/// the user drags, a resize handle — its silhouette against the ground is the
/// information. WCAG 1.4.11 applies to it as to a silhouette, so it is the
/// [`border`] weight (`Theme::lines.border`) by default and takes the border's
/// bar under increase-contrast. A separator reads [`rule`]; a control's only
/// outline reads [`border`]; a track an indicator moves over (the spinner's)
/// reads [`track`] — there the indicator must clear the track, and a stronger
/// track would hide it.
pub fn handle(theme: &Theme) -> Color {
    theme.on_background.with_alpha(theme.lines.border)
}

/// **A THIN graphic's colour on `ground`** — a squiggle, an
/// underline, a strikethrough, the DevTools flame graph's budget line,
/// ColorWell's "none" slash. `colour` is resolved in `theme` (a role follows a
/// brand, a scope, dark mode and increase contrast; a literal is itself) and
/// moved by the smallest step, toward the pole opposite the ground, that clears
/// [`GRAPHIC_CONTRAST`] against `ground`: a thin line is a non-text graphic
/// (WCAG 1.4.11), whatever its colour came from. A colour that already clears
/// is returned byte for byte. `ground` must be opaque (composite a translucent
/// one first).
pub fn graphic_on(theme: &Theme, colour: impl Into<crate::ThemeColor>, ground: Color) -> Color {
    crate::contrast::seek_contrast(
        colour.into().resolve(theme),
        (ground).pole(),
        &[ground],
        GRAPHIC_CONTRAST,
    )
}

/// **The `error` red for a THIN graphic** on `ground` — [`graphic_on`] of the
/// `error` role. At stock it is a no-op on every stock ground (the tightest,
/// the dark surface, is 3.01:1). Follows a brand's `error`.
pub fn error_graphic(theme: &Theme, ground: Color) -> Color {
    graphic_on(theme, crate::ColorRole::Error, ground)
}

/// **The Error badge's pill fill** — `theme.error` moved by the smallest step
/// (toward the pole opposite `on_error`) at which `on_error` clears
/// [`BADGE_GLYPH_CONTRAST`]: the 11px count / label glyph is small text, and
/// the stock red (4.62:1 math under white) renders below 4.5 at that size.
/// The shared target is applied through the same seeker on every host.
/// Follows a brand's `error` / `on_error`; the nominal target is calibrated
/// against count-5, as described by [`BADGE_GLYPH_CONTRAST`].
pub fn badge_fill(theme: &Theme) -> Color {
    crate::contrast::seek_contrast(
        theme.error,
        (theme.on_error).pole(),
        &[theme.on_error],
        BADGE_GLYPH_CONTRAST,
    )
}

/// Which pointer state a [`wash`] is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WashState {
    /// The pointer is over the surface.
    Hover,
    /// The pointer is held down on it — heavier, so a press reads as "pushed
    /// in" against the hover.
    Pressed,
}

impl WashState {
    /// Every state, for rosters that sweep them. A slice: its length is not
    /// API (A13).
    pub const fn all() -> &'static [WashState] {
        const ALL: &[WashState] = &[WashState::Hover, WashState::Pressed];
        ALL
    }

    /// This state's alpha in `theme`.
    pub fn alpha(self, theme: &Theme) -> u8 {
        match self {
            Self::Hover => theme.wash.hover,
            Self::Pressed => theme.wash.pressed,
        }
    }
}

/// **THE state layer** — the wash a surface painted with `ground` takes in
/// pointer state `state`.
///
/// The ink is the ground's OWN pair ([`GroundRole::ink`]) at the theme's alpha
/// for that state, so one expression covers light, dark and a branded fill
/// with zero mode logic: a wash on the page darkens on light and lightens on
/// dark because `on_background` flips; a wash on a `primary` button is
/// `on_primary`, not the page ink, so it stays legible on the brand colour.
///
/// Returned UNRESOLVED as [`ThemeColor::RoleAlpha`], which is exactly the
/// shape the role vocabulary already has — a wash needs no `Derived` variant,
/// because it is a role at reduced alpha and nothing more.
///
/// The parameter is a [`GroundRole`], not a [`ColorRole`], so laying a wash on
/// an INK (`wash(theme, OnPrimary, ..)`, which would paint ink on ink) cannot
/// be written at all rather than being rejected at runtime.
pub fn wash(theme: &Theme, ground: GroundRole, state: WashState) -> ThemeColor {
    ThemeColor::RoleAlpha(ground.ink(), state.alpha(theme))
}

/// A state slot carrying nothing but its wash — the ONE shape every stock
/// pointer rung has.
///
/// One field per rung is the rule the ladder needs: with `selected` resolving
/// UNDER the pointer states, any other field a pointer slot declared would
/// erase the same field of the ON look, and a latched control would lose its
/// latch the moment a pointer crossed it (`conf_style_composing_washes`).
pub fn wash_slot(theme: &Theme, ground: GroundRole, state: WashState) -> Style {
    Style {
        wash: Some(wash(theme, ground, state)),
        ..Style::default()
    }
}

/// **The text caret's width** in logical px —
/// the one width every editor's insertion bar paints at: the theme's
/// [`Theme::caret_width`], or [`STOCK_CARET_WIDTH`] for a non-finite or
/// non-positive value (a caret is never invisible or inverted by a bad token).
pub fn caret_width(theme: &Theme) -> f32 {
    let width = theme.caret_width;
    if width.is_finite() && width > 0.0 {
        width
    } else {
        STOCK_CARET_WIDTH
    }
}

/// **THE disabled dim** — the opacity a disabled SUBTREE
/// composites at, once, at its root: [`Theme::disabled_opacity`] clamped to
/// `[0, 1]` (a non-finite token reads as the theme's own derivation,
/// [`Theme::derived_disabled_opacity`]).
///
/// The ONE reader shape, like [`wash`]: every stock pack's `disabled` rung
/// declares it ([`disabled_slot`]), and the runtime falls back to it for a
/// subtree root that declares no rung of its own (a container, plain
/// content). A sub-part painted WITHOUT a node of its own (a disabled menu
/// item, a stepper half) multiplies this same value into its alpha — never a
/// literal.
pub fn disabled_opacity(theme: &Theme) -> f32 {
    let opacity = theme.disabled_opacity;
    if opacity.is_finite() {
        opacity.clamp(0.0, 1.0)
    } else {
        theme.derived_disabled_opacity()
    }
}

/// The stock `disabled` rung: nothing but THE disabled dim — one field per
/// rung, so a caller's `.disabled_style(Style::default().with_opacity(..))` replaces
/// exactly it.
pub fn disabled_slot(theme: &Theme) -> Style {
    Style {
        opacity: Some(disabled_opacity(theme)),
        ..Style::default()
    }
}

// ─── Ground-aware secondary ink / rule (card `w3-03`) ───────────────────────
//
// What sits ON a ground — a secondary ink ([`muted_ink`]) or a structural line
// ([`rule_on`]) — reads THAT ground's own ink ([`GroundRole::ink`]), never the
// inherited text ink re-alpha'd by hand: on the page and on surfaces the
// page's reading (the muted role, [`rule`]); on a brand, status or selection
// fill that fill's ink at a TOKEN strength. Both are returned UNRESOLVED,
// like [`wash`].

/// **THE secondary ink on `ground`** — a chevron, a shortcut hint, an idle tab
/// label: the ink that says "this belongs here, but it is not the label". On
/// the page and on surfaces it is the `on_background_muted` ROLE (the M2 grey
/// the whole text family uses); on a brand, status or selection fill that
/// ground's ink at [`Theme::muted_opacity`] (the grey role would be illegible
/// there).
pub fn muted_ink(theme: &Theme, ground: GroundRole) -> ThemeColor {
    match ground {
        GroundRole::Background | GroundRole::Surface => {
            ThemeColor::from(ColorRole::OnBackgroundMuted)
        }
        _ => {
            let opacity = if theme.muted_opacity.is_finite() {
                theme.muted_opacity.clamp(0.0, 1.0)
            } else {
                STOCK_MUTED_OPACITY
            };
            ThemeColor::RoleAlpha(ground.ink(), (opacity * 255.0).round() as u8)
        }
    }
}

/// **THE rule ink on `ground`** — a structural line drawn on it (the loading
/// spinner's track inside a Primary button): the ground's ink at `theme`'s
/// rule token (`Theme::lines.rule`). On `Background` / `Surface` it is [`rule`].
pub fn rule_on(theme: &Theme, ground: GroundRole) -> ThemeColor {
    ThemeColor::RoleAlpha(ground.ink(), theme.lines.rule)
}

/// **An accent ROLE read as TEXT on `ground`** — a syntax
/// token, a link: the role's hue, stepped toward the ground's own ink
/// ([`GroundRole::ink`]) until it clears [`ACCENT_INK_TARGET`] against the
/// ground. Accent roles are FILLS — `primary`, `warning`, `info` as text on a
/// light surface do not clear 4.5:1 as they are — so a token ink is derived
/// from its role by the bar, never picked: a theme swap, a `with_theme` scope
/// and increase contrast move it with the roles. A role that already clears
/// is returned byte for byte. Resolved, like the grounds it is measured on.
pub fn accent_ink(theme: &Theme, role: ColorRole, ground: GroundRole) -> Color {
    crate::contrast::seek_contrast(
        role.resolve(theme),
        ground.ink().resolve(theme),
        &[ground.resolve(theme)],
        ACCENT_INK_TARGET,
    )
}

/// **THE link ink** (launch lane C) — the one colour every link paints its
/// text in: a `Text` link run and a `ButtonVariant::Link` label. It is the
/// `primary` role read as text on the page ([`accent_ink`]), so a theme swap,
/// a `with_theme` scope and increase contrast move it with the role, and it
/// clears the text-contrast bar the accent fill alone may not. There is no
/// visited ink (veto 7).
pub fn link_ink(theme: &Theme) -> Color {
    accent_ink(theme, ColorRole::Primary, GroundRole::Background)
}

// ─── Selection (card `w3-03`) ───────────────────────────────────────────────

/// **The ground a SELECTED item sits on** — the ONE decision every collection
/// row and menu / popup highlight reads.
///
/// While the item's collection holds keyboard focus (or the highlight is the
/// live keyboard / pointer target of an open menu) it is the `selection`
/// ground — the accent row, inked `on_selection`. Otherwise the row stays on
/// the PAGE ground, tinted by the quiet [`Theme::derived_selection_inactive`]
/// and inked `on_background`: an unfocused list keeps its selection visible
/// without competing with the focused one (the macOS rule). A hover wash on a
/// selected row lands on this ground ([`wash`] with it).
pub fn selection_ground(focused: bool) -> GroundRole {
    if focused {
        GroundRole::Selection
    } else {
        GroundRole::Background
    }
}

/// The stock look of a selected row — the [`selection_ground`]'s fill and its
/// ink — the `selected` rung of [`collection_slots`]: focused,
/// the `selection` / `on_selection` pair; unfocused, the translucent
/// [`Theme::derived_selection_inactive`] under the `on_background` ink.
pub fn selected_row(theme: &Theme, focused: bool) -> Style {
    let (fill, ink): (ThemeColor, ThemeColor) = if focused {
        (theme.selection.into(), theme.on_selection.into())
    } else {
        (
            theme.derived_selection_inactive(),
            ColorRole::OnBackground.into(),
        )
    };
    Style {
        background: Some(fill.into()),
        color: Some(ink),
        ..Style::default()
    }
}

/// The token-driven default [`StyleSlots`] pack for `SelectableRow`: no
/// resting fill, the page's row hover
/// wash ([`row_hover_slot`]) while the pointer is inside the row
/// (hover-within), the [`selected_row`] look for its
/// ON state, the stock ring for its own keyboard focus (a row is a Tab
/// stop unless its content is one) and the one disabled dim. Its selection is
/// the quiet one (a row's own focus is not a list's); its content owns the
/// press. A declared Active slot reads the runtime ancestor fact; this stock
/// pack adds no press wash. A hover on a selected row washes the
/// [`selection_ground`] of that quiet selection — the page.
pub fn selectable_row_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: None,
        hover: Some(row_hover_slot(theme, selection_ground(false))),
        focus: Some(focus_slot(theme)),
        selected: Some(selected_row(theme, false)),
        disabled: Some(disabled_slot(theme)),
        ..StyleSlots::default()
    }
}

/// The token-driven default [`StyleSlots`] pack of a ROW HOST — `ListView`,
/// `TableView`, `Tree`, `ColumnView`,
/// for the host node's own focus bit `focused`.
///
/// The base slot is the collection's BOX, which paints no fill of its own
/// (the host's ground shows through) and lets the cascaded text ink through;
/// the hover rung washes the ONE row under the pointer at the fainter row
/// step ([`row_hover_slot`] — the owner's pick "R1 lighter"; the press rung
/// is the stock pressed layer), OVER its selection when it has one, taking
/// the ink of the `ground` the row sits on — the page
/// ([`GroundRole::Background`]) for an unselected row, the
/// [`selection_ground`] for a selected one (the `chip_slots` rule: a layer's
/// ink is its ground's); `selected` is
/// [`selected_row`] for `focused` (THE selection decision);
/// `focus` rings the box; `disabled` is the one dim.
pub fn collection_slots(theme: &Theme, focused: bool, ground: GroundRole) -> StyleSlots {
    StyleSlots {
        base: None,
        hover: Some(row_hover_slot(theme, ground)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, ground, WashState::Pressed)),
        selected: Some(selected_row(theme, focused)),
        disabled: Some(disabled_slot(theme)),
    }
}

// Heat 3 / U5-11 B — The row hover now derives from the theme's hover wash
// ([`row_hover_alpha`]).

/// **The row hover alpha** of `theme`: half the theme's
/// hover wash (`theme.wash.hover`) — the owner's "R1 lighter" pick, a row's
/// own fainter step (stock 24 → 12) — guarded at run time below the quiet
/// selection's alpha, so hover < quiet selection < focused selection holds on
/// any theme (a heavy hover token clamps; a low-feedback theme washes rows
/// fainter and keeps its selection: the selection does not follow the hover
/// token).
pub fn row_hover_alpha(theme: &Theme) -> u8 {
    (theme.wash.hover / 2).min(SELECTION_INACTIVE_ALPHA - 1)
}

/// **THE row hover rung** of every row host ([`collection_slots`],
/// [`selectable_row_slots`]): the wash of the `ground` the row sits on — its
/// ink, the [`wash`] rule — at [`row_hover_alpha`]. Over a selected row the
/// ground is its [`selection_ground`], so a hovered selected row keeps the
/// additive tint (the selection plus this layer).
pub fn row_hover_slot(theme: &Theme, ground: GroundRole) -> Style {
    Style {
        wash: Some(ThemeColor::RoleAlpha(ground.ink(), row_hover_alpha(theme))),
        ..Style::default()
    }
}

/// **The stock progress indicator**: the primary hue moved by the
/// smallest contrast-seeking step toward the pole opposite its grounds.
/// Background, surface and secondary are the focus ring's ground set; the
/// supplied theme already carries adapted grounds under increase-contrast.
/// The primary token itself is unchanged. Explicit progress parts keep the
/// caller's declared paint instead of passing through this default.
pub fn indicator(theme: &Theme) -> Color {
    crate::contrast::seek_contrast(
        theme.primary,
        theme.background.pole(),
        &[theme.background, theme.surface, theme.secondary],
        GRAPHIC_CONTRAST,
    )
}

/// **The stock track beneath an indicator**: its own hue at the
/// strongest alpha up to [`PROGRESS_TRACK_FRACTION`] of its alpha that keeps
/// the indicator at 3:1 over background, surface and secondary. The supplied
/// theme already carries accessibility-adapted grounds when enabled.
/// If no alpha satisfies all grounds, return transparent: the indicator's
/// ground contrast is unsatisfiable and a track cannot repair that ink.
pub fn track(indicator: Color, theme: &Theme) -> Color {
    let ceiling = (f32::from(indicator.a()) * PROGRESS_TRACK_FRACTION)
        .round()
        .clamp(0.0, 255.0) as u8;
    let grounds = [theme.background, theme.surface, theme.secondary];
    let alpha = (0..=ceiling)
        .rev()
        .find(|&alpha| {
            let tint = indicator.with_alpha(alpha);
            grounds.iter().all(|&ground| {
                let under = tint.over(ground);
                indicator.over(under).contrast_against(under) >= GRAPHIC_CONTRAST
            })
        })
        .unwrap_or(0);
    indicator.with_alpha(alpha)
}

/// **The stock fill of a calendar's TODAY cell** — `primary` at
/// [`CALENDAR_TODAY_FILL_ALPHA`], DECLARED on the today part (it was the role
/// re-alpha'd at paint). Returned UNRESOLVED, like [`wash`].
pub fn calendar_today_fill() -> ThemeColor {
    ThemeColor::RoleAlpha(ColorRole::Primary, CALENDAR_TODAY_FILL_ALPHA)
}

/// Stock selected calendar cell fill, resolved by its declared part.
/// Returned as an unresolved [`ThemeColor`] role, so it follows the
/// painting theme's `primary` colour.
pub fn calendar_selected_fill() -> ThemeColor {
    ThemeColor::Role(ColorRole::Primary)
}
/// Stock selected calendar number ink, paired with the cell fill.
/// Returned as an unresolved [`ThemeColor`] role (`on_primary`), so it
/// stays legible on [`calendar_selected_fill`].
pub fn calendar_selected_ink() -> ThemeColor {
    ThemeColor::Role(ColorRole::OnPrimary)
}

/// **The stock fill of a chip's dismiss disc** on the chip's `ground` — the
/// ground's own ink at [`CHIP_DISMISS_FILL_ALPHA`], DECLARED on the dismiss
/// part (it was the label ink re-alpha'd at paint). Returned UNRESOLVED.
pub fn chip_dismiss_fill(ground: GroundRole) -> ThemeColor {
    ThemeColor::RoleAlpha(ground.ink(), CHIP_DISMISS_FILL_ALPHA)
}

/// **The stock fill of a banner's action pill** on its severity `ground` — the
/// ground's OWN ink at [`BANNER_ACTION_FILL_ALPHA`], a declared role (it was
/// the label ink re-alpha'd by hand). Returned UNRESOLVED, like [`wash`].
pub fn banner_action_fill(ground: GroundRole) -> ThemeColor {
    ThemeColor::RoleAlpha(ground.ink(), BANNER_ACTION_FILL_ALPHA)
}

/// **The text-selection highlight** — the `selection` role at
/// [`TEXT_SELECTION_ALPHA`], painted UNDER the glyphs, which keep their own
/// ink (macOS text selection). Every editor, selectable `Text`, CodeArea,
/// RichDocArea and the CommandPalette's matched glyphs read it.
pub fn text_selection(theme: &Theme) -> Color {
    ThemeColor::RoleAlpha(ColorRole::Selection, TEXT_SELECTION_ALPHA).resolve(theme)
}

/// **The token-driven default [`StyleSlots`] pack for a SheetView CELL** —
/// the pack SheetView resolves its cells through
/// (`ItemSurfaces::resolve`, the collection family's item door): a selected
/// cell's surface is the `selection` role at [`CELL_SELECTION_ALPHA`] over
/// the cell substrate (the active cell's outline is the role opaque, painted
/// apart), plus THE disabled dim like every stock pack. Cells carry no pointer
/// state of their own, so the pointer and focus rungs are empty.
pub fn sheet_cell_slots(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: None,
        hover: None,
        focus: None,
        active: None,
        selected: Some(Style {
            background: Some(
                ThemeColor::RoleAlpha(ColorRole::Selection, CELL_SELECTION_ALPHA).into(),
            ),
            ..Style::default()
        }),
        // THE disabled dim (card `w3-03`), like every stock pack.
        disabled: Some(disabled_slot(theme)),
    }
}

/// **A raised surface on the neutral track** — the selected
/// segment's pill, the active tab: "the current one of N", NOT a selection, so
/// not the selection role.
///
/// It is the `surface` role when that is already lighter than the
/// `secondary` track (light: `#FFFFFF`), else `surface` lifted toward
/// `on_background` by [`RAISED_SURFACE_LIFT`] (dark: `#2C2C2E` → `#636365`,
/// exactly the retired indicator pair). No mode bit is read.
pub fn raised_surface(theme: &Theme) -> Color {
    let (surface, track) = (theme.surface, theme.secondary);
    if (surface).luminance() > (track).luminance() {
        return surface;
    }
    surface
        .mix(theme.on_background, RAISED_SURFACE_LIFT)
        .with_alpha(surface.a())
}

/// The RESOLVED wash colour, for a pack that needs to bake a pointer look into
/// a static fill — the "pushed in" identity a latched control wears at rest.
fn wash_color(theme: &Theme, ground: GroundRole, state: WashState) -> Color {
    wash(theme, ground, state).resolve(theme)
}

/// **The ink for a label on a fill the widget did not choose** — a `Styled`
/// `.background` on a Badge or a Chip. `preferred` (the widget's own paired
/// role ink, e.g. a severity's `on_*`) when it clears `target` against every
/// color the fill paints; otherwise whichever ROLE pole — `on_background` or
/// `background` — contrasts that fill most. A gradient is measured at each of
/// its stops, a translucent color composited on `theme.background` first; an
/// image fill cannot be measured, so it keeps `preferred`. Never a literal.
pub fn ink_on(theme: &Theme, fill: &Paint, preferred: Color, target: f64) -> Color {
    let page = theme.background;
    let Some(colors) = fill.colors() else {
        return preferred;
    };
    let grounds: Vec<Color> = colors.into_iter().map(|c| c.over(page)).collect();
    let worst = |ink: Color| {
        grounds
            .iter()
            .map(|g| (ink).contrast_against(*g))
            .fold(f64::INFINITY, f64::min)
    };
    if grounds.is_empty() || worst(preferred) >= target {
        return preferred;
    }
    if worst(theme.on_background) >= worst(theme.background) {
        theme.on_background
    } else {
        theme.background
    }
}

/// **THE scroll thumb color** — every scroll thumb: the `ScrollArea`'s and the
/// popup lists' (`Dropdown`, `Combobox`, `CommandPalette`).
/// `theme.on_background` at [`SCROLL_THUMB_ALPHA`] — a ROLE, never the
/// inherited text ink. A hover / drag state derives from it by MULTIPLYING its
/// alpha, never by replacing it.
pub fn scroll_thumb(theme: &Theme) -> Color {
    theme.on_background.with_alpha(SCROLL_THUMB_ALPHA)
}

/// **THE scroll track color** — the strip a [`scroll_thumb`] slides in:
/// `theme.on_background` at [`SCROLL_TRACK_ALPHA`]. One fn beside the thumb's
/// so the pair (whose contrast is measured together) cannot drift apart.
pub fn scroll_track(theme: &Theme) -> Color {
    theme.on_background.with_alpha(SCROLL_TRACK_ALPHA)
}

/// The token-driven default menu-separator [`Style`] — the [`rule`] ink.
pub fn menu_separator(theme: &Theme) -> Style {
    Style {
        background: Some(rule(theme).into()),
        ..Style::default()
    }
}

/// **The tooltip bubble fill** — `theme.on_background` at [`TOOLTIP_FILL_ALPHA`].
/// A tooltip reads as the OPPOSITE shade of the app backdrop (a dark bubble on a
/// light app, a light bubble on a dark one), so it never blends into the
/// surface it floats over. A ROLE, never the inherited ink: an overlay inherits
/// its owner's cascade, and an owner's `color` must not recolor the bubble.
pub fn tooltip_fill(theme: &Theme) -> Color {
    theme.on_background.with_alpha(TOOLTIP_FILL_ALPHA)
}

/// **The tooltip text ink** — `theme.background`, the inverse surface of the
/// [`tooltip_fill`] bubble. The pair is contrast-safe by the role contract
/// (`on_background` is the ink drawn ON `background`), for every theme.
pub fn tooltip_ink(theme: &Theme) -> Color {
    theme.background
}

/// Resolve the menu panel palette from `theme`.
/// The [`Style`] (surface fill, hairline [`Border`] and corner radius) a
/// menu, context menu or popup list paints behind its rows.
pub fn menu_panel(theme: &Theme) -> Style {
    Style {
        border: Some(Border {
            color: rule(theme).into(),
            width: MENU_PANEL_BORDER_WIDTH,
            style: BorderStyle::Solid,
        }),
        corner_radius: Some(theme.radius.lg.into()),
        shadow: Some(theme.elevation.menu.into()),
        ..Style::default()
    }
}

// ─── Widget-specific neutral chrome (CARD B2) ───────────────────────────────
//
// `neutral_fill` reads the `secondary` role (theme-roles).
// The OTHER colors below have NO semantic `Theme` role (`Theme` carries the
// surface / role system + ramps + mode bit ONLY — the "semantic roles only"
// doctrine), yet they are genuinely mode-SELECTED: each is one of a `palette` `_LIGHT`/`_DARK`
// pair that the retired sub-themes / inline paint bodies picked with an
// `is_dark` branch. B2 collapses the WIDGET-side branch to a single call here,
// so the mode discrimination lives in ONE place — this token layer, beside the
// two token SETS it mirrors — and never inline in a paint body. Every value is
// byte-identical to the pre-B2 constant the widget selected (the value-parity
// witnesses pin both modes). A widget-color field on `Theme` would have been a
// grab-bag against the roles-only doctrine; a token-derived default here is the
// B1-blessed home for a widget's stock look.

/// THE neutral control fill — the `secondary` role: the resting surface of
/// every neutral control (Secondary button, chip, segmented-control track,
/// sidebar, slider / dial track, number-field stepper cluster). Design pass B9
/// collapsed four near-identical greys onto this ONE fill so the neutral
/// family reads as one material; theme-roles made it the role, so a brand's
/// `secondary` recolours the whole family.
pub fn neutral_fill(theme: &Theme) -> Color {
    theme.secondary
}

/// THE quiet resting fill — a resting fill whose ONLY
/// separation from the page is the fill itself (the Breadcrumb segment chip):
/// [`Theme::derived_quiet_fill`], the neutral fill lifted to
/// [`crate::contrast::QUIET_FILL_TARGET`]. A neutral CONTROL keeps
/// [`neutral_fill`]: its border, ink and shape separate it.
pub fn quiet_fill(theme: &Theme) -> Color {
    theme.derived_quiet_fill()
}

// ─── Focus ring ────────────────────────────────────────────────────────────

/// **THE focus ring** — the [`Outline`] every stock `focus` slot carries and
/// every not-yet-`Styleable` widget paints for keyboard focus.
///
/// Geometry comes from the [`crate::FocusRing`] tokens (`theme.focus_ring`).
/// The color is the brand [`Theme::primary`], OPAQUE, moved by the smallest
/// blend step toward the [`Theme::on_background`] pole that reaches
/// [`FOCUS_RING_MIN_CONTRAST`] against [`Theme::background`], [`Theme::surface`]
/// AND [`Theme::secondary`] — a ring inside a panel or dialog must stay visible,
/// and so must a ring around (and touching) a neutral-filled control.
/// `secondary` is in the set because the unblended dark-theme primary measures 2.61:1 on it
/// (graphite 2.42), and under increase-contrast 1.79:1 against the adapted
/// grounds — this derivation runs on whichever theme it is given, so the
/// adapted ring is derived against the adapted grounds. A no-op wherever
/// `primary` already clears all three (stock light); a minimal lighten in dark.
/// Total on any input: a ring that no blend reaches the bar with is the
/// `on_background` pole itself.
pub fn focus_outline(theme: &Theme) -> Outline {
    let primary = Color::rgba(
        theme.primary.r(),
        theme.primary.g(),
        theme.primary.b(),
        0xFF,
    );
    let toward = crate::accessibility_adapt::forced_backdrop(theme.on_background);
    let color = crate::contrast::seek_contrast(
        primary,
        toward,
        &[theme.background, theme.surface, theme.secondary],
        FOCUS_RING_MIN_CONTRAST,
    );
    Outline::new(theme.focus_ring.width, theme.focus_ring.offset, color)
}

/// A `focus` state slot carrying the stock ring ([`focus_outline`]) and
/// nothing else — the focus step of every stock control pack.
pub fn focus_slot(theme: &Theme) -> Style {
    Style {
        outline: Some(focus_outline(theme)),
        ..Style::default()
    }
}

/// The `Toolbar` overflow indicator's RESTING fill — the subtle pill behind
/// the "…" affordance, which reads as a hovered toolbar button at rest. So it
/// is exactly that: the toolbar's own HOVER layer, the [`wash`] on the
/// toolbar's `background` ground.
///
/// Reading the same token keeps the pill and the hover it imitates one look.
pub fn toolbar_overflow_wash(theme: &Theme) -> Color {
    wash_color(theme, GroundRole::Background, WashState::Hover)
}

/// The mode's SURFACE extreme pole — pure white on light, pure black on dark
/// (the `.0` of `poles`; the INVERSE of the `on_background` ink pole): the
/// opaque legibility floor an occluding overlay falls back to
/// (`surface_fallback`, the menu bar).
pub fn surface_pole(theme: &Theme) -> Color {
    poles(theme.is_dark).0
}

// ─── Spacing packs (card padding-defaults) ──────────────────────────────────
//
// Every stock inset and gap a control lays out, as a pure function of the
// SPACING ramp. A widget reads the ramp from its cascade
// (`ComputedStyle::spacing` — layout, measurement and geometry preparation see
// only the cascade) and hands the pack's value to the resolver it already
// uses as the DEFAULT, so every override path (`Styled::padding`, a part's
// `.padding(..)`, a `Styleable` base slot's `padding`) still wins. An inset
// that is exactly half or twice a step is spelled only through
// `SpacingScale::half` / `double`.

/// The size step of a sized control — `Button::size`, `Chip::size` and
/// `SegmentedControl::size` all take it. One vocabulary: a `Small` button and
/// a `Small` segmented control are the same step, each control mapping it to
/// its own padding, height and type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ControlSize {
    /// Compact.
    Small,
    /// Standard padding and type scale.
    #[default]
    Medium,
    /// Roomy.
    Large,
}
impl ControlSize {
    /// Multiplier applied to the resolved label face.
    pub fn font_scale(self) -> f32 {
        self.select(0.875, 1.0, 1.125)
    }

    /// The value a control gives this step: `small`, `medium` or `large`.
    /// The one place the steps are matched, so a control maps the step to its
    /// own metric (a height, a type step, a padding) without matching it.
    pub fn select<T>(self, small: T, medium: T, large: T) -> T {
        match self {
            Self::Small => small,
            Self::Medium => medium,
            Self::Large => large,
        }
    }
}
/// A button's stock padding for one size. The size picks a horizontal ramp
/// step (Small `md`, Medium `lg`, Large `xl`); the vertical padding is half of
/// it.
pub fn button_padding(spacing: &SpacingScale, size: ControlSize) -> Insets {
    let horizontal = match size {
        ControlSize::Small => spacing.md,
        ControlSize::Medium => spacing.lg,
        ControlSize::Large => spacing.xl,
    };
    Insets::symmetric(SpacingScale::half(horizontal), horizontal)
}

/// The gap between a control's leading glyph (icon, avatar) and its label —
/// shared by Button, ToggleButton, Chip, SegmentedControl and MenuButton — and
/// between a button's label and its shortcut hint.
pub fn icon_label_gap(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// A chip's stock padding around its content row.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn chip_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(0.0, spacing.lg)
}

/// A segmented control's stock padding inside one segment.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn segment_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(spacing.sm, spacing.lg)
}

/// A closed picker trigger's / input's stock padding (Dropdown, MenuButton,
/// DatePicker, Combobox input).
pub fn trigger_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(0.0, spacing.md)
}

/// A popup list panel's stock padding around its rows (the Combobox and
/// Dropdown lists, the Breadcrumb overflow list).
pub fn popup_list_padding(spacing: &SpacingScale) -> Insets {
    Insets::uniform(spacing.sm)
}

/// A breadcrumb segment's stock padding around its label.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn breadcrumb_segment_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(0.0, spacing.md)
}

/// The stock gap on each side of a breadcrumb separator.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn breadcrumb_segment_gap(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// A disclosure header's stock inset — from the header edge to the chevron,
/// and from the chevron to the label.
pub fn disclosure_header_inset(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// The minimum inset of a time picker's segment label inside its segment.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn time_segment_inset(spacing: &SpacingScale) -> f32 {
    spacing.xs
}

/// The gap between a time picker's digit/day-period segments.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn time_segment_gap(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// **The stock fill of a time picker's ACTIVE field** — the
/// mark behind the field the keyboard types into while the picker has the
/// focus: the `primary` role, solid, declared on the `active_field` part.
/// Returned UNRESOLVED, like [`wash`].
pub fn time_picker_active_field_fill() -> ThemeColor {
    ThemeColor::Role(ColorRole::Primary)
}

/// **The stock ink of a time picker's active field** —
/// `on_primary`, legible on [`time_picker_active_field_fill`] by the role
/// contract. Returned UNRESOLVED.
pub fn time_picker_active_field_ink() -> ThemeColor {
    ThemeColor::Role(ColorRole::OnPrimary)
}

/// The stock padding of a time picker's active-field mark around its text.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn time_picker_active_field_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(spacing.xs, spacing.xs)
}

/// A tooltip bubble's stock padding around its text.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn tooltip_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(spacing.sm, spacing.md)
}

/// The stock gap between a tooltip's anchor and its bubble.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn tooltip_anchor_gap(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// The stock gap between a colour picker's saturation/value field and its
/// strips (and between the strips).
pub fn color_picker_gap(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// A single-line text field's stock padding around its text (TextField,
/// RichTextField, RichTextArea): the `sm` step vertically, half the `lg` step
/// horizontally.
pub fn field_padding(spacing: &SpacingScale) -> Insets {
    Insets {
        top: spacing.sm,
        right: SpacingScale::half(spacing.lg),
        bottom: spacing.sm,
        left: SpacingScale::half(spacing.lg),
    }
}

/// A multi-line text area's stock padding around its text.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn text_area_padding(spacing: &SpacingScale) -> Insets {
    Insets::uniform(spacing.md)
}

/// A code area's stock horizontal padding between its gutter / text and their
/// content.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn code_area_padding_x(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// A sheet cell's stock horizontal padding around its text.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn sheet_cell_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(0.0, spacing.sm)
}

/// A dialog's stock uniform content padding (Dialog, ModalDialog,
/// AboutDialog).
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn dialog_padding(spacing: &SpacingScale) -> f32 {
    spacing.xl
}

/// A group box's stock uniform content padding.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn group_box_padding(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// A group box's stock horizontal inset of its title from the frame edge.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn group_box_title_inset(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// A form dialog's stock inset between its dialog surface and the form wrapper.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn form_dialog_inset(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// **The form-field band:** the preferred width of a form's fields,
/// [`FORM_FIELD_BAND_EM`] × the theme's body size — derived, so it follows the
/// type ramp. Not a minimum: a single-line entry's usable floor is its own
/// fact (`TextField`'s intrinsic, 120 px). A `FormDialog`'s fitted content is
/// at least this wide, so its fields fill the band and the dialog follows.
/// Takes the ramp (`ComputedStyle::type_scale`, the theme's `type_scale`):
/// layout sees the cascade, never the `Theme` — the [`form_dialog_inset`]
/// idiom.
pub fn form_field_band_width(type_scale: &TypeScale) -> f32 {
    FORM_FIELD_BAND_EM * type_scale.body
}

/// The stock gap between a wizard's footer buttons.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn wizard_footer_gap(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// The stock gap between a date-time picker's date half and time half.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn date_time_picker_gap(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// The documented minimum WIDTH of an inline file picker:
/// sixteen ems of the covering font, so a row shows a short file name beside
/// its indent and disclosure glyph. The picker FILLS the width it is handed;
/// this is the floor a hugging parent cannot squeeze it under (its tree has
/// no max-content width of its own to bring). Em-based, so it grows with the
/// text size.
pub fn inline_file_picker_min_width(font_size: f32) -> f32 {
    16.0 * font_size
}

/// A menu bar's stock leading inset before its first top-level label.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn menu_bar_leading_inset(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// A menu row's stock horizontal padding: before the check gutter on the
/// leading edge, and after the accelerator column on the trailing edge.
pub fn menu_row_padding_x(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// A menu separator rule's stock inset from each row edge.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn menu_separator_inset(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// A menu panel's stock vertical padding above its first row and below its
/// last.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn menu_panel_padding_y(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// A command palette body's stock padding.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn palette_padding(spacing: &SpacingScale) -> Insets {
    Insets::symmetric(spacing.md, spacing.lg)
}

/// The stock gap between a command palette's search input and its results.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn palette_section_gap(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// The stock margin between a command palette and the window's side edges
/// (the FindBar's — both are command overlays at the
/// window's top). The palette's width keeps it through the widgets crate's
/// one rule for window-anchored overlays (`overlay_width_in`).
pub fn palette_margin(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// A notification banner's stock content inset from its band edges.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn banner_padding(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// The stock gap between a notification banner's inline action and its
/// dismiss affordance.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn banner_affordance_gap(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// The stock margin between a resting toast and the window edges it is
/// anchored to.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn toast_margin(spacing: &SpacingScale) -> f32 {
    spacing.xl
}

/// The stock vertical gap between stacked toasts.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn toast_spacing(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// The stock gutter between a toast's severity strip and its leading glyph.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn toast_glyph_gutter(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// The stock padding box of a labeled control (Checkbox, Switch) in
/// left-to-right order: the `sm` step on the leading, top and bottom edges,
/// half the `lg` step on the trailing edge.
pub fn labeled_control_padding(spacing: &SpacingScale) -> Insets {
    Insets {
        top: spacing.sm,
        right: SpacingScale::half(spacing.lg),
        bottom: spacing.sm,
        left: spacing.sm,
    }
}

/// A badge pill's stock horizontal padding around its text.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn badge_padding_x(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// The stock gap between a dialog's title header and its content.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn dialog_title_gap(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// A notification banner's inline-action button padding, each side of its
/// label.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn banner_action_padding_x(spacing: &SpacingScale) -> f32 {
    spacing.lg
}

/// A radio option's stock padding around its dot + label.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn radio_option_padding(spacing: &SpacingScale) -> f32 {
    spacing.sm
}

/// The stock gap between a radio group's options.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn radio_option_gap(spacing: &SpacingScale) -> f32 {
    spacing.md
}

/// A tab header's stock horizontal padding around its label.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn tab_padding_x(spacing: &SpacingScale) -> f32 {
    spacing.xl
}

/// The stock gap between a tab's label and its close affordance.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn tab_close_gap(spacing: &SpacingScale) -> f32 {
    SpacingScale::half(spacing.lg)
}

/// The stock gap between a toolbar's items.
/// Computed from the theme's [`SpacingScale`], so a theme built with
/// [`ThemeSpec::with_spacing`](crate::ThemeSpec::with_spacing) moves it too.
pub fn toolbar_gap(spacing: &SpacingScale) -> f32 {
    spacing.md
}

// Family 2's primary surface is the value handle, on the Primary ground.
fn range_defaults(theme: &Theme) -> StyleSlots {
    StyleSlots {
        base: Some(Style {
            background: Some(theme.primary.into()),
            ..Style::default()
        }),
        hover: Some(wash_slot(theme, GroundRole::Primary, WashState::Hover)),
        focus: Some(focus_slot(theme)),
        active: Some(wash_slot(theme, GroundRole::Primary, WashState::Pressed)),
        selected: None,
        disabled: Some(disabled_slot(theme)),
    }
}
/// Slider thumb defaults: the Primary fill, a page-surface separation border,
/// pointer washes and shared focus outline. The stock 16px thumb used a 14%
/// separation ring; its 2.24px width is now an overridable border declaration.
///
/// # Panics
///
/// Only on a broken internal invariant: the range pack it extends without a base slot.
pub fn slider_slots(theme: &Theme) -> StyleSlots {
    let mut slots = range_defaults(theme);
    slots.base.as_mut().expect("range base").border = Some(crate::Border {
        color: theme.surface.into(),
        width: 2.24,
        style: crate::BorderStyle::Solid,
    });
    slots
}
/// Paired range-thumb defaults on the Primary ground. Transient slots apply to
/// the participating handle; there is no persistent selected state for a range.
pub fn range_slider_slots(theme: &Theme) -> StyleSlots {
    range_defaults(theme)
}
/// Dial value-indicator defaults on the Primary ground, using the same pointer
/// wash and focus policy as the linear ranges. The rotary track remains a part.
pub fn dial_slots(theme: &Theme) -> StyleSlots {
    range_defaults(theme)
}

/// **A motion ROLE**: what a transition does, which picks its
/// step on the [`crate::MotionScale`]. A widget names its role; it never holds
/// a duration or an easing of its own. (A dwell — a wait before something
/// happens: a tooltip's delay, a scrollbar's autohide — is not motion and has
/// no role; the submenu dwells are [`crate::DwellScale`].)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MotionRole {
    /// Hover / press / selection feedback — the radio's pop, the segmented
    /// indicator's slide (`quick`).
    Feedback,
    /// Something opens or closes in place — a disclosure's body, a sidebar's
    /// rail, a reordered row settling (`standard`).
    ExpandCollapse,
    /// Something arrives from an edge — a toast, a banner (`emphasized`).
    SlideIn,
    /// One subtree fades into another (`slow`, `Linear`).
    CrossFade,
    /// An invalid input shakes (`slow`, `Linear` — a waveform, not a curve).
    ErrorShake,
}

/// **What a line box holds**, which picks its line height
/// when the cascade declares none. A widget names its role; it never holds a
/// line-height factor of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineBoxRole {
    /// Any UI text — a label, a single-line field, a field's placeholder: R15's
    /// normalised box (the text engine's `NORMALISED_LINE_HEIGHT`, 1.2 em).
    Text,
    /// A multi-line prose editor (TextArea, RichTextArea): its lines DECLARE
    /// 1.4 em, the editors' reading spacing (the coordinator's ruling Q2 (b),
    /// 2026-10-03 — the status quo kept; reversible here, in this one place).
    ProseEditor,
    /// A code editor's line grid (CodeArea): 1.5 em, declared the same way.
    CodeEditor,
}

/// **THE line-height rule**: the multiplier a paragraph in
/// `role` is shaped at under `cascade`, `None` for R15's normalised box. A line
/// height the cascade carries — declared here or inherited from an ancestor
/// that declared it (a value other than the root default) — wins when it is
/// finite and positive; else the role's own: an editor role DECLARES its
/// spacing (read like a declared line height, so the paragraph is shaped at it
/// and the box and the ink agree), any other text takes R15's box.
pub fn line_height(cascade: &crate::ComputedStyle, role: LineBoxRole) -> Option<f32> {
    let carried = cascade.line_height_declared
        || cascade.line_height != crate::ComputedStyle::root_default().line_height;
    if carried && cascade.line_height.is_finite() && cascade.line_height > 0.0 {
        return Some(cascade.line_height);
    }
    match role {
        LineBoxRole::Text => None,
        LineBoxRole::ProseEditor => Some(1.4),
        LineBoxRole::CodeEditor => Some(1.5),
    }
}

/// **THE row rule**: a row's height for its resolved row type
/// under `density` — `round(row_type × density.row)` logical px (the owner's
/// ruling, 2026-10-02: regular 1.8, so Small 13 → 23 and Body 14 → 25). Every
/// stock row host calls it with its RESOLVED row type — the cascade and the
/// row's part (`openapp_widgets::typography::row_pitch` composes the two) —
/// and the cascade's [`crate::ComputedStyle::density`]. An app's explicit
/// row height wins over it; the density sets the default.
pub fn row_pitch(row_type: f32, density: &crate::Density) -> f32 {
    (row_type * density.row).round()
}

/// **THE motion reader**: a role's `(duration, easing)` on
/// `motion` (the cascade's [`crate::ComputedStyle::motion`], the theme scope's
/// scale). Reduce motion arrives as [`crate::MotionScale::instant`], so every
/// role reads `0` and its transition ends in the frame it starts.
pub fn motion(
    motion: &crate::MotionScale,
    role: MotionRole,
) -> (std::time::Duration, crate::MotionEasing) {
    match role {
        MotionRole::Feedback => (motion.quick, motion.easing),
        MotionRole::ExpandCollapse => (motion.standard, motion.easing),
        MotionRole::SlideIn => (motion.emphasized, motion.easing),
        MotionRole::CrossFade => (motion.slow, crate::MotionEasing::Linear),
        MotionRole::ErrorShake => (motion.slow, crate::MotionEasing::Linear),
    }
}

#[cfg(test)]
mod button_variant_tests {
    use super::*;

    /// Every variant, by exhaustive match: a NEW variant is a compile error
    /// here. `ButtonVariantKind` is `#[non_exhaustive]`, so the widgets
    /// integration test `conf_5/conf_style_interaction_inks.rs` reads each
    /// variant's ground through [`button_ground`] instead of matching; this is
    /// where the variant set is matched whole.
    fn every_variant() -> [ButtonVariantKind; 5] {
        let roster = [
            ButtonVariantKind::Primary,
            ButtonVariantKind::Secondary,
            ButtonVariantKind::Destructive,
            ButtonVariantKind::Toolbar,
            ButtonVariantKind::Link,
        ];
        for variant in roster {
            match variant {
                ButtonVariantKind::Primary
                | ButtonVariantKind::Secondary
                | ButtonVariantKind::Destructive
                | ButtonVariantKind::Toolbar
                | ButtonVariantKind::Link => {}
            }
        }
        roster
    }

    /// The ground a variant reports is the one its pack inks for: the base
    /// text colour of [`button_slots`] is the ink of [`button_ground`]; the
    /// Link pack (launch lane C) inks its page ground with [`link_ink`], the
    /// accent readable on that ground.
    #[test]
    fn button_ground_is_the_ground_its_pack_inks_for() {
        for theme in [Theme::light(), Theme::dark()] {
            for variant in every_variant() {
                let ground = button_ground(variant);
                let ink = button_slots(&theme, variant)
                    .base
                    .and_then(|base| base.color)
                    .map(|color| color.resolve(&theme));
                let expected = if variant == ButtonVariantKind::Link {
                    link_ink(&theme)
                } else {
                    crate::ThemeColor::from(ground.ink()).resolve(&theme)
                };
                assert_eq!(
                    ink,
                    Some(expected),
                    "{variant:?}: its pack's base ink is the ink of {ground:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod unified_button_types {
    use super::*;
    #[test]
    fn shared_sizes_and_variants_keep_defaults_packs_and_traits() {
        fn traits<T: Copy + Eq + std::hash::Hash + Default + openapp_geo::MemoEq>() {}
        traits::<ButtonVariant>();
        traits::<ControlSize>();
        assert_eq!(ButtonVariant::default(), ButtonVariant::Primary);
        assert_eq!(ControlSize::default(), ControlSize::Medium);
        for theme in [Theme::light(), Theme::dark()] {
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Destructive,
                ButtonVariant::Toolbar,
                ButtonVariant::Link,
            ] {
                let alias: ButtonVariantKind = variant;
                let canonical: ButtonVariant = alias;
                let slots = button_slots(&theme, canonical);
                assert!(
                    slots.base.is_some()
                        && slots.hover.is_some()
                        && slots.focus.is_some()
                        && slots.active.is_some()
                        && slots.disabled.is_some(),
                    "{variant:?} must supply a total fallback pack"
                );
            }
            let small = button_padding(&SpacingScale::baseline(), ControlSize::Small);
            let medium = button_padding(&SpacingScale::baseline(), ControlSize::Medium);
            let large = button_padding(&SpacingScale::baseline(), ControlSize::Large);
            assert!(small.left < medium.left && medium.left < large.left);
        }
    }
}
