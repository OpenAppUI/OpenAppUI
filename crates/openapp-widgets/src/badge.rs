//! [`Badge`] — a small overlay indicator: a count, a dot or a short label,
//! stamped on top of another widget.
//!
//! It pairs with most other widgets via the [`WidgetBadge`]
//! extension trait (an overlay decoration that wraps the parent
//! widget's paint pass and stamps the badge on top).
//!
//! ## Surface
//!
//! ```text
//! pub struct Badge { /* ... */ }
//!
//! impl Badge {
//!     pub fn count(count: impl Into<MaybeSignal<u32>>) -> Self;
//!     pub fn dot() -> Self;
//!     pub fn label(text: impl Into<MaybeSignal<String>>) -> Self;
//!     pub fn color(self, color: Color) -> Self;
//!     pub fn max_count(self, max: u32) -> Self;        // default 99 → "99+"
//!     pub fn hide_when_zero(self, hide: bool) -> Self; // default true
//!     pub fn position(self, position: BadgePosition) -> Self;
//! }
//! pub enum BadgePosition { TopTrailing, TopLeading, BottomTrailing, BottomLeading, Inline }
//! pub trait WidgetBadge: Widget { fn badge(self, badge: Badge) -> BadgedWidget; }
//! ```
//!
//! ## Count-overflow rendering rules
//!
//! | count value          | rendered text     |
//! |----------------------|-------------------|
//! | 0 (with hide_when_zero(true)) | not rendered |
//! | 0 (with hide_when_zero(false)) | "0"        |
//! | 1, 5                 | "1", "5"          |
//! | 99                   | "99"              |
//! | 100, 999             | "99+" (default `max_count = 99`) |
//! | 1000                 | "999+" when `max_count = 999`; otherwise "99+" |
//! | 1_000_000            | "99+"             |
//!
//! Formatter rule: any `count > max_count` renders as `max_count` + "+",
//! every number in the format locale's digits through the one door — one
//! overflow form for every count. See [`Badge::format_count`].
//!
//! ## Styling (badge-chip-styled)
//!
//! Badge is [`Styled`](openapp_widget::Styled) — the shared vocabulary, no
//! private one: `.background` is the pill / dot FILL, `.color` the glyph INK,
//! `.border` the pill's boundary (the stock one is `defaults::border`;
//! `Border::NONE` removes it), `.padding` / `.corner_radius` the pill's
//! geometry, `.font_*` the glyph's typography. `.color` is never the FILL:
//! on every `Styled` widget `.color` is ink.
//!
//! ## Severity — the DEFAULT fill + ink
//!
//! Each [`Severity`] is the theme's matching role with its own `on_*` ink
//! (`info` / `success` / `warning` / `error`); [`Severity::Error`] is the
//! default, filled with the derived `defaults::badge_fill` (the 11px glyph
//! gate). `.severity(..)` only picks that DEFAULT: a `.background` beats its
//! fill and a `.color` beats its ink, in either call order. On a
//! `.background` the badge did not choose, the glyph ink is
//! `defaults::ink_on` — the severity's ink if it stays legible, else the
//! better ROLE pole. An ancestor's `.color` never reaches the glyph: the ink
//! pairs with the fill (as a Button's pack ink beats the cascade).
//!
//! ## Theme cascade discipline
//!
//! [`Badge::paint`] reads the painting theme (`ctx.app_theme()`) per
//! paint, so a brand `error` and a `with_theme` scope recolour the default
//! badge.
//!
//! ## Overlay anchoring (WidgetBadge trait)
//!
//! [`WidgetBadge::badge`] returns a [`BadgedWidget`] that wraps the
//! parent widget. The parent is an arena child the runtime paints; the
//! wrapper then paints the badge as a top-right (or other `BadgePosition`)
//! overlay on the parent's bounds (its [`Renderable::paint`] draws the badge
//! only in a detached frame). The Badge is paint-only decoration.

use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Insets, Size, WidgetId};
type Point = SpacePoint<Committed>;
type Rect = SpaceRect<Committed>;
use openapp_paint::{Color, Paint, Paragraph, ParagraphPlacement as _, TextBox};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_text::LaidOutParagraph;
use openapp_widget::ChildSlot;
use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget, WidgetArena,
};
use std::cell::Cell;

// ─────────────────────────────────────────────────────────────────────
// BadgePosition — overlay anchor
// ─────────────────────────────────────────────────────────────────────

/// Position of a Badge when used as an overlay on another widget via
/// [`WidgetBadge::badge`].
///
/// `#[non_exhaustive]`: a `match` in downstream code needs a `_ => ...` arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BadgePosition {
    /// Top-trailing corner (default — matches macOS Mail / Slack /
    /// Discord conventions).
    #[default]
    TopTrailing,
    /// Top-leading corner.
    TopLeading,
    /// Bottom-trailing corner.
    BottomTrailing,
    /// Bottom-leading corner.
    BottomLeading,
    /// Inline alongside the parent — the badge widget renders at its
    /// natural size with NO overlay anchoring. As a decoration on another
    /// widget it currently paints at the top-trailing corner, like
    /// [`Self::TopTrailing`].
    Inline,
}

// ─────────────────────────────────────────────────────────────────────
// Severity — additive color sugar
// ─────────────────────────────────────────────────────────────────────

/// Severity tint for a [`Badge`] — its DEFAULT fill + ink (a `Styled`
/// `.background` / `.color` beats it).
///
/// `#[non_exhaustive]` per the framework-wide enum-additivity discipline.
/// Each severity is the theme's matching role + its `on_*` ink — the same
/// roles the Toast levels read, so the notification surfaces (Toast, Badge,
/// NotificationBanner) share one colour identity and follow the theme.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Informational tint — the `info` role + `on_info`.
    Info,
    /// Success tint — the `success` role + `on_success`.
    Success,
    /// Warning tint — the `warning` role + `on_warning`.
    Warning,
    /// Error tint — the `error` role with its `on_error` ink (the default).
    Error,
}

impl Severity {
    /// Resolve this severity to its `(fill, ink)` pair — the theme's
    /// severity role and its own `on_*` ink, read from the PAINTING theme.
    /// The one mapping the Badge and the [`crate::NotificationBanner`] share.
    pub(crate) fn fill_and_ink(self, theme: &openapp_style::Theme) -> (Color, Color) {
        match self {
            Severity::Info => (theme.info, theme.on_info),
            Severity::Success => (theme.success, theme.on_success),
            Severity::Warning => (theme.warning, theme.on_warning),
            Severity::Error => (theme.error, theme.on_error),
        }
    }

    /// The GROUND this severity paints — what a wash or a
    /// secondary ink on its band is computed against.
    pub(crate) fn ground(self) -> openapp_style::GroundRole {
        match self {
            Severity::Info => openapp_style::GroundRole::Info,
            Severity::Success => openapp_style::GroundRole::Success,
            Severity::Warning => openapp_style::GroundRole::Warning,
            Severity::Error => openapp_style::GroundRole::Error,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────
// BadgeKind — internal enum capturing count vs dot vs label variants
// ─────────────────────────────────────────────────────────────────────

/// Internal kind enum — captures which constructor was used. Not part
/// of the public surface (the constructor entry points map 1:1 to
/// variants).
enum BadgeKind {
    /// Reactive numeric count. The `MaybeSignal<u32>` is read on every
    /// paint; the rendered text follows `Badge::format_count`.
    Count(MaybeSignal<u32>),
    /// Status dot — no text; renders as a small filled circle.
    Dot,
    /// Arbitrary short label (e.g. "NEW", "BETA"). The
    /// `MaybeSignal<String>` is read on every paint.
    Label(MaybeSignal<String>),
}

// ─────────────────────────────────────────────────────────────────────
// Badge — public struct
// ─────────────────────────────────────────────────────────────────────

/// A small overlay indicator widget.
///
/// Construct via [`Badge::count`] / [`Badge::dot`] / [`Badge::label`].
/// All builder methods return `Self` by value. Use as a standalone
/// widget OR attach as an overlay to another widget via
/// [`WidgetBadge::badge`].
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{Badge, Severity};
/// use openapp_paint::{Color, Paint};
/// use openapp_widget::Styled as _;
///
/// // Count Badge — renders "99+" when count > 99.
/// let _b = Badge::count(150u32).max_count(99);
///
/// // Dot Badge — pure status indicator.
/// let _d = Badge::dot();
///
/// // Label Badge — short text like "NEW", in a role...
/// let _l = Badge::label("NEW".to_string()).severity(Severity::Success);
///
/// // ...or on a fill of your own (the glyph ink stays legible by itself).
/// let _c = Badge::label("NEW".to_string())
///     .background(Paint::Solid(Color::rgb(0x34, 0xC7, 0x59)));
/// ```
pub struct Badge {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Which constructor produced this badge. Drives the paint body's
    /// text/dot rendering branch.
    kind: BadgeKind,
    /// The DEFAULT fill + ink — [`Severity::Error`] unless
    /// [`Badge::severity`] picks another. `props.background` / `props.color`
    /// beat it.
    severity: Severity,
    /// **The ONE style storage** — fill
    /// (`background`), glyph ink (`color`), boundary (`border`), `padding`,
    /// `corner_radius`, typography. A badge resolves no pseudo-state of its
    /// own, so only the declared BASE slot is ever filled.
    slots: StyleSlots<StyleProps>,
    /// Maximum count rendered before the "+" overflow suffix kicks in.
    /// Default 99 → counts > 99 render as "99+" (every overflow, a million
    /// included).
    max_count: u32,
    /// An explicit format locale (`.locale(..)`, static), else
    /// the app's format locale, live — the count's digits.
    locale: Option<crate::Locale>,
    /// When `true` (default), a [`BadgeKind::Count`] with value 0
    /// renders nothing (zero-sized layout, no paint). When `false`,
    /// a 0 count renders as "0".
    hide_when_zero: bool,
    /// Overlay position when used via [`WidgetBadge::badge`]. Default
    /// [`BadgePosition::TopTrailing`].
    position: BadgePosition,
}

/// House free fn — equivalent to [`Badge::count`] (the canonical count
/// binding). Shipped per the house free-fn convention.
pub fn badge(count: impl Into<MaybeSignal<u32>>) -> Badge {
    Badge::count(count)
}

impl Badge {
    /// Construct a count Badge bound to a reactive `u32`.
    ///
    /// The rendered text follows
    /// [`Badge::format_count`] — see the module-level rustdoc for the
    /// rendering table.
    pub fn count(count: impl Into<MaybeSignal<u32>>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            kind: BadgeKind::Count(count.into()),
            severity: Severity::Error,
            slots: StyleSlots::default(),
            max_count: 99,
            locale: None,
            hide_when_zero: true,
            position: BadgePosition::default(),
        }
    }

    /// Construct a status-dot Badge — pure filled-circle indicator
    /// with no text content. Default size ~10px diameter.
    pub fn dot() -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            kind: BadgeKind::Dot,
            severity: Severity::Error,
            slots: StyleSlots::default(),
            max_count: 99,
            locale: None,
            hide_when_zero: false,
            position: BadgePosition::default(),
        }
    }

    /// Construct a label Badge with arbitrary short text — e.g. "NEW",
    /// "BETA". The text is reactive via `MaybeSignal<String>`.
    pub fn label(text: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            kind: BadgeKind::Label(text.into()),
            severity: Severity::Error,
            slots: StyleSlots::default(),
            max_count: 99,
            locale: None,
            hide_when_zero: false,
            position: BadgePosition::default(),
        }
    }

    /// Set the maximum count before the "+" overflow suffix kicks in.
    /// Default 99 → counts > 99 render as "99+".
    pub fn max_count(mut self, max: u32) -> Self {
        self.max_count = max;
        self
    }

    /// Pin an EXPLICIT, STATIC locale for the count's digits
    /// (NumberField's rule): it wins over the format locale and does not track
    /// it. Without it the badge follows the app's format locale live.
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// Configure whether a count of zero renders nothing (true) or
    /// renders the literal "0" (false). Default `true`.
    pub fn hide_when_zero(mut self, hide: bool) -> Self {
        self.hide_when_zero = hide;
        self
    }

    /// Set the overlay position when used via [`WidgetBadge::badge`].
    pub fn position(mut self, position: BadgePosition) -> Self {
        self.position = position;
        self
    }

    /// Pick the badge's DEFAULT fill + ink: the [`Severity`]'s theme role and
    /// its own `on_*` ink ([`Severity::Error`], the default, fills with the
    /// derived `defaults::badge_fill`). A `Styled` `.background` / `.color`
    /// beats it, whichever is called first.
    pub fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// Format a count value per the overflow rules. Pure function;
    /// consumed by [`Renderable::paint`] AND the
    /// `badge_count_overflow.rs` ship-gate.
    ///
    /// | input  | output  | rule |
    /// |--------|---------|------|
    /// | 0..=max | "0".."max" | the count |
    /// | > max | "{max}+" | overflow suffix |
    ///
    /// The number goes through the one format door in `locale`
    /// (its digits and grouping — ar-EG "٩٩+").
    pub fn format_count(count: u32, max_count: u32, locale: &crate::Locale) -> String {
        let shown = count.min(max_count);
        let digits = openapp_i18n::format::value(
            &openapp_i18n::format::Value::integer(i128::from(shown), true),
            locale,
        );
        if count > max_count {
            format!("{digits}+")
        } else {
            digits
        }
    }

    /// The count's text in this badge's locale (subscribing).
    fn count_text(&self, count: u32) -> String {
        Self::format_count(
            count,
            self.max_count,
            &crate::numeric_domain::format_locale(&self.locale),
        )
    }

    /// Resolve the pill `(fill, glyph ink)` against the painting theme.
    ///
    /// The DEFAULT is the severity's theme pair — [`Severity::Error`]
    /// (`defaults::badge_fill` / `on_error`) unless `.severity(..)` picked
    /// another. A `Styled` `.background` beats the fill; its glyph ink is then
    /// `defaults::ink_on` (the severity's ink if it stays legible on that
    /// fill, else the better ROLE pole). A `.color` beats the ink. Both are
    /// SUBSCRIBING reads (the paint body calls this), so a bound signal
    /// repaints the badge.
    pub(crate) fn resolved_fill_and_ink(&self, theme: &openapp_style::Theme) -> (Paint, Color) {
        let (fill, ink) = match self.severity {
            // The Error pill carries an 11px glyph — small text the stock red
            // renders below 4.5:1 under — so it reads the DERIVED badge fill
            // (`defaults::badge_fill`, the red darkened until its ink clears
            // the rendered glyph gate). The other severities keep their role.
            Severity::Error => (openapp_style::defaults::badge_fill(theme), theme.on_error),
            s => s.fill_and_ink(theme),
        };
        let declared = self.style_properties();
        let (fill, ink) = match declared.and_then(|d| d.background.as_ref()) {
            Some(background) => {
                let fill = background.get().resolve(theme);
                let ink = openapp_style::defaults::ink_on(
                    theme,
                    &fill,
                    ink,
                    openapp_style::stock_literals::BADGE_GLYPH_CONTRAST,
                );
                (fill, ink)
            }
            None => (Paint::Solid(fill), ink),
        };
        // The declared glyph ink beats the severity's — a subscribing read,
        // like every property read on this paint path.
        (
            fill,
            declared
                .and_then(|d| d.color.as_ref())
                .map_or(ink, |c| c.get().resolve(theme)),
        )
    }

    /// `#[doc(hidden)]` accessor — was this badge constructed via
    /// [`Self::count`]? Used by the
    /// `badge_count_overflow.rs` ship-gate to introspect the kind
    /// without naming the private enum.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __is_count_kind(&self) -> bool {
        matches!(self.kind, BadgeKind::Count(_))
    }

    /// `#[doc(hidden)]` accessor — peek the current count value when
    /// this badge is count-kind, else `None`. Used by the
    /// `badge_count_overflow.rs` ship-gate.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __peek_count(&self) -> Option<u32> {
        match &self.kind {
            BadgeKind::Count(s) => Some(s.get()),
            _ => None,
        }
    }

    /// `#[doc(hidden)]` accessor — peek the current label string when
    /// this badge is label-kind, else `None`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __peek_label(&self) -> Option<String> {
        match &self.kind {
            BadgeKind::Label(s) => Some(s.get()),
            _ => None,
        }
    }

    /// Whether this badge would be hidden by the `hide_when_zero` rule at
    /// the current count.
    ///
    /// Production-internal API — the paint / intrinsic-size paths call
    /// it — that integration tests also probe, so it is `pub` (cross-crate
    /// test visibility) + `#[doc(hidden)]` (kept off the user surface),
    /// NOT a `__`-prefixed test-only seam.
    #[doc(hidden)]
    pub fn is_hidden(&self) -> bool {
        match &self.kind {
            BadgeKind::Count(s) if self.hide_when_zero => s.get() == 0,
            _ => false,
        }
    }

    /// Returns the [`BadgePosition`] for overlay anchoring.
    /// Test observer, not app API: the host reads the position at mount.
    #[doc(hidden)]
    pub fn position_value(&self) -> BadgePosition {
        self.position
    }
}

// ─────────────────────────────────────────────────────────────────────
// Renderable / Widget
// ─────────────────────────────────────────────────────────────────────

/// Default badge height (logical pixels) for the pill shape — matches
/// macOS Mail / Slack convention of ~16-18px tall unread-count pills.
const BADGE_HEIGHT: f32 = 16.0;
/// Default dot diameter (logical pixels).
const BADGE_DOT_DIAMETER: f32 = 8.0;
/// Horizontal padding inside the pill — text glyph width plus this
/// padding on each side determines the pill width.
// Card `padding-defaults`: the retired `BADGE_PADDING_X` (an off-ramp 5,
// snapped to `sm`) is `defaults::badge_padding_x`.
/// Font size used for badge text. 11pt is the macOS HIG "label small"
/// size and renders cleanly inside a 16px pill.
const BADGE_FONT_SIZE: f32 = 11.0;

impl Badge {
    /// Measure with stock theme defaults and the current explicit font source.
    /// Mounted consumers use their own live cascade instead of this convenience.
    /// Test observer, not app API: mounted badges measure through their cascade.
    #[doc(hidden)]
    pub fn intrinsic_size(&self) -> Size {
        self.resolved_size(&openapp_style::ComputedStyle::root_default())
    }

    /// The glyph's paragraph: the badge's own inherited `Styled` declarations
    /// over `theme` (the ONE overlay — an inline badge on a `BadgedWidget` has
    /// no arena node for the runtime to apply it to), the Caption step unless
    /// `.font_size` sets one.
    fn paragraph(
        &self,
        text: &str,
        theme: &openapp_style::ComputedStyle,
        color: Color,
        direction: openapp_geo::LayoutDirection,
    ) -> LaidOutParagraph {
        let (theme, size) = self.label_face(theme);
        crate::typography::paragraph(&theme, direction, text, size, color)
    }

    /// The label's size, for a caller that measures.
    fn label_size(&self, text: &str, theme: &openapp_style::ComputedStyle) -> Size {
        let (theme, size) = self.label_face(theme);
        crate::typography::label_size(&theme, text, size)
    }

    /// The label's cascade (the badge's declarations over `theme`) and size.
    fn label_face(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> (openapp_style::ComputedStyle, f32) {
        let declared = self.style_properties();
        let theme = match declared {
            Some(declared) => declared.overlay_inherited(theme, false),
            None => theme.clone(),
        };
        let size = crate::typography::font_size(
            &theme,
            theme.type_scale.caption,
            declared
                .and_then(|d| d.font_size.as_ref())
                .map(|value| value.get()),
        );
        (theme, size)
    }

    /// The pill's content inset: `.padding` if set, else the stock horizontal
    /// `defaults::badge_padding_x` (no vertical inset — the glyph centres).
    fn insets(&self, spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
        openapp_geo::ContentInsets::new(
            self.style_properties()
                .and_then(|d| d.padding.as_ref())
                .map_or_else(
                    || {
                        openapp_geo::Insets::symmetric(
                            0.0,
                            openapp_style::defaults::badge_padding_x(spacing),
                        )
                    },
                    |value| value.get().resolve(spacing),
                ),
        )
    }

    fn resolved_size(&self, theme: &openapp_style::ComputedStyle) -> Size {
        if self.is_hidden() {
            return Size::default();
        }
        let text = match &self.kind {
            BadgeKind::Dot => {
                return Size {
                    width: BADGE_DOT_DIAMETER,
                    height: BADGE_DOT_DIAMETER,
                }
            }
            BadgeKind::Count(s) => self.count_text(s.get()),
            BadgeKind::Label(s) => s.get(),
        };
        let size = self.label_size(&text, theme);
        let height = (size.height + BADGE_HEIGHT - BADGE_FONT_SIZE).max(BADGE_HEIGHT);
        let width = self
            .insets(&theme.spacing)
            .expand(Size {
                width: size.width,
                height: 0.0,
            })
            .width;
        // A pill is never narrower than tall: a one-digit count is a CIRCLE
        // (min-width = height), so the pill radius really is half its height —
        // narrower, Skia clamps the radius and paints an upright rounded rect.
        Size {
            width: width.max(height),
            height,
        }
    }

    /// The pill's boundary: `.border` if set (`Border::NONE` removes it), else
    /// the stock `defaults::border` 1 px line — THE derived silhouette ink
    /// (owner-look: some severity fills fail 3:1 against the page by
    /// themselves). A dot has no stock boundary.
    fn boundary(&self, theme: &openapp_style::Theme, stock: bool) -> openapp_style::Border {
        let default = if stock {
            openapp_style::Border::new(
                1.0,
                openapp_style::BorderStyle::Solid,
                openapp_style::defaults::border(theme),
            )
        } else {
            openapp_style::Border::NONE
        };
        self.style_properties()
            .and_then(|d| d.border.as_ref())
            .map_or(default, MaybeSignal::get)
    }

    /// Paint the pill (or the dot) and its label in `bounds`.
    fn paint_body(&self, ctx: &mut PaintCtx<'_>, bounds: Rect) {
        // The fill and its ink come from the painting theme (a `with_theme`
        // scope included): a default badge is the `error` role + `on_error`.
        let (fill, ink) = self.resolved_fill_and_ink(ctx.app_theme());
        let (rect, stock_radius, text) = match &self.kind {
            BadgeKind::Dot => {
                let d = BADGE_DOT_DIAMETER;
                let rect = Rect {
                    origin: Point::new(
                        bounds.origin.x + (bounds.size.width - d) * 0.5,
                        bounds.origin.y + (bounds.size.height - d) * 0.5,
                    ),
                    size: Size {
                        width: d,
                        height: d,
                    },
                };
                (rect, d * 0.5, None)
            }
            BadgeKind::Count(s) => (
                bounds,
                bounds.size.height * 0.5,
                Some(self.count_text(s.get())),
            ),
            BadgeKind::Label(s) => (bounds, bounds.size.height * 0.5, Some(s.get())),
        };
        let declared_radius = self
            .style_properties()
            .and_then(|d| d.corner_radius.as_ref())
            .map(|radius| radius.get().resolve(&ctx.theme.radius));
        let radius = declared_radius.unwrap_or(stock_radius);
        match (&self.kind, declared_radius.is_some()) {
            // The stock dot is a filled circle.
            (BadgeKind::Dot, false) => {
                let center = Point::new(
                    rect.origin.x + rect.size.width * 0.5,
                    rect.origin.y + rect.size.height * 0.5,
                );
                ctx.painter.fill_circle(center, radius, &fill);
            }
            _ => ctx.painter.fill_rrect(rect, radius, &fill),
        }
        let boundary = self
            .boundary(ctx.app_theme(), text.is_some())
            .resolve(ctx.app_theme());
        if boundary.is_visible() {
            openapp_paint::paint_box_border(
                ctx.painter,
                rect,
                radius,
                &Paint::Solid(boundary.color),
                &boundary.stroke(),
            );
        }
        let Some(text) = text else {
            return;
        };
        let paragraph = self.paragraph(&text, &ctx.theme, ink, ctx.direction);
        if paragraph.glyph_count() == 0 {
            return;
        }
        // A count is a glyph in a disc — an icon in effect — so its INK sits
        // on the pill's centre (centring the line box rode the digits high:
        // they have no descender; centring the advance box let a "1" drift by
        // its bearings).
        let content = self.insets(&ctx.theme.spacing).content_rect(bounds);
        let origin = paragraph.origin_in(content, TextBox::Ink, Alignment::Center);
        ctx.painter.save();
        ctx.painter.clip_rect(bounds);
        ctx.painter.draw_paragraph(&paragraph, origin);
        ctx.painter.restore();
    }
}

impl Renderable for Badge {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Hidden badge — paint nothing (matches `intrinsic_size`
        // zero-size return).
        if self.is_hidden() {
            return;
        }
        // Badge is non-interactive (`Widget::handle` returns `Ignored`) and
        // paints no state of its own. Inside a disabled subtree the runtime
        // dims it — fill AND label — in the subtree's one layer at the
        // theme's `disabled_opacity` (card w3-03; the retired 50 % dim of the
        // fill alone left the label at full strength).
        self.paint_body(ctx, bounds);
    }
}

impl openapp_widget::Sizable for Badge {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// badge-chip-styled — the shared property vocabulary: `.background` is the
/// fill, `.color` the glyph ink, `.border` the pill boundary, `.padding` /
/// `.corner_radius` its geometry, `.font_*` the glyph. A badge is a flat
/// pill: `.shadow` is not one of its properties.
impl Styleable for Badge {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    /// A badge is a flat pill that paints no state of its own: `.shadow` and
    /// `.outline` reach no pixel, and the STATES axis has nothing to overlay
    /// (a badge is decorative — it is never hovered, focused or pressed, and
    /// its host dims it), so all six are rejected at the builder.
    fn supports(&self, target: StyleTarget) -> bool {
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Padding
                | StyleTarget::Border
                | StyleTarget::CornerRadius
        )
    }
}

impl Badge {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for Badge {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Badge {
    fn layout_style_resolved(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let mut style =
            openapp_widget::Sizable::into_layout_style(self).resolve_spacing(&theme.spacing);
        let size = self.resolved_size(theme);
        style
            .width
            .get_or_insert(openapp_style::Dimension::Px(size.width));
        style
            .height
            .get_or_insert(openapp_style::Dimension::Px(size.height));
        style
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    /// The pill's antialiased edge touches `bounds` on every side. A damage
    /// clip that lands exactly on that edge lets the GPU backend (Graphite)
    /// resolve the edge pixels with slightly different coverage than a full
    /// frame does (one-LSB drift on the outer column), so a partial repaint
    /// no longer matches a fresh scene. Reaching one pixel past the pill puts
    /// the clip boundary on plain background instead.
    fn paint_overflow(&self) -> Insets {
        if self.is_hidden() {
            Insets::ZERO
        } else {
            Insets::uniform(1.0)
        }
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget — no children.
    }

    fn type_name(&self) -> &'static str {
        "Badge"
    }

    /// The connected measurement receives the same live cascade as paint.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        Some(self.resolved_size(theme).into())
    }

    /// **AccessKit accessibility-node override.**
    ///
    /// Name-from-content by default: count/label badges
    /// name + publish themselves from their visible kind text (the
    /// formatted count pill "3"/"99+" or the label text) with ZERO a11y
    /// calls. Dot badges have nothing to say and stay `None` ALWAYS —
    /// even with an explicit role — unless an explicit name was given.
    /// The explicit `.accessibility_label(..)` /
    /// `.accessibility_role(role).accessibility_label(..)` override always wins.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Signal reads are non-subscribing here: the `publish_ax` call
        // site runs with no `push_widget_tracking` guard active (same
        // disposition as `Text::accessibility`).
        let content = match &self.kind {
            // OWNER RULING — a dot is pure decoration: publish ONLY when
            // an explicit name was supplied (a role-only opt-in no longer
            // publishes an unnamed dot node — nothing to announce).
            BadgeKind::Dot => {
                self.ax.name.as_ref()?;
                String::new()
            }
            // A hidden count badge (`hide_when_zero` at count 0) renders
            // nothing, so it contributes no content name (an explicit
            // role/name still publishes — the gate below only fires with
            // no builder at all).
            BadgeKind::Count(_) if self.is_hidden() => String::new(),
            BadgeKind::Count(s) => self.count_text(s.get()),
            BadgeKind::Label(s) => s.get(),
        };
        // NAME-FROM-CONTENT gate: publish when a role OR an explicit name
        // was set, OR the badge has visible kind text; a contentless badge
        // with no builder has nothing to name → `None`.
        if !self.ax.opted_in() && content.is_empty() {
            return None;
        }
        let role = openapp_a11y::AxRole::Generic;
        // Explicit `.accessibility_label(..)` override wins; else the
        // visible kind text names the badge (name-from-content). An
        // opted-in badge with empty content keeps its `None` name.
        let name = (!content.is_empty()).then(|| content.clone());
        Some(openapp_widget::AccessibilityNode::new(role).with_name(name))
    }
}

// ─────────────────────────────────────────────────────────────────────
// WidgetBadge trait + BadgedWidget wrapper — overlay anchoring
// ─────────────────────────────────────────────────────────────────────

/// Composition extension trait — attach a [`Badge`] as an overlay to
/// any [`Widget`]:
///
/// ```text
/// pub trait WidgetBadge: Widget {
///     fn badge(self, badge: Badge) -> BadgedWidget;
/// }
/// ```
///
/// The trait is blanket-implemented for every `W: Widget + Sized`, so
/// any widget supports `.badge(...)` natively (mirrors the
/// `WidgetExt` pattern from `openapp-widget`).
///
/// Sealed: the blanket below is the one implementation.
pub trait WidgetBadge: Widget + Sized + badge_sealed::Sealed {
    /// Wrap this widget in a [`BadgedWidget`] with the supplied badge
    /// overlay. The badge paints on top of the parent at the position
    /// configured via [`Badge::position`].
    fn badge(self, badge: Badge) -> BadgedWidget;
}

mod badge_sealed {
    /// The seal of [`super::WidgetBadge`]: every sized widget.
    pub trait Sealed {}
    impl<W: openapp_widget::Widget + Sized> Sealed for W {}
}

impl<W: Widget + Sized> WidgetBadge for W {
    fn badge(self, badge: Badge) -> BadgedWidget {
        let inner = ChildSlot::new(self);
        BadgedWidget {
            sizing: openapp_widget::LayoutStyle::default(),
            inner,

            badge,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            prepared_overflow: Cell::new(Insets::ZERO),
            painted_overflow: Cell::new(Insets::ZERO),
        }
    }
}

/// Composite widget — wraps an inner widget and paints a [`Badge`]
/// overlay at the configured [`BadgePosition`].
///
/// Returned by [`WidgetBadge::badge`]. The wrapper delegates layout +
/// event handling to the inner widget; the only behavior it adds is
/// the per-paint stamp of the badge overlay at the inner widget's
/// bounds.
///
/// **Layout behavior.** A transparent single-child wrapper — the badge is
/// paint-only decoration and claims no layout area, so the wrapper carries no
/// `taffy_style_contribution`. Its allocation can include margins or unused
/// space; decoration follows the actual child allocation. **Paint
/// behavior.** The inner is an arena child painted by the runtime's
/// `paint_subtree` walk under its own committed rect; [`Widget::paint_over_children`]
/// paints ONLY the badge overlay, anchored to the corner specified by
/// [`Badge::position_value`].
///
/// **Overlay overflow** — the badge overhangs the parent's bounds by
/// half its size in each axis (matches macOS Mail / Slack
/// "notification bubble" affordance). The overlay is not clipped to the
/// parent's container; downstream containers must allocate
/// margin for the overhang.
pub struct BadgedWidget {
    sizing: openapp_widget::LayoutStyle,
    /// Child ownership and mounted references in declaration order.
    inner: ChildSlot,
    badge: Badge,
    geometry_bounds: openapp_widget::GeometryBounds,
    prepared_overflow: Cell<Insets>,
    painted_overflow: Cell<Insets>,
}

impl BadgedWidget {
    fn paint_badge_overlay(&self, ctx: &mut PaintCtx<'_>) {
        // phase7.3 `p7-3-11` — the inner is an arena child painted by the
        // runtime's `paint_subtree` walk under its OWN committed rect; the
        // inline `self.inner.paint` severance shortcut is GONE. This wrapper
        // paints ONLY the badge overlay: the badge is a per-paint decoration
        // stamp that overhangs the parent's bounds — it has no arena identity
        // and no layout area, so it is never a `paint_subtree` node of its own.
        if self.badge.is_hidden() {
            self.painted_overflow.set(Insets::ZERO);
            return;
        }
        // Resolve the actual inner allocation on this after-children pass;
        // wrapper margin and unused space are not badge anchor geometry.
        let badge_size = self.badge.resolved_size(&ctx.theme);
        let bound = self.geometry_bounds.is_bound();
        let local = crate::prepared_paint::local(ctx, &self.geometry_bounds, bound);
        let anchor = if ctx.detached_frame().is_some() {
            ctx.detached_frame().unwrap().local()
        } else {
            let Some(child) = self.inner.id() else {
                self.painted_overflow.set(Insets::ZERO);
                return;
            };
            let Some(rect) = ctx.child_bounds(child) else {
                self.painted_overflow.set(Insets::ZERO);
                return;
            };
            self.geometry_bounds.to_local_rect(rect)
        };
        let logical = compute_overlay_bounds(anchor, badge_size, self.badge.position_value());
        let visual =
            crate::prepared_paint::visual(ctx, &self.geometry_bounds, bound, anchor, logical);
        let overlay = crate::prepared_paint::visual_rect(ctx, &self.geometry_bounds, bound, visual);
        // The badge is painted INLINE (no arena node of its own), so the
        // runtime's group opacity never sees its `.opacity`: apply it here.
        let opacity = self
            .badge
            .style_properties()
            .and_then(|declared| declared.opacity.as_ref())
            .map(MaybeSignal::get)
            .filter(|o| o.is_finite())
            .map_or(1.0, |o| o.clamp(0.0, 1.0));
        crate::pseudo_state_paint::with_inline_opacity_layer(ctx, opacity, |ctx| {
            self.badge.paint(ctx, overlay);
        });
        self.painted_overflow.set(self.overflow(
            &ctx.theme,
            local,
            anchor,
            crate::prepared_paint::direction(ctx, &self.geometry_bounds, bound),
        ));
    }
    fn overflow(
        &self,
        theme: &openapp_style::ComputedStyle,
        bounds: SpaceRect<openapp_geo::space::Local>,
        anchor: SpaceRect<openapp_geo::space::Local>,
        direction: openapp_geo::LayoutDirection,
    ) -> Insets {
        if self.badge.is_hidden() {
            return Insets::ZERO;
        }
        let overlay = direction.visual(
            anchor,
            compute_overlay_bounds(
                anchor,
                self.badge.resolved_size(theme),
                self.badge.position_value(),
            ),
        );
        let bounds = direction.visual(bounds, bounds);
        Insets {
            left: (bounds.origin.x - overlay.origin.x + 1.0).max(0.0),
            top: (bounds.origin.y - overlay.origin.y + 1.0).max(0.0),
            right: (overlay.origin.x + overlay.size.width - bounds.origin.x - bounds.size.width
                + 1.0)
                .max(0.0),
            bottom: (overlay.origin.y + overlay.size.height - bounds.origin.y - bounds.size.height
                + 1.0)
                .max(0.0),
        }
    }
}

impl Renderable for BadgedWidget {
    fn paint(&self, ctx: &mut PaintCtx<'_>, _bounds: Rect) {
        // Explicit transient painting has no runtime child walk. Retain its
        // decoration in this phase; mounted decoration runs only after children.
        if ctx.detached_frame().is_some() {
            self.paint_badge_overlay(ctx);
        }
    }
}

impl openapp_widget::Sizable for BadgedWidget {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for BadgedWidget {
    fn paint_over_children(&self, ctx: &mut PaintCtx<'_>, _bounds: Rect) {
        if ctx.detached_frame().is_none() {
            self.paint_badge_overlay(ctx);
        }
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let mount = openapp_widget::GeometryMount::bounds(&self.geometry_bounds);
        Some(match self.inner.id() {
            Some(child) => mount.observe_child(child),
            None => mount,
        })
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let local = if self.geometry_bounds.is_bound() {
            self.geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
        } else {
            ctx.detached_frame()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                .local()
        };
        let anchor = if let Some(frame) = ctx.detached_frame() {
            frame.local()
        } else {
            let Some(child) = self.inner.id() else {
                self.prepared_overflow.set(Insets::ZERO);
                return;
            };
            let Some(rect) = ctx.child_bounds(child) else {
                self.prepared_overflow.set(Insets::ZERO);
                return;
            };
            self.geometry_bounds.to_local_rect(rect)
        };
        self.prepared_overflow
            .set(self.overflow(ctx.theme, local, anchor, ctx.direction));
    }
    fn paint_overflow(&self) -> Insets {
        openapp_widget::union_overflow(self.prepared_overflow.get(), self.painted_overflow.get())
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Delegate to inner — the badge is non-interactive overlay
        // decoration. The Badge widget's own `Widget::handle`
        // returns `Ignored` per the rustdoc above; this delegation
        // means a click on the badge region still reaches the inner
        // widget's click handler (Apple HIG: badge does not steal
        // clicks from its parent). Post-drain the inner is an arena
        // node of its own, so the runtime's hit-test dispatches to it
        // directly by id; the wrapper has nothing to forward to.
        match self.inner.pending() {
            Some(inner) => inner.handle(ctx, event),
            None => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        // Post-drain the arena-resident inner reports its own focusability.
        self.inner.pending().is_some_and(|w| w.is_focusable())
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// A TRANSPARENT single-child wrapper (the `MenuBarGroup` /
    /// `Dynamic` shape): the badge is paint-only decoration over the inner
    /// widget's box, so the wrapper has no geometry of its own — its fill
    /// intent derives from the inner widget, and a structural placement reaches
    /// through it to the inner widget.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_anchor(openapp_geo::Alignment::TopLeft)
                .with_pass_through(true),
        )
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-11` arena-sole-owner migration: report the realized
        // inner's OWN arena id (the typed `Child`) so the live arena
        // `children()` walk reaches the inner directly — hit-test / paint /
        // a11y / find / teardown all traverse this surface. This REPLACES the
        // pre-migration `self.inner.children(out)` delegation (which pushed the
        // inner's GRANDchildren, never the inner itself). Pre-drain (a direct,
        // never-mounted use) `inner_child` is `None` and the walk sees a leaf —
        // the historical shape, mirroring [`crate::Dialog`]'s `children()`.
        if let Some(child) = self.inner.child() {
            out.push(child.id());
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.inner.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.inner.forget(id);
    }

    fn type_name(&self) -> &'static str {
        "BadgedWidget"
    }

    /// **AccessKit accessibility-node override.** Badges are decorative
    /// annotation, not the primary AT surface, so the
    /// wrapper publishes the inner widget's accessibility node
    /// verbatim. Callers who want the badge content announced should
    /// opt the wrapped widget's name into reflecting the badge
    /// (e.g. "Inbox, 5 unread").
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // Post-drain the arena-resident inner publishes its own AT node via
        // the arena walk; the wrapper (decorative) publishes nothing.
        self.inner.pending().and_then(|w| w.accessibility())
    }
}

/// Compute the badge overlay bounds anchored to a corner of the
/// inner widget's bounds. The overlay overhangs the inner bounds by
/// half its size in each axis — matches macOS Mail / Slack
/// "notification bubble" overhang.
///
/// Pure function — consumed by [`Widget::paint_over_children`] and exposed for
/// testing.
pub fn compute_overlay_bounds<S>(
    inner_bounds: SpaceRect<S>,
    badge_size: Size,
    position: BadgePosition,
) -> SpaceRect<S> {
    let overhang_x = badge_size.width * 0.5;
    let overhang_y = badge_size.height * 0.5;
    let origin = match position {
        BadgePosition::TopTrailing | BadgePosition::Inline => SpacePoint::new(
            inner_bounds.origin.x + inner_bounds.size.width - overhang_x,
            inner_bounds.origin.y - overhang_y,
        ),
        BadgePosition::TopLeading => SpacePoint::new(
            inner_bounds.origin.x - overhang_x,
            inner_bounds.origin.y - overhang_y,
        ),
        BadgePosition::BottomTrailing => SpacePoint::new(
            inner_bounds.origin.x + inner_bounds.size.width - overhang_x,
            inner_bounds.origin.y + inner_bounds.size.height - overhang_y,
        ),
        BadgePosition::BottomLeading => SpacePoint::new(
            inner_bounds.origin.x - overhang_x,
            inner_bounds.origin.y + inner_bounds.size.height - overhang_y,
        ),
    };
    SpaceRect {
        origin,
        size: badge_size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The property builders come from the blanket `impl<T: Styleable> Styled`,
    // so the trait has to be in scope to call one.
    use openapp_widget::Styled;

    impl Badge {
        /// The rule in en-US (`format_count` takes a locale).
        fn format_count_en(count: u32, max_count: u32) -> String {
            Badge::format_count(count, max_count, &"en-US".parse().expect("en-US"))
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-count-format-rule
    #[test]
    fn format_count_below_max_is_literal() {
        assert_eq!(Badge::format_count_en(0, 99), "0");
        assert_eq!(Badge::format_count_en(1, 99), "1");
        assert_eq!(Badge::format_count_en(5, 99), "5");
        assert_eq!(Badge::format_count_en(99, 99), "99");
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-count-overflow-suffix
    #[test]
    fn format_count_above_max_renders_overflow_suffix() {
        assert_eq!(Badge::format_count_en(100, 99), "99+");
        assert_eq!(Badge::format_count_en(999, 99), "99+");
        assert_eq!(Badge::format_count_en(1000, 999), "999+");
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-1M-shorthand
    #[test]
    fn format_count_one_million_renders_million_plus_shorthand() {
        assert_eq!(Badge::format_count_en(1_000_000, 99), "99+");
        assert_eq!(Badge::format_count_en(1_500_000, 99), "99+");
        // Boundary — 999_999 does NOT trigger the shorthand.
        assert_eq!(Badge::format_count_en(999_999, 99), "99+");
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-hide-when-zero
    #[test]
    fn hide_when_zero_default_true_hides_count_of_zero() {
        let b = Badge::count(0u32);
        assert!(b.is_hidden(), "hide_when_zero(true) + count==0 should hide");
        let visible = Badge::count(0u32).hide_when_zero(false);
        assert!(!visible.is_hidden());
    }

    fn solid(p: Paint) -> Color {
        p.solid_color()
            .unwrap_or_else(|| panic!("expected a solid fill, got {p:?}"))
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-severity-is-a-default-the-properties-beat
    #[test]
    fn background_and_color_beat_the_severity_in_either_order() {
        let theme = openapp_style::Theme::light();
        let mark = Color::rgb(0x10, 0x20, 0x30);
        let ink = Color::rgb(0xF0, 0xE0, 0xD0);
        for b in [
            Badge::count(3u32)
                .background(Paint::Solid(mark))
                .color(ink)
                .severity(Severity::Warning),
            Badge::count(3u32)
                .severity(Severity::Warning)
                .background(Paint::Solid(mark))
                .color(ink),
        ] {
            let (fill, glyph) = b.resolved_fill_and_ink(&theme);
            assert_eq!((solid(fill), glyph), (mark, ink));
        }
        // The severity alone is the default pair.
        let (fill, glyph) = Badge::count(3u32)
            .severity(Severity::Warning)
            .resolved_fill_and_ink(&theme);
        assert_eq!((solid(fill), glyph), Severity::Warning.fill_and_ink(&theme));
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-own-fill-gets-a-legible-role-ink
    #[test]
    fn an_own_background_gets_a_legible_role_ink() {
        for theme in [openapp_style::Theme::light(), openapp_style::Theme::dark()] {
            // White under the Error severity's white ink: the ink moves to the
            // better ROLE pole, never a literal.
            let white = Color::rgb(0xFF, 0xFF, 0xFF);
            let (_, glyph) = Badge::label("W")
                .background(Paint::Solid(white))
                .resolved_fill_and_ink(&theme);
            assert!(
                glyph == theme.on_background || glyph == theme.background,
                "a role pole, got {glyph:?}"
            );
            assert!((glyph).contrast_against(white) >= 4.5);
            // A dark fill keeps the severity's own white ink.
            let dark = Color::rgb(0x20, 0x20, 0x20);
            let (_, glyph) = Badge::label("W")
                .background(Paint::Solid(dark))
                .resolved_fill_and_ink(&theme);
            assert_eq!(glyph, theme.on_error);
        }
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-default-color-is-the-error-role
    #[test]
    fn default_badge_is_the_error_role_and_its_ink() {
        for theme in [openapp_style::Theme::light(), openapp_style::Theme::dark()] {
            let (fill, glyph) = Badge::count(5u32).resolved_fill_and_ink(&theme);
            assert_eq!(
                (solid(fill), glyph),
                (openapp_style::defaults::badge_fill(&theme), theme.on_error),
                "the default badge is the error role's DERIVED badge fill"
            );
        }
        let mut brand = openapp_style::Theme::light();
        brand.error = Color::rgb(0x12, 0x34, 0x56);
        brand.on_error = Color::rgb(0xFE, 0xDC, 0xBA);
        let (fill, glyph) = Badge::count(5u32).resolved_fill_and_ink(&brand);
        assert_eq!(
            (solid(fill), glyph),
            (brand.error, brand.on_error),
            "a brand error pair recolours the default badge"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-overlay-bounds-top-trailing
    #[test]
    fn overlay_bounds_top_trailing_overhangs_corner() {
        let inner = Rect {
            origin: Point::new(100.0, 200.0),
            size: Size {
                width: 40.0,
                height: 40.0,
            },
        };
        let badge_size = Size {
            width: 20.0,
            height: 16.0,
        };
        let r = compute_overlay_bounds(inner, badge_size, BadgePosition::TopTrailing);
        // Overhang = badge.size * 0.5 in each axis. Top-trailing →
        // x = inner.right - overhang_x; y = inner.top - overhang_y.
        assert!((r.origin.x - (100.0 + 40.0 - 10.0)).abs() < f32::EPSILON);
        assert!((r.origin.y - (200.0 - 8.0)).abs() < f32::EPSILON);
        assert_eq!(r.size, badge_size);
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-dot-has-no-text
    #[test]
    fn dot_kind_intrinsic_size_is_dot_diameter() {
        let b = Badge::dot();
        let s = b.intrinsic_size();
        assert_eq!(s.width, BADGE_DOT_DIAMETER);
        assert_eq!(s.height, BADGE_DOT_DIAMETER);
        assert!(b.__peek_count().is_none());
        assert!(b.__peek_label().is_none());
        // P4.13-fix1 wiring — assert `__is_count_kind()` returns false
        // for a dot badge. Pairs with the count-kind assertion below.
        assert!(!b.__is_count_kind());
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-label-peek-roundtrip
    #[test]
    fn label_kind_peek_returns_text() {
        let b = Badge::label(String::from("NEW"));
        assert_eq!(b.__peek_label(), Some(String::from("NEW")));
        assert!(b.__peek_count().is_none());
        // P4.13-fix1 wiring — label-kind badge is also not count-kind.
        assert!(!b.__is_count_kind());
    }

    // SEAM-TEST-TAXONOMY: cell=D8×L2; kind=mechanism-witness; mechanism=badge-count-kind-roundtrip
    #[test]
    fn count_kind_is_count_kind_returns_true() {
        // P4.13-fix1 — pairs with `dot_kind_intrinsic_size_is_dot_diameter`
        // and `label_kind_peek_returns_text` to round-trip the
        // count/dot/label discriminator via `__is_count_kind()` per
        // the `badge_count_overflow.rs` ship-gate consumer shape.
        let b = Badge::count(3u32);
        assert!(b.__is_count_kind());
        assert_eq!(b.__peek_count(), Some(3));
        assert!(b.__peek_label().is_none());
    }
}

#[cfg(test)]
mod logical_overlay_controls {
    use super::*;
    #[test]
    fn all_logical_corners_reflect_overlay_and_overflow_together() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                use openapp_geo::{space::Local, LayoutDirection};
                let local = SpaceRect::<Local>::new(0.0, 0.0, 123.0, 39.0);
                let theme = openapp_style::ComputedStyle::root_default();
                for position in [
                    BadgePosition::TopTrailing,
                    BadgePosition::TopLeading,
                    BadgePosition::BottomTrailing,
                    BadgePosition::BottomLeading,
                    BadgePosition::Inline,
                ] {
                    let widget =
                        WidgetBadge::badge(crate::button("host"), badge(3u32).position(position));
                    let logical =
                        compute_overlay_bounds(local, widget.badge.resolved_size(&theme), position);
                    let left = LayoutDirection::Ltr.visual(local, logical);
                    let right = LayoutDirection::Rtl.visual(local, logical);
                    assert_eq!(
                        right.origin.x,
                        local.size.width - left.origin.x - left.size.width
                    );
                    assert_eq!(right.origin.y, left.origin.y);
                    assert_eq!(right.size, left.size);
                    let ltr = widget.overflow(&theme, local, local, LayoutDirection::Ltr);
                    let rtl = widget.overflow(&theme, local, local, LayoutDirection::Rtl);
                    assert_eq!(ltr.left, rtl.right);
                    assert_eq!(ltr.right, rtl.left);
                    assert_eq!(ltr.top, rtl.top);
                    assert_eq!(ltr.bottom, rtl.bottom);
                    assert!(
                        ltr.left > 0.0 || ltr.right > 0.0,
                        "real overhang must remain declared"
                    );
                }
            })
        });
    }
}

#[cfg(all(test, feature = "__test-support"))]
mod canonical_child_anchor_controls {
    use super::*;
    use openapp_geo::LayoutDirection;
    use openapp_signals::Signal;
    use openapp_widget::{LayoutStyle, Sizable, Styled, WidgetApp};

    const MARKER: Color = Color::rgb(225, 32, 160);
    struct Child {
        width: Signal<f32>,
        margin: Signal<f32>,
    }
    impl Renderable for Child {
        fn paint(&self, ctx: &mut PaintCtx<'_>, rect: Rect) {
            ctx.painter
                .fill_rect(rect, &Paint::Solid(Color::rgb(30, 70, 170)));
        }
    }
    impl Widget for Child {
        fn style_properties(&self) -> Option<&StyleProps> {
            None
        }
        fn type_name(&self) -> &'static str {
            "BadgeAnchorChild"
        }
        fn layout_style(&self) -> LayoutStyle {
            LayoutStyle::default()
                .with_width(openapp_widget::Dimension::Px(self.width.get()))
                .with_margin(Insets::uniform(self.margin.get()).into())
        }
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::rigid(Size {
                width: self.width.get(),
                height: 32.0,
            }))
        }
    }
    #[test]
    fn explicit_transient_badge_keeps_exactly_one_decoration_draw() {
        crate::test_worker::on_main(|| {
            let wrapper = openapp_widget::build_arena::paint_build(|| {
                Child {
                    width: Signal::new(120.0),
                    margin: Signal::new(0.0),
                }
                .badge(Badge::dot().background(MARKER))
            });
            let mut mock = openapp_widgets_testkit::MockPainter::new();
            openapp_widgets_testkit::paint_prepared_fixture(
                (
                    &wrapper,
                    Rect::new(80.0, 50.0, 120.0, 80.0),
                    &openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()),
                ),
                &mut mock,
            );
            assert_eq!(
                mock.circles.len(),
                1,
                "explicit detached decoration is retained exactly once"
            );
            assert_eq!(mock.circles[0].center, Point::new(200.0, 50.0));
            assert_eq!(mock.circles[0].radius, 4.0);
            assert!(matches!(&mock.circles[0].paint, Paint::Solid(color) if *color == MARKER));
            // This deliberately does not assert pending-child rendering, which
            // the historical never-mounted wrapper did not perform.
        });
    }
    #[test]
    fn child_resize_and_margin_reprepare_badge_anchor_under_unchanged_outer_container() {
        crate::test_worker::on_main(|| {
            for row in [false, true] {
                for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                    let width = Signal::new(140.0);
                    let margin = Signal::new(6.0);
                    let (w, m) = (width.clone(), margin.clone());
                    let position = if direction.is_rtl() {
                        BadgePosition::TopLeading
                    } else {
                        BadgePosition::TopTrailing
                    };
                    let app = WidgetApp::new_once(move || {
                        // The Badge wrapper is transparent: hold the outer
                        // container fixed while the real child changes.
                        let decorated = crate::container().width(200.0).height(96.0).body(
                            Child {
                                width: w,
                                margin: m,
                            }
                            .badge(Badge::dot().position(position).background(MARKER)),
                        );
                        let root: Box<dyn Widget> = if row {
                            Box::new(crate::row().padding(Insets::uniform(64.0)).child(decorated))
                        } else {
                            Box::new(
                                crate::column()
                                    .padding(Insets::uniform(64.0))
                                    .child(decorated),
                            )
                        };
                        WidgetApp::root(root)
                    });
                    let viewport = Size {
                        width: 420.0,
                        height: 180.0,
                    };
                    let mut h = {
                        let __w606_mount_app = app;
                        let __w606_mount_size = viewport;
                        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                            .unpainted()
                            .install(__w606_mount_app)
                    };
                    let window = h.app().primary_window();
                    h.app_mut().set_layout_direction(window, direction);
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let (parent, child, outer) = {
                        let rt = h.app().runtime(window).unwrap();
                        let arena = rt.arena();
                        let ids = rt.descendants(rt.root().unwrap());
                        (
                            ids.iter()
                                .copied()
                                .find(|id| arena.get(*id).unwrap().type_name() == "BadgedWidget")
                                .unwrap(),
                            ids.iter()
                                .copied()
                                .find(|id| {
                                    arena.get(*id).unwrap().type_name() == "BadgeAnchorChild"
                                })
                                .unwrap(),
                            ids.iter()
                                .copied()
                                .find(|id| arena.get(*id).unwrap().type_name() == "Container")
                                .unwrap(),
                        )
                    };
                    let original_outer = h.widget_bounds(outer).unwrap();
                    for (next_width, next_margin) in [(140.0, 6.0), (220.0, 12.0)] {
                        width.set_if_changed(next_width);
                        margin.set_if_changed(next_margin);
                        {
                            let rt = h.app_mut().runtime_mut(window).unwrap();
                            rt.flush_signals();
                            rt.layout(viewport);
                            rt.flush_signals();
                            rt.prepare_geometry();
                            let own = rt.bounds_for_test_support().get(parent).unwrap();
                            let anchor = rt.bounds_for_test_support().get(child).unwrap();
                            assert_eq!(
                                rt.bounds_for_test_support().get(outer).unwrap().size,
                                original_outer.size,
                                "the enclosing allocation stays fixed"
                            );
                            assert_eq!(
                                own.size, anchor.size,
                                "transparent Badge carries the actual child box"
                            );
                            assert_eq!(anchor.size.width, next_width);
                            let arena = rt.arena();
                            let badged = (arena.get(parent).unwrap() as &dyn std::any::Any)
                                .downcast_ref::<BadgedWidget>()
                                .unwrap();
                            let required =
                                (anchor.origin.x + anchor.size.width + BADGE_DOT_DIAMETER * 0.5
                                    - own.origin.x
                                    - own.size.width)
                                    .max(0.0);
                            assert!(
                                badged.prepared_overflow.get().right >= required,
                                "child geometry must invalidate prepared overflow BEFORE paint"
                            );
                        }
                        h.tick();
                        let anchor = h.widget_bounds(child).unwrap();
                        let center = (anchor.origin.x + anchor.size.width, anchor.origin.y);
                        let (pw, ph) = h.physical_size();
                        let x = (center.0 * pw as f32 / viewport.width).round() as usize;
                        let y = (center.1 * ph as f32 / viewport.height).round() as usize;
                        assert!(x < pw as usize && y < ph as usize,
                            "badge sample must be inside native canvas: row={row} direction={direction:?} width={next_width} margin={next_margin} anchor={anchor:?} pixel=({x},{y}) canvas=({pw},{ph})");
                        let pixels = h.framebuffer_rgba();
                        let offset = (y * pw as usize + x) * 4;
                        assert_eq!(&pixels[offset..offset + 3], &[225, 32, 160],
                            "badge dot must anchor to current actual child: row={row} direction={direction:?} width={next_width} margin={next_margin} anchor={anchor:?}");
                        // This point is inside BOTH the opaque child and the dot,
                        // well inside its radius4: parent-before-child paint is wrong.
                        let inside_x =
                            ((center.0 - 1.0) * pw as f32 / viewport.width).round() as usize;
                        let inside_y =
                            ((center.1 + 1.0) * ph as f32 / viewport.height).round() as usize;
                        assert!(inside_x < pw as usize && inside_y < ph as usize);
                        let inside = (inside_y * pw as usize + inside_x) * 4;
                        assert_eq!(&pixels[inside..inside+3], &[225,32,160],
                            "badge must paint OVER its opaque child: row={row} direction={direction:?} width={next_width} margin={next_margin} anchor={anchor:?}");
                    }
                }
            }
        });
    }
}
