//! [`Divider`] — a hairline RULE between regions.
//!
//! Defaults to a horizontal divider;
//! [`divider_horizontal`] / [`divider_vertical`] select orientation
//! explicitly. Its one style axis is the PARTS axis:
//! [`Divider::rule_style`] takes the shared [`HairlineStyle`] kind.
//!
//! The rule is painted through the kind's ONE geometry
//! ([`HairlineStyle::rule_rect`]): `thickness` across the run, trimmed by
//! `inset` at both ends of the run, CENTRED on the cross axis of the box the
//! divider is laid out into. The divider's own cross size is the thickness;
//! room around it is layout (give it a `.height(..)` / `.width(..)`, or space
//! its parent), not a property of the rule.
//!
//! All Dividers report `is_focusable() -> false`.

use crate::Orientation;
use openapp_geo::{Size, WidgetId};
use openapp_widget::{HairlineStyle, PaintCtx, Renderable, Widget};

/// The stock rule thickness (logical px) when [`Divider::rule_style`] sets none.
const DEFAULT_THICKNESS: f32 = 1.0;
/// The stock along-run trim (logical px) when [`Divider::rule_style`] sets none.
const DEFAULT_INSET: f32 = 0.0;

/// A hairline rule. Direction defaults to horizontal.
///
/// Stock look: a 1 px rule in THE derived rule color
/// ([`openapp_style::defaults::rule`] — `on_background` at a fixed alpha, so it
/// follows the theme's text role and a `with_theme` scope), no trim. Restyle it
/// with [`Self::rule_style`]; every field of the [`HairlineStyle`] is reactive.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{divider, divider_vertical};
/// use openapp_widget::HairlineStyle;
/// use openapp_paint::Color;
///
/// let _h = divider().rule_style(HairlineStyle::new().color(Color::rgb(0xCC, 0xCC, 0xCC)));
/// // A 2 px vertical rule, pulled in 4 px from its top and bottom ends.
/// let _v = divider_vertical().rule_style(HairlineStyle::new().thickness(2.0).inset(4.0));
/// ```
pub struct Divider {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    orientation: Orientation,
    /// The RULE part (`color` / `thickness` / `inset`), all-unset by default.
    /// Every field resolves through a SUBSCRIBING read where it is consumed:
    /// `thickness` in `layout` (the cross size — a bound signal relayouts),
    /// `color` / `thickness` / `inset` in `paint` (a bound signal repaints).
    rule: HairlineStyle,
}

impl Divider {
    /// Construct a horizontal divider with default styling.
    pub fn new() -> Self {
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            orientation: Orientation::Horizontal,
            rule: HairlineStyle::new(),
        }
    }

    /// **The RULE part** — style the divider's rule with the shared
    /// [`HairlineStyle`] kind. Unset fields keep the stock look:
    ///
    /// * `color` — default [`openapp_style::defaults::rule`] of the theme in
    ///   scope (`on_background` at a fixed alpha);
    /// * `thickness` — the rule's extent across its run, default `1.0`. It is
    ///   also the divider's cross size, so a bound `Signal` relayouts;
    /// * `inset` — symmetric trim from both ends along the run, default `0.0`.
    ///
    /// Each field accepts a plain value or a `Signal`; a `set()` repaints (and,
    /// for `thickness`, relayouts).
    pub fn rule_style(mut self, style: HairlineStyle) -> Self {
        self.rule = style;
        self
    }
}

impl Default for Divider {
    fn default() -> Self {
        Self::new()
    }
}

/// Horizontal 1px divider. Same as [`divider_horizontal`].
pub fn divider() -> Divider {
    Divider::new()
}

/// Horizontal 1px [`Divider`]. Companion to [`divider_vertical`];
/// shorthand for [`divider`] (the orientation-default constructor).
/// Re-exported from the `openapp` umbrella next to its vertical
/// sibling.
pub fn divider_horizontal() -> Divider {
    Divider::new()
}

/// Vertical 1px [`Divider`]. Companion to [`divider_horizontal`].
/// Re-exported from the `openapp` umbrella alongside its horizontal
/// sibling; the canonical user-visible API for vertical separators.
pub fn divider_vertical() -> Divider {
    let mut d = Divider::new();
    d.orientation = Orientation::Vertical;
    d
}

impl Renderable for Divider {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The kind's ONE rule geometry: thickness across the run, trimmed by
        // the inset at both ends, centred on the cross axis of `bounds`.
        let line = HairlineStyle::rule_rect(
            bounds,
            self.orientation,
            self.rule.resolve_thickness(DEFAULT_THICKNESS),
            self.rule.resolve_inset(DEFAULT_INSET),
        );
        // The stock ink is THE derived rule color of the theme in scope; a
        // part `color` wins (SUBSCRIBING read — a bound signal repaints).
        let ink = self.rule.resolve_color(
            openapp_style::defaults::rule(ctx.app_theme()),
            ctx.app_theme(),
        );
        // Round-to-pixel SNAP (ARCH §7.2 step 4; v0.1 polish) and the
        // empty-rule guard: the divider is the canonical 1-logical-pixel
        // FILLED line, so its near edge lands on a whole device pixel
        // (`PaintCtx::snap_fill_rect`) — and an empty rule (thickness 0,
        // fully trimmed) paints nothing instead of a snapped 1 px dot.
        HairlineStyle::fill_rule(ctx, line, ink);
    }
}

impl openapp_widget::Sizable for Divider {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for Divider {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Divider {
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget — no children.
    }

    fn type_name(&self) -> &'static str {
        "Divider"
    }

    /// **Mechanism B.** The Divider's MAIN axis tracks the
    /// available extent (`c.max`); the CROSS axis is the rule
    /// thickness. So it is width-DEPENDENT and sources its
    /// first-class connected-tree size from a `width→Size` closure (the
    /// connected-tree `width→Size` contract). For the default Horizontal orientation the width
    /// arg IS the main axis: the divider FILLS it (`Some(w) ⇒ w`); the
    /// max-content ask (`None`) reports `0` so the divider does NOT inflate
    /// its container's intrinsic width — exactly the live driver's
    /// `c.constrain(c.max)` fill behavior. For a Vertical divider the width
    /// arg is the CROSS axis (= the rule's thickness) and the main
    /// (height) tracks the parent. Replaces the capture-from-bridge channel.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let orientation = self.orientation;
        let cross = self.rule.resolve_thickness(DEFAULT_THICKNESS);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                match orientation {
                    // Horizontal: width arg = main; FILL it (`None` ⇒ 0 max-content
                    // so the divider does not inflate the container width).
                    Orientation::Horizontal => Size {
                        width: width.unwrap_or(0.0),
                        height: cross,
                    },
                    // Vertical: width arg = cross (the rule's thickness); the
                    // main (height) is governed by the parent's cross-stretch, not
                    // the measure closure, so report the cross width + a 0-height
                    // max-content (the live `c.constrain(c.max.height)` fill).
                    Orientation::Vertical => Size {
                        width: cross,
                        height: 0.0,
                    },
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when a role or name was declared (`Accessible`)
    /// to opt the divider into AT publishing. The opt-in shape mirrors
    /// `Button::accessibility` — Divider is structurally a layout-only
    /// primitive and the framework default is to skip it from the AT
    /// tree (return `None`). Consumers that want a separator role on
    /// the AT tree (canonical use case: top-level horizontal separator
    /// between regions, vertical splitter between panes) opt in via
    /// `.accessibility_role(AxRole::Separator)`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14h — opt-in via EITHER a declared role (`Accessible::accessibility_role`) OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to the natural `AxRole::Separator` when
        // only a name was supplied. A plain `divider()` with no a11y builder
        // stays decorative and returns `None` (the v0.1 opt-in contract holds).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Separator;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
}

/// __test-support helpers. Gated behind the crate's
/// `__test-support` feature.
#[cfg(any(test, feature = "__test-support"))]
impl Divider {
    /// Whether this divider is horizontal (__test-support).
    #[doc(hidden)]
    pub fn is_horizontal_for_test(&self) -> bool {
        matches!(self.orientation, Orientation::Horizontal)
    }

    /// Whether this divider is vertical (__test-support).
    #[doc(hidden)]
    pub fn is_vertical_for_test(&self) -> bool {
        matches!(self.orientation, Orientation::Vertical)
    }
}
