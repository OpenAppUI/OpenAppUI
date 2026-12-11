//! **The DevTools chrome's background + text pair, and its surface painters.**
//!
//! Every DevTools chrome surface (the [`crate::DevToolsRoot`] shell and all
//! eight pane Widgets) paints in the self-contained dark instrument palette
//! (`devtools_palette`, imported here as `dp`), independent of the inspected
//! app's theme: [`resolve_chrome_paint`] answers `dp::SURFACE` for the fill and
//! `dp::TEXT_PRIMARY` for the text whatever theme it is handed, so a light, a
//! dark and an unthemed (`ComputedStyle::root_default`) host all resolve the
//! same pair, which clears WCAG 2.1 AA by a wide margin. The module also holds
//! the pane-surface and chip painters, the palette's scrollbar parts, and the
//! test-build check that every DevTools surface paints inside the instrument
//! palette.

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_style::ComputedStyle;
use openapp_widget::PaintCtx;

use crate::inner::devtools_palette as dp;

/// LIVE-UI (Graphite) — inset margin (logical px) of a pane surface inside its
/// laid-out bounds. The margin becomes a visible GAP between adjacent panes
/// (the ground shows through), which — with the rounded border — reads as
/// floating panels.
const PANE_CARD_MARGIN: f32 = 4.0;

/// LIVE-UI — pane surface corner radius.
const PANE_CARD_RADIUS: f32 = 8.0;

/// The widest stroke [`paint_pane_surface`] draws the surface border with (the
/// focused and pressed looks); the stroke is centred on the surface's edge.
const PANE_CARD_STROKE_MAX: f32 = 2.0;

/// The rect a pane's SCROLLED rows occupy inside its laid-out
/// `bounds`, below `top` (pane-local): inside the surface's border (the margin
/// plus the widest stroke's inner half) on both sides, and ending the surface's
/// corner radius above its bottom edge, so a row band's square corners never
/// cross the rounded border.
pub(crate) fn pane_card_rows<S>(bounds: Rect<S>, top: f32) -> Rect<S> {
    let side = PANE_CARD_MARGIN + PANE_CARD_STROKE_MAX * 0.5;
    let bottom = bounds.origin.y + bounds.size.height - PANE_CARD_MARGIN - PANE_CARD_RADIUS;
    let y = bounds.origin.y + top;
    Rect {
        origin: Point::new(bounds.origin.x + side, y),
        size: Size {
            width: (bounds.size.width - 2.0 * side).max(0.0),
            height: (bottom - y).max(0.0),
        },
    }
}

/// Test-support: a pane's surface at its laid-out `bounds` — the surface rect, its
/// corner radius and the widest border stroke ([`paint_pane_surface`]'s).
#[cfg(any(test, feature = "__test-support"))]
#[doc(hidden)]
pub fn pane_card_for_test<S>(bounds: Rect<S>) -> (Rect<S>, f32, f32) {
    let card = Rect {
        origin: Point::new(
            bounds.origin.x + PANE_CARD_MARGIN,
            bounds.origin.y + PANE_CARD_MARGIN,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * PANE_CARD_MARGIN).max(0.0),
            height: (bounds.size.height - 2.0 * PANE_CARD_MARGIN).max(0.0),
        },
    };
    (card, PANE_CARD_RADIUS, PANE_CARD_STROKE_MAX)
}

/// LIVE-UI — chip/button corner radius.
const CHIP_RADIUS: f32 = 6.0;

/// **K-thumb** — a DevTools scroll engine's thumb + track in the
/// Graphite palette. The inspector paints its own palette under either host
/// theme (`tests/goldens/README.md`), so its scrollbar reads the palette's
/// primary ink at the stock thumb / track alphas
/// ([`openapp_style::stock_literals::SCROLL_THUMB_ALPHA`] / `SCROLL_TRACK_ALPHA`),
/// through the scroll area's own part axis — never the HOST theme's
/// `on_background`, which under a light host is dark ink on the dark pane
/// (~1.2:1). Every DevTools `scroll_area` is built through this.
pub(crate) fn graphite_scrollbar<C: openapp_widget::Widget>(
    area: openapp_widgets::ScrollArea<C>,
) -> openapp_widgets::ScrollArea<C> {
    area.track_style(graphite_track())
        .thumb_style(graphite_thumb())
}

/// The Graphite scrollbar TRACK: the palette's primary ink at the stock track
/// alpha (one definition for both holders below).
fn graphite_track() -> openapp_widget::SurfaceStyle {
    use openapp_style::stock_literals::SCROLL_TRACK_ALPHA;
    openapp_widget::SurfaceStyle::new().background(Paint::Solid(
        dp::TEXT_PRIMARY.with_alpha(SCROLL_TRACK_ALPHA),
    ))
}

/// The Graphite scrollbar THUMB: the palette's primary ink at the stock thumb
/// alpha.
fn graphite_thumb() -> openapp_widget::SurfaceStyle {
    use openapp_style::stock_literals::SCROLL_THUMB_ALPHA;
    openapp_widget::SurfaceStyle::new().background(Paint::Solid(
        dp::TEXT_PRIMARY.with_alpha(SCROLL_THUMB_ALPHA),
    ))
}

/// **A DevTools pane's declared-bar parts in the Graphite palette**
/// (the runtime paints the bar a pane's scroll declaration carries): the same
/// inks as [`graphite_scrollbar`], held by the pane for `track_part` /
/// `thumb_part`.
pub(crate) struct GraphiteBar {
    pub(crate) track: openapp_widget::SurfaceChrome,
    pub(crate) thumb: openapp_widget::SurfaceChrome,
}

impl GraphiteBar {
    pub(crate) fn new() -> Self {
        Self {
            track: openapp_widget::SurfaceChrome::new(graphite_track()),
            thumb: openapp_widget::SurfaceChrome::new(graphite_thumb()),
        }
    }
}

/// The `(background, text_color)` pair a DevTools chrome surface paints with:
/// `dp::SURFACE` and `dp::TEXT_PRIMARY`, the instrument palette's pane fill
/// and primary ink.
///
/// The theme argument is not read: the DevTools chrome does not follow the
/// inspected app's theme, so every theme — light, dark, or the unthemed
/// `ComputedStyle::root_default` — resolves the same pair.
#[must_use]
pub fn resolve_chrome_paint(_theme: &ComputedStyle) -> (Paint, Color) {
    (
        Paint::Solid(crate::inner::devtools_palette::SURFACE),
        crate::inner::devtools_palette::TEXT_PRIMARY,
    )
}

/// LIVE-UI (Graphite) — paint a pane's surface as a rounded, bordered "panel"
/// inset from its laid-out `bounds`. The inset creates a visible gap between
/// adjacent panes (the dark ground shows through) and the border crisply
/// delineates the panel — depth from layering + a border, no shadows. Panes call
/// this in place of a flat `fill_rrect(bounds, 0.0, &bg)`; they continue to draw
/// their content relative to `bounds` (the panel sits a few px inside, so content
/// at `bounds + PADDING` lands comfortably within it).
pub fn paint_pane_surface(ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
    #[cfg(any(test, feature = "__test-support"))]
    assert_paints_in_instrument_palette(ctx);
    let card = Rect {
        origin: Point::new(
            bounds.origin.x + PANE_CARD_MARGIN,
            bounds.origin.y + PANE_CARD_MARGIN,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * PANE_CARD_MARGIN).max(0.0),
            height: (bounds.size.height - 2.0 * PANE_CARD_MARGIN).max(0.0),
        },
    };
    // Use the runtime's interaction state so pointer, keyboard and disabled
    // feedback agrees across all panes. The card outline remains visible when
    // a pane paints an opaque header or virtualized rows over its surface.
    let bits = ctx.arena.pseudo_state_bits(ctx.widget_id());
    let disabled = bits & openapp_widget::pseudo::DISABLED != 0;
    let focused = bits & openapp_widget::pseudo::FOCUS != 0;
    // D-06 — a pane is a SURFACE, not a control: a press on it (a held
    // mouse-down, `ACTIVE`) leaves the card as it was. The pressed look
    // belongs to the control under the pointer (a chip, a row).
    let fill = if disabled {
        dp::SURFACE_SUNKEN
    } else {
        dp::SURFACE
    };
    let (border, width) = if disabled {
        (dp::TEXT_TERTIARY, 1.0)
    } else if focused {
        (dp::FOCUS_RING, PANE_CARD_STROKE_MAX)
    } else if bits & openapp_widget::pseudo::HOVER != 0 {
        (dp::TEXT_SECONDARY, 1.0)
    } else {
        (dp::BORDER, 1.0)
    };
    // Muted accents carry alpha. Composite over the opaque instrument surface,
    // never over the host's light canvas (which would wash out white row text).
    if fill.a() < 255 {
        ctx.painter
            .fill_rrect(card, PANE_CARD_RADIUS, &Paint::Solid(dp::SURFACE));
    }
    ctx.painter
        .fill_rrect(card, PANE_CARD_RADIUS, &Paint::Solid(fill));
    ctx.painter.stroke_rrect(
        card,
        PANE_CARD_RADIUS,
        &Paint::Solid(border),
        &openapp_paint::Stroke::default().with_width(width),
    );
}

/// Test-only observation of the actual shared chip painter input.
#[cfg(any(test, feature = "__test-support"))]
#[derive(Clone, Copy, Debug)]
pub struct ChipPaintForTest {
    /// Receiving paint owner.
    pub widget: openapp_geo::WidgetId,
    /// Chip allocation passed by the real pane/shell.
    pub rect: Rect<Committed>,
    /// Active input before color resolution.
    pub active: bool,
}
#[cfg(any(test, feature = "__test-support"))]
thread_local! {
    static CHIP_PAINT_CAPTURE: std::cell::RefCell<Option<Vec<ChipPaintForTest>>> = const { std::cell::RefCell::new(None) };
}
/// Observe the actual active argument passed to shared chip paint, only during f.
#[cfg(any(test, feature = "__test-support"))]
pub fn capture_chip_paints_for_test(f: impl FnOnce()) -> Vec<ChipPaintForTest> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CHIP_PAINT_CAPTURE.with(|c| {
                c.borrow_mut().take();
            });
        }
    }
    CHIP_PAINT_CAPTURE.with(|c| {
        assert!(c.borrow().is_none(), "nested chip capture");
        *c.borrow_mut() = Some(Vec::new());
    });
    let _reset = Reset;
    f();
    CHIP_PAINT_CAPTURE.with(|c| c.borrow_mut().take().unwrap())
}
/// LIVE-UI (Graphite) — paint a rounded chip/button background. Inactive = an
/// elevated surface with a hairline outline; active = a system-blue accent-muted
/// wash with an accent outline. The caller draws the label on top (keep it
/// TEXT_PRIMARY for WCAG-AA on either state).
pub fn paint_chip(ctx: &mut PaintCtx<'_>, rect: Rect<Committed>, active: bool) {
    #[cfg(any(test, feature = "__test-support"))]
    CHIP_PAINT_CAPTURE.with(|c| {
        if let Some(records) = c.borrow_mut().as_mut() {
            records.push(ChipPaintForTest {
                widget: ctx.widget_id(),
                rect,
                active,
            });
        }
    });
    let (fill, border) = if active {
        (dp::ACCENT_MUTED, dp::ACCENT)
    } else {
        (dp::SURFACE_ELEVATED, dp::HAIRLINE_STRONG)
    };
    ctx.painter
        .fill_rrect(rect, CHIP_RADIUS, &Paint::Solid(fill));
    ctx.painter.stroke_rrect(
        rect,
        CHIP_RADIUS,
        &Paint::Solid(border),
        &openapp_paint::Stroke::default(),
    );
}

/// **Every DevTools surface paints inside the instrument palette.**
///
/// Compiled into test builds only (absent from every release and non-test
/// build). The pane surface ([`paint_pane_surface`], the ONE place every pane
/// paints its surface through) and the DevTools shell's ground call it: the
/// painting context's resolved app theme must BE the instrument palette
/// ([`instrument_palette`]), compared as a whole theme (every role), not a few
/// colours. A DevTools surface painted outside it is the defect this names: its
/// stock widgets would resolve from the host's theme.
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn assert_paints_in_instrument_palette(ctx: &PaintCtx<'_>) {
    assert!(
        *ctx.app_theme() == instrument_palette(),
        "[w5-117] a DevTools surface painted outside the instrument palette (widget {:?}) — mount the tool through `openapp_devtools::with_instrument_palette`; a pane fixture takes its palette from `openapp_devtools::in_instrument_palette`",
        ctx.widget_id()
    );
}

/// The instrument palette as the runtime resolves it:
/// [`openapp_style::Theme::devtools_graphite`] adapted to the live
/// accessibility preferences, exactly as the window root and a theme scope
/// adapt a theme. What the palette check compares against and what
/// [`in_instrument_palette`] gives a direct-paint fixture.
#[cfg(any(test, feature = "__test-support"))]
fn instrument_palette() -> openapp_style::Theme {
    let prefs = openapp_style::AccessibilityPreferences::signal().peek();
    openapp_style::Theme::devtools_graphite().adapted_for_accessibility(&prefs)
}

/// **A pane fixture's palette** (test builds only). The ONE way a
/// fixture that tests a pane (not the tool's mount) paints inside the
/// instrument palette:
///
/// - a [`openapp_widget::WidgetApp`] → the same app whose windows carry the
///   palette (the runtime adapts it to the live accessibility preferences,
///   like any window theme) — what the production framework-chrome window is;
/// - a hand-built [`openapp_widget::Runtime`] (`&mut`) → its window theme the
///   palette (adapted the same way);
/// - a hand-built [`PaintCtx`] (by value) → the same context with its app
///   theme set to the palette.
///
/// A mount of the whole tool goes through [`crate::with_instrument_palette`]
/// instead; this exercises a palette-carrying window, not the production
/// mount.
#[cfg(any(test, feature = "__test-support"))]
pub fn in_instrument_palette<T: InstrumentPaletteTarget>(target: T) -> T::Output {
    target.into_instrument_palette()
}

/// What [`in_instrument_palette`] can give the palette to (test builds only).
#[cfg(any(test, feature = "__test-support"))]
pub trait InstrumentPaletteTarget {
    /// What the target becomes.
    type Output;
    /// Give the target the palette.
    fn into_instrument_palette(self) -> Self::Output;
}

#[cfg(any(test, feature = "__test-support"))]
impl InstrumentPaletteTarget for openapp_widget::WidgetApp {
    type Output = openapp_widget::WidgetApp;
    fn into_instrument_palette(self) -> Self::Output {
        self.theme(openapp_signals::Signal::new(
            openapp_style::Theme::devtools_graphite(),
        ))
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl InstrumentPaletteTarget for &mut openapp_widget::Runtime {
    type Output = ();
    fn into_instrument_palette(self) -> Self::Output {
        self.subscribe_theme(openapp_signals::Signal::new(
            openapp_style::Theme::devtools_graphite(),
        ));
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl<'a> InstrumentPaletteTarget for PaintCtx<'a> {
    type Output = PaintCtx<'a>;
    fn into_instrument_palette(self) -> Self::Output {
        self.with_app_theme(instrument_palette())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inner::devtools_palette as dp;

    use openapp_style::Theme;

    /// LIVE-UI — the DevTools chrome is a SELF-CONTAINED dark palette: it
    /// returns SURFACE + TEXT_PRIMARY regardless of the inspected app's theme
    /// (dark / light / root_default all resolve identically).
    #[test]
    fn chrome_is_theme_independent_graphite_palette() {
        for style in [
            ComputedStyle::from_theme(&Theme::dark()),
            ComputedStyle::from_theme(&Theme::light()),
            ComputedStyle::root_default(),
        ] {
            let (bg, text) = resolve_chrome_paint(&style);
            match bg.solid_color() {
                Some(c) => assert_eq!(c, dp::SURFACE, "chrome bg is the SURFACE token"),
                None => panic!("expected solid SURFACE background, got {bg:?}"),
            }
            assert_eq!(text, dp::TEXT_PRIMARY, "chrome text is TEXT_PRIMARY");
        }
    }

    /// The chrome `(background, text)` pair clears WCAG 2.1 AA — the contrast
    /// contract this module exists to guarantee (now ≈ 14:1).
    #[test]
    fn chrome_pair_clears_wcag_aa() {
        let (_bg, text) = resolve_chrome_paint(&ComputedStyle::root_default());
        let contrast = (text).contrast_against(dp::SURFACE);
        assert!(
            contrast >= 4.5,
            "chrome text/surface must clear WCAG AA; got {contrast:.2}:1"
        );
    }
}

#[cfg(test)]
#[test]
fn u4_15_chip_capture_slot_has_a_registered_real_reset() {
    openapp_test_worker::on_main(|| {
        CHIP_PAINT_CAPTURE.with(|slot| *slot.borrow_mut() = Some(Vec::new()));
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(&mut registry, crate::__test_resets())
            .unwrap();
        registry
            .reset_selected(&["openapp_devtools::chrome_fallback::chip_paint_capture"])
            .unwrap();
        assert!(CHIP_PAINT_CAPTURE.with(|slot| slot.borrow().is_none()));
    });
}

#[cfg(any(test, feature = "__test-support"))]
fn reset_chip_capture_for_test() {
    let _ = CHIP_PAINT_CAPTURE.try_with(|slot| {
        slot.borrow_mut().take();
    });
}
#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    registry.register(openapp_trace::__test_reset::Reset::new(
        "openapp_devtools::chrome_fallback::chip_paint_capture",
        openapp_trace::__test_reset::Affinity::OwnerThread,
        &["openapp_devtools::inner::chrome_fallback::CHIP_PAINT_CAPTURE"],
        reset_chip_capture_for_test,
    ))
}
