//! **w3 — explicit per-widget styling WINS over the scope; `Some(default)`
//! suppresses a themed overlay (`SPEC.md` §Witness plan w3 / §Q3).**
//!
//! Precedence (SPEC §Q3): an explicit `.style(X)` slot REPLACES the scoped
//! themed slot for that state, so inside a scope a `.style(bg(EXPLICIT))` button
//! paints EXPLICIT (not the scoped base, not the window base), while a default
//! sibling in the SAME scope still paints the scoped base. A hover slot with
//! opacity's explicit none (`Style { opacity: Some(1.0), .. }`) SUPPRESSES the
//! themed hover dim (a user slot overlays the themed one per field): a hovered
//! such button opens NO opacity layer, unlike a default scoped button (whose
//! scoped Primary hover opens `opacity 0.85` — pinned by w2).
//!
//! # Band-aid immunity
//!
//! REAL recorded fills / push-layers from a genuine paint pass. EXPLICIT is a
//! pure color unlike any palette anchor, so a fill matching it proves the
//! explicit slot drove the paint. The scope acts ONLY through the theme
//! channels and never writes widget slots, so explicit-wins holds by
//! construction — this witness pins it against a regression that lets the scope
//! overwrite an explicit slot. Expected values via the public resolver.
//!
//! # RED-first (pre-bracket) evidence
//!
//! Authored before the `paint_subtree` scope bracket: with it absent the default
//! sibling paints the WINDOW blue, so `explicit_base_wins_default_sibling_scoped`
//! fails its scoped-sibling assertion. (The EXPLICIT arm is scope-independent
//! and green throughout — explicit slots never consult the scope.)
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the channel-2 half of the bracket re-REDs
//!   `explicit_base_wins_default_sibling_scoped`: the default sibling falls back
//!   to the window blue.
//! - Reverting the `resolve_style_slots` per-slot `slots.X.or(fallback.X)`
//!   override (so an explicit slot no longer replaces the palette) re-REDs the
//!   EXPLICIT assertion.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, ScopedTheme, Style,
    StyleSlots, Styleable, Theme, ThemeSpec,
};

fn primary_fallback(theme: &openapp_style::Theme) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(theme, openapp_style::ButtonVariantKind::Primary)
}
use openapp_widget::{pseudo, Runtime};
use openapp_widgets::{button, column, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 160.0,
};
const CENTER: Point = Point::new(100.0, 80.0);

const DISTINCT_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);
const EXPLICIT: Color = Color::rgb(0x77, 0x22, 0xEE);

fn scope_spec() -> ThemeSpec {
    ThemeSpec::from(Theme::light()).with_primary(DISTINCT_PRIMARY)
}

fn bg(color: Color) -> Style {
    Style::default().with_background(color)
}

fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

fn scoped_base_bg() -> Color {
    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    base_button_bg(&scoped.root, &scoped.theme)
}

fn base_button_bg(root: &ComputedStyle, theme: &openapp_style::Theme) -> Color {
    let computed = resolve_style_slots(
        root,
        &StyleSlots::default(),
        &primary_fallback(theme),
        AccessibilityPreferences::default(),
        PseudoStates::default(),
    );
    solid(&computed.fill(theme))
}

fn fillrrect_solids(painter: &MockPainter) -> Vec<Color> {
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

fn push_layer_opacity(painter: &MockPainter) -> Option<f32> {
    painter.calls.iter().find_map(|c| match c {
        PaintCall::PushLayer { opacity } => Some(*opacity),
        _ => None,
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Explicit `.style(bg(EXPLICIT))` wins over the scope; the default sibling in
// the SAME scope stays scoped.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn explicit_base_wins_default_sibling_scoped() {
    let solids = on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70031).unwrap()));
        // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
        let tree = runtime.scope_run(|| {
            with_theme(
                scope_spec(),
                column()
                    .child(button("Explicit").style(bg(EXPLICIT)))
                    .child(button("Default")),
            )
        });
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        drop(runtime);
        SignalRuntime::flush();
        fillrrect_solids(&painter)
    });

    let scoped_base = scoped_base_bg();
    let window_base = base_button_bg(&ComputedStyle::from_theme(&Theme::light()), &Theme::light());
    assert_ne!(
        EXPLICIT, scoped_base,
        "w3 setup — EXPLICIT must differ from scoped base"
    );
    assert_ne!(
        scoped_base, window_base,
        "w3 setup — scoped base must differ from window"
    );

    assert!(
        solids.contains(&EXPLICIT),
        "w3: the `.style(bg(EXPLICIT))` button must paint EXPLICIT {EXPLICIT:?} — \
         explicit slots WIN over the scope. Recorded = {solids:?}."
    );
    assert!(
        solids.contains(&scoped_base),
        "w3: the default sibling in the SAME scope must paint the SCOPED base \
         {scoped_base:?} (not the window blue {window_base:?}). Recorded = \
         {solids:?}. If the window color appears here instead, the channel-2 \
         bracket is missing / reverted (AP#18)."
    );
    assert!(
        !solids.contains(&window_base),
        "w3: NO button should paint the window blue {window_base:?} — the whole \
         column is inside the scope. Recorded = {solids:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// A hover slot with opacity's explicit none (`Some(1.0)`) SUPPRESSES the themed
// hover dim: hovering the button opens NO opacity layer (vs the scoped
// Primary's 0.85 — w2). A user slot overlays the themed one per field
// (state-slot-overlay), so removal is field-wise.
// ─────────────────────────────────────────────────────────────────────────
/// The hover slot that removes the themed hover dim: opacity's explicit none.
fn no_hover_dim() -> Style {
    Style::default().with_opacity(1.0)
}

#[test]
fn explicit_none_hover_suppresses_overlay() {
    let (fill, layer) = on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70032).unwrap()));
        // phase7.3 — construction is SESSION-ONLY (ADR §3.1).
        let tree =
            runtime.scope_run(|| with_theme(scope_spec(), button("B").hover_style(no_hover_dim())));
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);

        let mut kids: Vec<WidgetId> = Vec::new();
        runtime.arena().get(root).unwrap().children(&mut kids);
        let btn = kids[0];

        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: CENTER,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime.arena().pseudo_state_bits(btn) & pseudo::HOVER,
            pseudo::HOVER,
            "w3: MouseMove must set the real HOVER bit"
        );
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        drop(runtime);
        SignalRuntime::flush();
        let fill = fillrrect_solids(&painter);
        (fill, push_layer_opacity(&painter))
    });

    // The scoped Primary hover overlay (were it NOT suppressed) would open an
    // opacity < 1.0 layer — pinned distinct by w2. The hover slot's explicit
    // opacity none overlays that field, so no layer opens.
    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let suppressed_hover_op = resolve_style_slots(
        &scoped.root,
        &StyleSlots::default().with_hover(no_hover_dim()).into(),
        &primary_fallback(&scoped.theme),
        AccessibilityPreferences::default(),
        PseudoStates::new().with_hover(true),
    )
    .opacity;
    assert_eq!(
        suppressed_hover_op, 1.0,
        "w3 setup — a hover slot with `opacity: Some(1.0)` must suppress the \
         themed opacity overlay (resolver opacity 1.0)"
    );

    assert!(
        fill.contains(&scoped_base_bg()),
        "w3: the button still paints the SCOPED base {:?} (suppression touches \
         only the hover overlay). Recorded = {fill:?}.",
        scoped_base_bg()
    );
    assert_eq!(
        layer, None,
        "w3: `.hover_style(Style {{ opacity: Some(1.0), .. }})` must SUPPRESS the \
         scoped Primary hover dim — a hovered such button opens NO opacity \
         layer. Got {layer:?}. If Some(0.85), the explicit none did not \
         overlay the themed hover opacity (AP#18)."
    );
}
