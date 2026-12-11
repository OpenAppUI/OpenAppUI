//! **w11 — a `with_theme` scope's channels survive the STICKY-ON-SCROLL
//! deferred repaint (`docs/build/with_theme/SPEC.md` §Witness plan w11 +
//! §Popup & window semantics + §Mechanism item 5 sticky).**
//!
//! A sticky header inside a `with_theme(scope, …)` scope inside a
//! [`openapp_widgets::ScrollArea`] is NOT painted inline — the runtime's
//! sticky-on-scroll v1 mechanism DEFERS it (records it on the enclosing
//! viewport's frame) and repaints it after the viewport's in-flow content,
//! under a `+pin_y` translate. That deferred `paint_subtree` runs from the
//! ScrollArea's own frame — which is OUTSIDE the scope node's `paint_subtree`
//! bracket: by drain time the ThemeScope has already RESTORED both channels to
//! the window theme (the scope-inside-viewport ordering the ADVERSARY names in
//! Lens 3). So the deferred repaint must re-install the scope's channels from
//! the values captured at RECORD time.
//!
//! Channel 1 (the cascade root) is already carried: `try_defer_sticky` records
//! the sticky node's `parent_computed` (scope-rooted when the sticky sits in a
//! scope) and the drain passes it back as `paint_subtree`'s `parent_computed`.
//! Channel 2 (`ctx.app_theme`) is the C8 fix: the sticky record tuple grows the
//! current `ctx.app_theme` `Rc`, and the drain re-installs it around the
//! deferred `paint_subtree` (SPEC §Mechanism item 5 "sticky deferral").
//!
//! # Observables (band-aid-immune, all real production-path state)
//!
//! Scene: `scroll_area(column(FILLER, with_theme(scope, sticky(column(button,
//! ColorProbe))), FILLER))`. The scope re-points primary → `DISTINCT_PRIMARY`
//! (channel 2 — the default `Button`'s base fill via `ctx.app_theme().buttons`)
//! AND on_background → `DISTINCT_TEXT` (channel 1 — a leaf's `ctx.theme.ink(ctx.app_theme())`).
//! The whole sticky subtree paints ONLY through the deferred repaint (the
//! inline path returns early at `try_defer_sticky`), so every recorded fill /
//! probe read below is the deferred-repaint output.
//!
//! - **Channel 2 (the C8 fix):** the sticky `Button`'s base `FillRrect` solid
//!   == the SCOPED palette base (`buttons.primary.base` over `DISTINCT_PRIMARY`),
//!   never the window blue. RED without the record's `app_theme` carry: the
//!   drain repaints with the window `ctx.app_theme` → the button paints the
//!   window palette → the scoped fill is absent + the window fill present.
//! - **Channel 1 (already carried, regression arm):** the `ColorProbe` inside
//!   the sticky reads `DISTINCT_TEXT` through `ctx.theme.ink(ctx.app_theme())`. GREEN even
//!   pre-C8 (channel 1 rides the recorded `parent_computed`); pinned here so a
//!   future refactor that drops the channel-1 carry re-REDs.
//!
//! # RED-first evidence (pre-C8 sticky `app_theme` carry)
//!
//! Authored + run against the C6/C7 tree (scope bracket present in the connected
//! walk, sticky record tuple carrying ONLY `(WidgetId, ComputedStyle)`). The
//! channel-2 arm fails: the deferred `Button` paints the WINDOW primary base
//! (recorded FillRrect solids contain the window blue, NOT the scoped
//! `DISTINCT_PRIMARY`-derived fill). The channel-1 arm passes (parent_computed
//! carry predates C8).
//!
//! # AP#18 (revert-replay)
//!
//! - Revert the C8 sticky-record channel-2 carry (drop the `Rc<Theme>` field
//!   from `StickyFrame::deferred` / the `try_defer_sticky` capture / the drain
//!   re-install in `runtime.rs`) ⇒ `channel_2_button_palette_survives_deferral`
//!   re-REDs (the deferred button falls back to the window palette).
//! - Revert the channel-1 `parent_computed` carry (drain passes the window root
//!   instead of the recorded `sticky_parent_computed`) ⇒
//!   `channel_1_cascade_root_survives_deferral` re-REDs.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test guard_theme_scope_sticky_deferral
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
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
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{button, column, container, scroll_area, sticky, with_theme, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A viewport SMALLER than the content column so the ScrollArea is a genuine
// scroll viewport (its `scroll_offset()` is `Some`, opening the sticky
// deferral frame that defers + repaints the sticky subtree).
const VIEWPORT: Size = Size {
    width: 260.0,
    height: 200.0,
};

// A distinct pure primary role (channel 2 — the button base fill) unlike any
// framework anchor, so the scoped button fill cannot coincide with the
// window's default blue.
const DISTINCT_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);
// A distinct pure on_background (channel 1 — a leaf's text color).
const DISTINCT_TEXT: Color = Color::rgb(0xCC, 0x33, 0x77);
// Filler backdrop colors, distinct from both button bases (so the negative
// channel-2 assertion cannot be fooled by a filler fill).
const FILLER_A: Color = Color::rgb(0x22, 0x22, 0x22);
const FILLER_B: Color = Color::rgb(0x44, 0x44, 0x44);

/// The scope's spec: light-family, re-pointed at a DISTINCT primary (channel 2)
/// AND a DISTINCT on_background (channel 1).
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
/// slots) paints for the given palette — reproduced through the PUBLIC resolver
/// the Button itself calls (`resolve_style_slots` over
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

/// A fixed-height full-width solid-colored box (a real `Container`) — a scroll
/// filler so the content column overflows the viewport.
fn filler(color: Color, h: f32) -> openapp_widgets::Container {
    container()
        .width(Dimension::Px(VIEWPORT.width))
        .height(Dimension::Px(h))
        .background(Paint::Solid(color))
}

/// A leaf recording the `ctx.theme.ink(ctx.app_theme())` it consumes (channel 1) into a shared
/// spy cell, then drawing a fill so its paint body is genuine output.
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
        "W11ColorProbe"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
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

/// Mount `root_widget`, lay out at [`VIEWPORT`], run a genuine `Runtime::paint`
/// into a capturing `MockPainter`, and return it. MUST be called on the
/// singleton worker (inside an [`on_main`] block).
fn render(seed: u64, build: impl FnOnce() -> Box<dyn Widget>) -> MockPainter {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    // phase7.3 — construction is SESSION-ONLY (ADR §3.1): the scene builds
    // under the runtime's ambient build scope, then inserts.
    let root_widget = runtime.scope_run(build);
    let (root, _h) = runtime.insert_dyn_scoped(root_widget);
    runtime.set_root(root);
    // Single all-dirty first frame: `ScrollArea::scroll_offset()` is always
    // `Some`, so this one paint opens the sticky deferral frame and the whole
    // sticky subtree renders via the deferred repaint (never inline).
    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    drop(runtime);
    SignalRuntime::flush();
    painter
}

/// Build the scene: `scroll_area(column(FILLER_A, with_theme(scope,
/// sticky(column(button, ColorProbe))), FILLER_B))`. The scoped sticky subtree
/// paints ONLY through the deferred repaint.
fn scene(ch1_spy: Rc<Cell<Option<Color>>>) -> Box<dyn Widget> {
    let sticky_body = column()
        .child(button("Sticky"))
        .child(ColorProbe { observed: ch1_spy });
    let content = column()
        .gap(0.0)
        .child(filler(FILLER_A, 100.0))
        .child(with_theme(scope_spec(), sticky(sticky_body)))
        .child(filler(FILLER_B, 300.0));
    Box::new(scroll_area(content))
}

// ─────────────────────────────────────────────────────────────────────────
// CHANNEL 2 (the C8 fix) — the deferred sticky Button paints the SCOPED
// palette base, never the window blue.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn channel_2_button_palette_survives_deferral() {
    let solids = on_main(|| {
        let ch1_spy: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
        let painter = render(0x71101, || scene(Rc::clone(&ch1_spy)));
        fillrrect_solids(&painter)
    });

    // Expected values through the PUBLIC resolver — never hardcoded.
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
        "w11 setup invariant — the DISTINCT-primary scope must derive a button \
         base fill ({expected_scoped:?}) different from the window default blue \
         ({expected_window:?})."
    );
    assert!(
        solids.contains(&expected_scoped),
        "w11 (channel 2): the sticky-DEFERRED default Button must paint the \
         SCOPED palette base {expected_scoped:?}. Recorded FillRrect solids = \
         {solids:?}. The whole sticky subtree paints only via the deferred \
         repaint — if the scoped fill is absent, the sticky record did not carry \
         the scope's `ctx.app_theme` Rc so the drain repainted with the window \
         palette (the C8 sticky channel-2 carry is missing / reverted, AP#18)."
    );
    assert!(
        !solids.contains(&expected_window),
        "w11 (channel 2): the deferred Button must NOT paint the WINDOW primary \
         base {expected_window:?} — no other widget in the scene uses that color, \
         so its presence means the deferred repaint ran under the window \
         `ctx.app_theme`. Recorded FillRrect solids = {solids:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CHANNEL 1 (already carried) — a leaf inside the deferred sticky reads the
// SCOPED on_background through `ctx.theme.ink(ctx.app_theme())`. GREEN pre-C8 (rides the
// recorded `parent_computed`); pinned as a regression arm.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn channel_1_cascade_root_survives_deferral() {
    let observed = on_main(|| {
        let ch1_spy: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
        let _painter = render(0x71102, || scene(Rc::clone(&ch1_spy)));
        ch1_spy.get().expect(
            "w11 (channel 1): the sticky ColorProbe must have painted \
                     through the deferred repaint",
        )
    });

    let scoped = ScopedTheme::resolve(
        scope_spec(),
        &openapp_style::AccessibilityPreferences::default(),
    );
    let expected_scoped = scoped.root.ink(&scoped.theme);
    assert_eq!(
        expected_scoped, DISTINCT_TEXT,
        "w11 (channel 1) setup — the scope's root color must be its DISTINCT \
         on_background."
    );
    assert_eq!(
        observed, expected_scoped,
        "w11 (channel 1): a leaf inside the sticky-DEFERRED scope must read the \
         SCOPED on_background {expected_scoped:?} through ctx.theme.ink(ctx.app_theme()). Got \
         {observed:?}. If it is the window color, the deferred repaint did not \
         carry the recorded scoped `parent_computed` as its cascade root (AP#18)."
    );
}
