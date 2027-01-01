//! [`TimePicker`] — an hour/minute(/second) field selector over a caller-owned
//! [`SignalBinding<Time>`].
//!
//! `TimePicker` reuses [`NumberField`](crate::NumberField)'s per-segment
//! scroll/paint/hit-test *visual + interaction* idiom but **owns its own
//! wraparound math**: each scroll tick wraps the segment under the pointer (hour
//! `23 → 0`, minute/second `59 → 0`) via a `rem_euclid` modulus. That is the
//! Time-specific behavioral delta from `NumberField`, whose [`Number`](crate::Number) trait
//! *saturates* on overflow (`number_trait.rs:226`) and never wraps.
//!
//! # State model (state lives in signals)
//!
//! The wall-clock time is held in a caller-owned [`SignalBinding<Time>`] handle, **not**
//! a `Time`/`Cell<Time>` widget field — all three trait methods take `&self` and
//! the widget never mutates its own value field. The bound signal IS the single
//! source of truth, mirroring [`RadioGroup`](crate::RadioGroup):
//!
//! - **Value read (paint).** `paint()` reads the time via the subscribing
//!   [`SignalBinding::get`] so an external write to `value` re-paints the segments next
//!   frame.
//! - **Value write (interaction).** A `Scroll` over a segment's cached rect calls
//!   the matching `apply_*_tick`, which writes `value.set(next)` — the single
//!   source of truth. The signal write is what schedules the redraw.
//!
//! # SELF-MANAGING (REACTIVE-SWAP P0 — BINDING)
//!
//! `TimePicker` reads its `value` signal in its OWN `paint`/`layout` (the
//! radio.rs idiom) and is **never** a `dynamic()`/`show` reactive node — the prod
//! subtree-swap queue is dead on the real mount path, so a reactive-node picker
//! would freeze on its initial arm.

use std::cell::Cell;
use std::rc::Rc;

use openapp_i18n::format::date::{HourCycle, TimeField};
use openapp_platform::Key;

use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_geo::{Alignment, Size};
use openapp_paint::{Paragraph as _, ParagraphPlacement as _, TextBox};
use openapp_signals::SignalBinding;

// The numeric `Locale` carrier rides the existing `openapp_geo::Locale`
// re-export NumberField uses (`number/mod.rs:48`) — no new dependency, no
// i18n/geo edit.
use crate::Locale;

use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

// Heat 2 / U6-1: the value a `TimePicker` binds is the ONE civil family's
// `Time` (`openapp_civil`, re-exported by openapp-i18n `format::date`):
// public `hour` / `minute` / `second`, normalized by `Time::from_hms`.
pub use openapp_civil::Time;

fn tick_direction(delta: f32) -> Option<i32> {
    if delta > 0.0 {
        Some(1)
    } else if delta < 0.0 {
        Some(-1)
    } else {
        None
    }
}

/// The canonical, in-range projection of a bound `Time` — the family's one
/// normalizing constructor over its fields. A struct-literal seed like
/// `Time { hour: 200, minute: 99, second: 0 }` is canonicalized at every READ
/// boundary to keep the picker self-consistent (TP-4): `paint()` renders it
/// (no 3-char `"200"` in a 2-digit segment), `accessibility()` publishes it
/// (the spoken value stays within `0..=23`), and the `apply_*_tick`s step
/// from it (a clean `±1` from the value the user sees).
fn normalized(t: Time) -> Time {
    Time::from_hms(t.hour, t.minute, t.second)
}

/// A self-managing hour/minute(/second) field selector
/// over a caller-owned [`SignalBinding<Time>`].
///
/// The value is signal-backed (caller-owned [`SignalBinding<Time>`], bound via
/// [`Self::new`] / [`time_picker`]); the widget holds
/// the signal handle, not a `Time` field, and all trait methods take `&self`.
/// `paint()` reads the bound time via the subscribing [`SignalBinding::get`] and paints
/// the H / M (/ S) segments **inline as ONE leaf** (the NumberField visual
/// idiom — NOT child widgets, NOT a reactive node). `handle()`'s `Scroll` arm
/// hit-tests the cached segment rects and calls the matching `apply_*_tick`,
/// which wraps the segment via a `rem_euclid` modulus and writes `value.set`.
///
/// Construct via [`time_picker`] (free-fn shorthand) or [`TimePicker::new`].
pub struct TimePicker {
    /// **The field's style slots**: the
    /// frame box (fill, border, radius, shadow, padding) and its hover /
    /// focus / press / disabled rungs, resolved over
    /// [`openapp_style::defaults::trigger_slots`] by the one trigger chrome,
    /// plus the inherited segment ink / typography.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    /// The frame's retained shadow / ring reach (the next frame's damage).
    effects: openapp_widget::SurfacePaintState,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Caller-owned bound time. State lives in a
    /// caller-owned `Signal<Time>`, NOT a widget field. This is the single
    /// source of truth — `paint()` reads it and `apply_*_tick` writes the
    /// wrapped value back. Mirrors [`RadioGroup`]'s `selected`.
    value: SignalBinding<Time>,

    /// Whether the seconds segment is shown (`.seconds(true)`). When `false`
    /// (the default) the picker shows two segments (H/M); when `true`, three
    /// (H/M/S). The picker always uses the 24-hour clock; there is no AM/PM
    /// presentation.
    show_seconds: bool,

    /// Whether the picker paints the rounded field-family surface and hairline
    /// border, using the same themed radius as NumberField, Combobox and DatePicker.
    ///
    /// Default `true` — a bare `time_picker(..)` must READ as an editable
    /// field, not as two loose numbers on the page. Set `false` via
    /// [`TimePicker::frameless`] when a host already draws the field frame
    /// (paints exactly the bare segments).
    show_frame: bool,

    /// Disabled state (`impl Into<MaybeSignal<bool>>`, static or reactive),
    /// mirroring `RadioGroup::disabled` (radio.rs:249). When disabled, `handle`
    /// returns `Ignored` and `accessibility` publishes `disabled: true`.
    is_disabled: MaybeSignal<bool>,

    prepared_segments: Rc<openapp_widget::PreparedGeometry<Rc<TimeGeometry>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,

    /// The field cursor: the segment the keyboard types into
    /// and steps; `None` while the picker is not focused. A `Signal` — paint
    /// marks the active segment and the spoken value names it.
    cursor: openapp_signals::Signal<Option<TimeField>>,
    /// A typed digit waiting for its second: the field, the
    /// digit, and the time before it was typed (Backspace restores it). Never
    /// painted — the provisional value it wrote is.
    pending: Cell<Option<(TimeField, u8, Time)>>,
    /// The segment a pointer press landed on: the press
    /// reaches the picker BEFORE the focus it causes, so the focus's arrival
    /// ([`openapp_widget::FocusArrival::Pointer`]) places the cursor here.
    pressed: Cell<Option<TimeField>>,
    /// The ACTIVE-FIELD part: the mark behind the field the
    /// keyboard types into while the picker has the focus, and that field's
    /// text ink and size ([`Self::active_field_style`]).
    active_field_style: openapp_widget::InkSurfaceStyle,

    /// A name resolved at every publish from the widget catalog
    /// — the DateTimePicker's "Date" / "Time" for its halves — used
    /// when no explicit name was given; resolved inside the tracked publish, so
    /// a live locale change or a hot reload renames the half. Crate-private:
    /// an app names a picker with [`Self::accessibility_label`].
    catalog_name: Option<fn() -> String>,

    /// Locale carrier (rides the existing `openapp_geo::Locale` re-export
    /// NumberField uses). Plumbed for the future AM/PM-per-locale render layer;
    /// the h12/h23 derivation is deferred (no i18n hour-cycle query exists).
    /// The explicit locale of [`Self::locale`], or `None` to
    /// follow the format locale live.
    locale: Option<Locale>,
}

/// House free fn — equivalent to [`TimePicker::new`]. The documented
/// constructor surface, shipped per the house free-fn convention alongside
/// `TimePicker::new` (every shipped `openapp-widgets` widget ships a lowercase
/// free fn next to `Type::new` — `radio_group()`, `number_field()`,
/// `calendar_view()`).
pub fn time_picker(selected: impl Into<SignalBinding<Time>>) -> TimePicker {
    TimePicker::new(selected)
}

#[derive(PartialEq)]
struct TimeGeometry {
    segments: (Rect<Local>, Rect<Local>, Rect<Local>),
    fields: Vec<(TimeField, Rect<Local>)>,
    clip_style: Option<(f32, openapp_style::Border)>,
}

#[derive(Clone, Copy)]
struct TimeGeometryOptions {
    show_frame: bool,
    show_seconds: bool,
}

fn time_geometry(
    size: Size,
    cascade: &openapp_style::ComputedStyle,
    theme: &openapp_style::Theme,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    options: TimeGeometryOptions,
    locale: &Locale,
    direction: openapp_geo::LayoutDirection,
) -> TimeGeometry {
    let TimeGeometryOptions {
        show_frame,
        show_seconds,
    } = options;
    let insets = if show_frame {
        crate::field_chrome::box_insets(slots, &cascade.spacing)
    } else {
        openapp_geo::BoxInsets::default()
    };
    let clip_style = show_frame.then(|| {
        let computed = openapp_style::resolve_style_slots_for_layout(
            cascade,
            slots,
            &openapp_style::defaults::trigger_slots(theme),
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::default(),
        );
        (computed.corner_radius, computed.declared_border().clone())
    });
    let content = insets.content_rect(Rect::<Local>::new(0.0, 0.0, size.width, size.height));
    // One metric source for intrinsic width and the committed hit/paint cells.
    let metrics = segment_metrics(cascade, slots, show_seconds, locale);
    let order = visual_order(
        metrics.iter().map(|(field, _)| *field).collect(),
        direction.is_rtl(),
    );
    let count = order.len().max(1);
    let gap = if count > 1 {
        openapp_style::defaults::time_segment_gap(&cascade.spacing)
            .min(content.size.width / (count - 1) as f32)
    } else {
        0.0
    };
    let available = (content.size.width - gap * (count - 1) as f32).max(0.0);
    let natural: f32 = metrics.iter().map(|(_, width)| *width).sum();
    let mut x = content.origin.x;
    let fields: Vec<_> = order
        .into_iter()
        .map(|field| {
            let width = metrics.iter().find(|(f, _)| *f == field).unwrap().1;
            let width = if available >= natural {
                width + (available - natural) / count as f32
            } else if natural > 0.0 {
                width * available / natural
            } else {
                0.0
            };
            let rect = Rect::new(x, content.origin.y, width, content.size.height);
            x += width + gap;
            (field, rect)
        })
        .collect();
    let region = |field| {
        fields
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, r)| *r)
            .unwrap_or(Rect {
                origin: content.origin,
                size: Size::default(),
            })
    };
    let segments = (
        region(TimeField::Hour),
        region(TimeField::Minute),
        region(TimeField::Second),
    );
    TimeGeometry {
        segments,
        fields,
        clip_style,
    }
}

/// Reserve the widest localized digit pair and both day-period labels, independent
/// of the selected value. Each field owns its token inset on both sides.
fn segment_metrics(
    cascade: &openapp_style::ComputedStyle,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    show_seconds: bool,
    locale: &Locale,
) -> Vec<(TimeField, f32)> {
    let size = crate::pseudo_state_paint::resolve_declared(cascade, slots).font_size;
    let digit_width = openapp_i18n::format::number::symbols(locale)
        .digits
        .iter()
        .map(|digit| crate::typography::label_size(cascade, &format!("{digit}{digit}"), size).width)
        .fold(0.0f32, f32::max);
    let inset = openapp_style::defaults::time_segment_inset(&cascade.spacing);
    let parts = openapp_i18n::format::date::time_parts(13, 5, show_seconds.then_some(0), locale);
    let morning = openapp_i18n::format::date::time_parts(0, 5, show_seconds.then_some(0), locale);
    parts
        .into_iter()
        .map(|part| {
            let width = if part.field == TimeField::DayPeriod {
                let first = crate::typography::label_size(cascade, &part.text, size).width;
                let other = morning
                    .iter()
                    .find(|p| p.field == TimeField::DayPeriod)
                    .map(|p| crate::typography::label_size(cascade, &p.text, size).width)
                    .unwrap_or(0.0);
                first.max(other)
            } else {
                digit_width
            };
            (part.field, width + 2.0 * inset)
        })
        .collect()
}

impl TimePicker {
    /// The one intrinsic-box formula: measured segment widths plus token gaps,
    /// framed by the declared insets. Height keeps the closed-field row rule.
    pub(crate) fn intrinsic_size_for(
        show_frame: bool,
        insets: openapp_geo::BoxInsets,
        text_height: f32,
        text_width: f32,
    ) -> Size {
        let row = crate::field_chrome::row_height(text_height);
        insets.expand(Size {
            width: text_width,
            height: if show_frame { row - 2.0 } else { row },
        })
    }

    /// The TimePicker and DateTimePicker time half read the same segment recipe.
    pub(crate) fn segment_width_for(
        cascade: &openapp_style::ComputedStyle,
        slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
        show_seconds: bool,
        locale: &Locale,
    ) -> f32 {
        let metrics = segment_metrics(cascade, slots, show_seconds, locale);
        metrics.iter().map(|(_, width)| *width).sum::<f32>()
            + openapp_style::defaults::time_segment_gap(&cascade.spacing)
                * metrics.len().saturating_sub(1) as f32
    }

    /// The segments' text height under `cascade` for `slots`: the line box of
    /// two digits at the segment size the paint uses (the declared size, else
    /// the cascade's), so the row follows the type metrics.
    pub(crate) fn segment_text_height(
        cascade: &openapp_style::ComputedStyle,
        slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    ) -> f32 {
        let size = crate::pseudo_state_paint::resolve_declared(cascade, slots).font_size;
        crate::typography::label_size(cascade, "00", size).height
    }

    fn frame_insets(&self, cascade: &openapp_style::ComputedStyle) -> openapp_geo::BoxInsets {
        if self.show_frame {
            crate::field_chrome::box_insets(&self.slots, &cascade.spacing)
        } else {
            openapp_geo::BoxInsets::default()
        }
    }

    fn segment_regions(&self) -> Rc<TimeGeometry> {
        self.prepared_segments
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    fn owner_clip(&self, geometry: &TimeGeometry) -> openapp_widget::ChildClip {
        let bounds = self
            .geometry_bounds
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        Self::clip_in(geometry, bounds)
    }

    fn clip_in(geometry: &TimeGeometry, bounds: Rect<Committed>) -> openapp_widget::ChildClip {
        match &geometry.clip_style {
            Some((radius, border)) => openapp_widget::inner_border_clip(bounds, *radius, border),
            None => openapp_widget::ChildClip::square(bounds),
        }
    }

    /// Construct a `TimePicker` bound to the caller-owned `selected` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (the
    /// displayed segments) and `handle()` writes the wrapped value back to it.
    /// Mirrors `RadioGroup::new` / `NumberField::new`.
    pub fn new(selected: impl Into<SignalBinding<Time>>) -> Self {
        let selected = selected.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            slots: openapp_style::StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            value: selected,
            show_seconds: false,
            // The picker is a FIELD: it frames itself by default, matching
            // `NumberField` / `ComboBox` / `DatePicker`. Opt out via
            // `.frameless()`.
            show_frame: true,
            is_disabled: MaybeSignal::value(false),
            prepared_segments: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            geometry_bounds: Default::default(),
            cursor: openapp_signals::Signal::new(None),
            pending: Cell::new(None),
            pressed: Cell::new(None),
            active_field_style: openapp_widget::InkSurfaceStyle::default(),
            catalog_name: None,
            locale: None,
        }
    }

    /// Observe the selection read-only: the app holds
    /// the writable signal it passed in, and a user commit writes THAT signal;
    /// this is a view of it, never a second writer.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<Time> {
        self.value.read_only()
    }

    /// Pin an EXPLICIT, STATIC locale for this widget's formats
    /// (NumberField's rule): the explicit locale wins over the format
    /// locale and does NOT track it — a live locale or region change will not
    /// move the widget. A widget left WITHOUT this call follows the app-wide
    /// FORMAT locale live (en-US when no `LocaleService` is installed). Its
    /// Unicode extensions are kept: `en-US-u-hc-h23` pins a 24-hour time.
    pub fn locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// The locale this picker formats in: the explicit one, else the format
    /// locale — read subscribing (`get`) or not (`peek`).
    fn effective_locale(&self, mode: crate::format_locale::ReadMode) -> Locale {
        crate::format_locale::resolve(self.locale.as_ref(), Default::default, mode)
    }

    /// Style the ACTIVE FIELD — the mark behind the field the
    /// keyboard types into while the picker has the focus — through the shared
    /// ink-surface kind: its fill, border, corner radius, shadow and padding
    /// around the field's text, and the text's color and size. Stock look: the
    /// `primary` role behind `on_primary` text
    /// (`defaults::time_picker_active_field_fill` / `_ink`), the theme's small
    /// radius, `defaults::time_picker_active_field_padding`, no border, no
    /// shadow. Unset fields keep the stock values; every field is reactive.
    pub fn active_field_style(mut self, style: openapp_widget::InkSurfaceStyle) -> Self {
        self.active_field_style = style;
        self
    }

    /// Show (or hide) the seconds segment. Default `false` (H/M only).
    pub fn seconds(mut self, show: bool) -> Self {
        self.show_seconds = show;
        self
    }

    /// Paint the segments **bare** — suppress the default field chrome (the
    /// rounded `ctx.app_theme().surface` fill + hairline border).
    ///
    /// The default (`show_frame == true`) is the field look every sibling
    /// draws; call this only when a HOST already paints the field frame around
    /// the picker, so the two do not double up.
    ///
    /// A frameless picker HAS no box: its box targets and its pointer / focus
    /// rungs are rejected ([`openapp_style::Styleable::supports`]) — the host
    /// owns them (family 3). The inherited segment ink / typography and the
    /// disabled rung still apply. Mount refuses a box target or pointer /
    /// focus rung combined with frameless mode, naming both builders
    /// regardless of call order.
    pub fn frameless(mut self) -> Self {
        self.show_frame = false;
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive), mirroring `RadioGroup::disabled` (radio.rs:249). A disabled
    /// picker ignores scroll ticks and publishes `disabled: true` in its
    /// `AxState`.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Name the picker from the widget catalog at every publish
    /// (see the `catalog_name` field). An explicit
    /// [`Self::accessibility_label`] wins.
    pub(crate) fn accessibility_label_from_catalog(mut self, name: fn() -> String) -> Self {
        self.catalog_name = Some(name);
        self
    }

    /// Apply one hour scroll-tick: wrap the hour `0..=23` by `+1`/`-1`
    /// (the OpenApp wheel convention — `dy > 0` is "up"), write the bound
    /// signal,. Returns `true` iff the tick actually wrote
    /// the bound signal (so `handle()` can return `Ignored` for a no-op tick —
    /// TP-3).
    ///
    /// **Load-bearing.** The `self.value.set_if_changed(next)` write below is the
    /// ONLY path that moves `value.peek().hour`; reverting it freezes the hour
    /// at its seed. The `rem_euclid(24)` modulus is the Time-specific
    /// wraparound: from `hour = 23`, a `+1` tick wraps to `0` (a `NumberField`
    /// saturating clamp would stay at `23`). From `hour = 0`, a `-1` tick wraps
    /// to `23` (`rem_euclid` keeps the result non-negative). The seed is read
    /// `normalized()` so an out-of-range seed ticks a clean `±1` from the same
    /// canonical value `paint()` displays (TP-4).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_hour_tick(&self, dy: f32) -> bool {
        self.tick_field(TimeField::Hour, dy)
    }
    /// Test support: apply one cyclic minute tick without carrying into hours.
    /// Returns whether a nonzero, non-NaN tick was accepted by an enabled picker.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_minute_tick(&self, dy: f32) -> bool {
        self.tick_field(TimeField::Minute, dy)
    }
    /// Test support: apply one cyclic second tick without carrying into minutes.
    /// Returns whether a nonzero, non-NaN tick was accepted by an enabled picker.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_second_tick(&self, dy: f32) -> bool {
        self.tick_field(TimeField::Second, dy)
    }

    /// Cyclic stored-time stepping, distinct from displayed-field SetValue.
    /// Numeric NaN deltas are rejected; day period historically toggles for any
    /// nonzero delta, including NaN. Keep that policy explicit.
    fn tick_field(&self, field: TimeField, dy: f32) -> bool {
        if self.is_disabled.get() {
            return false;
        }
        let direction = tick_direction(dy)
            .or_else(|| (matches!(field, TimeField::DayPeriod) && dy != 0.0).then_some(1));
        let Some(direction) = direction else {
            return false;
        };
        let cur = normalized(self.value.peek());
        let wrap = |value: u8, cycle: i32| (i32::from(value) + direction).rem_euclid(cycle) as u8;
        let next = match field {
            TimeField::Hour => Time::from_hms(wrap(cur.hour, 24), cur.minute, cur.second),
            TimeField::Minute => Time::from_hms(cur.hour, wrap(cur.minute, 60), cur.second),
            TimeField::Second => Time::from_hms(cur.hour, cur.minute, wrap(cur.second, 60)),
            TimeField::DayPeriod => Time::from_hms((cur.hour + 12) % 24, cur.minute, cur.second),
        };
        self.value.set_if_changed(next);
        true
    }

    /// The fields in READING order (Tab's order) — the
    /// formatted time's fields in the format locale's order.
    fn reading_fields(&self) -> Vec<TimeField> {
        let t = normalized(self.value.peek());
        openapp_i18n::format::date::time_parts(
            t.hour,
            t.minute,
            self.show_seconds.then_some(t.second),
            &self.effective_locale(crate::format_locale::ReadMode::Untracked),
        )
        .into_iter()
        .map(|p| p.field)
        .collect()
    }

    /// The fields as DRAWN, left to right (← / →'s order) —
    /// the laid-out segments.
    fn drawn_fields(&self) -> Vec<TimeField> {
        self.segment_regions()
            .fields
            .iter()
            .map(|(f, _)| *f)
            .collect()
    }

    /// The hour cycle this picker writes (the format locale's,
    /// a `-u-hc` extension winning).
    fn cycle(&self) -> HourCycle {
        openapp_i18n::format::date::hour_cycle(
            &self.effective_locale(crate::format_locale::ReadMode::Untracked),
        )
    }

    /// Step `field` by one tick (`up`), through the wheel's own tick path.
    fn step_field(&self, field: TimeField, up: bool) -> bool {
        self.tick_field(field, if up { 1.0 } else { -1.0 })
    }

    /// Move the cursor to the next (`forward`) or previous field of `order`;
    /// `false` at its end (the key is then not the picker's). A waiting digit
    /// is dropped: its value stays.
    fn move_cursor(&self, order: &[TimeField], forward: bool) -> bool {
        let Some(at) = self
            .cursor
            .peek()
            .and_then(|c| order.iter().position(|f| *f == c))
        else {
            return false;
        };
        let next = if forward {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        match next.and_then(|i| order.get(i)) {
            Some(field) => {
                self.pending.set(None);
                self.cursor.set(Some(*field));
                true
            }
            None => false,
        }
    }

    /// Type digit `d` into the active field. A digit that a
    /// second digit could still complete writes itself (when it is a value on
    /// its own) and waits; one that cannot be completed writes itself and moves
    /// the cursor on in reading order; a pair that is no value of the field
    /// starts anew with its second digit. No timer: the wait ends with the
    /// next key, a cursor move or the focus leaving.
    fn type_digit(&self, d: u8) -> bool {
        let Some(field) = self.cursor.peek() else {
            return false;
        };
        if field == TimeField::DayPeriod {
            return false;
        }
        let cycle = self.cycle();
        let (lo, hi) = field_range(field, cycle);
        let cur = normalized(self.value.peek());
        if let Some((waiting, first, _)) = self.pending.take() {
            let v = first * 10 + d;
            if waiting == field && (lo..=hi).contains(&v) {
                self.value.set_if_changed(with_field(cur, field, v, cycle));
                self.move_cursor(&self.reading_fields(), true);
                return true;
            }
        }
        let completable = (0..=9).any(|e| (lo..=hi).contains(&(d * 10 + e)));
        if (lo..=hi).contains(&d) {
            self.value.set_if_changed(with_field(cur, field, d, cycle));
        }
        if completable {
            self.pending.set(Some((field, d, cur)));
        } else {
            self.move_cursor(&self.reading_fields(), true);
        }
        true
    }

    /// A typed letter on the day-period segment: the first
    /// letter where the locale's two day-period names differ picks one (en
    /// a / p, ar ص / م, ja 前 / 後), and so do the Latin a / p.
    fn type_day_period(&self, key: char) -> bool {
        let locale = self.effective_locale(crate::format_locale::ReadMode::Untracked);
        let name = |hour: u8| {
            openapp_i18n::format::date::time_parts(hour, 0, None, &locale)
                .into_iter()
                .find(|p| p.field == TimeField::DayPeriod)
                .map(|p| {
                    p.text
                        .chars()
                        .filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}'))
                        .collect::<Vec<char>>()
                })
        };
        let same = |a: char, b: char| a.to_lowercase().eq(b.to_lowercase());
        let mut period = match key.to_ascii_lowercase() {
            'a' => Some(0),
            'p' => Some(1),
            _ => None,
        };
        if let (Some(am), Some(pm)) = (name(9), name(21)) {
            if let Some((a, p)) = am.iter().zip(pm.iter()).find(|(a, p)| a != p) {
                if same(key, *a) {
                    period = Some(0);
                } else if same(key, *p) {
                    period = Some(1);
                }
            }
        }
        let Some(period) = period else { return false };
        let cur = normalized(self.value.peek());
        self.value
            .set_if_changed(with_field(cur, TimeField::DayPeriod, period, self.cycle()));
        true
    }

    /// The segment under `pos` (the committed-bounds point dispatch hands
    /// `handle`), as the wheel's hit-test finds it.
    fn segment_at(&self, pos: Point<Committed>) -> Option<TimeField> {
        self.geometry_bounds.peek()?;
        let geometry = self.prepared_segments.get()?;
        if !self.owner_clip(&geometry).contains(pos) {
            return None;
        }
        let pos = self.geometry_bounds.to_local(pos);
        geometry
            .fields
            .iter()
            .find(|(_, r)| {
                r.size.width > 0.0
                    && pos.x >= r.origin.x
                    && pos.x < r.origin.x + r.size.width
                    && pos.y >= r.origin.y
                    && pos.y < r.origin.y + r.size.height
            })
            .map(|(f, _)| *f)
    }

    /// The keyboard on a focused picker.
    fn handle_key(&self, key: &Key, modifiers: openapp_platform::Modifiers) -> EventResult {
        let Some(field) = self.cursor.peek() else {
            return EventResult::Ignored;
        };
        if openapp_platform::Shortcut::accelerator_class(
            modifiers,
            crate::editor::caret_edit::nav_platform(),
        ) || modifiers.alt
        {
            return EventResult::Ignored;
        }
        let taken = match key {
            Key::ArrowLeft => self.move_cursor(&self.drawn_fields(), false),
            Key::ArrowRight => self.move_cursor(&self.drawn_fields(), true),
            Key::Tab => self.move_cursor(&self.reading_fields(), !modifiers.shift),
            Key::ArrowUp | Key::ArrowDown => {
                self.pending.set(None);
                self.step_field(field, matches!(key, Key::ArrowUp))
            }
            Key::Home | Key::End | Key::PageUp | Key::PageDown => {
                self.pending.set(None);
                let cycle = self.cycle();
                let (lo, hi) = field_range(field, cycle);
                let current = f64::from(field_value(normalized(self.value.peek()), field, cycle));
                let value = match key {
                    Key::Home => f64::from(lo),
                    Key::End => f64::from(hi),
                    Key::PageUp => current + 10.0,
                    Key::PageDown => current - 10.0,
                    _ => unreachable!(),
                };
                self.apply_ax_value(openapp_a11y::AxValueAction::SetValue(value));
                true
            }
            Key::Backspace => match self.pending.take() {
                Some((_, _, before)) => {
                    self.value.set_if_changed(before);
                    true
                }
                None => false,
            },
            Key::Character(text) => {
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => match self.digit_of(c) {
                        Some(d) => self.type_digit(d),
                        None if field == TimeField::DayPeriod => self.type_day_period(c),
                        None => false,
                    },
                    _ => false,
                }
            }
            _ => false,
        };
        if taken {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    /// `c` as a digit: ASCII, or the format locale's own digits (ar-EG ٠–٩).
    fn digit_of(&self, c: char) -> Option<u8> {
        if c.is_ascii_digit() {
            return Some(c as u8 - b'0');
        }
        let digits = openapp_i18n::format::number::symbols(
            &self.effective_locale(crate::format_locale::ReadMode::Untracked),
        )
        .digits;
        digits.iter().position(|g| *g == c).map(|i| i as u8)
    }

    /// Test-only: the cached hour-segment rect from the most recent paint pass.
    /// Lets the behavioral witness target a `Scroll` at the hour segment's
    /// center without standing up the full event-dispatch pipeline (mirrors the
    /// `*_for_test` seams on `CalendarView`/`RadioGroup`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn hour_segment_rect_for_test(&self) -> Rect<Local> {
        self.segment_regions().segments.0
    }

    /// Test-only: the cached minute-segment rect from the most recent paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn minute_segment_rect_for_test(&self) -> Rect<Local> {
        self.segment_regions().segments.1
    }

    /// Test-only: the cached second-segment rect from the most recent paint
    /// (zero-sized when `show_seconds == false`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn second_segment_rect_for_test(&self) -> Rect<Local> {
        self.segment_regions().segments.2
    }
}

// ── Layout / paint geometry (pure constants — no inlined color). ──
// Intrinsic size of the field selector (HIG-ish: a compact stepper row).

impl Renderable for TimePicker {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // §3.2 read-tracking — read the bound time via the subscribing `get()`
        // so the widget auto-subscribes: an external write to `value` re-paints
        // this widget next frame. THIS is the load-bearing controlled-binding
        // read. `normalized()` canonicalizes an out-of-range seed so a segment
        // never renders a 3-char overflow like `"200"` (TP-4) — and the next
        // tick advances a clean `±1` from the SAME value the user sees.
        let t = normalized(self.value.get());

        // Cascaded theme colors (ARCH §8.4.1) — NEVER inlined literals. The
        // segment ink / size: the declared inherited properties over the
        // cascade, with the process accessibility prefs — the plain cascade
        // when nothing is declared.
        let computed = crate::pseudo_state_paint::resolve_declared(&ctx.theme, &self.slots);
        let font_size = computed.font_size;
        // **Disabled.** The runtime's DISABLED bit (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor). A disabled picker
        // paints its enabled look; the runtime composites it once at the
        // theme's `disabled_opacity` (card w3-03).
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let ink = computed.ink(ctx.app_theme());

        // ── Field chrome (C6) — painted UNDER the digits. ──
        // `TimePicker` is a FIELD, so it draws the SAME rounded surface +
        // hairline border its family draws (`NumberField` fill+outline,
        // `ComboBox` / `DatePicker` `ctx.app_theme().surface` fill + hairline). Without
        // it a default picker renders as two loose numbers on the page.
        // `.frameless()` suppresses it for hosts that already frame the picker.
        if self.show_frame {
            // Family 3 — THE trigger chrome over the one pack; the text
            // family's ring shows on any focus (owner's variant D). A
            // `.frameless()` picker's host frames (and rings) it.
            let (chrome, fallback) = crate::field_chrome::resolve(
                ctx,
                &self.slots,
                openapp_style::defaults::trigger_slots,
                crate::pseudo_state_paint::trigger_states(
                    psr,
                    crate::pseudo_state_paint::FocusRingOn::AnyFocus,
                ),
            );
            crate::field_chrome::paint(ctx, &self.effects, bounds, &self.slots, &chrome, &fallback);
        }

        // ── Segment geometry by direct rect math (the NumberField idiom). ──
        // Two segments (H, M) by default; three (H, M, S) when `show_seconds`.
        // p63-04 v0.1: 24h field selector; AM/PM-per-locale render deferred
        // until an i18n hour-cycle query lands (no substrate today).
        let geometry = self.segment_regions();
        let clip = if self.prepared_segments.is_reactive() {
            self.owner_clip(&geometry)
        } else {
            let frame = ctx
                .detached_frame()
                .expect("transient time picker paint requires a detached frame");
            Self::clip_in(&geometry, frame.to_committed_rect(frame.local()))
        };
        ctx.painter.save();
        ctx.painter.clip_rrect(clip.band, clip.corner_radius);
        // Each segment paints its field's text as the format locale writes it
        // (card `w5-116`: the locale's digits, its hour cycle, its day-period
        // name). `active_locale()` subscribes, so a locale change repaints.
        let parts = openapp_i18n::format::date::time_parts(
            t.hour,
            t.minute,
            self.show_seconds.then_some(t.second),
            &self.effective_locale(crate::format_locale::ReadMode::Tracked),
        );
        let segment_inset = openapp_style::defaults::time_segment_inset(&ctx.theme.spacing);
        // The field cursor (card `w5-122`), read subscribing: a cursor move
        // repaints the mark.
        let active = self.cursor.get();
        for (field, rect) in geometry.fields.iter() {
            let Some(part) = parts.iter().find(|p| p.field == *field) else {
                continue;
            };
            let rect = crate::prepared_paint::rect_with_offset(
                ctx,
                &self.geometry_bounds,
                self.prepared_segments.is_reactive(),
                *rect,
                0.0,
                0.0,
            );
            let is_active = active == Some(*field);
            let (text_ink, text_size) = if is_active {
                (
                    self.active_field_style.resolve_color(
                        openapp_style::defaults::time_picker_active_field_ink(),
                        ctx.app_theme(),
                    ),
                    self.active_field_style
                        .resolve_font_size(font_size, &ctx.theme.type_scale),
                )
            } else {
                (ink, font_size)
            };
            let paragraph = crate::typography::paragraph(
                &ctx.theme,
                ctx.direction,
                &part.text,
                text_size,
                text_ink,
            );
            let mut origin = paragraph.origin_in(rect, TextBox::CapBand, Alignment::Center);
            // A segment narrower than its text keeps the leading inset rather
            // than letting it hang off its left edge.
            origin.x = origin.x.max(rect.origin.x + segment_inset);
            origin.y = origin.y.max(rect.origin.y);
            if is_active {
                self.paint_active_field(
                    ctx,
                    Rect {
                        origin,
                        size: paragraph.intrinsic_size(),
                    },
                    rect,
                );
            }
            ctx.painter.draw_paragraph(&paragraph, origin);
        }
        ctx.painter.restore();
    }
}

impl TimePicker {
    /// The active-field mark: the `active_field` part's box
    /// around the field's text box `text`, its padding outside the text, kept
    /// inside the field's segment `segment` where it fits.
    fn paint_active_field(
        &self,
        ctx: &mut PaintCtx<'_>,
        text: Rect<Committed>,
        segment: Rect<Committed>,
    ) {
        let theme = ctx.app_theme();
        let part = &self.active_field_style;
        let pad = part.resolve_padding(
            openapp_style::defaults::time_picker_active_field_padding(&ctx.theme.spacing),
            &ctx.theme.spacing,
        );
        let around = Rect {
            origin: Point::new(text.origin.x - pad.left, text.origin.y - pad.top),
            size: Size {
                width: text.size.width + pad.left + pad.right,
                height: text.size.height + pad.top + pad.bottom,
            },
        };
        // The padding yields to the segment's edges; the text never does.
        let mark = around.intersection(segment).filter(|m| {
            m.origin.x <= text.origin.x
                && m.origin.y <= text.origin.y
                && m.origin.x + m.size.width >= text.origin.x + text.size.width
                && m.origin.y + m.size.height >= text.origin.y + text.size.height
        });
        let mark = mark.unwrap_or(around);
        let surface = openapp_widget::ResolvedSurface::new(
            part.resolve_background(
                openapp_style::defaults::time_picker_active_field_fill(),
                theme,
            ),
            openapp_widget::ResolvedSurface::NO_WASH,
            part.resolve_border(openapp_style::Border::NONE)
                .resolve(theme),
            part.resolve_shadow(openapp_style::ShadowStyle::NONE, theme),
        );
        let radius = part.resolve_corner_radius(theme.radius.sm, &ctx.theme.radius);
        openapp_widget::paint_resolved_surface(ctx, mark, radius, &surface);
    }
}

impl openapp_widget::Sizable for TimePicker {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl TimePicker {}

/// Family 3 — the field frame is this widget's primary surface, styled
/// through its slots over [`openapp_style::defaults::trigger_slots`]; `.color`
/// / `.font_*` reach the segments.
impl openapp_style::Styleable for TimePicker {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    fn can_declare(&self, target: openapp_style::StyleTarget) -> bool {
        // Framing may be selected later in the chain. Selected is never supported.
        !matches!(target, openapp_style::StyleTarget::Selected)
    }

    /// Every box target and every rung but SELECTED (no persistent ON state)
    /// — while framed. A `.frameless()` picker has no box: only the disabled
    /// rung (the runtime's layer) remains.
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        use openapp_style::StyleTarget as T;
        !matches!(target, T::Selected) && (matches!(target, T::Disabled) || self.show_frame)
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for TimePicker {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl TimePicker {
    fn apply_ax_value(&self, action: openapp_a11y::AxValueAction) {
        if self.is_disabled.get() {
            return;
        }
        let field = self.cursor.peek().unwrap_or(TimeField::Hour);
        match action {
            openapp_a11y::AxValueAction::Increment => {
                self.step_field(field, true);
            }
            openapp_a11y::AxValueAction::Decrement => {
                self.step_field(field, false);
            }
            openapp_a11y::AxValueAction::SetValue(v) => {
                let cycle = self.cycle();
                let (lo, hi) = field_range(field, cycle);
                let v = v.round().clamp(lo as f64, hi as f64) as u8;
                self.pending.set(None);
                let cur = normalized(self.value.peek());
                self.value.set_if_changed(with_field(cur, field, v, cycle));
            }
        }
    }
}

impl Widget for TimePicker {
    // Heat 3 / U5-1 c — the segment row's intrinsic box.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        Some(openapp_widget::IntrinsicSize::new(
            Self::intrinsic_size_for(
                self.show_frame,
                self.frame_insets(theme),
                Self::segment_text_height(theme, &self.slots),
                Self::segment_width_for(
                    theme,
                    &self.slots,
                    self.show_seconds,
                    &self.effective_locale(crate::format_locale::ReadMode::Tracked),
                ),
            ),
        ))
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node
            || self
                .accessibility()
                .is_none_or(|node| node.state.numeric.is_none())
        {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default().values(|action, _ctx| self.apply_ax_value(action))
    }

    fn mount(&self, _: &openapp_widget::MountCtx<'_>) {
        use openapp_style::StyleTarget as T;
        if !self.show_frame {
            for target in [
                T::Background,
                T::Padding,
                T::Border,
                T::CornerRadius,
                T::Shadow,
                T::Outline,
                T::Hover,
                T::Focus,
                T::Active,
            ] {
                assert!(!self.slots.declares_any(&[target]),
                    "TimePicker::frameless with `{}` cannot mount: a frameless picker has no frame to paint it on", target.name());
            }
        }
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    /// The frame's shadow and focus ring reach outside it (the one field
    /// chrome's damage reach).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::overflow(&self.effects, &self.slots)
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring / shadow), the
    /// skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::ink_overflow(&self.effects)
    }

    // Card `w3-03` / family 3: this node's state-rung opacity — its
    // declaration over the SAME pack and states its paint resolves.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let psr = state;
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::trigger_slots(theme),
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        )
    }

    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        // Surface paint history is a resource, not a second source of current regions.
        if self.show_frame {
            self.effects.prepare_box(
                ctx,
                bounds,
                self.frame_insets(ctx.theme),
                openapp_paint::Shadow::NONE,
            );
        }
        if ctx.detached_frame().is_some() && !self.prepared_segments.is_reactive() {
            self.prepared_segments.set_detached(Rc::new(time_geometry(
                bounds.size,
                ctx.theme,
                ctx.app_theme,
                &self.slots,
                TimeGeometryOptions {
                    show_frame: self.show_frame,
                    show_seconds: self.show_seconds,
                },
                &self.effective_locale(crate::format_locale::ReadMode::Tracked),
                ctx.direction,
            )));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let slots = self.slots.clone();
        let locale = self.locale.clone();
        let options = TimeGeometryOptions {
            show_frame: self.show_frame,
            show_seconds: self.show_seconds,
        };
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_segments, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            let bounds = bounds.get()?;
                            let cascade = inputs.style()?;
                            let theme = inputs.app_theme()?;
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let locale = crate::format_locale::resolve(
                                locale.as_ref(),
                                Default::default,
                                crate::format_locale::ReadMode::Tracked,
                            );
                            Some(Rc::new(time_geometry(
                                bounds.size,
                                &cascade,
                                &theme,
                                &slots,
                                options,
                                &locale,
                                inputs.direction()?,
                            )))
                        },
                    )
                }),
            ),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        match event {
            // A scroll over a segment's cached rect ticks that segment with
            // wraparound. The segment under the pointer decides which field
            // moves (the NumberField per-segment scroll idiom).
            UiEvent::Scroll { pos, delta_y, .. } => {
                // The owner clip is square bounds or their inner-border clip,
                // so it already implies the former wheel-only outer guard.
                // A field in a disabled form keeps its time.
                let applied = !ctx.recipient_disabled()
                    && self
                        .segment_at(*pos)
                        .is_some_and(|field| self.tick_field(field, *delta_y));
                if applied {
                    // As after an arrow key, the next digit begins a number.
                    self.pending.set(None);
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            // The field cursor follows the focus (card `w5-122`) and lands
            // where the focus came from (card `w5-130`): Tab on the first
            // field in reading order, Shift+Tab on the last, a press on the
            // pressed segment, the program on the first; leaving, it goes.
            UiEvent::FocusGained => {
                self.pending.set(None);
                let fields = self.reading_fields();
                let pressed = self.pressed.take();
                let landing = match ctx.focus_arrival() {
                    Some(openapp_widget::FocusArrival::Backward) => fields.last().copied(),
                    Some(openapp_widget::FocusArrival::Pointer) => {
                        pressed.or_else(|| fields.first().copied())
                    }
                    _ => fields.first().copied(),
                };
                self.cursor.set(landing);
                EventResult::Handled
            }
            // A press on a segment (card `w5-130`): the focus it causes lands
            // there; on a focused picker the cursor moves there at once. The
            // press stays unclaimed (the runtime's click-to-focus runs).
            UiEvent::MouseDown { pos, .. } => {
                let field = self.segment_at(*pos);
                self.pressed.set(field);
                if let (Some(field), Some(_)) = (field, self.cursor.peek()) {
                    self.pending.set(None);
                    self.cursor.set(Some(field));
                }
                EventResult::Ignored
            }
            UiEvent::FocusLost => {
                self.pending.set(None);
                self.cursor.set(None);
                EventResult::Handled
            }
            UiEvent::KeyDown { key, modifiers, .. } => self.handle_key(key, *modifiers),
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        !self.is_disabled.get()
    }

    /// Tab walks the fields: the picker takes Tab / Shift+Tab
    /// while a field lies in that direction and returns `Ignored` past the
    /// last / first, where the runtime moves the focus on.
    fn wants_tab(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "TimePicker"
    }

    // `children()` defaults to empty — a single leaf (H/M/S segments are NOT
    // child widgets, they are painted inline).

    /// **AccessKit accessibility node.** A `TimePicker` is a Tab stop, so it
    /// publishes a FOCUSABLE role: `AxRole::SpinButton` by
    /// default, with the hour cycle `0..=23` as its `AxNumeric` range,
    /// mirroring NumberField's SpinButton+AxNumeric publish
    /// (`number/mod.rs:668`) — not the `Generic` group role,
    /// which AT cannot focus.
    ///
    /// The value is a `peek()` — the per-frame accessibility dirty path runs
    /// through the paint-side `value.get()` subscription. The format locale is
    /// a subscribing read (`accessibility()` runs tracked), so a
    /// live locale or region change republishes the spoken time.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card F — pickers PUBLISH BY DEFAULT. Default
        // role `AxRole::SpinButton` (w3-19: focusable, like the Tab stop it
        // is); name = explicit > labelled_by relation (consumer-resolved) >
        // unnamed.
        let role = openapp_a11y::AxRole::SpinButton;
        // `normalized()` so the advertised numeric value never exceeds the
        // declared `0..=23` range and the spoken readout is canonical, even for
        // an out-of-range seed (TP-4).
        let t = normalized(self.value.peek());
        // The published numeric range is the ACTIVE field's (card `w5-122`):
        // the field the cursor stands on, else the hour — in the locale's
        // cycle (1–12 or 0–23), minutes and seconds 0–59, the day period 0–1.
        let cursor = self.cursor.peek();
        let field = cursor.unwrap_or(TimeField::Hour);
        let cycle = self.cycle();
        let (lo, hi) = field_range(field, cycle);
        let numeric = openapp_widget::AxNumeric::default()
            .with_value(Some(field_value(t, field, cycle) as f64))
            .with_min(Some(lo as f64))
            .with_max(Some(hi as f64))
            .with_step(Some(1.0));
        let state = openapp_widget::AxState::default()
            .with_disabled(self.is_disabled.get())
            .with_numeric(Some(numeric));
        // The spoken value is the time as the format locale writes it (card
        // `w5-116`) — the same fields the segments paint. While the picker has
        // the focus it names the active field first (card `w5-122`: "Hour,
        // 2:05 PM"), so a cursor move is a value change the AT announces.
        let time = openapp_i18n::format::value(
            &openapp_i18n::format::Value::time(t, self.show_seconds),
            &self.effective_locale(crate::format_locale::ReadMode::Tracked),
        );
        let formatted = match cursor {
            Some(active) => {
                let name = match active {
                    TimeField::Hour => crate::bundled_i18n::tr!("time-picker-field-hour"),
                    TimeField::Minute => crate::bundled_i18n::tr!("time-picker-field-minute"),
                    TimeField::Second => crate::bundled_i18n::tr!("time-picker-field-second"),
                    TimeField::DayPeriod => {
                        crate::bundled_i18n::tr!("time-picker-field-day-period")
                    }
                };
                crate::collection_a11y::ax_readout(crate::bundled_i18n::tr!(
                    "time-picker-value",
                    field = crate::collection_a11y::ax_readout(name),
                    time = time
                ))
            }
            None => time,
        };
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(self.catalog_name.map(|name| name()))
                .with_value(Some(formatted))
                .with_state(state),
        )
    }
}

/// The values a typed field takes: the hour in the cycle
/// (1–12 or 0–23), minutes and seconds 0–59, the day period 0 (AM) / 1 (PM).
fn field_range(field: TimeField, cycle: HourCycle) -> (u8, u8) {
    match (field, cycle) {
        (TimeField::Hour, HourCycle::H12) => (1, 12),
        (TimeField::Hour, _) => (0, 23),
        (TimeField::Minute | TimeField::Second, _) => (0, 59),
        (TimeField::DayPeriod, _) => (0, 1),
    }
}

/// `field`'s value in `t`, as [`field_range`] counts it.
fn field_value(t: Time, field: TimeField, cycle: HourCycle) -> u8 {
    match (field, cycle) {
        (TimeField::Hour, HourCycle::H12) => match t.hour % 12 {
            0 => 12,
            h => h,
        },
        (TimeField::Hour, _) => t.hour,
        (TimeField::Minute, _) => t.minute,
        (TimeField::Second, _) => t.second,
        (TimeField::DayPeriod, _) => t.hour / 12,
    }
}

/// `t` with `field` set to `v` (a value of [`field_range`]): a 12-hour hour
/// keeps the day period, a day period keeps the hour on the clock face.
fn with_field(t: Time, field: TimeField, v: u8, cycle: HourCycle) -> Time {
    let pm = if t.hour >= 12 { 12 } else { 0 };
    match (field, cycle) {
        (TimeField::Hour, HourCycle::H12) => Time::from_hms(v % 12 + pm, t.minute, t.second),
        (TimeField::Hour, _) => Time::from_hms(v, t.minute, t.second),
        (TimeField::Minute, _) => Time::from_hms(t.hour, v, t.second),
        (TimeField::Second, _) => Time::from_hms(t.hour, t.minute, v),
        (TimeField::DayPeriod, _) => Time::from_hms(t.hour % 12 + 12 * v, t.minute, t.second),
    }
}

/// The time fields in VISUAL order: the digit run (hour,
/// minute, second — consecutive fields) is one run, the day period another;
/// under RTL the runs swap order while each keeps its own.
fn visual_order(fields: Vec<TimeField>, rtl: bool) -> Vec<TimeField> {
    if !rtl {
        return fields;
    }
    let mut runs: Vec<Vec<TimeField>> = Vec::new();
    for field in fields {
        let digit = field != TimeField::DayPeriod;
        match runs.last_mut() {
            Some(run) if digit && run.last().is_some_and(|f| *f != TimeField::DayPeriod) => {
                run.push(field)
            }
            _ => runs.push(vec![field]),
        }
    }
    runs.into_iter().rev().flatten().collect()
}

#[cfg(test)]
mod derived_time_work_controls {
    use super::*;
    use openapp_widget::Styled;
    #[test]
    fn current_clip_follows_owner_and_region_reads_share_one_allocation() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let value = openapp_signals::Signal::new(Time::from_hms(10, 30, 20));
                let picker = time_picker(value.clone())
                    .seconds(true)
                    .padding(openapp_style::SpacingStep::Sm);
                let bounds = openapp_signals::Signal::new(Some(Rect::<Committed>::new(
                    100.0, 200.0, 240.0, 48.0,
                )));
                let direction = openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr);
                let style = openapp_signals::Signal::new(Some(
                    openapp_style::ComputedStyle::root_default(),
                ));
                let theme = openapp_signals::Signal::new_shared_payload(Some(Rc::new(
                    openapp_style::Theme::light(),
                )));
                let bits = openapp_signals::Signal::new(0);
                let _binding = picker.geometry().unwrap().bind(
                    openapp_widget::GeometryBinding::detached_with_theme(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                        theme.read_only(),
                        bits.read_only(),
                    ),
                );
                openapp_signals::SignalRuntime::settle_derived();
                let first = picker.segment_regions();
                let baseline = picker.geometry_evaluations.get();
                for _ in 0..32 {
                    assert!(Rc::ptr_eq(&first, &picker.segment_regions()));
                    let _ = picker.owner_clip(&first);
                }
                value.set(Time::from_hms(11, 31, 21));
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(
                    picker.geometry_evaluations.get(),
                    baseline,
                    "changing displayed digits never remeasures equal-share bands"
                );
                style.set_if_changed(style.peek());
                bounds.set_if_changed(bounds.peek());
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(picker.geometry_evaluations.get(), baseline);
                // Click and wheel share the same committed clip and half-open local bands.
                let regions = picker.segment_regions();
                for (field, rect) in &regions.fields {
                    let center = Point::<Committed>::new(
                        100.0 + rect.origin.x + rect.size.width * 0.5,
                        200.0 + rect.origin.y + rect.size.height * 0.5,
                    );
                    assert_eq!(picker.segment_at(center), Some(*field));
                    let outside = Point::<Committed>::new(
                        100.0 + rect.origin.x + rect.size.width,
                        200.0 + rect.origin.y + rect.size.height,
                    );
                    assert_ne!(
                        picker.segment_at(outside),
                        Some(*field),
                        "both trailing edges are half open"
                    );
                }
                assert!(picker.segment_at(Point::new(99.0, 220.0)).is_none());
                assert!(picker.segment_at(Point::new(341.0, 220.0)).is_none());
                let old_hour = picker.segment_regions().segments.0;
                let mut scoped = style.peek().unwrap();
                scoped.spacing.sm *= 2.0;
                style.set(Some(scoped));
                openapp_signals::SignalRuntime::settle_derived();
                assert!(
                    picker.segment_regions().segments.0.origin.x > old_hour.origin.x,
                    "actual token padding follows the current cascade without prepare"
                );
                assert_eq!(picker.geometry_evaluations.get(), baseline + 1);
                let old_clip = picker.owner_clip(&first);
                bounds.set(Some(Rect::new(150.0, 260.0, 240.0, 48.0)));
                openapp_signals::SignalRuntime::settle_derived();
                let current = picker.segment_regions();
                let new_clip = picker.owner_clip(&current);
                assert_eq!(new_clip.band.origin.x - old_clip.band.origin.x, 50.0);
                assert_eq!(new_clip.band.origin.y - old_clip.band.origin.y, 60.0);
                assert_eq!(new_clip.corner_radius, old_clip.corner_radius);
                assert_eq!(picker.geometry_evaluations.get(), baseline + 2);
            })
        });
    }
}

#[cfg(test)]
mod unified_time_steps {
    use super::*;
    #[test]
    fn cyclic_ticks_preserve_siblings_and_legacy_nonfinite_delta_policy() {
        crate::test_worker::on_main(|| {
            for disabled in [false, true] {
                for field in [
                    TimeField::Hour,
                    TimeField::Minute,
                    TimeField::Second,
                    TimeField::DayPeriod,
                ] {
                    for delta in [
                        0.0,
                        -0.0,
                        1.0,
                        -1.0,
                        f32::INFINITY,
                        f32::NEG_INFINITY,
                        f32::NAN,
                    ] {
                        let seed = Time::from_hms(23, 59, 59);
                        let value = openapp_signals::Signal::new(seed);
                        let picker = time_picker(value.clone()).disabled(disabled);
                        let accepted = !disabled
                            && if matches!(field, TimeField::DayPeriod) {
                                delta != 0.0
                            } else {
                                matches!(
                                    delta.partial_cmp(&0.0),
                                    Some(std::cmp::Ordering::Less | std::cmp::Ordering::Greater)
                                )
                            };
                        assert_eq!(picker.tick_field(field, delta), accepted);
                        let actual = value.peek();
                        if !accepted {
                            assert_eq!(actual, seed);
                            continue;
                        }
                        match field {
                            TimeField::Hour => {
                                assert_eq!(actual.hour, if delta > 0.0 { 0 } else { 22 });
                                assert_eq!((actual.minute, actual.second), (59, 59));
                            }
                            TimeField::Minute => {
                                assert_eq!(actual.minute, if delta > 0.0 { 0 } else { 58 });
                                assert_eq!((actual.hour, actual.second), (23, 59));
                            }
                            TimeField::Second => {
                                assert_eq!(actual.second, if delta > 0.0 { 0 } else { 58 });
                                assert_eq!((actual.hour, actual.minute), (23, 59));
                            }
                            TimeField::DayPeriod => assert_eq!(actual, Time::from_hms(11, 59, 59)),
                        }
                    }
                }
            }
        });
    }
    #[test]
    fn hour_stepping_crosses_noon_and_midnight_in_stored_24_hour_time() {
        crate::test_worker::on_main(|| {
            for locale in ["en-US-u-hc-h12", "en-US-u-hc-h23"] {
                for (seed, next) in [(11, 12), (23, 0)] {
                    let value = openapp_signals::Signal::new(Time::from_hms(seed, 15, 20));
                    let picker =
                        time_picker(value.clone()).locale(crate::Locale::from_bcp47(locale));
                    assert!(picker.step_field(TimeField::Hour, true));
                    assert_eq!(value.peek(), Time::from_hms(next, 15, 20));
                }
            }
        });
    }
    #[test]
    fn absent_prepared_geometry_is_not_a_segment_hit() {
        crate::test_worker::on_main(|| {
            let picker = time_picker(openapp_signals::Signal::new(Time::from_hms(10, 20, 30)));
            assert!(picker.segment_at(Point::new(10.0, 10.0)).is_none());
        });
    }
}
