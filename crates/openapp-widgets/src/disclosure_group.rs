//! [`DisclosureGroup`] — a header that expands and collapses the body below it.
//!
//! # Animation
//!
//! DisclosureGroup's height transition uses [`Animated<f32>`]
//! verbatim. No parallel animation machinery: the reactive height
//! drives an internal `Animated<f32>` whose `animate_to` / `snap_to`
//! semantics flow through that primitive.
//!
//! # Reduce-motion seam
//!
//! The expand / collapse eases over the `ExpandCollapse` motion role of the
//! cascade's `MotionScale` (200 ms ease-out stock). Reduce
//! motion arrives as `MotionScale::instant()` — collapsed in ONE place,
//! `Theme::adapted_for_accessibility` — so the role reads `0` and the toggle
//! commits the target in one synchronous `snap_to` (`is_animating()` is
//! `false` right after it).
//!
//! # Theme cascade
//!
//! Paint reads `ctx.theme.color` per paint for the header text + the
//! chevron. The body's intrinsic paint flows through whatever
//! theme-aware children the user supplied.
//!
//! # Production caller
//!
//! Wired in `examples/todo/src/lib.rs::build_todo_body` as a sidebar
//! "Advanced filters" collapsible section.
use openapp_signals::SignalBinding;
use openapp_widget::ChildSlot;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Local};
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{EventResult, MouseButton, UiEvent};
use openapp_signals::{guarded_root_effect, EffectHandle, ReadSignal, Signal};
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, StyleProps, StyleSlots, StyleTarget, Styleable,
};
use openapp_widget::animation::{motion_animated, Animated};
use openapp_widget::{EventCtx, MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena};

/// Visual constants per macOS HIG conventions.
const HEADER_HEIGHT: f32 = 32.0;
const HEADER_FONT_SIZE: f32 = 14.0;
const CHEVRON_GLYPH_SIZE: f32 = 12.0;
/// The disclosure glyphs: the one place to swap them.
const DISCLOSURE_COLLAPSED: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronRight;
/// See [`DISCLOSURE_COLLAPSED`].
const DISCLOSURE_EXPANDED: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronDown;
/// The header's inset from its edge to the chevron (and from the chevron to the
/// label) — the stock pack over the cascade's spacing ramp.
fn chevron_inset(style: &openapp_style::ComputedStyle) -> f32 {
    openapp_style::defaults::disclosure_header_inset(&style.spacing)
}

/// The label's inset past a leading chevron: inset + glyph + inset (the retired
/// `LABEL_INSET` was `28.0` = `8 + 12 + 8`).
fn label_inset(style: &openapp_style::ComputedStyle) -> f32 {
    chevron_inset(style) + CHEVRON_GLYPH_SIZE + chevron_inset(style)
}
#[derive(Clone, Copy, PartialEq)]
struct HeaderMetrics {
    font_size: f32,
    height: f32,
    label_width: f32,
}
impl Default for HeaderMetrics {
    fn default() -> Self {
        Self {
            font_size: HEADER_FONT_SIZE,
            height: HEADER_HEIGHT,
            label_width: 0.0,
        }
    }
}

#[derive(Clone, PartialEq)]
struct DisclosureHeaderGeometry {
    header: openapp_geo::space::Rect<Local>,
    content: openapp_geo::space::Rect<Local>,
    metrics: HeaderMetrics,
    typography: Rc<openapp_style::ComputedStyle>,
}
fn disclosure_header_metrics(
    theme: &openapp_style::ComputedStyle,
    label: &MaybeSignal<String>,
    custom: bool,
    declared: Option<&MaybeSignal<openapp_style::FontSize>>,
    part: &openapp_widget::LabelStyle,
    custom_height: f32,
) -> HeaderMetrics {
    if custom {
        return HeaderMetrics {
            height: if custom_height.is_finite() {
                custom_height.max(HEADER_HEIGHT)
            } else {
                HEADER_HEIGHT
            },
            ..HeaderMetrics::default()
        };
    }
    // Card `w3-21`: the header LABEL part over the declared size.
    let font_size = crate::typography::label_part_font_size(
        theme,
        theme.type_scale.body,
        declared.map(|value| value.get()),
        part,
    );
    let text_size = crate::typography::label_size(theme, &label.get(), font_size);
    HeaderMetrics {
        font_size,
        height: (text_size.height + HEADER_HEIGHT - HEADER_FONT_SIZE).max(HEADER_HEIGHT),
        label_width: text_size.width,
    }
}
fn disclosure_header_preferred_width(
    style: &openapp_style::ComputedStyle,
    metrics: HeaderMetrics,
    position: ChevronPosition,
    has_icon: bool,
) -> f32 {
    let inset = chevron_inset(style);
    let icon = if has_icon {
        crate::button::button_icon_box(metrics.font_size) + crate::button::icon_label_gap(style)
    } else {
        0.0
    };
    match position {
        ChevronPosition::Leading => label_inset(style) + icon + metrics.label_width + inset,
        ChevronPosition::Trailing => {
            inset
                + icon
                + metrics.label_width
                + crate::button::icon_label_gap(style)
                + CHEVRON_GLYPH_SIZE
                + inset
        }
    }
}
fn disclosure_header_geometry(
    bounds: openapp_geo::space::Rect<Committed>,
    theme: &openapp_style::ComputedStyle,
    metrics: HeaderMetrics,
    position: ChevronPosition,
    has_icon: bool,
) -> DisclosureHeaderGeometry {
    let local =
        openapp_geo::space::Rect::<Local>::new(0.0, 0.0, bounds.size.width, bounds.size.height);
    let mut geometry = DisclosureHeaderGeometry {
        header: local
            .split_edge(openapp_geo::RectEdge::Top, metrics.height, 0.0)
            .0,
        content: openapp_geo::space::Rect::new(0.0, 0.0, 0.0, 0.0),
        metrics,
        typography: Rc::new(theme.clone()),
    };
    let (_, _, _, x) = disclosure_header_positions(&geometry, position, has_icon);
    geometry.content = disclosure_header_content_rect(&geometry, x, position);
    geometry
}
fn disclosure_header_positions(
    geometry: &DisclosureHeaderGeometry,
    position: ChevronPosition,
    has_icon: bool,
) -> (f32, f32, f32, f32) {
    let header = geometry.header;
    let inset = chevron_inset(&geometry.typography);
    let (chevron_x, label_x) = match position {
        ChevronPosition::Leading => (
            header.origin.x + inset,
            header.origin.x + label_inset(&geometry.typography),
        ),
        ChevronPosition::Trailing => (
            header.origin.x + header.size.width - inset - CHEVRON_GLYPH_SIZE,
            header.origin.x + inset,
        ),
    };
    let label_text_x = if has_icon {
        label_x
            + (crate::button::button_icon_box(geometry.metrics.font_size)
                + crate::button::icon_label_gap(&geometry.typography))
    } else {
        label_x
    };
    (inset, chevron_x, label_x, label_text_x)
}
fn disclosure_header_content_rect(
    geometry: &DisclosureHeaderGeometry,
    label_text_x: f32,
    position: ChevronPosition,
) -> openapp_geo::space::Rect<Local> {
    let right = match position {
        ChevronPosition::Leading => {
            geometry.header.origin.x + geometry.header.size.width
                - chevron_inset(&geometry.typography)
        }
        ChevronPosition::Trailing => {
            geometry.header.origin.x + geometry.header.size.width
                - chevron_inset(&geometry.typography)
                - CHEVRON_GLYPH_SIZE
                - crate::button::icon_label_gap(&geometry.typography)
        }
    };
    openapp_geo::space::Rect::new(
        label_text_x,
        geometry.header.origin.y,
        (right - label_text_x).max(0.0),
        geometry.metrics.height,
    )
}

// ─────────────────────────────────────────────────────────────────────────
// ChevronPosition
// ─────────────────────────────────────────────────────────────────────────

/// Where the disclosure-triangle (`▶` / `▼`) renders relative to the
/// header label.
///
/// `#[non_exhaustive]` per the workspace's enum-stability convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ChevronPosition {
    /// Triangle at the leading (left in LTR) edge of the header — the
    /// macOS-system convention (System Settings sections, Finder Get
    /// Info disclosures). Default variant.
    #[default]
    Leading,
    /// Triangle at the trailing (right in LTR) edge of the header.
    Trailing,
}

// ─────────────────────────────────────────────────────────────────────────
// DisclosureGroup
// ─────────────────────────────────────────────────────────────────────────

/// Header + collapsible body widget.
///
/// `DisclosureGroup` consumes the [`Animated<f32>`] primitive
/// to animate body height between `0` and the body's
/// measured intrinsic height on toggle.
///
/// Construction:
///
/// ```ignore
/// use openapp_widgets::{DisclosureGroup, container};
/// use openapp_signals::Signal;
///
/// let expanded = Signal::new(false);
/// let group = DisclosureGroup::new("Advanced filters", expanded)
///     .body(container());
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct DisclosureGroup {
    prepared_header: Rc<openapp_widget::PreparedGeometry<DisclosureHeaderGeometry>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    /// styleable-adoption family 4 — the header's ONE style storage, resolved
    /// over [`openapp_style::defaults::disclosure_group_slots`].
    slots: StyleSlots<StyleProps>,
    /// The storage `.disabled(..)` writes, handed to the
    /// runtime's DISABLED producer.
    is_disabled: MaybeSignal<bool>,
    sizing: openapp_widget::LayoutStyle,
    /// Header label — accepts static string or reactive
    /// `Signal<String>` via `MaybeSignal<String>`.
    label: MaybeSignal<String>,
    /// Reactive expand/collapse signal. Caller-owned. The widget
    /// subscribes via `.get()` in `layout`; a `set(...)` triggers the
    /// height animation on the next frame.
    expanded: SignalBinding<bool>,
    /// Canonical body slot, shared with the private clipping host. A pending
    /// value is realized through ChildSlot; both owners retain the same id.
    body: Rc<RefCell<ChildSlot>>,
    body_host: RefCell<ChildSlot>,
    toggle: RefCell<ChildSlot>,
    toggle_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    custom_header_height: Signal<f32>,
    /// Chevron position — leading (macOS default) or trailing.
    chevron_position: ChevronPosition,
    /// The cascade's motion scale, stamped on the layout pass
    /// and shared with the natural-body effect: the expand / collapse reads
    /// its `ExpandCollapse` role.
    motion: Rc<Cell<openapp_style::MotionScale>>,
    /// Internal `Animated<f32>` — lazy-constructed on first toggle.
    /// `RefCell` so the layout body (`&self`) can lazy-initialize.
    ///
    /// **coder-unit 3/4 (natural-body Signal bridge).** Wrapped in an
    /// `Rc` so the natural-body-height `root_effect` (installed in
    /// `mount`, `'static`, outlives any per-build scope)
    /// can clone-capture and drive the animation OFF the `&self` borrow.
    /// `Rc<RefCell<..>>` derefs to `&RefCell<..>`, so every existing
    /// `.borrow()` / `.borrow_mut()` call site is byte-unchanged.
    animated_height: Rc<RefCell<Option<Animated<f32>>>>,
    /// Cached body intrinsic height — measured on layout. The toggle
    /// path reads this to compute the target height for the
    /// `animate_to` call.
    ///
    /// This cell is written ONLY from the
    /// re-homed commit-walk hook [`Widget::commit_layout_side_effect`]
    /// (which moves [`Self::pending_measured_body_height`] into it AFTER
    /// the body's rect is committed), never from inside the measure phase
    /// (`Renderable::layout` / `__lay_out_children`). The in-measure
    /// `measured_body_height.set` writes (formerly at `:386` / `:661`)
    /// are gone — the grep gate pins this.
    ///
    /// **coder-unit 3/4 (natural-body Signal bridge).** Wrapped in an
    /// `Rc` so the natural-body-height `root_effect` can clone-capture
    /// and write the freshly-committed natural height (the write the
    /// next `structural_placement` read consumes) OFF the `&self`
    /// borrow. `Rc<Cell<f32>>` derefs to `&Cell<f32>`, so every existing
    /// `.get()` / `.set()` call site is byte-unchanged.
    measured_body_height: Rc<Cell<f32>>,
    /// **The body intrinsic STAGED during the
    /// pass.** `__lay_out_children` pre-measures the arena-resident body
    /// and stages the intrinsic height HERE (an internal scratch cell,
    /// NOT the load-bearing `measured_body_height` the toggle/animation
    /// read). The re-homed commit-walk hook
    /// [`Widget::commit_layout_side_effect`] moves this into
    /// [`Self::measured_body_height`] AFTER the rect commit, once per
    /// pass — re-homing the write out of the measure phase.
    /// Staging into a scratch cell is NOT a write to the sizing signal
    /// the grep gate scopes (`measured_body_height.set`); it is the
    /// measure→commit hand-off the commit-then-fire order requires.
    pending_measured_body_height: Cell<f32>,
    /// Previous `expanded` value observed at layout-time. The layout
    /// pass diffs current vs prior to drive `animate_to` exactly once
    /// per toggle (idempotent on no-change).
    prior_expanded: Cell<Option<bool>>,
    /// Header bounds published during geometry preparation, before input.
    /// The MouseUp arm uses the same band as paint and body placement.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Whether the `▶`/`▼` disclosure
    /// triangle mirrors horizontally under an RTL base direction. Default
    /// `true`; set `false` via [`Self::flip_in_rtl`] to keep it in its LTR
    /// orientation even under RTL.
    flip_in_rtl: bool,
    /// Optional LEADING glyph painted to
    /// the LEFT of the header label (after the chevron, before the title text;
    /// the label shifts right by `icon_box + gap`), mirroring [`crate::Button`]'s
    /// leading icon arm. Default `None` ⇒ no icon
    /// (the paint arm is fully short-circuited when `None`). Set
    /// via [`Self::icon`]. Holds the [`openapp_paint::Icon`] resource by value
    /// (Debug-not-Clone — it owns its `usvg::Tree` + per-`(size, scale_factor,
    /// tint)` raster cache), read through its `&self` rasterize entry in `paint`.
    icon: Option<openapp_paint::Icon>,
    /// **Animated-transition opt-out.** When `false`, an
    /// expand/collapse toggle jumps INSTANTLY (`snap_to`) instead of easing
    /// over the `ExpandCollapse` motion role — the same instant path reduce
    /// motion takes (its `instant` scale). Default `true`
    /// (animation on). Set via [`Self::animate`].
    animate: bool,
    /// **Custom header widget override.** When `Some`, the
    /// supplied widget mounts in the header content region in place of the
    /// default label. Handled child events win; unhandled header presses toggle.
    /// The empty slot retains the built-in label. Set via
    /// [`Self::header_widget`].
    header_widget: RefCell<ChildSlot>,
    /// The built-in header label's LABEL part (ink + type size).
    header_label_style: openapp_widget::LabelStyle,
    /// **coder-unit 3/4 (natural-body Signal bridge).** The arena-registered
    /// `Signal<f32>` carrying THIS group's cap-free natural body height. The
    /// runtime publishes into it — change-guarded, inside the traced
    /// `layout::commit_disclosure_natural_body_height` span — reading it back
    /// from the arena's `natural_body_height_registry` (mirrors the RS-6
    /// `SizeReporter` precedent). The `root_effect` installed in
    /// [`Widget::mount`] subscribes to this Signal (its SOLE
    /// tracked dep) and reproduces the old
    /// `__commit_disclosure_natural_body_height` override verbatim: write the
    /// `measured_body_height` cell + retarget the live animation. Init `0.0`
    /// (the effect's first at-install run is a guarded no-op).
    natural_body_height_signal: Signal<f32>,
    /// **coder-unit 3/4.** Idempotency latch so a re-`mount`
    /// (e.g. re-registration after a subtree swap) never installs a SECOND
    /// natural-body effect. Set `true` the first time the effect is installed.
    effect_installed: Cell<bool>,
    /// **coder-unit 3/4.** Holds the natural-body `root_effect`'s
    /// [`EffectHandle`] for exactly the widget's lifetime — dropping the
    /// `DisclosureGroup` drops this handle, which disposes the effect (the
    /// arena teardown sweep independently drops the registry's Signal clone).
    /// `root_effect` (not `effect`) is required: the effect is a
    /// per-widget-lifetime bridge that must OUTLIVE any transient per-build
    /// `SignalScope`.
    _natural_body_effect: RefCell<Option<EffectHandle>>,
}

/// House free fn — equivalent to [`DisclosureGroup::new`]. Shipped per the
/// house free-fn convention.
pub fn disclosure_group(
    label: impl Into<MaybeSignal<String>>,
    expanded: impl Into<SignalBinding<bool>>,
) -> DisclosureGroup {
    let expanded: SignalBinding<bool> = expanded.into();
    DisclosureGroup::new(label, expanded)
}

impl DisclosureGroup {
    fn resolve_header_metrics(&self, theme: &openapp_style::ComputedStyle) -> HeaderMetrics {
        let custom = !self.header_widget.borrow().is_empty();
        disclosure_header_metrics(
            theme,
            &self.label,
            custom,
            self.style_properties()
                .and_then(|declared| declared.font_size.as_ref()),
            &self.header_label_style,
            self.custom_header_height.get(),
        )
    }

    #[cfg(any(test, feature = "__test-support"))]
    #[doc(hidden)]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    /// Disable the group: its header takes no pointer or
    /// keyboard toggle, and the runtime dims header and body in one layer.
    /// Accepts a static value or a signal.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Construct a new DisclosureGroup with the given header label and
    /// expand/collapse signal.
    ///
    /// `expanded` is the ONE binding of the open/closed state: the group opens
    /// on its current value (seed it with the initial state), a header click
    /// writes the negated value back, and the group follows any write the app
    /// makes. Building the group never writes it.
    pub fn new(
        label: impl Into<MaybeSignal<String>>,
        expanded: impl Into<SignalBinding<bool>>,
    ) -> Self {
        let expanded: SignalBinding<bool> = expanded.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            slots: StyleSlots::default(),
            is_disabled: MaybeSignal::value(false),
            prepared_header: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            sizing: openapp_widget::LayoutStyle::default(),
            label: label.into(),
            expanded,
            body: Rc::new(RefCell::new(ChildSlot::default())),
            body_host: RefCell::new(ChildSlot::default()),
            toggle: RefCell::new(ChildSlot::default()),
            toggle_states: openapp_widget::MountBound::new(),
            custom_header_height: Signal::new(0.0),

            chevron_position: ChevronPosition::default(),
            motion: Rc::new(Cell::new(openapp_style::MotionScale::baseline())),
            animated_height: Rc::new(RefCell::new(None)),
            measured_body_height: Rc::new(Cell::new(0.0)),
            pending_measured_body_height: Cell::new(0.0),
            prior_expanded: Cell::new(None),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            // P5.0-i18n C6/B2c — direction-sensitive triangle mirrors under RTL
            // by default; opt out via `.flip_in_rtl(false)`.
            flip_in_rtl: true,
            // Phase 6.2 icon-sweep (card p62-08) — no leading glyph by default;
            // `None` short-circuits the header icon paint arm so a no-icon
            // DisclosureGroup header is byte-identical to pre-icon-sweep.
            icon: None,
            // WIDGETS.md §40 — animation on by default; `.animate(false)`
            // routes toggles through the instant `snap_to` path.
            animate: true,
            // Owner ruling #1: the bound `expanded` Signal IS the toggle
            // channel — there is no `on_toggle` callback (observe the Signal).
            // WIDGETS.md §40 — default text header; `.header_widget(..)` swaps
            // in a custom header subtree mounted in the header strip.
            header_widget: RefCell::new(ChildSlot::default()),
            header_label_style: openapp_widget::LabelStyle::new(),
            // coder-unit 3/4 — natural-body Signal bridge; init 0.0 so the
            // effect's at-install run is a guarded no-op.
            natural_body_height_signal: Signal::new(0.0),
            effect_installed: Cell::new(false),
            _natural_body_effect: RefCell::new(None),
        }
    }

    /// Set a LEADING glyph painted to
    /// the LEFT of the header label (after the chevron, before the title text;
    /// the label shifts right by `icon_box + gap`), mirroring
    /// [`crate::Button::icon`]. Takes the [`openapp_paint::Icon`] resource by
    /// value (it is Debug-not-Clone — it owns its `usvg::Tree` + raster cache).
    /// Pre-tint the glyph via the resource's own `.tint(Color)` before passing
    /// it for a themed monochrome icon.
    pub fn icon(mut self, icon: impl Into<openapp_paint::Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Set the body widget. Replaces any prior body.
    ///
    /// **Dual-mode adoption.** The body
    /// routes through [`openapp_widget::ChildSlot::new`]: with a
    /// live ambient build cx it self-inserts through the `insert_dyn` funnel
    /// AT CONSTRUCTION and only its arena id is stored (`body_id`);
    /// otherwise (the value-box fallback) it is held in the `body` slot
    /// until this group is itself inserted into a [`WidgetArena`] and the
    /// RETAINED [`Widget::register_children`] compat drain
    /// realizes it. Either way the connected paint/layout path
    /// is identical: `children()` reports `body_id` and the runtime walk
    /// drives the arena-resident body; the pending `self.body` measurement
    /// arms fire only for a never-inserted value box (the __test-support
    /// direct-`Renderable` path).
    ///
    /// Replace semantics: a prior PENDING body is dropped; a prior
    /// cx-live-adopted body is queued for the arena's deferred drop
    /// ([`ChildSlot::replace`]) — it never stays in the arena
    /// without a parent.
    pub fn body(self, body: impl Widget + 'static) -> Self {
        self.body.borrow_mut().replace(body.into_boxed_widget());
        self
    }

    /// Style the built-in header label — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part: its ink (unset: the
    /// header's) and type size (unset or invalid: the group's declared size,
    /// else the Body step), WITHOUT the body — `Styled::font_size` sizes both.
    /// Read by the header's measure AND paint. A custom header widget styles
    /// itself.
    pub fn header_label_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.header_label_style = style;
        self
    }

    /// Override the chevron position (default
    /// [`ChevronPosition::Leading`]).
    pub fn chevron_position(mut self, pos: ChevronPosition) -> Self {
        self.chevron_position = pos;
        self
    }

    /// Opt OUT of RTL mirroring for
    /// this disclosure group's `▶`/`▼` triangle glyph. Default `true` (the
    /// triangle mirrors horizontally under an RTL base direction). Pass `false`
    /// to keep the triangle in its LTR orientation even under RTL.
    pub fn flip_in_rtl(mut self, flip: bool) -> Self {
        self.flip_in_rtl = flip;
        self
    }

    /// The bound expanded/collapsed bit — the caller's Signal handed to
    /// [`Self::new`]. This Signal IS the toggle's change channel — observe it
    /// with an `effect`. A cheap refcount-bumped handle (the `*_signal()` accessor
    /// spelling).
    pub fn expanded_signal(&self) -> ReadSignal<bool> {
        self.expanded.read_only()
    }

    /// **Opt out of the animated height transition (default
    /// `true`).** When `false`, expand/collapse jumps instantly (`snap_to`)
    /// instead of easing over the `ExpandCollapse` motion role — the same
    /// instant path reduce motion takes (its `instant` scale).
    pub fn animate(mut self, animate: bool) -> Self {
        self.animate = animate;
        self
    }

    /// **Override the default text header with a custom
    /// widget.** The supplied widget renders in the header content region in
    /// place of the label text; the disclosure chevron (and the whole-header
    /// click-to-toggle affordance) are retained. Mounted in the header
    /// content region; descendants own normal input, focus and accessibility.
    /// Handled child events win; unhandled header presses toggle the group.
    pub fn header_widget(self, w: impl Widget + 'static) -> Self {
        self.header_widget
            .borrow_mut()
            .replace(Box::new(DisclosureContentHost::header(
                w.into_boxed_widget(),
                self.custom_header_height.clone(),
                self.prepared_header.clone(),
            )));
        self
    }

    /// `#[doc(hidden)]` __test-support — read the current animated
    /// height value.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __current_height_for_test(&self) -> f32 {
        match self.animated_height.borrow().as_ref() {
            Some(anim) => anim.value_signal().peek(),
            None => 0.0,
        }
    }

    /// `#[doc(hidden)]` __test-support — `true` if the height animation
    /// is currently in progress.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __is_animating_for_test(&self) -> bool {
        match self.animated_height.borrow().as_ref() {
            Some(anim) => anim.is_animating(),
            None => false,
        }
    }

    /// `#[doc(hidden)]` __test-support — read the measured body
    /// intrinsic height.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __measured_body_height_for_test(&self) -> f32 {
        self.measured_body_height.get()
    }

    // w3-17 retirement (2026-09-23): __poison_pending_for_test and its
    // pending_body_rect/pending_own_size stores are gone. Structural placement
    // has used solved geometry since the structural-pass migration.

    /// `#[doc(hidden)]` __test-support — invoke the toggle handler
    /// (read reduce_motion + drive animate_to/snap_to) WITHOUT a
    /// synthetic event. Used by the reduce-motion ship-gate to drive
    /// the toggle through the SAME code path as a header click.
    ///
    /// Returns the target height the toggle drove toward.
    ///
    /// **cfg-gated test backdoor.** The
    /// production path is the header MouseUp arm at
    /// `Widget::handle` (line 502-522) which calls the same
    /// `.set(...) + drive_animation_to(...)` sequence; that
    /// arm is the production caller for the DisclosureGroup
    /// expanded-toggle behaviour. A ship-gate test
    /// drives the toggle through the
    /// header click rather than this backdoor; the reduce-motion
    /// crate-local test keeps the
    /// backdoor as the per-frame animation seam witness shape
    /// (the test sub-shape there asserts on
    /// `is_animating()` immediately post-toggle, which
    /// requires bypassing the layout pass). Gated with
    /// `#[cfg(any(test, feature = "__test-support"))]`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __toggle_for_test(&self) -> f32 {
        let new_state = !self.expanded.peek();
        self.expanded.set_if_changed(new_state);
        // Drive the animation path explicitly — production code does
        // this from `layout` based on the prior_expanded diff, but the
        // __test-support hook bypasses the layout pass.
        let target = if new_state {
            self.measured_body_height.get()
        } else {
            0.0
        };
        self.drive_animation_to(target);
        // Mirror the header-click gesture so the test backdoor drives the SAME
        // observable path (the `expanded` Signal write).
        target
    }

    /// **Painted-frame __test-support hook.**
    ///
    /// Snap the internal `Animated<f32>` to `progress * measured_body_height`
    /// without running the easing curve. Used by the 0%/50%/100%
    /// painted-frame goldens (`disclosure_group_painted_frame.rs`) to
    /// observe an intermediate animation state in a deterministic
    /// painted frame.
    ///
    /// `progress` is clamped to `[0.0, 1.0]`. `expanded` is also
    /// set (`true` when progress > 0; `false` when progress == 0)
    /// so the paint body's clip-to-rendered-height arm fires
    /// correctly.
    ///
    /// Gated with `#[cfg(any(test, feature = "__test-support"))]` —
    /// production code never calls this.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __set_animation_progress_for_test(&self, progress: f32) {
        let clamped = progress.clamp(0.0, 1.0);
        self.ensure_animated();
        let target = self.measured_body_height.get() * clamped;
        if let Some(anim) = self.animated_height.borrow().as_ref() {
            anim.snap_to(target);
        }
        self.expanded.set_if_changed(clamped > 0.0);
    }

    /// Force-resolve the animated height (seed if necessary) and
    /// drive the animation toward `target` over the `ExpandCollapse` motion
    /// role (a zero duration — reduce motion — snaps).
    ///
    /// **coder-unit 3/4.** Thin `&self` delegate over
    /// [`drive_animation_to_core`] — the SAME body the natural-body
    /// `root_effect` calls (off the `&self` borrow) with the `Rc`-shared
    /// state. Both paths are byte-identical drivers.
    fn drive_animation_to(&self, target: f32) {
        // coder-unit 3/4 — delegate to the `&self`-free core so the natural-body
        // `root_effect` shares the SAME driver. `self.animate` threads the
        // WIDGETS.md §40 `.animate(false)` instant-path opt-out (landed after
        // this branch's base) INTO the core, so both the toggle path and the
        // effect honor it.
        drive_animation_to_core(
            &self.animated_height,
            &self.expanded,
            &self.measured_body_height,
            self.motion.get(),
            self.animate,
            target,
        );
    }

    /// **WCAG 2.1.1 keyboard-operability toggle.** The single toggle
    /// primitive the pointer-`MouseUp` header arm AND the keyboard
    /// `Space`/`Enter` arm ([`Widget::handle`]) share: flip `expanded`,
    /// retarget the collapse/expand animation. Byte-identical to the sequence the
    /// header-click and the inbound AT `set_accessibility_expand_action`
    /// paths run, so a keyboard toggle is indistinguishable from a pointer
    /// toggle to every downstream reader (the bound `expanded` signal, the
    /// animation, the callback).
    fn toggle_expanded(&self) {
        let new_state = !self.expanded.peek();
        self.expanded.set_if_changed(new_state);
        let target = if new_state {
            self.measured_body_height.get()
        } else {
            0.0
        };
        self.drive_animation_to(target);
    }

    /// Lazy-initialize the internal `Animated<f32>`. Mirrors the
    /// `Sidebar::ensure_animated` shape: `animated()` requires the
    /// active animation scope which exists at layout/paint time
    /// (the runtime provides it while it lays out and paints).
    ///
    /// **coder-unit 3/4.** Thin `&self` delegate over
    /// [`ensure_animated_core`].
    fn ensure_animated(&self) {
        ensure_animated_core(
            &self.animated_height,
            &self.expanded,
            &self.measured_body_height,
        );
    }
}

/// **coder-unit 3/4 — the `&self`-free animation driver.** Body extracted
/// verbatim from `DisclosureGroup::drive_animation_to` so BOTH the `&self`
/// method AND the natural-body `root_effect` (which cannot borrow `&self`)
/// can drive the animation over the `Rc`-shared cells. The timing is the
/// `ExpandCollapse` motion role of `motion`: reduce motion
/// arrives as its `instant` scale and snaps.
fn drive_animation_to_core(
    animated_height: &RefCell<Option<Animated<f32>>>,
    expanded: &SignalBinding<bool>,
    measured_body_height: &Cell<f32>,
    motion: openapp_style::MotionScale,
    animate: bool,
    target: f32,
) {
    ensure_animated_core(animated_height, expanded, measured_body_height);
    if let Some(anim) = animated_height.borrow().as_ref() {
        // WIDGETS.md §40 — `.animate(false)` forces the instant path: jump
        // straight to the target, no easing frames.
        if animate {
            anim.animate_to_with(
                target,
                openapp_style::defaults::motion(
                    &motion,
                    openapp_style::defaults::MotionRole::ExpandCollapse,
                ),
            );
        } else {
            anim.snap_to(target);
        }
    }
}

/// **coder-unit 3/4 — the `&self`-free lazy `Animated<f32>` seed.** Body
/// extracted verbatim from `DisclosureGroup::ensure_animated`.
fn ensure_animated_core(
    animated_height: &RefCell<Option<Animated<f32>>>,
    expanded: &SignalBinding<bool>,
    measured_body_height: &Cell<f32>,
) {
    if animated_height.borrow().is_some() {
        return;
    }
    let initial = if expanded.peek() {
        measured_body_height.get()
    } else {
        0.0
    };
    let anim = motion_animated::<f32>(initial);
    *animated_height.borrow_mut() = Some(anim);
}

impl Renderable for DisclosureGroup {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let geometry = self
            .prepared_header
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let metrics = geometry.metrics;
        // P4.22 §3.8 AP#15 BINDING (HOVER header) + AP#11 (PRESSED/
        // FOCUS/DISABLED) — pseudo-state-bit read.
        let mut psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        if let Some(bits) = self.toggle_states.get() {
            // The toggle's focus and press drive the header look (api-leftovers-5:
            // through the read's doors; was four field writes).
            let toggle = crate::pseudo_state_paint::PseudoStateRead::from_bits(bits);
            psr = psr.with_focus_from(toggle).with_pointer(
                psr.hovered(),
                toggle.active(),
                toggle.pressed(),
            );
        }
        // Phase 5.7 (Color Wiring, p57-11 / D8): the chrome-overlay +
        // focus-ring discriminator reads the AUTHORITATIVE mode bit on the
        // resolved `Theme` (guess->fact; byte-identical for the built-in
        // themes per D8b/D5) instead of the eradicated luminance guess.
        let label = self.label.get();
        let cur_expanded = self.expanded.peek();
        // styleable-adoption family 4 — the HEADER resolves the group's one
        // slot stack over its stock pack: the band's box, the pointer wash
        // (P4.22 §3.8), the focus ring and the label ink all come out of it.
        // A disabled group's dim is the runtime's one layer around the header
        // AND the body (card w3-03), not a per-ink alpha here.
        let header = resolve_style_slots(
            &geometry.typography,
            &self.slots,
            &openapp_style::defaults::disclosure_group_slots(ctx.app_theme()),
            AccessibilityPreferences::default(),
            psr.states(), // A disclosure has no ON state: expanded is the chevron's.
        );
        let fg = header.ink(ctx.app_theme());

        // Header chrome.
        let header_rect = crate::prepared_paint::rect_with_offset(
            ctx,
            &self.geometry_bounds,
            self.prepared_header.is_reactive(),
            geometry.header,
            0.0,
            0.0,
        );
        openapp_widget::paint_resolved_surface(
            ctx,
            header_rect,
            header.corner_radius,
            &openapp_widget::ResolvedSurface::of(&header, ctx.app_theme()),
        );
        // focus-outline — the resolved focus rung's ring, drawn just INSIDE the
        // full-width header row (an outside ring would overlap the body below
        // and the row above), through the one painter.
        openapp_widget::paint_outline_ring(
            ctx,
            header_rect,
            header.corner_radius,
            header.outline(ctx.app_theme()).inside(),
        );
        let chevron = if cur_expanded {
            DISCLOSURE_EXPANDED
        } else {
            DISCLOSURE_COLLAPSED
        };
        // Card `w3-03`: the disclosure chevron is THE secondary ink on the
        // header's ground (the page) — it was the inherited text ink @ 192.
        let chevron_color = openapp_style::defaults::muted_ink(
            ctx.app_theme(),
            openapp_style::GroundRole::Background,
        )
        .resolve(ctx.app_theme());
        let header_local = geometry.header;
        let place =
            |ctx: &PaintCtx<'_>, rect: openapp_geo::space::Rect<openapp_geo::space::Local>| {
                crate::prepared_paint::visual_rect(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_header.is_reactive(),
                    crate::prepared_paint::visual(
                        ctx,
                        &self.geometry_bounds,
                        self.prepared_header.is_reactive(),
                        header_local,
                        rect,
                    ),
                )
            };
        let (inset, chevron_x, label_x, label_text_x) =
            disclosure_header_positions(&geometry, self.chevron_position, self.icon.is_some());
        // P5.0-i18n C6/B2c (p5i18n-21) — mirror the chevron glyph box about
        // its own center under an RTL base direction, unless opted out via
        // `.flip_in_rtl(false)`. The leading/trailing INSET already follows
        // `ChevronPosition`; the shared mapping also reflects its position.
        // The header LABEL draw below is NOT mirrored. Card glyph-icons: the
        // chevron is a template icon on the icon ink ladder, not text.
        let mirror_chevron = ctx.direction.is_rtl() && self.flip_in_rtl;
        let chevron_center = place(
            ctx,
            openapp_geo::space::Rect::new(
                chevron_x + CHEVRON_GLYPH_SIZE * 0.5,
                header_local.origin.y + metrics.height * 0.5,
                0.0,
                0.0,
            ),
        )
        .origin;
        crate::glyph_icon::draw_glyph_icon(
            ctx.painter,
            ctx.scale_factor,
            chevron,
            chevron_center,
            crate::glyph_icon::glyph_side(CHEVRON_GLYPH_SIZE),
            chevron_color,
            mirror_chevron,
        );
        // Phase 6.2 icon-sweep (card p62-08) — leading icon arm. When an icon is
        // set, paint the glyph at the label inset (`label_x`, after the chevron)
        // and shift the title text right by `icon_box + gap` (so the glyph
        // precedes the label). When `None`, this arm is skipped and the label
        // paints at the unshifted `label_x` — byte-identical to pre-icon-sweep.
        // Mirror of `Button::icon`'s Leading arm; rasterize via the resource's
        // `(size, scale_factor, tint)` cache and blit through the EXISTING
        // `Painter::draw_image`. The chevron position is untouched.
        if let Some(icon) = self.icon.as_ref() {
            let icon_box = crate::button::button_icon_box(metrics.font_size);
            let icon_y = header_local.origin.y + (metrics.height - icon_box) * 0.5;
            let dest = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(label_x, icon_y),
                size: Size {
                    width: icon_box,
                    height: icon_box,
                },
            };
            if let Some(image) = icon.rasterized_image_or_tinted(
                icon_box,
                icon_box,
                ctx.scale_factor,
                openapp_paint::IconInk::inherited(fg),
            ) {
                let dest = place(ctx, dest);
                ctx.painter.draw_image(&image, dest);
            }
        }
        // WIDGETS.md §40 header_widget — when a custom header widget is set it
        // replaces the default label text in the header content region (from
        // `label_text_x` to the header's right edge); the chevron + any leading
        // icon are retained. A realized header paints through the runtime.
        // An empty slot keeps the built-in paragraph.
        if self.header_widget.borrow().is_empty() {
            let label_para = crate::typography::paragraph(
                &geometry.typography,
                ctx.direction,
                &label,
                metrics.font_size,
                // Card `w3-21`: the header LABEL part's ink.
                self.header_label_style.resolve_color(fg, ctx.app_theme()),
            );
            let right = match self.chevron_position {
                ChevronPosition::Leading => header_local.origin.x + header_local.size.width - inset,
                ChevronPosition::Trailing => {
                    chevron_x - crate::button::icon_label_gap(&geometry.typography)
                }
            };
            let label_clip = place(
                ctx,
                openapp_geo::space::Rect::new(
                    label_text_x,
                    header_local.origin.y,
                    (right - label_text_x).max(0.0),
                    header_local.size.height,
                ),
            );
            ctx.painter.save();
            ctx.painter.clip_rect(label_clip);
            let band = openapp_geo::space::Rect::new(
                label_text_x,
                header_local.origin.y,
                (right - label_text_x).max(0.0),
                metrics.height,
            );
            let band = place(ctx, band);
            ctx.painter.draw_paragraph(
                &label_para,
                label_para.origin_in(
                    band,
                    TextBox::CapBand,
                    if ctx.direction.is_rtl() {
                        Alignment::CenterRight
                    } else {
                        Alignment::CenterLeft
                    },
                ),
            );
            ctx.painter.restore();
        }

        // The runtime paints registered body content at its animated allocation
        // after this node's chrome. Pending values do not paint descendants.
    }
}

// Private mounted layout owners. Natural measurement is the existing runtime
// producer, never the animated band fed back into the content's intrinsic size.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DisclosureContentKind {
    Header,
    Body,
}
struct DisclosureContentHost {
    sizing: openapp_widget::LayoutStyle,
    content: Rc<RefCell<ChildSlot>>,
    natural_extent: Signal<f32>,
    kind: DisclosureContentKind,
    mounted_id: Cell<Option<WidgetId>>,
    header_geometry: Option<Rc<openapp_widget::PreparedGeometry<DisclosureHeaderGeometry>>>,
    geometry_bounds: openapp_widget::GeometryBounds,
}
impl DisclosureContentHost {
    fn header(
        content: Box<dyn Widget>,
        natural_extent: Signal<f32>,
        geometry: Rc<openapp_widget::PreparedGeometry<DisclosureHeaderGeometry>>,
    ) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            content: Rc::new(RefCell::new(ChildSlot::new(content))),
            natural_extent,
            kind: DisclosureContentKind::Header,
            mounted_id: Cell::new(None),
            header_geometry: Some(geometry),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
        }
    }
    fn body(content: Rc<RefCell<ChildSlot>>, natural_extent: Signal<f32>) -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            content,
            natural_extent,
            kind: DisclosureContentKind::Body,
            mounted_id: Cell::new(None),
            header_geometry: None,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
        }
    }
}
impl Renderable for DisclosureContentHost {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: openapp_geo::space::Rect<Committed>) {}
}
impl openapp_widget::Sizable for DisclosureContentHost {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for DisclosureContentHost {
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.content.borrow().id());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.content.borrow_mut().realize(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.content.borrow_mut().forget(id);
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        if self.kind == DisclosureContentKind::Body {
            openapp_widget::Mapping::new().clip(openapp_widget::MappingValue::computed(|bounds| {
                Some(openapp_widget::ChildClip::square(bounds))
            }))
        } else {
            openapp_widget::Mapping::new().hit_self(false)
        }
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::sequence(
            openapp_widget::FlexDirection::Column,
            0.0,
            openapp_widget::FloorAxes::CrossOnly,
            self.content.borrow().id(),
        ))
    }
    fn natural_measure_body(&self) -> Option<WidgetId> {
        if self.kind == DisclosureContentKind::Header {
            self.mounted_id.get()
        } else {
            None
        }
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.mounted_id.set(Some(mount.widget_id()));
        // Measure the host itself: only its allocation is unpinned. The actual
        // header keeps declared dimensions and ordinary wrapping/flex rules.
        if self.kind == DisclosureContentKind::Header {
            mount.natural_body_height(self.natural_extent.clone());
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        if self.kind == DisclosureContentKind::Header {
            // Natural measurement and placement share the group's content
            // region, including the chevron and icon reservations.
            let padding = self
                .header_geometry
                .as_ref()
                .and_then(|geometry| geometry.get())
                .map_or(openapp_geo::Insets::ZERO, |geometry| {
                    let rect = self
                        .geometry_bounds
                        .direction()
                        .unwrap_or_default()
                        .visual(geometry.header, geometry.content);
                    openapp_geo::Insets {
                        left: rect.origin.x.max(0.0),
                        right: (geometry.header.size.width - rect.origin.x - rect.size.width)
                            .max(0.0),
                        top: 0.0,
                        bottom: 0.0,
                    }
                });
            Some(
                openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                    .with_padding(padding),
            )
        } else {
            Some(openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Auto,
                Vec::new(),
            ))
        }
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        if self.kind == DisclosureContentKind::Header {
            return None;
        }
        let id = self.content.borrow().id()?;
        let height = self.natural_extent.get().max(0.0);
        Some(openapp_widget::StructuralPlacement::new(vec![
            openapp_widget::StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::new(0.0, 0.0, own.width, height),
            ),
        ]))
    }
    fn type_name(&self) -> &'static str {
        match self.kind {
            DisclosureContentKind::Header => "DisclosureHeaderHost",
            DisclosureContentKind::Body => "DisclosureBodyHost",
        }
    }
}
struct DisclosureToggle {
    sizing: openapp_widget::LayoutStyle,
    expanded: SignalBinding<bool>,
    ax: openapp_widget::AxDecl,
    states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    ax_effect: RefCell<Option<EffectHandle>>,
}
impl Renderable for DisclosureToggle {
    fn paint(&self, _: &mut PaintCtx<'_>, _: openapp_geo::space::Rect<Committed>) {}
}
impl openapp_widget::Sizable for DisclosureToggle {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl Widget for DisclosureToggle {
    // Heat 3 / U5-1 c — the toggle has no box of its own.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Button)
                .with_name(self.ax.name.as_ref().map(|name| name.get()))
                .with_state(
                    openapp_widget::AxState::default().with_expanded(Some(self.expanded.get())),
                ),
        )
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default()
            .expansion(self.expanded.peek(), |action, _| {
                self.expanded
                    .set_if_changed(matches!(action, openapp_a11y::AxExpandAction::Expand));
            })
            .click(|_| {
                self.expanded.set_if_changed(!self.expanded.peek());
            })
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn activates_on_space_enter(&self) -> bool {
        true
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        match event {
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if !ctx.press_released_outside() {
                    self.expanded.set_if_changed(!self.expanded.peek());
                }
                EventResult::Handled
            }
            UiEvent::KeyDown {
                key: openapp_platform::Key::Space | openapp_platform::Key::Enter,
                repeat: false,
                ..
            } => {
                self.expanded.set_if_changed(!self.expanded.peek());
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.bind(
            &self.states,
            mount
                .arena()
                .pseudo_state_source(mount.widget_id())
                .expect("mounted toggle state"),
        );
        let (expanded, name, states, repaint) = (
            self.expanded.clone(),
            self.ax.name.clone(),
            self.states.clone(),
            mount.repaint_handle(),
        );
        *self.ax_effect.borrow_mut() = Some(guarded_root_effect(move || {
            if states.get().is_none() {
                return;
            }
            let _ = expanded.get();
            if let Some(name) = &name {
                let _ = name.get();
            }
            repaint.accessibility();
        }));
    }
    fn type_name(&self) -> &'static str {
        "DisclosureToggle"
    }
}

/// styleable-adoption family 4 — the group's one style storage styles its
/// HEADER band: its box (fill, border, radius), the pointer wash, the focus
/// ring and the label ink, over
/// [`openapp_style::defaults::disclosure_group_slots`]. The disabled rung is
/// the runtime's one layer over header AND body. Rejected: `padding` (the
/// header's insets are theme tokens), `shadow` (the band casts none) and
/// `selected` (a disclosure is expanded, not selected — the chevron says so).
impl Styleable for DisclosureGroup {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Shadow | StyleTarget::Selected
        )
    }
}

impl openapp_widget::Sizable for DisclosureGroup {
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
impl openapp_widget::Accessible for DisclosureGroup {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl DisclosureGroup {
    fn apply_ax_expansion(&self, action: openapp_a11y::AxExpandAction) -> bool {
        let want = matches!(action, openapp_a11y::AxExpandAction::Expand);
        if self.expanded.peek() != want {
            self.expanded.set_if_changed(want);
            let target = if want {
                self.measured_body_height.get()
            } else {
                0.0
            };
            self.drive_animation_to(target);
        }
        true
    }
}

impl Widget for DisclosureGroup {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        let Some(expanded) = self.accessibility().and_then(|node| node.state.expanded) else {
            return openapp_widget::AxActionTable::default();
        };
        let table = openapp_widget::AxActionTable::default().expansion(expanded, |action, _ctx| {
            let _ = self.apply_ax_expansion(action);
        });
        table.click(|_ctx| {
            self.toggle_expanded();
        })
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        // Card `w3-25` — stamp the cascade's motion scale.
        self.motion.set(cascade.motion);
        // The header is this node's own chrome, not its body's content floor.
        // A hugging structural ancestor (including a ScrollContent root) must
        // see it before post-solve placement makes the body absolute. Otherwise
        // the ancestor solves to zero and feeds zero back into this group.
        //
        // w3-34b — the header's height is a FLOOR and a preference: a declared
        // `.height(..)` below it gets the floor (a minimum beats a declared
        // box, CSS), a declared `.min_height(..)` wins.
        let metrics = self.resolve_header_metrics(cascade);
        crate::flex_helper::floor_min_height(
            self.layout_style().resolve_spacing(&cascade.spacing),
            metrics.height,
        )
    }

    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let cascade = ctx.theme();
        if !self.header_widget.borrow().is_empty() {
            return None;
        }
        let metrics = self.resolve_header_metrics(cascade);
        let preferred = disclosure_header_preferred_width(
            cascade,
            metrics,
            self.chevron_position,
            self.icon.is_some(),
        );
        // This Auto structural container measures only its own horizontal
        // chrome. The real body's CrossOnly floor and the existing header /
        // animated-body height remain their respective sources of truth.
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.map_or(preferred, |width| preferred.min(width.max(0.0))),
                    height: 0.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let label = self.label.clone();
        let custom = !self.header_widget.borrow().is_empty();
        let declared = self
            .style_properties()
            .and_then(|props| props.font_size.clone());
        let header_label = self.header_label_style.clone();
        let custom_height = self.custom_header_height.clone();
        let position = self.chevron_position;
        let has_icon = self.icon.is_some();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_header, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let theme = inputs.style()?;
                            let metrics = disclosure_header_metrics(
                                &theme,
                                &label,
                                custom,
                                declared.as_ref(),
                                &header_label,
                                custom_height.get(),
                            );
                            Some(disclosure_header_geometry(
                                bounds, &theme, metrics, position, has_icon,
                            ))
                        },
                    )
                }),
            ),
        )
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            if self.prepared_header.is_reactive() {
                let _ = self.prepared_header.get();
            } else {
                self.prepared_header
                    .set_detached(disclosure_header_geometry(
                        bounds,
                        ctx.theme,
                        self.resolve_header_metrics(ctx.theme),
                        self.chevron_position,
                        self.icon.is_some(),
                    ));
            }
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states the header paints with — for the runtime's layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::disclosure_group_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // A disabled group never toggles (the Radio / Checkbox gate): the
        // runtime routes events to a disabled leaf, so the widget ignores them.
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        if let UiEvent::MouseUp {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            if let Some(header) = self.prepared_header.get() {
                let via = ctx.bubbled_from();
                let from_header = via.is_none()
                    || via == self.header_widget.borrow().id()
                    || via == self.toggle.borrow().id();
                if from_header
                    && !ctx.press_released_outside()
                    && header.header.contains(self.geometry_bounds.to_local(*pos))
                {
                    // WIDGETS.md §40 — the shared toggle primitive flips
                    // `expanded`, retargets the animation, and fires the
                    // imperative side-effect hook with the post-toggle value
                    // (Switch/Button idiom). The bound `expanded` signal stays
                    // the reactive source of truth.
                    self.toggle_expanded();
                    return EventResult::Handled;
                }
            }
        }
        // **WCAG 2.1.1 keyboard operability.** A disclosure is an expandable
        // button ([`Self::accessibility`] publishes `AxRole::Button` +
        // `state.expanded`); the keyboard contract for a button-like control is
        // `Space`/`Enter` activates. The runtime only routes a KeyDown here
        // when THIS widget holds focus (`is_focusable() == true` below puts it
        // in the tab ring), so an unfocused disclosure never sees this — it is
        // focus-scoped, not a global grab. Mirrors `Button` / `TabPanel`'s
        // `Space | Enter` activation and drives the SAME `toggle_expanded`
        // primitive the pointer + inbound-AT paths run.
        if let UiEvent::KeyDown {
            key: openapp_platform::Key::Space | openapp_platform::Key::Enter,
            repeat,
            ..
        } = event
        {
            if ctx.bubbled_from().is_none()
                || ctx.bubbled_from() == self.header_widget.borrow().id()
            {
                // A held key toggles once: the header lets its repeats through.
                if !*repeat {
                    self.toggle_expanded();
                }
                return EventResult::Handled;
            }
        }
        // Pending fixture body — delegate other events. Arena-resident bodies
        // get events through the runtime's own dispatch path; no
        // delegation needed here.
        if let Some(body) = self.body.borrow().pending() {
            return body.handle(ctx, event);
        }
        EventResult::Ignored
    }

    /// **WCAG 2.1.1 keyboard operability (a11y-airtight keyboard-operability
    /// gate).** A disclosure header is an interactive, expandable
    /// button-like control: it toggles on pointer click AND declares the
    /// inbound AccessKit `Action::Expand`/`Collapse` for VoiceOver. Before
    /// this it was NOT in the window tab ring (the `Widget` default
    /// `is_focusable() == false`), so keyboard-only users could reach it with
    /// neither Tab nor a `Space`/`Enter` toggle — a keyboard trap-by-omission.
    /// Making it focusable enrolls it in the window's tab ring so Tab lands
    /// on it and the KeyDown arm above operates it. The focus pseudo-state bit
    /// the runtime flips on gain is read by the header paint's cascaded style
    /// like every other focusable control.
    fn is_focusable(&self) -> bool {
        self.header_widget.borrow().is_empty()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "DisclosureGroup"
    }

    /// **AccessKit accessibility-node override.** The load-bearing
    /// semantic is the published
    /// `state.expanded = Some(self.expanded.peek())` — AT clients
    /// announce "expanded" / "collapsed" per the AccessKit
    /// `set_expanded(bool)` mapping (already wired through
    /// `ax_node_to_accesskit`).
    ///
    /// NAME-FROM-CONTENT by default, as for every labelled control: a
    /// disclosure with a visible header `label` names +
    /// publishes itself with ZERO a11y calls, exactly like a
    /// `<button>Advanced</button>` disclosure header on the web. Publish when a
    /// role OR an explicit name OR a named in-house icon
    /// (`owned_icon(OpenIcon::SettingsGear)` → `Icon::semantic_name`) OR a
    /// non-empty header label is present, defaulting the role to
    /// [`openapp_a11y::AxRole::Button`] (a disclosure is an expandable button).
    /// Name priority: an explicit `.accessibility_label(..)`
    /// > the icon's `semantic_name()` > the header `label` (name-from-content).
    /// A truly-empty disclosure (no builder, no named icon, empty label — a raw
    /// user SVG icon carries no name) still returns `None`: nothing to name;
    /// `a11y_audit` flags it.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let icon_name = self.icon.as_ref().and_then(|i| i.semantic_name());
        // Header-label read for name-from-content (signal-safe: the runtime's
        // publish step runs with no widget-tracking guard active, so this
        // `MaybeSignal::get` is non-subscribing there; the paint-side label
        // read already registers the repaint edge).
        let label = self.label.get();
        if !self.ax.opted_in() && icon_name.is_none() && label.is_empty() {
            return None;
        }
        // A disclosure is an expandable button — default the role to Button when
        // only a name / icon / label supplied it; an explicit
        // a declared role (`Accessible::accessibility_role`) still wins (`unwrap_or`, not a hard-coded
        // Button).
        let custom = !self.header_widget.borrow().is_empty();
        let role = if custom {
            openapp_a11y::AxRole::Generic
        } else {
            self.ax.role.unwrap_or(openapp_a11y::AxRole::Button)
        };
        let state = openapp_widget::AxState::default().with_expanded(if custom {
            None
        } else {
            Some(self.expanded.peek())
        });
        // An explicit `.accessibility_label(..)` always wins; below it, an
        // in-house icon's baked-in name supplies the base name (so an icon-only
        // disclosure built from `owned_icon(OpenIcon::SettingsGear)` announces
        // "Settings gear"); below that, the visible header label names the
        // disclosure (NAME-FROM-CONTENT, G14j). An empty label contributes
        // nothing (no `Some("")` — worse than `None` for AT).
        let name = icon_name
            .map(str::to_owned)
            .or_else(|| (!label.is_empty()).then(|| label.clone()));
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(name)
                .with_state(state),
        )
    }

    /// Expose the body's arena id (post-registration) so the runtime's
    /// `paint_subtree` walk reaches the body. Mirrors
    /// `Sidebar::children`.
    fn children(&self, out: &mut Vec<WidgetId>) {
        // Toggle is below the content in hit order; empty content space bubbles
        // through the header host, and body space through the body host.
        out.extend(self.toggle.borrow().id());
        out.extend(self.header_widget.borrow().id());
        out.extend(self.body_host.borrow().id());
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        // The body host owns its clip. Header siblings remain paintable/hittable.
        openapp_widget::Mapping::new()
    }

    /// **The re-homed commit-walk side-effect.**
    ///
    /// Moves the body intrinsic STAGED this pass
    /// (`Self::pending_measured_body_height`, set during the measure
    /// phase's pre-measure) into the load-bearing
    /// `Self::measured_body_height` cell — the write the animation
    /// target + the inline paint read. This is the re-home of the former
    /// in-measure `measured_body_height.set` sites (`Renderable::layout`
    /// `:386`, `__lay_out_children` `:661`): the runtime fires this hook
    /// AFTER the group's rect (and its body's rect) are committed and
    /// AFTER `__lay_out_children` has staged the intrinsic, ONCE per pass.
    /// So the END-of-pass `measured_body_height` value is byte-identical
    /// to the pre-re-home driver, but the WRITE now happens in the
    /// commit-walk phase, not the measure phase (the grep gate pins
    /// `measured_body_height.set` to this hook only).
    ///
    /// `committed_rect` is the group's own committed rect; unused here
    /// (the staged intrinsic is the body's, not the group's, height) but
    /// part of the hook's commit-walk contract.
    fn commit_layout_side_effect(
        &self,
        committed_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = committed_rect;
        // FREEZE FIX: the connected/arena path publishes the cap-free natural
        // body height into `natural_body_height_signal` (pending stays 0 there —
        // the arena body's inline layout is the capped intrinsic, deliberately
        // NOT staged). The inline __test-support path stages `pending` (signal
        // stays 0). Prefer the published Signal when present, so the connected
        // natural height is not clobbered back to 0 on every commit pass (which
        // froze reduce-motion-OFF expands at height 0); fall back to the staged
        // inline intrinsic otherwise.
        let signal = self.natural_body_height_signal.peek();
        let resolved = if signal > 0.5 {
            signal
        } else {
            self.pending_measured_body_height.get()
        };
        self.measured_body_height.set(resolved);
    }

    /// **Declare the body subtree for NATURAL
    /// measurement.** The body's content height must be solved FREE of the
    /// `__lay_out_children` 10,000-px cap (`Column::layout`'s `any_grow`
    /// substitute when the body holds a flex-grow leaf). The connected
    /// solve measures the body subtree as a separate `MaxContent` pass and
    /// publishes the natural height into this group's registered
    /// `natural_body_height_signal` (the traced
    /// `layout::commit_disclosure_natural_body_height` event), which the
    /// `mount` `root_effect` subscribes to. `None` before the
    /// body is registered.
    ///
    /// A LEAF body (no children) that carries a
    /// `measure_context` is ALSO measured by this pass — it is the sole
    /// driver-independent source of a leaf body's intrinsic height (see
    /// `structural_placement`). The `shadow.rs` reconcile skips ONLY a leaf
    /// body with neither children nor a measure context.
    fn natural_measure_body(&self) -> Option<WidgetId> {
        self.body.borrow().id()
    }

    /// The group stacks its header band over its body, and its body
    /// floors it ACROSS that stack only: [`FloorAxes::CrossOnly`](openapp_widget::FloorAxes::CrossOnly).
    ///
    /// The block axis is the group's OWN: [`Self::structural_placement`]
    /// sizes it to the header plus the body's ANIMATED height, after the
    /// floor pass. A floor at the body's full extent held a collapsing group
    /// open, measured at 42px over a body placed at 0
    /// (`behav_22::…::a_disclosure_group_that_collapses_in_a_hugging_parent_closes`).
    /// The width is where the group needs one: it echoes its solved width, so
    /// without a floor it collapses to zero wide in a hugging parent. `gap`
    /// is `0.0`. A custom header contributes its child width plus the
    /// reserved chevron/icon/insets; only the cross-axis floor is propagated.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        use openapp_widget::{FlexDirection, FloorAxes, FloorNode};
        let mut items = Vec::new();
        items.extend(self.header_widget.borrow().id().map(FloorNode::Child));
        items.extend(self.body_host.borrow().id().map(FloorNode::Child));
        Some(openapp_widget::ContentFloor::Tree(
            FloorNode::sequence(FlexDirection::Column, 0.0, items),
            FloorAxes::CrossOnly,
        ))
    }
    /// **The connected-tree structural-style source.**
    ///
    /// Returns an own-size-only
    /// [`TaffyStyleContribution::StructuralContainer`](openapp_widget::TaffyStyleContribution::StructuralContainer)
    /// (children EMPTY) for the group's PERSISTENT shadow node, so the
    /// reconcile (`openapp_widget::shadow::ShadowTree`) records the group as a
    /// structural-placement container: the body solves in flow at its
    /// intrinsic size, then the post-solve `structural_placement` pass
    /// re-stamps it absolute at the animated body rect (origin
    /// `y = HEADER_HEIGHT`, height = the ANIMATED rendered height — NOT the
    /// measured intrinsic) and pins the group's own `HEADER_HEIGHT +
    /// rendered_h` size. It answers `Some` even with no body, so an empty
    /// group is never measured as a leaf against the whole root viewport.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // P4.15.14-a1 — the body placement + the group's own committed size
        // are now supplied POST-solve by `structural_placement` (from the
        // SOLVED box + the animated rendered height), NOT the old driver's
        // `pending_body_rect`/`pending_own_size` stages. `taffy_style_contribution`
        // returns an own-size-only `StructuralContainer` (children EMPTY): the
        // body solves in-flow (its intrinsic size), then the post-solve pass
        // re-stamps it Absolute at the animated body rect + pins the group's
        // own `HEADER_HEIGHT + rendered_h` size. This retires the
        // `pending_body_rect`/`pending_own_size` reads as the authoritative
        // source. Still `Some` so the reconcile records this group as a
        // structural-placement container. (The body NATURAL height — the
        // cap-free `natural_measure_body` pass — is a SEPARATE quantity,
        // UNCHANGED.)
        // An empty built-in still owns structural sizing. Returning None here
        // classifies it as a legacy leaf measured against the entire root
        // viewport, which can floor it beyond its actual parent's allocation.
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **The DRIVER-INDEPENDENT structural-placement source.**
    ///
    /// Computes the body rect + the group's own committed size from the
    /// SOLVED group box (`own_solved_size`): the body rect is at the ANIMATED
    /// rendered height (`animated_height` value via `.peek()` — NOT the
    /// measured intrinsic), origin `y = HEADER_HEIGHT`, full solved width;
    /// the group's own committed size is `(width, HEADER_HEIGHT + rendered_h)`
    /// — so `own_size` is `Some` (the group pins its own footprint, the
    /// parity witness's GROUP leg). The body PLACEMENT (animated) stays
    /// DISTINCT from the body natural HEIGHT (the cap-free
    /// `natural_measure_body` pass — the animation TARGET).
    /// `solved_children` is unused.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let metrics = self.resolve_header_metrics(_cascade);
        let body_id = self.body_host.borrow().id();
        // P4.15.14-a (ruling #13 (i)) — the LEAF-body intrinsic-height
        // measure the deleted `__lay_out_children` staged is re-homed via the
        // NATURAL-MEASURE pass (`shadow.rs` reconcile: a leaf body that
        // carries a `measure_context` now goes through the cap-free
        // `MaxContent` solve, exactly like a container body), which the
        // runtime publishes into this group's natural-body `Signal<f32>` (the
        // traced `layout::commit_disclosure_natural_body_height` event) in the
        // commit walk AFTER `commit_layout_side_effect`; the subscribing
        // `root_effect` then writes `measured_body_height` and WINS. Staging
        // the body's IN-FLOW
        // SOLVED height from `solved_children` here would be WRONG: inside the
        // own-size-only `StructuralContainer` node a leaf body stretches to the
        // cross-axis extent (the viewport height, 300), NOT its leaf intrinsic
        // (140) — that stretched value reddened the wave-3 parity fences. So
        // `solved_children` is NOT consumed for the intrinsic; the
        // natural-measure pass is the sole, driver-independent source.
        let _ = solved_children;
        // **Phase 5.8 CLEANUP (Fix A) — drive the expand/collapse animation
        // ON THE CONNECTED PATH + subscribe `LayoutAffecting`.**
        //
        // The bug this closes: the DG's animation-driving logic — subscribe to
        // `expanded`, lazy-create the `Animated<f32>`, diff `prior_expanded` and
        // `drive_animation_to(target)`, read the rendered height — lived ONLY in
        // [`Renderable::layout`]. But the production connected runtime NEVER
        // calls a hooked widget's `Renderable::layout` (it drives layout via
        // `taffy_style_contribution` + the natural-measure pass +
        // `structural_placement`; `Renderable::layout` is invoked only as the
        // no-hook custom-leaf measure fallback — `shadow.rs` P4.15.18-f). So on
        // the connected path the animation was never created, `expanded`/the
        // animation value were never read with a tracking `.get()`, and a
        // header-click toggle's `Signal::set` marked NOTHING `layout_dirty`. The
        // P4.15.15 nothing-dirty skip gate then re-published the stale body rect
        // (`height = 0`) forever — the disclosure body never appeared on screen
        // (the defect the painted-frame 100% witness exposes; the prior
        // `seam_disclosure_group_runtime_walk_paints_body` masked it by asserting
        // only that the body's paint is REACHED, not that it has non-zero
        // height).
        //
        // `structural_placement` runs once per solve for this group under the
        // connected reconcile's per-container
        // `push_widget_tracking(self, LayoutAffecting)` guard (`shadow.rs` site
        // 3), so it is the correct connected-path home for the driving logic:
        // - `self.expanded.get()` registers a `(DG, expanded, LayoutAffecting)`
        //   edge → a toggle re-solves.
        // - `anim.value().get()` registers a `(DG, animated_value,
        //   LayoutAffecting)` edge → every `advance_animations` value tick
        //   re-solves, so the body rect tracks the easing curve frame-by-frame.
        //
        // Natural height is published after this solve. The tracked read
        // below makes that publication schedule the next structural solve,
        // including for bare layout callers that do not flush root effects.
        // The animation target is zero before the first natural measurement;
        // the next pass consumes the measured extent and retargets it.
        let cur_expanded = self.expanded.get();
        self.ensure_animated();
        // This path has a registered body; its published natural extent is
        // authoritative, including zero. Track that actual layout input so a
        // bare Runtime::layout drains its change before the owned-root cache
        // check, without requiring the animation effect to flush first.
        let body_h = if self.body.borrow().id().is_some() {
            self.natural_body_height_signal.get()
        } else {
            0.0
        };
        let prior = self.prior_expanded.get();
        if prior != Some(cur_expanded) {
            let target = if cur_expanded { body_h } else { 0.0 };
            self.drive_animation_to(target);
            self.prior_expanded.set(Some(cur_expanded));
        } else if cur_expanded {
            // The natural-measure re-home may have landed a new
            // `measured_body_height` since the toggle fired (frame 1's target
            // was the stale 0); retarget to the freshly-measured height once it
            // is meaningfully different and the prior animation has settled.
            if let Some(anim) = self.animated_height.borrow().as_ref() {
                let cur_val = anim.value_signal().peek();
                if (cur_val - body_h).abs() > 0.5 && !anim.is_animating() {
                    self.drive_animation_to(body_h);
                }
            }
        }
        let rendered_h = match self.animated_height.borrow().as_ref() {
            Some(anim) => anim.value_signal().get(),
            None => 0.0,
        };
        let body_rect = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0,
            0.0,
            own_solved_size.width,
            metrics.height + rendered_h.max(0.0),
        )
        .split_edge(openapp_geo::RectEdge::Top, metrics.height, 0.0)
        .1;
        let mut children = Vec::new();
        if let Some(id) = self.toggle.borrow().id() {
            children.push(openapp_widget::StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::new(0.0, 0.0, own_solved_size.width, metrics.height),
            ));
        }
        if let Some(id) = self.header_widget.borrow().id() {
            children.push(openapp_widget::StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::new(0.0, 0.0, own_solved_size.width, metrics.height),
            ));
        }
        if let Some(id) = body_id {
            children.push(
                openapp_widget::StructuralChildPlacement::new(id, body_rect)
                    .with_hidden(rendered_h.is_nan() || rendered_h <= 0.0),
            );
        }
        // A bodyless built-in has no animated footprint to override. Preserve
        // its solved declaration/parent allocation; layout_style_resolved already
        // supplies the header floor. Custom headers and bodies keep strip sizing.
        let own_size =
            (body_id.is_some() || !self.header_widget.borrow().is_empty()).then_some(Size {
                width: own_solved_size.width,
                height: metrics.height + rendered_h.max(0.0),
            });
        Some(openapp_widget::StructuralPlacement::new(children).with_own_size(own_size))
    }

    /// Realize the header and private hosts through the ordinary insertion funnel.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.header_widget.get_mut().realize(arena);
        self.body.borrow_mut().realize(arena);
        if self.body.borrow().id().is_some() && self.body_host.get_mut().is_empty() {
            *self.body_host.get_mut() = ChildSlot::deferred(Box::new(DisclosureContentHost::body(
                self.body.clone(),
                self.natural_body_height_signal.clone(),
            )));
            self.body_host.get_mut().realize(arena);
        }
        if !self.header_widget.get_mut().is_empty() && self.toggle.get_mut().is_empty() {
            let mut ax = self.ax.clone();
            ax.role = None;
            let name = ax
                .name
                .clone()
                .or_else(|| {
                    self.icon
                        .as_ref()
                        .and_then(|icon| icon.semantic_name())
                        .map(|name| MaybeSignal::from(name.to_owned()))
                })
                .unwrap_or_else(|| self.label.clone());
            ax.name = Some(name);
            *self.toggle.get_mut() = ChildSlot::deferred(Box::new(DisclosureToggle {
                sizing: openapp_widget::LayoutStyle::default(),
                expanded: self.expanded.clone(),
                ax,
                states: self.toggle_states.clone(),
                ax_effect: RefCell::new(None),
            }));
            self.toggle.get_mut().realize(arena);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.header_widget.get_mut().forget(id);
        self.toggle.get_mut().forget(id);
        if self.body_host.get_mut().forget(id) {
            let body = self.body.borrow().id();
            if let Some(body) = body {
                self.body.borrow_mut().forget(body);
            }
        }
    }

    /// **coder-unit 3/4 — self-register the natural-body-height `Signal<f32>`
    /// + install the retarget `root_effect`.** Mirrors `Container`'s RS-6
    /// size-reporter registration (`container.rs`): the FIRST-class post-id
    /// `&WidgetArena` hook (fires from `insert_dyn` AFTER `my_id` is minted,
    /// arena interior-mutable). Two jobs:
    ///
    /// 1. `arena.register_natural_body_height(my_id, signal.clone())` — the
    ///    runtime's commit walk reads this back and publishes THIS group's
    ///    cap-free natural body height into the Signal, change-guarded, inside
    ///    the traced `layout::commit_disclosure_natural_body_height` span.
    ///
    /// 2. (guarded by `effect_installed` so a re-register never double-installs)
    ///    spawn a `root_effect` that subscribes to the Signal (its SOLE tracked
    ///    dep, via `.get()`) and reproduces the old
    ///    `__commit_disclosure_natural_body_height` override VERBATIM: write the
    ///    `measured_body_height` cell (the write the next `structural_placement`
    ///    read at the `body_h` fetch consumes) and — when expanded + at-rest +
    ///    `|cur - h| > 0.5` + `!is_animating` — `drive_animation_to(h)`. The
    ///    drive's tracked `Signal::set` on the animated value is the WAKE the
    ///    old override supplied (`structural_placement` subscribes to it under
    ///    the `LayoutAffecting` guard ⇒ marks the group `layout_dirty` ⇒ the
    ///    skip gate takes the SOLVE branch), so an initially-expanded
    ///    group shows its body instead of freezing at height 0.
    ///    `expanded` is PEEKED (never `.get()`) so the effect subscribes
    ///    ONLY to the natural-body Signal, matching the override.
    ///
    /// The Signal is init `0.0`, so `root_effect`'s at-install run (which
    /// captures the initial dep set) is a guarded no-op: `h == 0.0` writes the
    /// already-`0.0` cell and, if collapsed, returns; if expanded the `> 0.5`
    /// at-rest gate against the `0.0`-seeded animation suppresses the drive. No
    /// spurious `Signal::set` — goldens byte-exact. The runtime publishes
    /// change-guarded (`> 0.5px`) so a steady/no-change pass never re-fires the
    /// Signal ⇒ the effect is not even scheduled.
    ///
    /// The `EffectHandle` is stashed in `_natural_body_effect` so it lives
    /// EXACTLY as long as this widget — dropping the `DisclosureGroup` drops the
    /// handle ⇒ disposes the effect; the arena teardown sweep independently
    /// drops the registry's Signal clone. `root_effect` (not `effect`) is
    /// mandatory: this per-widget-lifetime bridge must OUTLIVE any transient
    /// per-build `SignalScope`.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.natural_body_height(self.natural_body_height_signal.clone());

        if self.effect_installed.get() {
            return;
        }
        self.effect_installed.set(true);

        // Cheap capture bundle of EXACTLY the state the old override body
        // touched. `Signal` is an owning handle whose `clone()` shares the
        // cell; the `Rc`-wrapped cells share the same interior the `&self`
        // methods read/write; `Duration` is `Copy`.
        let signal = self.natural_body_height_signal.clone();
        let expanded = self.expanded.clone();
        let measured_body_height = Rc::clone(&self.measured_body_height);
        let animated_height = Rc::clone(&self.animated_height);
        let motion = Rc::clone(&self.motion);
        // WIDGETS.md §40 `.animate(false)` opt-out — a plain `bool` fixed by the
        // builder before registration, so capturing its value here is stable;
        // threaded into the core so an effect-driven retarget snaps too.
        let animate = self.animate;

        let handle = guarded_root_effect(move || {
            // The SOLE tracked subscription — the natural-body Signal.
            let h = signal.get();
            // Defensive NaN/negative guard (a degenerate solve must not poison
            // the animation target); the live solve is always finite >= 0.
            if !(h.is_finite() && h >= 0.0) {
                return;
            }
            // The write the next `structural_placement` read consumes.
            measured_body_height.set(h);
            // Collapsed groups do not retarget — PEEK (untracked), matching the
            // override, so the effect never subscribes to `expanded`.
            if !expanded.peek() {
                return;
            }
            // Decide the retarget WITHOUT holding the `animated_height` borrow
            // across `drive_animation_to_core` (which re-borrows it).
            let should_retarget = match animated_height.borrow().as_ref() {
                Some(anim) => {
                    let cur_val = anim.value_signal().peek();
                    (cur_val - h).abs() > 0.5 && !anim.is_animating()
                }
                None => false,
            };
            if should_retarget {
                drive_animation_to_core(
                    &animated_height,
                    &expanded,
                    &measured_body_height,
                    motion.get(),
                    animate,
                    h,
                );
            }
        });
        *self._natural_body_effect.borrow_mut() = Some(handle);
    }

    // P4.15.14-a — `DisclosureGroup::__lay_out_children` (the SA32 body
    // placement hook the deleted old driver called: it pre-measured the
    // body, staged `pending_measured_body_height` / `pending_body_rect` /
    // `pending_own_size`) is RETIRED. Under the connected tree the body's
    // NATURAL (cap-free) intrinsic height is produced by the natural-measure
    // pass (published into the group's natural-body `Signal<f32>` via the
    // traced `layout::commit_disclosure_natural_body_height` event + the
    // subscribing `root_effect`, ADR §(f) / G7), and the animated body rect +
    // the group's own committed size are
    // derived from the SOLVED group box by `structural_placement`
    // (P4.15.14-a1, the SAME geometry); all `pending_*` staging is gone.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chevron_position_default_is_leading() {
        assert_eq!(ChevronPosition::default(), ChevronPosition::Leading);
    }

    #[test]
    fn animation_duration_default_is_200ms() {
        // w3-25: the expand / collapse reads the `ExpandCollapse` motion role;
        // its stock duration is still 200 ms (WIDGETS.md §40 line 1673).
        let (duration, _) = openapp_style::defaults::motion(
            &openapp_style::MotionScale::baseline(),
            openapp_style::defaults::MotionRole::ExpandCollapse,
        );
        assert_eq!(duration, std::time::Duration::from_millis(200));
    }
    #[test]
    fn default_header_has_shrinkable_preferred_width_and_preserves_explicit_sizing() {
        openapp_widgets_testkit::on_main(|| {
            use openapp_widget::Sizable;
            let label = Signal::new("More".to_string());
            let group = DisclosureGroup::new(label.clone(), Signal::new(false));
            let style = openapp_style::ComputedStyle::root_default();
            let measure = group
                .measure_context(&openapp_widget::MeasureCtx::new(
                    &style,
                    openapp_geo::LayoutDirection::Ltr,
                    1.0,
                ))
                .expect("default header owns a preferred measure");
            let short = measure(openapp_widget::MeasureInput::new(None, None))
                .size
                .width;
            assert!(short > CHEVRON_GLYPH_SIZE + 2.0 * chevron_inset(&style));
            assert_eq!(
                measure(openapp_widget::MeasureInput::new(Some(12.0), None)).size,
                Size {
                    width: 12.0,
                    height: 0.0
                }
            );
            assert_eq!(
                group.layout_style_resolved(&style).min_width,
                None,
                "the label's max-content width is not a hard minimum"
            );
            label.set("A much wider disclosure header".to_string());
            assert!(
                group
                    .measure_context(&openapp_widget::MeasureCtx::new(
                        &style,
                        openapp_geo::LayoutDirection::Ltr,
                        1.0
                    ))
                    .unwrap()(openapp_widget::MeasureInput::new(None, None))
                .size
                .width
                    > short
            );
            let fixed = group.width(12.0).min_width(9.0).max_width(18.0);
            let declared = fixed.layout_style_resolved(&style);
            assert_eq!(declared.width, Some(openapp_style::Dimension::Px(12.0)));
            assert_eq!(declared.min_width, Some(openapp_style::Dimension::Px(9.0)));
            assert_eq!(declared.max_width, Some(openapp_style::Dimension::Px(18.0)));
        });
    }
}
