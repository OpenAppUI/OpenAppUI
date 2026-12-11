//! A date and time editor with one authoritative `Signal<DateTime>`.
//!
//! Hosted DatePicker, CalendarView and TimePicker use writable signal bindings
//! into that cell. A half reads the latest parent value and replaces only its
//! field synchronously, preserving the sibling even before graph settlement.
//! No half-value cells, bridge effects or preparation/paint reconciliation exist.
//! The runtime prepares and paints each mounted half through those bindings.

use openapp_widget::ChildSlot;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect, Visual};
#[cfg(test)]
use openapp_geo::Rect;
use openapp_geo::{Size, WidgetId};
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::ReadSignal;
use openapp_signals::SignalBinding;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, UiEvent, Widget, WidgetArena,
};

use crate::calendar_view::CalendarDate;
use crate::date_picker::DatePicker;
#[cfg(any(test, feature = "__test-support"))]
use crate::time_picker::Time;
use crate::time_picker::TimePicker;

// Heat 2 / U6-1: the value a `DateTimePicker` binds is the ONE civil family's
// `DateTime { date, time }` (`openapp_civil`, re-exported by
// openapp-i18n `format::date`).
pub use openapp_civil::DateTime;

/// A self-managing composite picker hosting one
/// [`DatePicker`] + one [`TimePicker`]
/// over a single combined `Signal<DateTime>`.
///
/// The bound value is signal-backed (a caller-owned `Signal<DateTime>` or a
/// projection of one, bound via [`Self::new`] / [`date_time_picker`]);
/// the widget
/// holds the combined signal handle, not a `DateTime` field, and all trait
/// methods take `&self`. `paint()` reads the combined value via the subscribing
/// [`Signal::get`](openapp_signals::Signal::get) (so any half-edit re-paints both halves) and paints the two
/// halves side by side. Each half reads and writes its field through a binding
/// into that same cell, including when the runtime dispatches directly to it.
///
/// Construct via [`date_time_picker`] (free-fn shorthand) or
/// [`DateTimePicker::new`].
pub struct DateTimePicker {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The SINGLE source of truth — the combined date+time the composite binds.
    /// Both hosted halves write their field directly through this same signal;
    /// no independent half-value cells exist.
    /// State lives in a caller-owned signal.
    selected: SignalBinding<DateTime>,
    /// The storage `.disabled(..)` writes, handed to the runtime's DISABLED
    /// producer; a disabled composite disables both hosted halves with it.
    is_disabled: openapp_widget::MaybeSignal<bool>,
    /// The composite's style declaration. It paints no box of its own, so it
    /// supports no box target or state slot; its inherited declarations
    /// (type, ink) cascade onto both halves and its composition properties
    /// (opacity, ...) apply to the whole group.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,

    /// Child ownership and mounted references in declaration order.
    date_half: ChildSlot<DatePicker>,

    /// The date half's canonical arena id (a typed [`openapp_widget::build_arena::Child`]), established at
    /// cx-live construction or by the drain. `None` only pre-drain (a direct,
    /// never-mounted use) or after [`Widget::forget_child`].

    /// Child ownership and mounted references in declaration order.
    time_half: ChildSlot<TimePicker>,
    /// The explicit locale of [`Self::locale`], or `None` to
    /// follow the format locale live; handed to both halves.
    locale: Option<crate::Locale>,

    /// The time half's canonical arena id. See [`Self::date_half`].

    /// One derived local interaction geometry, supplied by the canonical inputs.
    prepared_halves: Rc<openapp_widget::PreparedGeometry<(SpaceRect<Visual>, SpaceRect<Visual>)>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// The date|time gap, resolved from the covering cascade's spacing ramp by
    /// `layout_style_resolved` (read before the post-solve structural
    /// placement that consumes it), layout, geometry preparation and paint.
    /// Shared with the pre-drain geometry bindings, which have no cascade.
    half_gap: Rc<Cell<f32>>,
    /// The time half's width (a stock framed `TimePicker`,
    /// [`stock_time_half_width`]), stamped from the covering cascade beside
    /// `half_gap`, so the date half takes what is left within its band.
    /// Shared with the pre-drain geometry bindings.
    time_half_width: Rc<Cell<f32>>,

    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
}

impl DateTimePicker {
    fn half_rects(&self) -> (SpaceRect<Visual>, SpaceRect<Visual>) {
        self.prepared_halves
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }

    fn effective_locale(&self) -> crate::Locale {
        crate::format_locale::resolve(
            self.locale.as_ref(),
            Default::default,
            crate::format_locale::ReadMode::Tracked,
        )
    }

    /// Stamp the date|time gap from the covering cascade's spacing ramp.
    fn stamp_half_gap(&self, style: &openapp_style::ComputedStyle) {
        self.half_gap
            .set(openapp_style::defaults::date_time_picker_gap(
                &style.spacing,
            ));
        self.time_half_width
            .set(stock_time_half_width(style, &self.effective_locale()));
    }

    /// The composite's band `[floor, preferred]`: the date half's
    /// `[DATE_HALF_MIN_W, DATE_HALF_MAX_W]` plus the gap and the time half.
    fn band(&self) -> (f32, f32) {
        let rest = self.half_gap.get() + self.time_half_width.get();
        (DATE_HALF_MIN_W + rest, DATE_HALF_MAX_W + rest)
    }

    /// Construct a `DateTimePicker` bound to the caller-owned combined
    /// `selected` value — a `Signal<DateTime>` or a binding into a larger
    /// value ([`openapp_signals::Signal::project`]), like every picker.
    ///
    /// The supplied binding IS the source of truth: `paint()` reads it and each
    /// half-edit replaces only its field in the latest canonical value.
    /// The halves hold bindings, not independently writable value copies.
    pub fn new(selected: impl Into<SignalBinding<DateTime>>) -> Self {
        let selected = selected.into();
        // Card `w5-08`: each half is its own focusable control, so each names
        // itself ("Date" / "Time", from the widget catalog). The composite's
        // `.accessibility_label` / a `labeled(..)` row names the GROUP around
        // them, e.g. "Start, group" then "Date, combobox". The halves used to be
        // unnamed interactive controls.
        //
        // Card `w5-120a`: the names are resolved at every publish (they were
        // resolved once, here), so a live locale change renames the halves.
        // Card `w7-11`: the date half binds `Option<CalendarDate>` but always
        // reads `Some` — a date-time has no "no date" state, so the value stays
        // a plain `DateTime` and a `None` write (none is ever made) is ignored.
        let date_half = DatePicker::new(selected.project(
            |value| Some(value.date),
            |value, date: Option<CalendarDate>| {
                if let Some(date) = date {
                    value.date = date;
                }
            },
        ))
        .accessibility_label_from_catalog(|| {
            crate::collection_a11y::ax_readout(crate::bundled_i18n::tr!(
                "date-time-picker-date-label"
            ))
        });
        let time_half =
            TimePicker::new(selected.project(|value| value.time, |value, time| value.time = time))
                .accessibility_label_from_catalog(|| {
                    crate::collection_a11y::ax_readout(crate::bundled_i18n::tr!(
                        "date-time-picker-time-label"
                    ))
                });

        let date_half = ChildSlot::adopt(date_half);
        let time_half = ChildSlot::adopt(time_half);

        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            selected,
            is_disabled: openapp_widget::MaybeSignal::value(false),
            slots: openapp_style::StyleSlots::default(),
            date_half,

            time_half,

            prepared_halves: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            half_gap: Rc::new(Cell::new(openapp_style::defaults::date_time_picker_gap(
                &openapp_style::SpacingScale::baseline(),
            ))),
            time_half_width: Rc::new(Cell::new(stock_time_half_width(
                &openapp_style::ComputedStyle::root_default(),
                &crate::Locale::default(),
            ))),
            geometry_bounds: Default::default(),
            locale: None,
        }
    }

    /// Pin an EXPLICIT, STATIC locale for this widget's formats
    /// (NumberField's rule): the explicit locale wins over the format
    /// locale and does NOT track it — a live locale or region change will not
    /// move the widget. It is handed to both halves (the DatePicker and the
    /// TimePicker) and formats the group value. A picker left WITHOUT this call
    /// follows the app-wide FORMAT locale live.
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        let (date_locale, time_locale) = (locale.clone(), locale.clone());
        self.date_half
            .update_pending(move |half| half.locale(date_locale));
        self.time_half
            .update_pending(move |half| half.locale(time_locale));
        self.locale = Some(locale);
        self
    }

    /// Disable the picker: both halves take no pointer or keyboard input and
    /// leave the tab ring, and the runtime dims the group in one layer.
    /// Accepts a static value or a signal (a form's disabled state).
    pub fn disabled(mut self, disabled: impl Into<openapp_widget::MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Access the single authoritative combined selection cell.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> ReadSignal<DateTime> {
        self.selected.read_only()
    }

    /// Test-only: use the same field binding as the hosted calendar.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn commit_date_for_test(&self, date: CalendarDate) {
        self.selected
            .project(|value| value.date, |value, date| value.date = date)
            .set_if_changed(date);
    }

    /// Test-only: use the same field binding as the hosted time picker.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn commit_time_for_test(&self, time: Time) {
        self.selected
            .project(|value| value.time, |value, time| value.time = time)
            .set_if_changed(time);
    }

    /// Test-only: the current date half's local hit rect, read from the same
    /// derived output as interaction and inline paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn date_half_rect_for_test(&self) -> SpaceRect<Visual> {
        self.half_rects().0
    }

    /// Test-only: the time half's current hit rect. See
    /// [`Self::date_half_rect_for_test`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn time_half_rect_for_test(&self) -> SpaceRect<Visual> {
        self.half_rects().1
    }

    /// Test-only: the same canonical date field the hosted binding reads.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn date_half_value_for_test(&self) -> CalendarDate {
        self.selected.peek().date
    }

    /// Test-only: the same canonical time field the hosted binding reads.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn time_half_value_for_test(&self) -> Time {
        self.selected.peek().time
    }
}

/// House free fn — equivalent to [`DateTimePicker::new`]: the snake_case
/// spelling of the type (`DateTimePicker` -> `date_time_picker`), matching
/// every other two-word widget's free fn (`range_slider`, `color_well`,
/// `menu_button`, `list_view`, ...).
pub fn date_time_picker(selected: impl Into<SignalBinding<DateTime>>) -> DateTimePicker {
    DateTimePicker::new(selected)
}

// ── Layout / paint geometry (pure constants — no inlined color). ──
// Card `padding-defaults`: the inline gap between the date half and the time
// half (retired `HALF_GAP`, 8) is `defaults::date_time_picker_gap`, stamped
// from the covering cascade into `DateTimePicker::half_gap`.

/// The date half's width clamp band — MIRRORS `DatePicker::measure_context`
/// (`date_picker.rs`: `width.clamp(120.0, 220.0)`). The
/// post-drain [`Widget::structural_placement`] split has no `MeasureCtx`/theme
/// to consult the drained half's measure closure through, so the composite
/// replicates the clamp; the pre-drain inline paint used the measure closure,
/// which computes the IDENTICAL value for any available width.
const DATE_HALF_MIN_W: f32 = 120.0;
/// See [`DATE_HALF_MIN_W`].
const DATE_HALF_MAX_W: f32 = 220.0;

/// The time half uses the stock TimePicker's measured segment recipe, with
/// the same locale and covering cascade as its child.
fn stock_time_half_width(cascade: &openapp_style::ComputedStyle, locale: &crate::Locale) -> f32 {
    stock_time_half(cascade, locale).width
}

fn stock_time_half_height(cascade: &openapp_style::ComputedStyle) -> f32 {
    let text = TimePicker::segment_text_height(cascade, &openapp_style::StyleSlots::default());
    // Width/locale cannot change the established closed-field height.
    TimePicker::intrinsic_size_for(
        true,
        crate::field_chrome::box_insets(&openapp_style::StyleSlots::default(), &cascade.spacing),
        text,
        0.0,
    )
    .height
}

fn stock_time_half(cascade: &openapp_style::ComputedStyle, locale: &crate::Locale) -> Size {
    let slots = openapp_style::StyleSlots::default();
    TimePicker::intrinsic_size_for(
        true,
        crate::field_chrome::box_insets(&slots, &cascade.spacing),
        TimePicker::segment_text_height(cascade, &slots),
        TimePicker::segment_width_for(cascade, &slots, false, locale),
    )
}

/// **The clamped date|time split — the ONE geometry
/// source both modes share.** The date half takes the left portion (its
/// intrinsic clamped width, [`DATE_HALF_MIN_W`]..[`DATE_HALF_MAX_W`]); the
/// time half takes the remainder past the `gap`; both span the full composite
/// height.
///
/// The date half is what the composite has left after the gap and the
/// time half's width (`time_w`), clamped to its band: in a composite narrower
/// than its preferred width the date half SHRINKS toward 120 instead of
/// pushing the time half out. At or above the preferred width (date 220 +
/// gap + time) the date half is 220 wide and the time half takes
/// the rest. Generic over the coordinate space: the split is the same
/// arithmetic in every space.
fn split_rects<S>(bounds: SpaceRect<S>, gap: f32, time_w: f32) -> (SpaceRect<S>, SpaceRect<S>) {
    // (`time_w` is the time half's width, [`stock_time_half_width`].)
    let date_w = (bounds.size.width - gap - time_w).clamp(DATE_HALF_MIN_W, DATE_HALF_MAX_W);
    bounds.split_edge(openapp_geo::RectEdge::Left, date_w, gap)
}

impl Renderable for DateTimePicker {
    fn paint(&self, ctx: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {
        let _ = crate::prepared_paint::local(
            ctx,
            &self.geometry_bounds,
            self.prepared_halves.is_reactive(),
        );
    }
}

impl openapp_widget::Sizable for DateTimePicker {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The composite paints no box of its own: every box target and state slot is
/// refused at the builder, while its inherited declarations cascade onto the
/// hosted halves and its composition properties apply to the group.
impl openapp_style::Styleable for DateTimePicker {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    fn supports(&self, _target: openapp_style::StyleTarget) -> bool {
        false
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for DateTimePicker {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for DateTimePicker {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let prepared = Rc::clone(&self.prepared_halves);
        let locale = self.locale.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = Rc::clone(&self.geometry_evaluations);
        let mut declaration = openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
            openapp_widget::GeometryMount::derived(&prepared, move |bounds| {
                openapp_signals::derived_with_eq(
                    |a, b| a == b,
                    move || {
                        #[cfg(any(test, feature = "__test-support"))]
                        evaluations.set(evaluations.get() + 1);
                        let bounds = bounds.get()?;
                        let style = inputs.style()?;
                        inputs.direction()?;
                        let local = SpaceRect::<Local>::new(
                            0.0,
                            0.0,
                            bounds.size.width,
                            bounds.size.height,
                        );
                        let (date, time) = split_rects(
                            local,
                            openapp_style::defaults::date_time_picker_gap(&style.spacing),
                            stock_time_half_width(
                                &style,
                                &crate::format_locale::resolve(
                                    locale.as_ref(),
                                    Default::default,
                                    crate::format_locale::ReadMode::Tracked,
                                ),
                            ),
                        );
                        Some((inputs.visual(local, date), inputs.visual(local, time)))
                    },
                )
            }),
        );
        if let Some(date) = self.date_half.pending()
            && let Some(child) = date.geometry()
        {
            let prepared = Rc::clone(&self.prepared_halves);
            let owner = self.geometry_bounds.clone();
            declaration =
                declaration.and(openapp_widget::GeometryMount::bind_with(move |source| {
                    child.bind(source.map_bounds(move |bounds| {
                        openapp_signals::derived_with_eq(
                            |a, b| a == b,
                            move || {
                                bounds.get()?;
                                Some(owner.to_committed_visual_rect(prepared.get()?.0))
                            },
                        )
                    }))
                }));
        }
        if let Some(time) = self.time_half.pending()
            && let Some(child) = time.geometry()
        {
            let prepared = Rc::clone(&self.prepared_halves);
            let owner = self.geometry_bounds.clone();
            declaration =
                declaration.and(openapp_widget::GeometryMount::bind_with(move |source| {
                    child.bind(source.map_bounds(move |bounds| {
                        openapp_signals::derived_with_eq(
                            |a, b| a == b,
                            move || {
                                bounds.get()?;
                                Some(owner.to_committed_visual_rect(prepared.get()?.1))
                            },
                        )
                    }))
                }));
        }
        Some(declaration)
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            self.stamp_half_gap(ctx.theme);
            if !self.prepared_halves.is_reactive() {
                let local = ctx
                    .detached_frame()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                    .local();
                let (date, time) =
                    split_rects(local, self.half_gap.get(), self.time_half_width.get());
                self.prepared_halves.set_detached((
                    ctx.direction.visual(local, date),
                    ctx.direction.visual(local, time),
                ));
            }
        }
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Mounted halves receive events directly. Their bindings write the
        // canonical combined value before the handler returns.
        let (Some(date_half), Some(time_half)) =
            (self.date_half.pending(), self.time_half.pending())
        else {
            return EventResult::Ignored;
        };

        // Detached halves share committed geometry with their parent. Choose
        // using local regions, then preserve committed event coordinates.
        if let Some(pos) = event_pos(event) {
            let local = self.geometry_bounds.to_local(pos);
            if self
                .geometry_bounds
                .visual_contains(self.half_rects().0, local)
            {
                return date_half.handle(ctx, event);
            }
            if self
                .geometry_bounds
                .visual_contains(self.half_rects().1, local)
            {
                return time_half.handle(ctx, event);
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        // PRE-drain: the composite is the (historical) focus surface.
        // POST-drain (phase7.3 `p7-3-13`): the arena-resident halves report
        // their own focusability to the runtime; the wrapper is not the focus
        // surface (the FontPicker dual-mode shape).
        self.date_half.pending().is_some() || self.time_half.pending().is_some()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The band's floor (120 + gap + the time half) is the node's
    /// minimum: a declared `.width(..)` below it gets the floor (a
    /// `.min_width(..)` wins).
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.stamp_half_gap(cascade);
        // w3-34b — the height twin: the halves' row (the time half's; the
        // content floor raises it to a taller date half) is the minimum height.
        crate::flex_helper::floor_min_height(
            crate::flex_helper::floor_min_width(
                self.layout_style().resolve_spacing(&cascade.spacing),
                self.band().0,
            ),
            stock_time_half_height(cascade),
        )
    }

    /// The composite's width is its band: the proposed width clamped
    /// to `[floor, preferred]`, the preferred width (date 220 + gap + time)
    /// when the parent proposes none; a stretching parent still fills it. The
    /// height is the time half's; the content floor raises it to a taller
    /// date half.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.stamp_half_gap(theme);
        let (floor, preferred) = self.band();
        let height = stock_time_half_height(theme);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.map_or(preferred, |w| w.clamp(floor, preferred)),
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn type_name(&self) -> &'static str {
        "DateTimePicker"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-13` arena-sole-owner migration: report the realized
        // halves' OWN arena ids (typed `Child`s) so the live arena `children()`
        // walk reaches them — hit-test / paint / a11y / find / teardown all
        // traverse this surface. Declaration order: date, then time (matches
        // the visual left→right split and `structural_placement`). Pre-drain
        // (a direct, never-mounted use — the construction-time unit-test
        // shape) both are `None` and the walk sees a leaf: the historical
        // self-managing shape. The composite remains REACTIVE-SWAP-P0 safe
        // either way: it hosts no `dynamic()`/`show` reactive node.
        if let Some(child) = &self.date_half.child() {
            out.push(child.id());
        }
        if let Some(child) = &self.time_half.child() {
            out.push(child.id());
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.date_half.realize(arena);
        self.time_half.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.date_half.forget(id);
        self.time_half.forget(id);
    }

    /// Declare the mounted composite a structural
    /// container so its arena-resident halves are placed at the imperative
    /// clamped date|time split derived from the composite's own SOLVED box
    /// (the `Toolbar` template): an own-size-only `StructuralContainer`
    /// (children EMPTY — the placement is supplied POST-solve by
    /// [`Self::structural_placement`]). `None` pre-drain (a never-inserted
    /// value box; it contributes measurement until the runtime registers it).
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.date_half.child().is_none() && self.time_half.child().is_none() {
            return None;
        }
        Some(TaffyStyleContribution::structural(
            // w3-34 — the composite's OWN box is its measured band
            // ([`openapp_widget::OwnSize::Measured`], the Combobox shape of
            // w3-33): [`Self::measure_context`] answers the width, the halves
            // are placed inside by [`Self::structural_placement`].
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }

    /// **The floor its parts make.** A `DateTimePicker` is a
    /// ROW of two parts (the date half, then the time half, `half_gap` apart —
    /// the gap [`Self::structural_placement`] splits with, read from the same
    /// cell). It stays a structural container rather than an ordinary flex
    /// row because the placement CLAMPS the date half to
    /// `[DATE_HALF_MIN_W, DATE_HALF_MAX_W]` and hands the time half the rest,
    /// which the connected solve cannot say. So it declares how its parts
    /// combine, and a hugging parent no longer collapses it to zero width.
    ///
    /// Both halves count at CONSTANT bands along the row — the date
    /// half at its floor `DATE_HALF_MIN_W` (the placement shrinks it that
    /// far), the time half at its stock width — so the composite's minimum is
    /// 120 + gap + the time half and no placed (remainder) width feeds back;
    /// across the row the floor is the taller half.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        use openapp_widget::{FlexDirection, FloorNode};
        let mut items = Vec::with_capacity(2);
        if let Some(date) = self.date_half.child() {
            items.push(FloorNode::band(
                FlexDirection::Row,
                DATE_HALF_MIN_W,
                FloorNode::Child(date.id()),
            ));
        }
        if let Some(time) = self.time_half.child() {
            // The time half's band is its measured stock width, never its
            // placed (remainder) width, which would echo the box it floors.
            items.push(FloorNode::band(
                FlexDirection::Row,
                self.time_half_width.get(),
                FloorNode::Child(time.id()),
            ));
        }
        Some(openapp_widget::ContentFloor::Tree(
            FloorNode::sequence(FlexDirection::Row, self.half_gap.get(), items),
            openapp_widget::FloorAxes::Both,
        ))
    }

    /// **Driver-independent half placement.** The
    /// connected solve assigns the composite its own box (`own_solved_size` —
    /// the viewport when mounted as root, matching the retired inline paint's
    /// root bounds); this hook places the date half at the left clamped
    /// portion and the time half at the remainder past the gap — the
    /// UNCHANGED inline split geometry (`split_rects`), now a post-solve
    /// absolute placement the runtime commits as the halves' bounds (the rects
    /// the arena hit-test routes events by, and `paint_subtree` paints at).
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        if self.date_half.child().is_none() && self.time_half.child().is_none() {
            return None;
        }
        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        let (date_rect, time_rect) =
            split_rects(bounds, self.half_gap.get(), self.time_half_width.get());
        let date_rect = direction.visual(bounds, date_rect);
        let time_rect = direction.visual(bounds, time_rect);

        let mut children: Vec<StructuralChildPlacement> = Vec::with_capacity(2);
        if let Some(date) = &self.date_half.child() {
            children.push(StructuralChildPlacement::visual(
                date.id(),
                date_rect,
                false,
            ));
        }
        if let Some(time) = &self.time_half.child() {
            children.push(StructuralChildPlacement::visual(
                time.id(),
                time_rect,
                false,
            ));
        }
        // w3-34 — no pin: the composite's own box is its MEASURED band
        // (`OwnSize::Measured`), which never collapses, so nothing need
        // hold it through the re-solve (the Combobox shape).
        Some(StructuralPlacement::new(children))
    }

    /// **AccessKit accessibility-node override.** Publishes
    /// [`AxRole::Generic`](openapp_a11y::AxRole::Generic) (the `ChipGroup`
    /// precedent for a logical layout-only container — REUSES the existing
    /// variant, no a11y-crate edit). The two halves carry their OWN roles
    /// (`DatePicker` → `ComboBox`, `TimePicker` → the `Generic` SpinButton
    /// group) from their own widgets. The group node carries the COMBINED
    /// date+time as its `value` (via `combined_value_string`) so an AT that
    /// lands on the group announces the current value, not an empty control.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // DTP a11y (widget-role-state family): the composite is a `Generic`
        // group whose two halves carry their own roles/values — but a bare
        // node with `value: None` made VoiceOver announce an EMPTY control when
        // it landed on the group. Publish the COMBINED date+time as the group's
        // value so the summary is meaningful. The value is a non-subscribing
        // `peek()` (the `Slider`/`Dial` idiom): `paint()` already subscribes to
        // `selected` via `get()`, and the accessibility-dirty propagation
        // republishes the node when the value changes. The format locale is a
        // subscribing read (card `w5-120a`: `accessibility()` runs tracked), so
        // a live locale or region change republishes the spoken date and time.
        let locale = self.effective_locale();
        let combined = combined_value_string(&self.selected.peek(), &locale);
        Some(
            openapp_widget::AccessibilityNode::new(
                // `Generic` (the `ChipGroup` precedent for a logical layout-only
                // container; the two halves carry their OWN roles). Unnamed unless
                // declared (w5-160: folded by the runtime).
                openapp_a11y::AxRole::Generic,
            )
            .with_value(Some(combined)),
        )
    }
}

/// The composite [`DateTimePicker`]'s accessible VALUE: the
/// date and the time as the format locale joins them (`format_date_time`, the
/// medium date with the time to the minute — en "Apr 15, 2026, 9:30 AM").
/// Total for any field values: a year beyond the calendar's range prints
/// through the door's civil fallback, and the time fields wrap into their
/// cycle.
fn combined_value_string(dt: &DateTime, locale: &crate::Locale) -> String {
    // The time components wrap into `0..=23` / `0..=59` inside the door (the
    // same canonicalization `Time` applies at every read boundary).
    openapp_i18n::format::value(
        &openapp_i18n::format::Value::date_time(*dt, openapp_i18n::format::date::DateStyle::Medium),
        locale,
    )
}

/// Extract the cursor position from a pointer event (the events the composite
/// forwards to a half). Non-pointer events yield `None` (forwarded to nobody).
fn event_pos(event: &UiEvent<Committed>) -> Option<SpacePoint<Committed>> {
    match event {
        UiEvent::MouseDown { pos, .. }
        | UiEvent::MouseUp { pos, .. }
        | UiEvent::MouseMove { pos, .. }
        | UiEvent::Scroll { pos, .. } => Some(*pos),
        _ => None,
    }
}

#[cfg(test)]
mod content_region_characterization {
    use super::*;
    #[test]
    fn region_baseline_date_time_ordinary_gap_and_translation() {
        let gap =
            openapp_style::defaults::date_time_picker_gap(&openapp_style::SpacingScale::baseline());
        // w3-34: a third argument, the time half's width (0: unsolved, the
        // pre-w3-34 split).
        let a = split_rects(Rect::new(10.0, 20.0, 300.0, 40.0), gap, 0.0);
        let b = split_rects(Rect::new(0.0, 0.0, 300.0, 40.0), gap, 0.0);
        assert_eq!(a.0.origin.x, b.0.origin.x + 10.0);
        assert_eq!(a.1.origin.x, a.0.origin.x + a.0.size.width + gap);
        assert_eq!(a.1.origin.x + a.1.size.width, 310.0);
    }
    #[test]
    fn region_baseline_date_time_tiny_remainder_stays_in_bounds() {
        let (_, time) = split_rects(
            Rect::new(0.0, 0.0, 4.0, 20.0),
            openapp_style::defaults::date_time_picker_gap(&openapp_style::SpacingScale::baseline()),
            0.0,
        );
        assert!(time.origin.x <= 4.0);
        assert_eq!(time.size.width, 0.0);
    }
}
