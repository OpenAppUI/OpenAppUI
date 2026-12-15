//! **w10 — shared-resolver parity across the core trio (`with_theme` C3) +
//! the text family (`with_theme` C4).**
//!
//! `Button` / `ToggleButton` / `MenuButton` (Part A/B, C3) and `TextField`
//! (+ its builder mirror) / `TextArea` / `RichTextField` / `RichTextArea`
//! (Part C, C4) are rewired off their hand-rolled paint-time style
//! compositions onto the ONE shared
//! [`openapp_style::resolve_style_slots`] substrate (SPEC §Q9 / §Mechanism
//! item 8 / §StyleSlots consolidation). This witness pins the two halves of
//! that rewrite through a REAL `Runtime::paint` pass (band-aid-immune fill
//! colors — `MockPainter` `FillRrect` with `Paint::Solid`, never a
//! `stroke_rect` = untyped `PaintCall::Other`; MenuButton default chrome via
//! the `theme.surface` pill fill presence, the G15 scar):
//!
//! ## Part A — default-chrome parity (GREEN before AND after)
//!
//! Regression pins the rewrite must NOT disturb. Authored BEFORE the rewrite
//! and kept green throughout:
//!
//! - `button_default_light_primary_base_is_system_blue_light`
//! - `button_default_dark_primary_base_is_system_blue_dark`
//! - `toggle_default_light_off_base_is_system_blue_light`
//! - `menu_button_default_light_fills_surface_pill`
//! - `menu_button_default_dark_fills_dark_surface`
//!
//! Under the DEFAULT (light) window theme the resolver output is
//! byte-identical to the pre-refactor palette (the frame palette == the old
//! constructor seed on light), and a default widget under a DARK window theme
//! already follows its resolved palette (`button_palette_for` reads
//! `ctx.app_theme()`) / `ctx.app_theme().surface`, both of which the rewrite
//! preserves.
//!
//! ## Part B — the B7 semantic fix (RED-FIRST)
//!
//! - `button_hover_style_only_dark_base_falls_back_to_dark_palette`
//! - `toggle_hover_style_only_dark_base_falls_back_to_dark_palette`
//!
//! A widget that overrides ONLY a non-`base` slot (`.hover_style(..)`) leaves
//! `base` UNSET. Under a DARK app theme the unset `base` slot must fall back
//! to the DARK frame palette (`#0A84FF`, `SYSTEM_BLUE_PRIMARY_DARK`).
//!
//! **This is FALSE pre-rewire** and is authored FIRST + confirmed RED: the
//! old code's `theme_default_styles` gate flips `false` the instant ANY
//! styling builder is called, and the un-set slots then read the STALE
//! constructor-seeded `ButtonTheme::primary_light()` fields (`#007AFF`,
//! `SYSTEM_BLUE_PRIMARY_LIGHT`) regardless of the live theme. The
//! `assert_eq!(fill, dark_base)` therefore fails at the color comparison
//! (captured fill is the LIGHT blue) — the right-reason RED. Post-rewire the
//! unset `base` slot resolves `slots.base.or(fallback.base)` where the
//! `fallback = StyleSlots::from_palette(&button_palette_for(ctx, variant))` is
//! the DARK palette, so the fill flips to the dark blue and the assertion
//! greens.
//!
//! The palette's non-`base` overlays (`hover`/`focus`/`active`/`disabled`) are
//! OPACITY-only and identical light-vs-dark, so `base` is the only
//! theme-differing slot and MUST be the unset one for the fix to be
//! observable — hence `.hover_style(..)`-only (base unset), not `.style(..)`.
//!
//! ## AP#18 (revert-replay)
//!
//! - Revert `Button::paint` / `ToggleButton::paint` to the pre-rewire gate
//!   (unset slots read the stale `primary_light()` seed instead of the live
//!   `from_palette(button_palette_for(..))` fallback) ⇒ re-REDs Part B
//!   (`*_hover_style_only_dark_base_falls_back_to_dark_palette`): the captured
//!   fill reverts to `SYSTEM_BLUE_PRIMARY_LIGHT`.
//! - Revert the `resolve_style_slots` call's fallback to a light-pinned
//!   palette (drop `button_palette_for`'s `ctx.app_theme()` read) ⇒ re-REDs
//!   `button_default_dark_primary_base_is_system_blue_dark` +
//!   `toggle_default_light_off_base_is_system_blue_light`'s dark sibling.
//! - Revert `MenuButton::paint`'s default-chrome fast path to a light-pinned
//!   surface ⇒ re-REDs `menu_button_default_dark_fills_dark_surface`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{defaults, ButtonVariantKind, Style, Styleable, Theme};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    menu_button, rich_text_area, rich_text_field, text_area, text_field, Button, ButtonVariant,
    ToggleButton,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A viewport comfortably containing a labeled control + padding (the
/// `button_state_machine` / `behav_p57` golden frame).
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// A `Style` whose only set field is a solid `background` — every other field
/// is `None`, so the cascade/overlay preserves the rest. The witness marker
/// for the "unset base, only a non-base slot set" B7 scenario.
fn bg(color: Color) -> Style {
    Style::default().with_background(color)
}

/// A distinct, theme-collision-free hover marker. Its color never coincides
/// with a palette anchor, so it cannot accidentally satisfy a base-fill
/// assertion; it exists only to force the widget out of the default-chrome
/// path (set a NON-base slot) while leaving `base` unset.
const HOVER_MARKER: Color = Color::rgb(0x33, 0x77, 0xBB);

/// The Primary base fill for a given mode, computed through the public
/// [`ButtonTheme`] palette (never hardcoded).
fn primary_base(dark: bool) -> Color {
    let t = if dark { Theme::dark() } else { Theme::light() };
    let base = defaults::button_slots(&t, ButtonVariantKind::Primary)
        .base
        .expect("primary base slot");
    paint_solid_color(
        &base
            .background
            .as_ref()
            .expect("primary base carries a solid background")
            .resolve(&t),
    )
    .expect("primary base background is a solid paint")
}

/// The `surface` pill fill for a window [`Theme`] — the theme's `surface`
/// role, which the runtime installs as `ctx.app_theme()` (never hardcoded).
fn surface_color(theme: &Theme) -> Color {
    theme.surface
}

/// Mount `build()`'s widget as the `Runtime` root, OPTIONALLY inject
/// `theme` through the production `Runtime::subscribe_theme(Signal<Theme>)`
/// seam (mirroring `behav_p57`), lay out, run a genuine `Runtime::paint` into
/// a `MockPainter`, and return the solid `FillRrect` colors in order.
///
/// The widget is constructed INSIDE the singleton worker (its non-`Send`
/// cached paragraph cannot cross the thread boundary); only the `Send`
/// `theme` / `rt_seed` are moved in. `drop(runtime) + flush` settles the
/// theme-subscription effect so the next `#[test]` on the shared worker
/// starts at `effect_count() == 0` (the `behav_p57` isolation discipline).
fn paint_fills<F, W>(rt_seed: u64, theme: Option<Theme>, build: F) -> Vec<Color>
where
    F: FnOnce() -> W + Send + 'static,
    W: Widget + 'static,
{
    on_main(move || {
        let widget = build();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
        let (root, _h) = runtime.arena_mut().insert(Box::new(widget));
        runtime.set_root(root);

        if let Some(theme) = theme {
            // Ambient-scope signal (never-dropped) so a teardown re-run of the
            // effect never reads a dropped scope — the p57 isolation note.
            let theme_signal: Signal<Theme> = Signal::new(theme);
            runtime.subscribe_theme(theme_signal);
            SignalRuntime::flush();
            assert!(
                runtime.has_theme_subscription(),
                "setup invariant: subscribe_theme installed the effect"
            );
        }

        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let fills = solid_rrect_fills(&painter);

        drop(runtime);
        SignalRuntime::flush();
        fills
    })
}

/// Every `FillRrect` carrying a `Paint::Solid`, in record order. Panics
/// loudly if the widget never painted a solid rounded-rect background, so a
/// paint regression surfaces as a hard failure, never a vacuous pass. (The
/// window backdrop clear is `clear_active_clip` = `PaintCall::Other`, so the
/// first solid `FillRrect` is unambiguously the control's own chrome.)
fn solid_rrect_fills(painter: &MockPainter) -> Vec<Color> {
    let fills: Vec<Color> = painter
        .calls
        .iter()
        .filter_map(|call| match call {
            PaintCall::FillRrect {
                paint: Paint::Solid(c),
                ..
            } => Some(*c),
            _ => None,
        })
        .collect();
    assert!(
        !fills.is_empty(),
        "expected at least one FillRrect{{ paint: Paint::Solid(..) }} from the \
         control's Runtime::paint pass; recorded calls = {:?}",
        painter.calls
    );
    fills
}

/// The FIRST solid `FillRrect` — the control's own background rounded-rect.
fn first_fill(fills: &[Color]) -> Color {
    fills[0]
}

/// A one-action File def (label = the trigger label) for the MenuButton arms.
fn fixture_def() -> MenuDef {
    MenuDef::new("File", vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_36.behav_style_slots_shared_resolver_parity.rs:220", openapp_signals::Event::new())])
}

/// The text-family `base` background fill for a given mode, computed through
/// the public [`TextFieldTheme`] palette (never hardcoded). This is the ONLY
/// theme-differing text-field slot: `focus` is a no-op overlay and `disabled`
/// is opacity-only, both identical light-vs-dark — so `base` (the surface
/// background) is what the B7 unset-slots fix must flip.
fn text_field_base(dark: bool) -> Color {
    let t = if dark { Theme::dark() } else { Theme::light() };
    let theme = defaults::text_field_slots(&t)
        .base
        .expect("text_field base slot");
    paint_solid_color(
        &theme
            .background
            .as_ref()
            .expect("text-field base carries a solid background")
            .resolve(&t),
    )
    .expect("text-field base background is a solid paint")
}

/// Install the production text-model registry factory (idempotent, process-
/// global) on the singleton worker so a `TextField` / `TextArea` / rich variant
/// constructed here registers its `Caret` against the real registry rather than
/// the noop one — the sibling text-field behavioral-test idiom
/// (`behav_p57_custom_theme_recolors_text_field.rs`).
fn install_text_registry() {
    openapp_text::install_default_text_model_registry_factory();
}

// ══════════════════════════════════════════════════════════════════════════
// Part A — default-chrome parity (GREEN before AND after the rewrite).
// ══════════════════════════════════════════════════════════════════════════

/// A default `Button(Primary)` under the default (light) window theme fills
/// its base with the Primary LIGHT blue — the resolver's frame-palette
/// fallback == the pre-refactor light seed. Byte-identical across the rewrite.
#[test]
fn button_default_light_primary_base_is_system_blue_light() {
    let fills = paint_fills(0x5301, Some(Theme::light()), || {
        Button::new("B").variant(ButtonVariant::Primary)
    });
    assert_eq!(
        first_fill(&fills),
        primary_base(false),
        "Part A: a default Button(Primary) on the light window theme must fill \
         its base with the Primary LIGHT palette base. Fills: {fills:?}."
    );
}

/// A default `Button(Primary)` under a DARK window theme fills its base with
/// the Primary DARK blue — `button_palette_for` reads `ctx.app_theme()`, so a
/// default (unset-slots) button follows the resolved palette. The rewrite
/// preserves this (frame palette IS the resolver fallback).
#[test]
fn button_default_dark_primary_base_is_system_blue_dark() {
    let fills = paint_fills(0x5302, Some(Theme::dark()), || {
        Button::new("B").variant(ButtonVariant::Primary)
    });
    assert_eq!(
        first_fill(&fills),
        primary_base(true),
        "Part A: a default Button(Primary) under a DARK window theme must fill \
         its base with the Primary DARK palette base (the resolved palette \
         follows the theme). Fills: {fills:?}."
    );
}

/// A default `ToggleButton(Primary)` OFF under the light window theme fills
/// its base with the Primary LIGHT blue — same frame-palette fallback as
/// `Button`. Byte-identical across the rewrite.
#[test]
fn toggle_default_light_off_base_is_system_blue_light() {
    let fills = paint_fills(0x5303, Some(Theme::light()), || {
        ToggleButton::new("B", Signal::new(false))
    });
    assert_eq!(
        first_fill(&fills),
        primary_base(false),
        "Part A: a default ToggleButton(Primary) OFF on the light window theme \
         must fill its base with the Primary LIGHT palette base. Fills: \
         {fills:?}."
    );
}

/// A default `MenuButton` under the light window theme fills the built-in
/// `theme.surface` pill (the G15 fast path). The rewrite keeps MenuButton's
/// bespoke all-None surface-pill fast path, so this is byte-identical.
#[test]
fn menu_button_default_light_fills_surface_pill() {
    let fills = paint_fills(0x5304, Some(Theme::light()), || menu_button(fixture_def()));
    let light_surface = surface_color(&Theme::light());
    assert!(
        fills.contains(&light_surface),
        "Part A: a default MenuButton on the light window theme must fill the \
         `theme.surface` pill ({light_surface:?}). Fills: {fills:?}."
    );
}

/// A default `MenuButton` under a DARK window theme fills the DARK
/// `theme.surface` pill and NOT the light one — the bespoke fast path reads
/// `ctx.app_theme().surface`, already scope/theme-coherent. Pins that the rewrite
/// does not light-pin the surface.
#[test]
fn menu_button_default_dark_fills_dark_surface() {
    let fills = paint_fills(0x5305, Some(Theme::dark()), || menu_button(fixture_def()));
    let dark_surface = surface_color(&Theme::dark());
    let light_surface = surface_color(&Theme::light());
    assert_ne!(
        dark_surface, light_surface,
        "test-setup invariant: the dark + light theme surfaces must differ"
    );
    assert!(
        fills.contains(&dark_surface),
        "Part A: a default MenuButton under a DARK window theme must fill the \
         DARK `theme.surface` pill ({dark_surface:?}). Fills: {fills:?}."
    );
    assert!(
        !fills.contains(&light_surface),
        "Part A: a default MenuButton under a DARK window theme must NOT fill \
         the LIGHT surface ({light_surface:?}) — the surface follows the \
         theme. Fills: {fills:?}."
    );
}

// ══════════════════════════════════════════════════════════════════════════
// Part B — the B7 semantic fix (RED-FIRST until the C3 rewire lands).
// ══════════════════════════════════════════════════════════════════════════

/// **RED-FIRST (B7).** A `Button` that sets ONLY `.hover_style(..)` (base
/// UNSET) under a DARK window theme must fill its base with the DARK Primary
/// blue — the unset `base` slot falls back to the DARK frame palette.
///
/// Pre-rewire: `.hover_style(..)` flips `theme_default_styles = false`, the
/// paint reads the STALE constructor-seeded `primary_light()` base
/// (`SYSTEM_BLUE_PRIMARY_LIGHT`), and the captured fill is the LIGHT blue —
/// `assert_eq!` fails at the color comparison (the right-reason RED).
#[test]
fn button_hover_style_only_dark_base_falls_back_to_dark_palette() {
    let fills = paint_fills(0x5306, Some(Theme::dark()), || {
        Button::new("B")
            .variant(ButtonVariant::Primary)
            .hover_style(bg(HOVER_MARKER))
    });
    assert_ne!(
        primary_base(true),
        primary_base(false),
        "test-setup invariant: the dark + light Primary base fills must differ"
    );
    assert_eq!(
        first_fill(&fills),
        primary_base(true),
        "B7: a Button with ONLY `.hover_style(..)` set (base unset) under a \
         DARK window theme must fall its unset base back to the DARK frame \
         palette base ({:?}), not the stale light seed ({:?}). Got {:?}. \
         Pre-rewire the gate reads the light constructor seed regardless of \
         theme (AP#18: reverting the from_palette fallback re-REDs this).",
        primary_base(true),
        primary_base(false),
        first_fill(&fills),
    );
}

/// **RED-FIRST (B7).** A `ToggleButton` OFF that sets ONLY `.hover_style(..)`
/// (base UNSET) under a DARK window theme must fill its base with the DARK
/// Primary blue — same unset-slot-keeps-palette fix as `Button`.
#[test]
fn toggle_hover_style_only_dark_base_falls_back_to_dark_palette() {
    let fills = paint_fills(0x5307, Some(Theme::dark()), || {
        ToggleButton::new("B", Signal::new(false)).hover_style(bg(HOVER_MARKER))
    });
    assert_eq!(
        first_fill(&fills),
        primary_base(true),
        "B7: a ToggleButton OFF with ONLY `.hover_style(..)` set (base unset) \
         under a DARK window theme must fall its unset base back to the DARK \
         frame palette base ({:?}), not the stale light seed ({:?}). Got {:?}. \
         Pre-rewire the gate reads the light constructor seed regardless of \
         theme (AP#18: reverting the from_palette fallback re-REDs this).",
        primary_base(true),
        primary_base(false),
        first_fill(&fills),
    );
}

// ══════════════════════════════════════════════════════════════════════════
// Part C — text family (`with_theme` C4 text-family sweep).
//
// `TextField` (+ its builder mirror) / `TextArea` / `RichTextField` /
// `RichTextArea` are rewired off their `theme_default_styles`-gated paint-time
// compositions onto the SAME shared [`openapp_style::resolve_style_slots`]
// substrate, with `fallback = StyleSlots::from_text_field_palette(
// ctx.app_theme().text_field)`. This is the 4th–7th `theme_default_styles`
// gate killed (SPEC §Mechanism item 8 / §Breaking B2).
//
// Observable: the FIRST solid `FillRrect` is the field's own background pill
// (`ctx.painter.fill_rrect(bounds, corner_radius, &computed.background)`) — the
// same band-aid-immune fill-color observable Part A/B use.
//
// Part C-A (default-chrome parity, GREEN before AND after): a default field
//   follows the resolved `text_field` palette both light and dark (the frame
//   palette IS the resolver fallback; byte-identical across the rewrite).
// Part C-B (the B7 semantic fix, RED-FIRST): a field that sets ONLY
//   `.focus_style(..)` (base UNSET) under a DARK app theme must fall its unset
//   `base` back to the DARK text-field palette. Pre-rewire `.focus_style(..)`
//   flips `theme_default_styles = false`, the paint reads the STALE
//   constructor-seeded `TextFieldTheme::light().base` (`NEUTRAL_SURFACE_WHITE`)
//   regardless of theme, and the captured fill is the LIGHT surface — the
//   `assert_eq!(fill, dark_base)` fails at the color comparison (right-reason
//   RED). Post-rewire the unset `base` resolves `slots.base.or(fallback.base)`
//   where `fallback = from_text_field_palette(ctx.app_theme().text_field)` is
//   the DARK palette, so the fill flips to the dark surface and it greens.
//   `focus`/`disabled` are opacity/no-op (identical light-vs-dark), so `base`
//   is the only theme-differing slot and MUST be the unset one — hence
//   `.focus_style(..)`-only (base unset), never `.style(..)`.
//
// AP#18 (revert-replay): reverting any text widget's `paint` to the
// `theme_default_styles` gate (unset slots read the stale light seed instead
// of the live `from_text_field_palette(ctx.app_theme().text_field)` fallback)
// re-REDs that widget's `*_focus_style_only_dark_base_falls_back_to_dark_palette`
// arm — the captured fill reverts to `NEUTRAL_SURFACE_WHITE`.
// ══════════════════════════════════════════════════════════════════════════

/// A default `TextField` under the light window theme fills its base with the
/// LIGHT text-field surface. Byte-identical across the rewrite.
#[test]
fn text_field_default_light_base_is_surface_light() {
    let fills = paint_fills(0x5310, Some(Theme::light()), || {
        install_text_registry();
        text_field(EditHistory::new(openapp_text::GapBuffer::new())).build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(false),
        "Part C-A: a default TextField on the light window theme must fill its \
         base with the LIGHT text-field surface. Fills: {fills:?}."
    );
}

/// A default `TextField` under a DARK window theme fills its base with the DARK
/// text-field surface — the default path reads the resolved
/// `ctx.app_theme().text_field`, which the rewrite preserves (frame palette IS
/// the resolver fallback).
#[test]
fn text_field_default_dark_base_is_surface_dark() {
    let fills = paint_fills(0x5311, Some(Theme::dark()), || {
        install_text_registry();
        text_field(EditHistory::new(openapp_text::GapBuffer::new())).build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "Part C-A: a default TextField under a DARK window theme must fill its \
         base with the DARK text-field surface (the resolved palette follows \
         the theme). Fills: {fills:?}."
    );
}

/// **RED-FIRST (B7).** A `TextField` that sets ONLY `.focus_style(..)` (base
/// UNSET) under a DARK window theme must fill its base with the DARK text-field
/// surface — the unset `base` slot falls back to the DARK frame palette.
#[test]
fn text_field_focus_style_only_dark_base_falls_back_to_dark_palette() {
    let fills = paint_fills(0x5312, Some(Theme::dark()), || {
        install_text_registry();
        text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .focus_style(bg(HOVER_MARKER))
            .build()
    });
    assert_ne!(
        text_field_base(true),
        text_field_base(false),
        "test-setup invariant: the dark + light text-field surfaces must differ"
    );
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "B7: a TextField with ONLY `.focus_style(..)` set (base unset) under a \
         DARK window theme must fall its unset base back to the DARK text-field \
         palette surface ({:?}), not the stale light seed ({:?}). Got {:?}. \
         Pre-rewire the gate reads the light constructor seed regardless of \
         theme (AP#18: reverting the from_text_field_palette fallback re-REDs \
         this).",
        text_field_base(true),
        text_field_base(false),
        first_fill(&fills),
    );
}

/// A default `TextArea` under a DARK window theme fills its base with the DARK
/// text-field surface (parity; byte-identical across the rewrite).
#[test]
fn text_area_default_dark_base_is_surface_dark() {
    let fills = paint_fills(0x5313, Some(Theme::dark()), || {
        install_text_registry();
        text_area(EditHistory::new(openapp_text::GapBuffer::new())).build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "Part C-A: a default TextArea under a DARK window theme must fill its \
         base with the DARK text-field surface. Fills: {fills:?}."
    );
}

/// **RED-FIRST (B7).** A `TextArea` that sets ONLY `.focus_style(..)` (base
/// UNSET) under a DARK window theme must fall its unset `base` back to the DARK
/// text-field palette.
#[test]
fn text_area_focus_style_only_dark_base_falls_back_to_dark_palette() {
    let fills = paint_fills(0x5314, Some(Theme::dark()), || {
        install_text_registry();
        text_area(EditHistory::new(openapp_text::GapBuffer::new()))
            .focus_style(bg(HOVER_MARKER))
            .build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "B7: a TextArea with ONLY `.focus_style(..)` set (base unset) under a \
         DARK window theme must fall its unset base back to the DARK text-field \
         palette surface ({:?}), not the stale light seed ({:?}). Got {:?}.",
        text_field_base(true),
        text_field_base(false),
        first_fill(&fills),
    );
}

/// A default `RichTextField` under a DARK window theme fills its base with the
/// DARK text-field surface (parity; byte-identical across the rewrite).
#[test]
fn rich_text_field_default_dark_base_is_surface_dark() {
    let fills = paint_fills(0x5315, Some(Theme::dark()), || {
        install_text_registry();
        rich_text_field(StyledString::with_text("", RichStyle::default())).build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "Part C-A: a default RichTextField under a DARK window theme must fill \
         its base with the DARK text-field surface. Fills: {fills:?}."
    );
}

/// **RED-FIRST (B7).** A `RichTextField` that sets ONLY `.focus_style(..)`
/// (base UNSET) under a DARK window theme must fall its unset `base` back to
/// the DARK text-field palette.
#[test]
fn rich_text_field_focus_style_only_dark_base_falls_back_to_dark_palette() {
    let fills = paint_fills(0x5316, Some(Theme::dark()), || {
        install_text_registry();
        rich_text_field(StyledString::with_text("", RichStyle::default()))
            .focus_style(bg(HOVER_MARKER))
            .build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "B7: a RichTextField with ONLY `.focus_style(..)` set (base unset) under \
         a DARK window theme must fall its unset base back to the DARK \
         text-field palette surface ({:?}), not the stale light seed ({:?}). \
         Got {:?}.",
        text_field_base(true),
        text_field_base(false),
        first_fill(&fills),
    );
}

/// A default `RichTextArea` under a DARK window theme fills its base with the
/// DARK text-field surface (parity; byte-identical across the rewrite).
#[test]
fn rich_text_area_default_dark_base_is_surface_dark() {
    let fills = paint_fills(0x5317, Some(Theme::dark()), || {
        install_text_registry();
        rich_text_area(StyledString::with_text("", RichStyle::default())).build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "Part C-A: a default RichTextArea under a DARK window theme must fill \
         its base with the DARK text-field surface. Fills: {fills:?}."
    );
}

/// **RED-FIRST (B7).** A `RichTextArea` that sets ONLY `.focus_style(..)`
/// (base UNSET) under a DARK window theme must fall its unset `base` back to
/// the DARK text-field palette.
#[test]
fn rich_text_area_focus_style_only_dark_base_falls_back_to_dark_palette() {
    let fills = paint_fills(0x5318, Some(Theme::dark()), || {
        install_text_registry();
        rich_text_area(StyledString::with_text("", RichStyle::default()))
            .focus_style(bg(HOVER_MARKER))
            .build()
    });
    assert_eq!(
        first_fill(&fills),
        text_field_base(true),
        "B7: a RichTextArea with ONLY `.focus_style(..)` set (base unset) under \
         a DARK window theme must fall its unset base back to the DARK \
         text-field palette surface ({:?}), not the stale light seed ({:?}). \
         Got {:?}.",
        text_field_base(true),
        text_field_base(false),
        first_fill(&fills),
    );
}
