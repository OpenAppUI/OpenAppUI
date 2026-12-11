//! **w2 — pseudo-states recolor COHERENTLY over the SCOPED palette, driven by
//! REAL arena pseudo-bit paths (`SPEC.md` §Witness plan w2 / §Q2 D1).**
//!
//! A default `Button` inside a `with_theme` scope, hovered via a genuine
//! `Runtime::dispatch_event(MouseMove)` (the arena HOVER bit — NOT a synthetic
//! state), paints the SCOPED palette's `apply_pseudo_states` output: its
//! background stays the scope's DISTINCT base fill (channel 2 — the hover
//! overlay is opacity-only for Primary) AND its body composites through the
//! hover overlay's `opacity` layer. The un-hovered control paints the same
//! scoped fill with NO opacity layer.
//!
//! # Band-aid immunity
//!
//! Two REAL recorded observables from a genuine paint pass: the `Button`
//! background `FillRrect { paint: Paint::Solid(_) }` (must be the SCOPED base,
//! not the window blue → kills a channel-2-unswapped impl) and the
//! `PushLayer { opacity }` the hover overlay opens (present when hovered,
//! absent at rest → proves the REAL HOVER arena bit engaged the SCOPED
//! palette's `apply_pseudo_states`). The hover bit is asserted through
//! `arena.pseudo_state_bits`, not synthesized. Expected values via the public
//! resolver.
//!
//! # RED-first (pre-bracket) evidence
//!
//! Authored before the `paint_subtree` scope bracket: with it absent the hovered
//! button paints the WINDOW palette blue, so `hover_recolors_over_scoped_palette`
//! fails its scoped-fill assertion.
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the channel-2 half of the bracket (the `ctx.app_theme`
//!   `std::mem::replace`) re-REDs `hover_recolors_over_scoped_palette`: the
//!   hovered fill falls back to the window blue.
//! - The `PushLayer` opacity arm re-REDs if the hover overlay stops applying
//!   over the scoped palette (a broken `resolve_style_slots`/pseudo path).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, ScopedTheme,
    StyleSlots, Theme, ThemeSpec,
};

fn primary_fallback(theme: &openapp_style::Theme) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(theme, openapp_style::ButtonVariantKind::Primary)
}
use openapp_widget::{pseudo, Runtime};
use openapp_widgets::{button, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 120.0,
};
const CENTER: Point = Point::new(100.0, 60.0);

const DISTINCT_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);

fn scope_spec() -> ThemeSpec {
    ThemeSpec::from(Theme::light()).with_primary(DISTINCT_PRIMARY)
}

fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

/// The resolved (background, opacity) a default Button paints for the given root
/// + palette + pseudo-states, via the PUBLIC resolver the Button calls.
fn button_paint(
    root: &ComputedStyle,
    theme: &openapp_style::Theme,
    states: PseudoStates,
) -> (Color, Color) {
    let computed = resolve_style_slots(
        root,
        &StyleSlots::default(),
        &primary_fallback(theme),
        AccessibilityPreferences::default(),
        states,
    );
    // Card `w3-13`: a pointer state is a LAYER over the fill, not an opacity
    // dim, so what this witness reads for the hovered case is the layer. The
    // INVARIANT is unchanged and is the reason the arm exists: a scoped
    // button's hover must be drawn from the SCOPE's palette, never the
    // window's.
    (solid(&computed.fill(theme)), computed.wash_ink(theme))
}

fn first_fill(painter: &MockPainter) -> Color {
    for c in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(color),
            ..
        } = c
        {
            return *color;
        }
    }
    panic!(
        "expected a Button FillRrect; recorded = {:?}",
        painter.calls
    );
}

/// The SECOND rounded fill on the button's silhouette — the state layer.
///
/// Card `w3-13` paints a pointer state as a second source-over op on the same
/// rrect rather than as a group-opacity layer, so this is where the hover is
/// now observable in the op stream. Fully transparent when the widget is in no
/// pointer state, and then there is no second op at all.
fn state_layer_fill(painter: &MockPainter) -> Color {
    let mut fills = painter.calls.iter().filter_map(|c| match c {
        PaintCall::FillRrect {
            paint: Paint::Solid(color),
            ..
        } => Some(*color),
        _ => None,
    });
    let _first = fills.next();
    fills
        .next()
        .unwrap_or(openapp_paint::Color::from_rgba_u32(0))
}

#[allow(dead_code)]
fn push_layer_opacity(painter: &MockPainter) -> Option<f32> {
    painter.calls.iter().find_map(|c| match c {
        PaintCall::PushLayer { opacity } => Some(*opacity),
        _ => None,
    })
}

#[test]
fn hover_recolors_over_scoped_palette() {
    let (rest, hovered) = on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70002).unwrap()));
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(with_theme(scope_spec(), button("B"))));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);

        // Resolve the scoped Button's arena id (the scope's single child).
        let mut kids: Vec<WidgetId> = Vec::new();
        runtime.arena().get(root).unwrap().children(&mut kids);
        let btn = kids[0];

        // ── At rest (no pseudo bits). ──
        assert_eq!(
            runtime.arena().pseudo_state_bits(btn),
            0,
            "w2: fresh button must have zero pseudo bits"
        );
        let mut p_rest = MockPainter::new();
        runtime.paint(&mut p_rest as &mut dyn Painter);

        // ── Real HOVER via runtime dispatch (arena bit, not synthetic). ──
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
            "w2: MouseMove over the scoped button must set the arena HOVER bit \
             (the real runtime pseudo path). If unset, the center point missed \
             the button's committed bounds."
        );
        let mut p_hover = MockPainter::new();
        runtime.paint(&mut p_hover as &mut dyn Painter);

        drop(runtime);
        SignalRuntime::flush();
        (
            (first_fill(&p_rest), state_layer_fill(&p_rest)),
            (first_fill(&p_hover), state_layer_fill(&p_hover)),
        )
    });

    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let (exp_base_bg, _exp_base_op) =
        button_paint(&scoped.root, &scoped.theme, PseudoStates::default());
    let (exp_hover_bg, exp_hover_op) = button_paint(
        &scoped.root,
        &scoped.theme,
        PseudoStates::new().with_hover(true),
    );
    let window_base_bg = button_paint(
        &ComputedStyle::from_theme(&Theme::light()),
        &Theme::light(),
        PseudoStates::default(),
    )
    .0;

    // Setup invariants: the scoped fill differs from the window blue, and the
    // hover overlay actually opens an opacity layer (< 1.0).
    assert_ne!(
        exp_base_bg, window_base_bg,
        "w2 setup — scoped fill must differ"
    );
    assert!(
        exp_hover_op.a() > 0,
        "w2 setup — the scoped Primary hover must lay a VISIBLE layer ({exp_hover_op:?})"
    );

    let (rest_bg, rest_op) = rest;
    let (hover_bg, hover_op) = hovered;

    // Channel-2 coherence: BOTH rest + hover paint the SCOPED base fill (the
    // hover overlay is opacity-only), never the window blue.
    assert_eq!(
        rest_bg, exp_base_bg,
        "w2: at-rest scoped button must paint the SCOPED base {exp_base_bg:?}, \
         got {rest_bg:?}."
    );
    assert_eq!(
        hover_bg, exp_hover_bg,
        "w2: hovered scoped button must paint the SCOPED palette's \
         apply_pseudo_states background {exp_hover_bg:?} (NOT the window blue \
         {window_base_bg:?}). Got {hover_bg:?}. If it is the window color, the \
         channel-2 bracket is missing / reverted (AP#18)."
    );

    // Pseudo-state application: the REAL hover bit laid the scoped hover LAYER;
    // at rest there is none. The layer's ink comes from the SCOPE's own
    // `on_*` pair, which is what makes this a scope-coherence witness rather
    // than a "something changed" one.
    assert_eq!(
        rest_op,
        openapp_paint::Color::from_rgba_u32(0),
        "w2: an at-rest button lays NO layer; got {rest_op:?}."
    );
    assert_eq!(
        hover_op, exp_hover_op,
        "w2: the hovered scoped button must lay the SCOPED palette's hover layer \
         {exp_hover_op:?}. Got {hover_op:?} — the real HOVER arena bit did not \
         engage the scoped palette's apply_pseudo_states."
    );
}
