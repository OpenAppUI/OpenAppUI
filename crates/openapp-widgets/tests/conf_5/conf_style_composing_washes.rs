//! **A pointer state is a WASH that composes; one field per rung** (card
//! `w3-13`, composing state washes).
//!
//! Card `styleable-adoption` gave the persistent ON state its own rung and had
//! to put it ABOVE `:active`, because a state look was an OPAQUE REPLACEMENT:
//! a selected fill resolved below the press would have been hidden by it. That
//! ordering bought one bug and papered over another:
//!
//! * a caller's own `.selected_style(background)` covers the stock press wash,
//!   so a control the caller styled stops answering the pointer while it is ON
//!   (witnessed, on purpose, by `behav_46`);
//! * the stock packs dodge it by compositing the LIVE wash into the selected
//!   slot per paint (`defaults::chip_slots(theme, variant, wash)`) — maths a
//!   caller has no way to reproduce.
//!
//! This card makes a pointer state a translucent LAYER that composes over
//! whatever is beneath it, and moves the ON state below the pointer states:
//!
//! ```text
//! base < selected < hover < focus < active < disabled
//! ```
//!
//! # The rule these arms actually enforce
//!
//! Reordering alone is not enough, and the reason is the whole content of this
//! card. Once `selected` resolves BELOW the pointer states, **any field a
//! pointer slot declares ERASES the same field of the `selected` slot** — the
//! per-field overlay does not care what a field means. Three stock packs break
//! on that today (`accent_slots` declares `opacity` in both; `toolbar_slots`
//! declares `background` in both), and the symptom would be a latched button
//! or a latched toolbar toggle silently LOSING its latch the moment a pointer
//! crosses it.
//!
//! So a stock pack owes one field per rung:
//!
//! | rung | may declare |
//! |------|-------------|
//! | `hover` / `active` | the wash, and nothing else |
//! | `focus` | the ring (`outline`), and nothing else |
//! | `disabled` | the dim (`opacity`), and nothing else |
//! | `selected` | the ON identity — fill, ink, border, radius |
//!
//! With one field per rung no rung can erase another, and for a STOCK pack the
//! ladder ORDER stops mattering at all. It matters only for what a CALLER
//! declares — which is exactly where the user-intent rule belongs, and where
//! `behav_46` watches it.
//!
//! These arms are values and source, not pixels: they fail while a pack still
//! spells a state look as a replacement, and they keep failing if a later pack
//! grows one. The pixels are `behav_46`'s half.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;

use openapp_paint::Paint;
use openapp_style::defaults::WashState;
use openapp_style::{
    defaults, ColorRole, GroundRole, Style, StyleField, StyleSlots, Theme, ThemeColor,
};

use crate::conf_style_interaction_inks::SLOT_PACKS;
use crate::style_support::roster::{brand_a, with_mode_flipped};
use crate::style_support::scan::{all_source_files, production_lines, widgets_src};
use crate::style_support::surface_primitives::{
    line_paints_a_surface, painting_helpers, NOT_ROUTERS, SURFACE_ROUTERS,
};

/// The name of every field `style` DECLARES.
///
/// Names EVERY field on purpose: a field added to the style vocabulary fails
/// to compile here until it is named, so no rung can acquire a new way to
/// erase another one behind this arm's back. That is also how the `wash`
/// field this card introduces enters the rule — by breaking this function,
/// not by someone remembering to update a list. `Style` is
/// `#[non_exhaustive]` (API policy P1), so the destructuring below needs
/// `..`; the break comes from the exhaustive `StyleField` match instead,
/// because every `Style` field has a `StyleField` variant (the FIELD-TAG
/// INVARIANT).
fn declared_fields(style: &Style) -> BTreeSet<&'static str> {
    let _named = |field: StyleField| match field {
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
        color,
        background,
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
        padding,
        border,
        corner_radius,
        shadow,
        outline,
        wash,
        opacity,
        ..
    } = style;
    let mut out = BTreeSet::new();
    let mut set = |name: &'static str, present: bool| {
        if present {
            out.insert(name);
        }
    };
    set("color", color.is_some());
    set("background", background.is_some());
    set("font_family", font_family.is_some());
    set("font_size", font_size.is_some());
    set("font_weight", font_weight.is_some());
    set("font_style", font_style.is_some());
    set("text_align", text_align.is_some());
    set("line_height", line_height.is_some());
    set("letter_spacing", letter_spacing.is_some());
    set("word_spacing", word_spacing.is_some());
    set("text_decoration", text_decoration.is_some());
    set("text_transform", text_transform.is_some());
    set("text_kind", text_kind.is_some());
    set("padding", padding.is_some());
    set("border", border.is_some());
    set("corner_radius", corner_radius.is_some());
    set("shadow", shadow.is_some());
    set("outline", outline.is_some());
    set("wash", wash.is_some());
    set("opacity", opacity.is_some());
    out
}

/// One rung of a stock pack: the slot, and the ONE field it is allowed to
/// carry. `selected` is absent on purpose — the ON identity is a LOOK (fill,
/// ink, border, radius), not one field.
type Rung = (
    &'static str,
    fn(&StyleSlots) -> Option<&Style>,
    &'static str,
);

const ONE_FIELD_PER_RUNG: &[Rung] = &[
    ("hover", |s| s.hover.as_ref(), "wash"),
    ("active", |s| s.active.as_ref(), "wash"),
    ("focus", |s| s.focus.as_ref(), "outline"),
    ("disabled", |s| s.disabled.as_ref(), "opacity"),
];

/// Every stock pack, in both modes, as `(label, theme, ground, slots)`.
fn every_pack() -> Vec<(String, Theme, Option<GroundRole>, StyleSlots)> {
    let mut out = Vec::new();
    for (mode, theme) in [
        ("light", brand_a()),
        ("dark", with_mode_flipped(&brand_a())),
    ] {
        for (pack, call) in SLOT_PACKS {
            for (variant, ground, slots) in call(&theme) {
                let label = if variant.is_empty() {
                    format!("defaults::{pack} [{mode}]")
                } else {
                    format!("defaults::{pack}({variant}) [{mode}]")
                };
                out.push((label, theme.clone(), ground, slots));
            }
        }
    }
    out
}

/// **One field per rung.** The arm the reorder needs: a pointer state carries
/// the wash and nothing else, focus carries the ring, disabled carries the dim.
#[test]
fn every_stock_rung_declares_only_its_own_field() {
    let mut offenders = Vec::new();
    for (label, _theme, _ground, slots) in every_pack() {
        for (rung, slot, allowed) in ONE_FIELD_PER_RUNG {
            let Some(style) = slot(&slots) else { continue };
            let declared = declared_fields(style);
            let extra: Vec<&str> = declared.iter().copied().filter(|f| f != allowed).collect();
            if !extra.is_empty() {
                offenders.push(format!(
                    "{label}: the `{rung}` slot declares {extra:?} beside its own \
                     `{allowed}` — after w3-13 the ladder is `base < selected < hover \
                     < focus < active < disabled`, so every field this rung declares \
                     ERASES the same field of `selected`. A latched control would lose \
                     its latch the moment a pointer crossed it."
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} stock rung(s) carry more than their own field:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The CONSEQUENCE stated in its own right, so it survives even if the rule
/// above is ever loosened: nothing a pointer, focus or press state declares may
/// collide with the ON identity.
#[test]
fn no_stock_pointer_state_can_erase_the_selected_look() {
    let mut offenders = Vec::new();
    for (label, _theme, _ground, slots) in every_pack() {
        let Some(selected) = slots.selected.as_ref() else {
            continue;
        };
        let on_identity = declared_fields(selected);
        for (rung, slot) in [
            ("hover", slots.hover.as_ref()),
            ("focus", slots.focus.as_ref()),
            ("active", slots.active.as_ref()),
        ] {
            let Some(style) = slot else { continue };
            let clash: Vec<&str> = declared_fields(style)
                .intersection(&on_identity)
                .copied()
                .collect();
            if !clash.is_empty() {
                offenders.push(format!(
                    "{label}: `{rung}` and `selected` both declare {clash:?} — under the \
                     w3-13 ladder `{rung}` resolves ABOVE `selected`, so the ON look is \
                     overwritten while that state is live"
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} rung collision(s) would silently erase a stock ON look:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The card's own wording, kept as its own arm because it catches a shape the
/// rule above would miss if the wash were ever spelled AS a background: a
/// stock pointer state must never declare an OPAQUE fill.
#[test]
fn no_stock_pack_declares_an_opaque_pointer_state_fill() {
    // Resolved against a real theme, because a background may now NAME a role
    // (`Background::Color(ThemeColor)`) rather than carry a literal — and the
    // question "is this fill opaque" is only answerable once it is resolved.
    let opaque = |style: &Style, theme: &Theme| -> Option<String> {
        match style.background.as_ref()?.resolve(theme) {
            Paint::Solid(c) if c.a() == u8::MAX => Some(format!("Solid(alpha {})", c.a())),
            Paint::Solid(_) => None,
            other => Some(format!("{other:?}")),
        }
    };
    let mut offenders = Vec::new();
    for (label, theme, _ground, slots) in every_pack() {
        for (rung, slot) in [
            ("hover", slots.hover.as_ref()),
            ("active", slots.active.as_ref()),
        ] {
            let Some(style) = slot else { continue };
            if let Some(what) = opaque(style, &theme) {
                offenders.push(format!(
                    "{label}: the `{rung}` slot declares an opaque fill ({what}) — a \
                     pointer state is a translucent layer OVER whatever is beneath, so \
                     it composes with a selected fill instead of replacing it"
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} stock pointer state(s) replace the surface instead of washing it:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **No widget composites the wash itself** — card item 4. The layer is
/// painted in ONE place (the shared resolved-surface sequence in
/// `openapp-widget`), so a widget can hand it over but never blend it, and the
/// hand-rolled `over(wash, fill)` maths the stock packs used to do per paint
/// cannot come back one widget at a time.
///
/// Detected in the two shapes it can take: a surface primitive (the DERIVED
/// list in `style_support::surface_primitives`, so a new painter method is
/// covered for free) taking a paint that names a wash, or a wash turned into a
/// `Paint` at all.
///
/// # What is still RED here, and whose it is
///
/// This card takes the STOCK PACKS off hand-rolled washes; it does not make
/// every widget resolve a style. The sites that remain are named, not
/// excused, and each belongs to a card that is already written:
///
/// * `dropdown.rs`, `menu_button.rs` (its legacy `paint_default_chrome`) and
///   `menu_chrome.rs` hand-roll a POINTER or OPEN layer because they paint
///   chrome without resolving a style at all — the `styleable-adoption`
///   families 2–4 are what give them one. Once they resolve, the layer is a
///   slot and this arm goes quiet for them by construction.
/// * `command_palette.rs` and `sheet_view.rs` tint MATCHED GLYPHS and a
///   SELECTED CELL. Those are not pointer states at all; they are the
///   selection-ink axis (`selection_ink_does_not_ride_the_inherited_text_ink`
///   is already RED about them). They match this arm only because the codebase
///   spells that tint "wash" too — which is itself worth fixing, in that card.
/// * Every caller of `pseudo_state_paint::chrome_overlay` — the stock layer,
///   read from the token since this card, painted by hand by chrome that does
///   not resolve a style: `breadcrumb.rs`, `disclosure_group.rs`, `toolbar.rs`
///   (two sites) and `tree/widget.rs` are `styleable-adoption` family 4;
///   `combobox.rs` and `number/mod.rs` (its whole-field overlay AND the
///   stepper half, which calls `defaults::wash` directly) are family 3.
///   `command_palette.rs`'s row overlay (a row hover / selected look) and
///   `toast.rs`'s dismiss / action affordance are family 4 as well (assigned
///   by the coordinator; they were on no family's list when this arm first
///   saw them).
///   `chrome_overlay` itself (`pseudo_state_paint.rs`) goes with its last
///   caller.
///
/// The arm is deliberately left strict rather than scoped to "packed widgets":
/// a list of who is allowed to offend is the ledger this suite refuses to
/// keep, and a RED arm with an exact list and a named owner is the house
/// answer instead.
///
/// The second needle matters as much as the first, and it was added because
/// the first one went quiet on a site that had not been fixed: routing a
/// hand-rolled wash fill through the shared sequence removes the primitive
/// from the line, which would leave this arm silent while the widget still
/// paints its wash as an opaque FILL of its own. A wash reaches the shared
/// painter as the `wash` FIELD of a resolved surface, never as its `fill`.
fn names_a_wash(line: &str) -> bool {
    // Tokenized, not substring-matched. "wash" is overloaded in this crate:
    // `SurfaceStyle::resolve_washed_background` is a PART's disabled-opacity
    // scaling, a different notion that must not be swept in here. A state
    // layer is spelled `wash`, `<state>_wash` (`hover_wash`, `pressed_wash`)
    // or `wash_<thing>` — so the test is on the identifier, not the letters.
    line.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|tok| tok == "wash" || tok.ends_with("_wash") || tok.starts_with("wash_"))
}

/// A wash turned into a `Paint` — the shape that survives routing.
fn turns_a_wash_into_a_paint(line: &str) -> bool {
    names_a_wash(line) && line.contains("Paint::Solid(")
}

/// A widget OBTAINING a stock state layer as a colour, to paint by hand — the
/// shape the two needles above cannot see, because the layer arrives under a
/// name the caller picks (`overlay`, `tint`) and is filled on a later line.
///
/// Added in the deletions commit, when re-pointing the retired literals showed
/// that this arm had never seen `chrome_overlay`'s callers or NumberField's
/// stepper half: they paint exactly the layer this card composes, and the
/// first two needles key on the word "wash" in the painting line.
///
/// Two calls hand a layer out: `pseudo_state_paint::chrome_overlay(..)` and
/// `defaults::wash(..)` itself. The one legitimate use of the second inside
/// this crate is DECLARING a slot (`wash: Some(defaults::wash(..))`, or
/// `.with_wash(defaults::wash(..))` now that `Style` is `#[non_exhaustive]` and
/// built through its setters; the shared sequence then paints it), and a
/// definition line is not a call.
fn obtains_a_state_layer(line: &str) -> bool {
    let t = line.trim_start();
    let is_definition =
        t.starts_with("pub fn ") || t.starts_with("pub(crate) fn ") || t.starts_with("fn ");
    let calls_the_overlay = !is_definition && line.contains("chrome_overlay(");
    let declares_a_slot = line.contains("wash: Some(") || line.contains(".with_wash(");
    let resolves_a_stock_layer = line.contains("defaults::wash(") && !declares_a_slot;
    calls_the_overlay || resolves_a_stock_layer
}

#[test]
fn no_widget_paints_the_state_wash_itself() {
    let mut offenders = Vec::new();
    for file in all_source_files() {
        let text = fs::read_to_string(widgets_src().join(&file)).expect("read source");
        for (n, code) in production_lines(&text) {
            if (line_paints_a_surface(&code) && names_a_wash(&code))
                || turns_a_wash_into_a_paint(&code)
                || obtains_a_state_layer(&code)
            {
                offenders.push(format!("{file}:{n}: `{}`", code.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget paint site(s) fill a surface with a wash of their own — the state \
         layer composes in ONE place, `openapp_widget::paint_resolved_surface`:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **A shared paint helper is NAMED to the source scanners, or it silently
/// exempts every widget that uses it** — the wave rule card `w3-13` produced.
///
/// Routing a widget's fill through a shared helper removes the painter
/// primitive from its paint body, and every source-scanning arm keys on the
/// call it can SEE. When this card routed eight sites,
/// `every_selection_painting_source_file_has_a_case` went RED reporting that
/// `button.rs` and `split_button.rs` were "no longer candidates" — they were;
/// the scanners had simply gone blind to them. That is the same hole
/// `styleable-adoption` closed from the other side (a widget painted out of
/// circles walked past a two-needle list), reopened by tidying up.
///
/// So the rule enforces itself here: every painting helper in `openapp-widget`
/// is either a ROUTER the scanners know, or carries a reason why a caller
/// naming it is not painting a surface. Derived from source, transitively, so
/// the next shared helper cannot be forgotten.
#[test]
fn every_shared_paint_helper_is_a_named_router_or_says_why_not() {
    let helpers = painting_helpers();
    assert!(
        helpers.len() >= 5,
        "harness control: the helper scan found {} painting helpers in openapp-widget          — the scanner is broken, not the crate",
        helpers.len()
    );
    let mut offenders = Vec::new();
    for (file, name) in &helpers {
        if NOT_ROUTERS.iter().any(|(f, n, _)| f == file && n == name) {
            continue;
        }
        let needle = format!("{name}(");
        if !SURFACE_ROUTERS.iter().any(|r| r.contains(&needle)) {
            offenders.push(format!(
                "{file}: `{name}` paints a surface on its caller's behalf but is in neither \
                 `SURFACE_ROUTERS` nor `NOT_ROUTERS` — a widget calling it drops out \
                 of every source scan that looks for a surface fill"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} shared paint helper(s) would silently exempt their callers:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// A `NOT_ROUTERS` entry states why, and names a helper that exists. A bare
/// exemption is the list this suite refuses to keep.
#[test]
fn a_not_a_router_entry_states_why_and_is_not_stale() {
    let helpers = painting_helpers();
    let mut offenders = Vec::new();
    for (file, name, reason) in NOT_ROUTERS {
        if reason.trim().len() < 40 {
            offenders.push(format!("{file}: `{name}` is excused without saying why"));
        }
        if !helpers.iter().any(|(f, n)| f == file && n == name) {
            offenders.push(format!(
                "{file}: `{name}` is excused but is no longer a painting helper — a stale                  exemption hides the next one"
            ));
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n  "));
}

/// **Every colour role is classified against the wash vocabulary** — a ground
/// a wash can be laid on, the ink of such a ground, or a named remainder with
/// a reason (card `w3-13`).
///
/// The point is not tidiness. `defaults::wash(theme, ground, state)` takes a
/// [`GroundRole`], so a role that is neither a ground nor an ink is a role
/// NOBODY can wash and nobody has said why — which is how a theme colour ends
/// up with no pointer feedback and nobody notices. The in-crate compile-gates
/// keep `ColorRole::all` and `GroundRole::all` honest; this arm is what forces
/// a NEW role to be given a place in the wash vocabulary.
#[test]
fn every_colour_role_is_a_ground_an_ink_or_a_named_remainder() {
    /// A role that is deliberately neither a ground nor a ground's ink.
    const REMAINDER: &[(ColorRole, &str)] = &[(
        ColorRole::OnBackgroundMuted,
        "a SECOND ink of Background / Surface (captions, placeholders), not a ground: \
         nothing is painted with it, so nothing can be washed on it",
    )];

    // `Vec`, not `BTreeSet`: `ColorRole` is not `Ord`, and seven grounds do
    // not need an ordered container to be searched.
    let inks: Vec<ColorRole> = GroundRole::all().iter().map(|g| g.ink()).collect();
    let grounds: Vec<ColorRole> = GroundRole::all().iter().map(|g| g.role()).collect();
    let mut unclassified = Vec::new();
    for &role in ColorRole::all() {
        let excused = REMAINDER.iter().find(|(r, _)| *r == role);
        if let Some((_, reason)) = excused {
            assert!(
                reason.trim().len() >= 40,
                "{role:?} is excused from the wash vocabulary without saying why"
            );
            continue;
        }
        if !grounds.contains(&role) && !inks.contains(&role) {
            unclassified.push(format!(
                "{role:?}: neither a `GroundRole` nor the ink of one, and not in the \
                 named remainder — a wash cannot be laid on it and nobody has said why"
            ));
        }
    }
    assert!(
        unclassified.is_empty(),
        "{} colour role(s) have no place in the wash vocabulary:\n  {}",
        unclassified.len(),
        unclassified.join("\n  ")
    );
    // A stale excuse hides the next one.
    for (role, _) in REMAINDER {
        assert!(
            ColorRole::all().contains(role),
            "{role:?} is excused but is no longer a colour role"
        );
        assert!(
            !grounds.contains(role) && !inks.contains(role),
            "{role:?} is excused but IS classified now — drop the excuse"
        );
    }
}

/// Every ground's wash is a ROLE at reduced alpha — never a literal, and never
/// a colour the theme does not name.
///
/// This is what keeps `defaults::wash` honest against openapp-bf's
/// role-capability arm: a wash that resolved to a baked constant would look
/// right in the stock themes and ignore a brand's own palette, which is the
/// whole failure the role vocabulary exists to stop.
#[test]
fn every_stock_wash_is_a_role_at_reduced_alpha() {
    let theme = brand_a();
    let mut offenders = Vec::new();
    for &ground in GroundRole::all() {
        for &state in WashState::all() {
            match defaults::wash(&theme, ground, state) {
                ThemeColor::RoleAlpha(role, alpha) => {
                    if role != ground.ink() {
                        offenders.push(format!(
                            "wash({ground:?}, {state:?}) inks with {role:?}, not the \
                             ground's own pair {:?} — a wash on a brand fill has to be \
                             that fill's ink or it stops being legible on it",
                            ground.ink()
                        ));
                    }
                    if alpha == 0 || alpha == u8::MAX {
                        offenders.push(format!(
                            "wash({ground:?}, {state:?}) has alpha {alpha} — a LAYER is \
                             neither invisible nor opaque"
                        ));
                    }
                }
                other => offenders.push(format!(
                    "wash({ground:?}, {state:?}) is {other:?} — a wash must be a role at \
                     reduced alpha, so a brand's palette reaches it"
                )),
            }
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n  "));
}

/// **A pointer layer takes the ink of the surface it LANDS ON** (card `w3-13`).
///
/// Found by the coordinator on the owner sheet and then MEASURED out of the
/// framedumps: a checked checkbox, an ON switch and a selected chip all paint
/// the `primary` fill, and all three DARKENED under the pointer
/// (`(0,105,219)` → `(0,95,198)`), while the identically-blue Primary button
/// beside them LIGHTENED. One vocabulary was giving one ground two directions.
///
/// The cause is structural, not a typo: those packs washed with the ink of
/// their RESTING ground because a pack cannot know which of its own rungs is
/// live. So the ground became a parameter of the pack, named by the widget
/// that knows which fill it is wearing — and this arm is what stops it drifting
/// back.
///
/// A surface that is not a plain role colour (a fill with the press layer
/// already composited into it, a transparent base) is reported as SKIPPED with
/// its pack named, so the arm says what it did not check instead of quietly
/// covering less than it looks like it covers.
#[test]
fn a_pointer_layer_inks_with_the_ground_it_lands_on() {
    let mut offenders = Vec::new();
    let mut unverifiable = Vec::new();
    for (label, theme, ground, slots) in every_pack() {
        let rungs: Vec<(&str, &Style)> = [
            ("hover", slots.hover.as_ref()),
            ("active", slots.active.as_ref()),
        ]
        .into_iter()
        .filter_map(|(n, s)| s.map(|s| (n, s)))
        .collect();
        let Some(ground) = ground else {
            assert!(
                rungs.iter().all(|(_, s)| s.wash.is_none()),
                "{label} declares a pointer layer but the roster gives it no ground — a \
                 layer with no named ground cannot be checked, and an unchecked layer is \
                 how the direction drifted in the first place"
            );
            continue;
        };
        // The pack's own ground must be a fill the pack actually paints —
        // otherwise the roster is naming a material the pack never wears.
        let fills: Vec<openapp_paint::Paint> = [slots.base.as_ref(), slots.selected.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|s| s.background.as_ref().map(|b| b.resolve(&theme)))
            .collect();
        let wears_it = fills.iter().any(|p| match p {
            openapp_paint::Paint::Solid(c) => *c == ground.resolve(&theme) || c.a() == 0,
            _ => false,
        });
        if !wears_it && !fills.is_empty() {
            unverifiable.push(format!(
                "{label} (ground {ground:?} is not a plain fill it paints)"
            ));
        }
        for (rung, style) in rungs {
            let Some(wash) = style.wash else { continue };
            match wash {
                ThemeColor::RoleAlpha(ink, _) if ink == ground.ink() => {}
                ThemeColor::RoleAlpha(ink, _) => offenders.push(format!(
                    "{label}: the `{rung}` layer inks with {ink:?}, but the pack is painted \
                     on the {ground:?} ground, whose ink is {:?}. Measured consequence: the \
                     SAME primary fill darkened under the pointer on a checked checkbox and \
                     lightened on a Primary button",
                    ground.ink()
                )),
                other => offenders.push(format!(
                    "{label}: the `{rung}` layer is {other:?}, not a role at reduced alpha"
                )),
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} pointer layer(s) ink with a ground they are not painted on:\n  {}\n\
         (rosters whose ground is not a plain fill, so only the INK was checked: {:?})",
        offenders.len(),
        offenders.join("\n  "),
        unverifiable
    );
}

/// Discriminator controls - each detector fires on a synthetic offender and
/// stays quiet on the shape the card wants. Without these an arm that silently
/// stopped looking would read as a pass.
#[test]
fn control_the_detectors_discriminate() {
    let wash_only = Style::default();
    assert!(
        declared_fields(&wash_only).is_empty(),
        "control: an empty slot declares nothing"
    );
    let dim = Style::default().with_opacity(0.4);
    assert_eq!(
        declared_fields(&dim),
        BTreeSet::from(["opacity"]),
        "control: the field reader names exactly what is set"
    );
    let two = Style::default()
        .with_opacity(0.4)
        .with_background(openapp_paint::Color::rgb(1, 2, 3));
    assert_eq!(
        declared_fields(&two),
        BTreeSet::from(["background", "opacity"]),
        "control: two fields read as two"
    );
    // The collision detector sees a collision when there is one.
    let colliding = StyleSlots::default()
        .with_selected(dim.clone())
        .with_active(dim.clone());
    let clash: Vec<&str> = declared_fields(colliding.active.as_ref().expect("control"))
        .intersection(&declared_fields(
            colliding.selected.as_ref().expect("control"),
        ))
        .copied()
        .collect();
    assert_eq!(clash, vec!["opacity"], "control: the intersection is found");
    // …and none when the rungs are disjoint.
    let disjoint = StyleSlots::default()
        .with_selected(two.clone())
        .with_focus(Style::default().with_outline(openapp_style::Outline::NONE));
    assert!(
        declared_fields(disjoint.focus.as_ref().expect("control"))
            .intersection(&declared_fields(
                disjoint.selected.as_ref().expect("control")
            ))
            .next()
            .is_none(),
        "control: disjoint rungs do not collide"
    );
    // The paint-site detector needs BOTH halves to fire.
    assert!(line_paints_a_surface(
        "ctx.painter.fill_rrect(r, 0.0, &Paint::Solid(wash));"
    ));
    assert!(!line_paints_a_surface(
        "let wash = defaults::hover_wash(theme);"
    ));
    // …and the second needle survives the routing that removes the primitive.
    assert!(turns_a_wash_into_a_paint("fill: &Paint::Solid(wash_ink),"));
    assert!(turns_a_wash_into_a_paint(
        "Paint::Solid(defaults::hover_wash(theme))"
    ));
    assert!(
        !turns_a_wash_into_a_paint(
            "self.track.resolve_washed_background(Paint::Solid(accent), opacity);"
        ),
        "control: a PART's disabled-opacity `washed_background` is a different \
         notion and must not be swept in"
    );
    assert!(
        !turns_a_wash_into_a_paint("wash: washed.wash,"),
        "control: handing the wash over as a FIELD is the shape the card wants"
    );
    assert!(!turns_a_wash_into_a_paint(
        "let c = Paint::Solid(theme.primary);"
    ));
    // The third needle sees a layer obtained under any name, and not a slot
    // DECLARATION, a definition, or a pack rung.
    assert!(obtains_a_state_layer(
        "if let Some(overlay) = crate::pseudo_state_paint::chrome_overlay(psr, ctx.app_theme()) {"
    ));
    assert!(obtains_a_state_layer(
        "let tint = openapp_style::defaults::wash("
    ));
    assert!(!obtains_a_state_layer(
        "pub fn chrome_overlay(psr: PseudoStateRead, theme: &Theme) -> Option<Color> {"
    ));
    assert!(!obtains_a_state_layer(
        "wash: Some(defaults::wash(theme, ground, WashState::Hover)),"
    ));
    assert!(!obtains_a_state_layer(
        "hover: Some(wash_slot(theme, ground, WashState::Hover)),"
    ));
    // The pack enumeration is not empty (a zero would read as a clean sweep).
    let packs = every_pack();
    assert!(
        packs.len() >= 12,
        "harness control: {} pack readings — the enumeration is broken, not the packs",
        packs.len()
    );
    let _ = Theme::light();
}
