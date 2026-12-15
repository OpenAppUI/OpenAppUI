//! **w1 — `with_theme` re-roots BOTH cascade channels for its subtree
//! (`docs/build/with_theme/SPEC.md` §Witness plan w1 + [N4]).**
//!
//! A default (un-styled) `Button` painted INSIDE a `with_theme(spec, …)` scope
//! paints the SCOPED per-variant palette (channel 2 — `ctx.app_theme().buttons`),
//! while an out-of-scope sibling in the SAME frame paints the WINDOW palette.
//! The [N4] arm pins channel 1: a leaf that reads `ctx.theme.ink(ctx.app_theme())` inside the
//! scope observes the scope's `on_background`, an out-of-scope sibling the
//! window's. Both expected values are computed through the public resolver
//! (`ScopedTheme::resolve` + the theme's derived button palette), never
//! hardcoded.
//!
//! # Band-aid immunity
//!
//! The observable is the REAL recorded fill from a genuine `Runtime::paint`
//! pass: the `Button`'s background `FillRrect { paint: Paint::Solid(_) }`
//! (channel 2) and a leaf probe's captured `ctx.theme.ink(ctx.app_theme())` (channel 1) — both
//! struct-field VALUE reads on the production paint path, never a return value /
//! trace / NextWake proxy. A channel-2-unswapped ("cascade-only") impl paints
//! the scoped button with the WINDOW palette → the fill set omits the scoped
//! color → RED. A channel-1-unswapped impl leaves the probe reading the window
//! color → RED.
//!
//! # RED-first (pre-bracket) evidence
//!
//! Authored against the `ThemeScope` widget + `theme_scope()` hook BEFORE the
//! `paint_subtree` dual-channel bracket existed. With the hook returning
//! `Some(_)` but the bracket absent, `ctx.app_theme` / `ctx.theme` stay the
//! window values for the scoped subtree, so `recolors_default_chrome` fails
//! with the scoped button painting the window blue (fill set = [window, window],
//! missing the scoped color) and `recolors_default_text_color` fails with the
//! scoped probe reading the window color.
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the channel-2 half of the `paint_subtree` scope bracket (the
//!   `ctx.app_theme` `std::mem::replace` install) re-REDs
//!   `recolors_default_chrome`: the scoped button falls back to the window
//!   palette.
//! - Reverting the channel-1 half (using `parent_computed` instead of the
//!   scope's `root` as the cascade parent) re-REDs `recolors_default_text_color`:
//!   the scoped probe reads the window `on_background`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, ScopedTheme,
    StyleSlots, Theme, ThemeSpec,
};

fn primary_fallback(theme: &openapp_style::Theme) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(theme, openapp_style::ButtonVariantKind::Primary)
}
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{button, column, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A viewport comfortably containing a small column of chrome.
const VIEWPORT: Size = Size {
    width: 240.0,
    height: 160.0,
};

// A distinct pure primary role — unlike any framework palette anchor — so the
// derived scoped button fill cannot coincide with the window's default blue.
const DISTINCT_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);
// A distinct pure on_background (text) role for the channel-1 arm.
const DISTINCT_TEXT: Color = Color::rgb(0xCC, 0x33, 0x77);

/// The scope's spec: a light-family theme re-pointed at a DISTINCT primary
/// (channel 2 — button fill) AND a DISTINCT on_background (channel 1 — text).
fn scope_spec() -> ThemeSpec {
    ThemeSpec::from(Theme::light())
        .with_primary(DISTINCT_PRIMARY)
        .with_on_background(DISTINCT_TEXT)
}

/// Extract the solid `Color` from a `Paint`; panics on any non-solid paint so a
/// gradient/image regression surfaces loudly rather than passing vacuously.
fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

/// The exact background a default `Button` (Primary, base state, no explicit
/// slots) paints for the given cascade root + palette — reproduced through the
/// PUBLIC resolver the Button itself calls (`resolve_style_slots` over
/// `StyleSlots::from_palette(palette)`). Background does not inherit, so the
/// `parent` root only needs to be a valid `ComputedStyle`.
fn base_button_bg(root: &ComputedStyle, theme: &openapp_style::Theme) -> Color {
    let fallback = primary_fallback(theme);
    let computed = resolve_style_slots(
        root,
        &StyleSlots::default(),
        &fallback,
        AccessibilityPreferences::default(),
        PseudoStates::default(),
    );
    solid(&computed.fill(theme))
}

/// Every solid `FillRrect` fill color in the recorded stream, in paint order.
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

/// Mount `root_widget` as the runtime root, lay out at [`VIEWPORT`], run a
/// genuine `Runtime::paint` into a capturing `MockPainter`, and return it.
/// MUST be called on the singleton worker (inside an [`on_main`] block) — it
/// touches the main-thread-pinned signals runtime.
fn render(seed: u64, build: impl FnOnce() -> Box<dyn Widget>) -> MockPainter {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY (ADR §3.1): the tree builds
    // under the runtime's ambient build scope, then inserts.
    let root_widget = runtime.scope_run(build);
    let (root, _h) = runtime.insert_dyn_scoped(root_widget);
    runtime.set_root(root);
    runtime.layout(VIEWPORT);

    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    drop(runtime);
    SignalRuntime::flush();
    painter
}

// ─────────────────────────────────────────────────────────────────────────
// Channel 2 — the scoped default Button paints the SCOPED per-variant palette;
// the out-of-scope sibling paints the WINDOW palette; same frame.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn recolors_default_chrome() {
    let painter = on_main(|| {
        render(0x71001, || {
            Box::new(
                column()
                    .child(with_theme(scope_spec(), button("Scoped")))
                    .child(button("Window")),
            )
        })
    });

    // Expected values via the PUBLIC resolver — never hardcoded.
    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let window = Theme::light();
    let window_root = ComputedStyle::from_theme(&window);
    let expected_scoped = base_button_bg(&scoped.root, &scoped.theme);
    let expected_window = base_button_bg(&window_root, &window);

    assert_ne!(
        expected_scoped, expected_window,
        "w1 setup invariant — the DISTINCT-primary scope must derive a button \
         fill ({expected_scoped:?}) different from the window's default blue \
         ({expected_window:?})."
    );

    let solids = fillrrect_solids(&painter);
    assert!(
        solids.contains(&expected_scoped),
        "w1 (channel 2): the scoped default Button must paint the SCOPED palette \
         fill {expected_scoped:?}. Recorded FillRrect solids = {solids:?}. If the \
         scoped button painted the window blue instead, the paint_subtree \
         channel-2 (ctx.app_theme) bracket is missing / reverted (AP#18)."
    );
    assert!(
        solids.contains(&expected_window),
        "w1 (channel 2): the out-of-scope sibling Button must paint the WINDOW \
         palette fill {expected_window:?}. Recorded FillRrect solids = {solids:?}. \
         If absent, the bracket leaked the scope past its subtree (restore \
         missing)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// [N4] Channel 1 — a leaf reading `ctx.theme.ink(ctx.app_theme())` inside the scope observes
// the scope's `on_background`; the out-of-scope sibling observes the window's.
// ─────────────────────────────────────────────────────────────────────────

/// A leaf probe recording the `ctx.theme.ink(ctx.app_theme())` it consumes (channel 1) into a
/// shared spy cell, then drawing a fill so its paint body is genuine output.
struct ColorProbe {
    observed: Rc<Cell<Option<Color>>>,
}

impl Renderable for ColorProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.observed.set(Some(ctx.theme.ink(ctx.app_theme())));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())));
    }
}

impl Widget for ColorProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "W1ColorProbe"
    }

    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: 30.0,
                    height: 18.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

#[test]
fn recolors_default_text_color() {
    // The whole flow runs on the singleton worker (the spy `Rc`s are non-Send,
    // so they are minted + read INSIDE `on_main`; only the `Copy` colors cross
    // the boundary out — the seam_p58 pattern).
    let (scoped_color, window_color) = on_main(|| {
        let scoped_spy: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
        let window_spy: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
        let _painter = render(0x71002, || {
            Box::new(
                column()
                    .child(with_theme(
                        scope_spec(),
                        ColorProbe {
                            observed: Rc::clone(&scoped_spy),
                        },
                    ))
                    .child(ColorProbe {
                        observed: Rc::clone(&window_spy),
                    }),
            )
        });
        (
            scoped_spy
                .get()
                .expect("w1 [N4]: the scoped ColorProbe must have painted"),
            window_spy
                .get()
                .expect("w1 [N4]: the out-of-scope ColorProbe must have painted"),
        )
    });

    // Expected scoped channel-1 color via the public resolver: the scope's
    // cascade root color == the resolved theme's on_background.
    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let expected_scoped = scoped.root.ink(&scoped.theme);
    assert_eq!(
        expected_scoped, DISTINCT_TEXT,
        "w1 [N4] setup — the scope's root color must be its DISTINCT on_background."
    );
    assert_eq!(
        scoped_color, expected_scoped,
        "w1 [N4] (channel 1): a leaf inside the scope must read the SCOPED \
         on_background {expected_scoped:?} through ctx.theme.ink(ctx.app_theme()). Got \
         {scoped_color:?}. If it is the window color, the cascade re-root (the \
         channel-1 half of the paint_subtree bracket) is missing / reverted \
         (AP#18)."
    );
    assert_ne!(
        window_color, expected_scoped,
        "w1 [N4] (channel 1): the out-of-scope sibling must NOT read the scoped \
         color {expected_scoped:?} — the bracket must restore the window cascade \
         root for the trailing sibling. Got {window_color:?}."
    );
}
