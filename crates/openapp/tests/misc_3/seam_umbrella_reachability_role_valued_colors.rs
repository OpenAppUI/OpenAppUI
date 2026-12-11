//! **Umbrella reachability — role-valued colours (card `role-valued-colors`,
//! half 2).**
//!
//! The card's whole payoff is that an app writes `.color(ColorRole::Primary)`
//! and the colour follows the theme that PAINTS it. An app that depends on the
//! `openapp` umbrella alone — the doctrine: it never names `openapp-style`
//! directly — could not write that line: `ColorRole`, `ThemeColor`,
//! `IntoThemeColor`, `Background`, `IntoBackground`, `ResolvedBorder`,
//! `ResolvedOutline`, `ShadowStyle`, `IntoShadowStyle` (and `Outline` itself,
//! a gap older than this card) were
//! public in `openapp-style` and absent from the umbrella. Found by
//! openapp-65 while closing the same gap for `GroundRole` / `WashScale`.
//!
//! Every name below is imported through `openapp::` ONLY. RED at base: the
//! `use` fails to resolve (E0432) — a compile failure, the strongest red this
//! family has. GREEN once the umbrella re-exports them (same commit).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp::paint::Shadow;
use openapp::{
    button, container, Background, Border, BorderStyle, Color, ColorRole, IntoBackground,
    IntoShadowStyle, IntoThemeColor, MaybeSignal, Outline, Point, ResolvedBorder, ResolvedOutline,
    ShadowStyle, Signal, SignalScope, Styled, Theme, ThemeColor, WidgetApp,
};

// ── on_main singleton-worker serializer (verbatim house idiom). ─────────────

use openapp_test_worker::on_main;

/// Every half-2 value type resolves through the umbrella, and resolves to the
/// READING theme: the same declaration yields the light theme's colour under
/// the light theme and the dark theme's under the dark one.
#[test]
fn role_valued_declarations_resolve_through_the_umbrella_to_the_reading_theme() {
    let (light, dark) = (Theme::light(), Theme::dark());

    let ink = ThemeColor::from(ColorRole::OnBackground);
    assert_eq!(ink.resolve(&light), light.on_background);
    assert_eq!(ink.resolve(&dark), dark.on_background);
    assert_ne!(
        light.on_background, dark.on_background,
        "setup: the poles differ"
    );

    let fill = Background::from(ColorRole::Surface);
    assert!(matches!(fill.resolve(&light), openapp::Paint::Solid(c) if c == light.surface));
    assert!(matches!(fill.resolve(&dark), openapp::Paint::Solid(c) if c == dark.surface));

    let border: ResolvedBorder = Border::solid(1.0, ColorRole::OnBackground).resolve(&dark);
    assert_eq!(border.color, dark.on_background);
    assert!(border.is_visible());
    let dashed = Border::new(2.0, BorderStyle::Dashed, ColorRole::Primary);
    assert_eq!(dashed.resolve(&light).color, light.primary);

    let ring: ResolvedOutline = Outline::new(2.0, 1.0, ColorRole::OnBackground).resolve(&light);
    assert_eq!(ring.color, light.on_background);
    assert!(ring.is_visible());

    // A shadow's DECLARATION is `ShadowStyle`; it resolves to the paint
    // crate's `Shadow` of the reading theme.
    let lift = ShadowStyle::new(Point::new(0.0, 2.0), 4.0, 0.0, ColorRole::OnBackground);
    let painted: Shadow = lift.resolve(&dark);
    assert_eq!(painted.color, dark.on_background);
    assert_eq!(lift.resolve(&light).color, light.on_background);

    // A literal stays a literal under every theme.
    let literal = ThemeColor::from(Color::rgb(0x12, 0x34, 0x56));
    assert_eq!(literal.resolve(&dark), Color::rgb(0x12, 0x34, 0x56));
}

/// The two doors are nameable as BOUNDS, so an app can write its own
/// role-capable builder on top of the umbrella — and `MaybeSignal::map`, the
/// peekable projection they are built on, is reachable through the umbrella's
/// `MaybeSignal`.
#[test]
fn the_colour_doors_are_nameable_bounds_through_the_umbrella() {
    fn app_ink(value: impl IntoThemeColor) -> MaybeSignal<ThemeColor> {
        value.into_theme_color()
    }
    fn app_fill(value: impl IntoBackground) -> MaybeSignal<Background> {
        value.into_background()
    }
    fn app_shadow(value: impl IntoShadowStyle) -> MaybeSignal<ShadowStyle> {
        value.into_shadow_style()
    }
    let t = Theme::light();
    assert_eq!(app_ink(ColorRole::Primary).peek().resolve(&t), t.primary);
    assert_eq!(
        app_ink(Color::rgb(1, 2, 3)).peek().resolve(&t),
        Color::rgb(1, 2, 3)
    );
    assert!(matches!(
        app_fill(ColorRole::Surface).peek().resolve(&t),
        openapp::Paint::Solid(c) if c == t.surface
    ));
    // Every pre-card literal `Shadow` still fits the shadow door.
    assert_eq!(app_shadow(Shadow::NONE).peek(), ShadowStyle::NONE);
    let doubled = MaybeSignal::value(21).map(|n| n * 2);
    assert_eq!(doubled.peek(), 42);
}

/// The call site the card exists for, written umbrella-only: a widget's
/// colour, background, border, shadow and outline builders each take a ROLE —
/// plain and bound to a signal. Each on a widget that PAINTS it: a container
/// has no focus ring (it rejects `.outline(..)`), a push button has no border
/// band or shadow, so the ring goes on the button.
#[test]
fn a_widget_takes_roles_at_every_colour_builder_through_the_umbrella() {
    on_main(|| {
        SignalScope::new().run(|| {
            let app = WidgetApp::new(|| {
                let _ = button("Ring")
                    .color(ColorRole::OnPrimary)
                    .background(ColorRole::Primary)
                    .outline(Outline::new(2.0, 1.0, ColorRole::Primary));
                let _ = container()
                    .color(ColorRole::OnBackground)
                    .background(ColorRole::Surface)
                    .border(Border::solid(1.0, ColorRole::Primary))
                    .shadow(ShadowStyle::new(
                        Point::new(0.0, 2.0),
                        4.0,
                        0.0,
                        ColorRole::OnBackground,
                    ));
                // An app swapping a ROLE at runtime.
                let role: Signal<ThemeColor> = Signal::new(ColorRole::Error.into());
                let _ = container().color(role.clone()).background(role);
                WidgetApp::root(container())
            });
            drop(app);
        });
    });
}
