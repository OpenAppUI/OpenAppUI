//! [`CalendarView`] — a self-painting month grid for choosing a day.
//!
//! `CalendarView` is the foundational picker leaf: a self-painting 6×7 month
//! grid over a **caller-owned** [`Signal<CalendarDate>`], with pointer day-cell
//! selection. It owns the [`CalendarDate`] civil-date value (its own
//! proleptic-Gregorian arithmetic — i18n's helpers are private) + the
//! `calendar_view()` free-fn constructor + the selection/paint contract.
//!
//! The same file carries the header navigation, keyboard roving, the locale
//! header/weekday strings and the `AxRole::ListBox` a11y publish.
//!
//! # State model (state lives in signals)
//!
//! The selected day is held in a caller-owned [`Signal<CalendarDate>`] handle,
//! **not** a `CalendarDate`/`Cell<CalendarDate>` widget field — all three trait
//! methods take `&self` and the widget never mutates its own selection field.
//! The bound signal IS the single source of truth, mirroring
//! [`RadioGroup`](crate::RadioGroup):
//!
//! - **Selection read (paint).** Each day-cell paints its selection fill iff
//!   its derived `CalendarDate == selected.get()`. `paint()` reads the
//!   selection via the subscribing [`Signal::get`] so an external write to
//!   `selected` re-paints the grid with the new selection next frame.
//! - **Selection write (interaction).** On a primary-button release inside a
//!   day cell, `handle()` writes `selected.set(date)` — the single source of
//!   truth. The signal write is what schedules the redraw.
//!
//! # SELF-MANAGING (REACTIVE-SWAP P0 — BINDING)
//!
//! `CalendarView` reads its `selected` / `visible_month` signals in its OWN
//! `paint`/`layout` (the radio.rs idiom) and is **never** a `dynamic()`/`show`
//! reactive node — the prod subtree-swap queue is dead on the real mount path,
//! so a reactive-node calendar would freeze on its initial arm.

use std::cell::Cell;
use std::rc::Rc;

use crate::Locale;
use openapp_geo::space::{Point, Rect};
use openapp_geo::{Alignment, Size};
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{Key, MouseButton};
use openapp_signals::{Event, Signal};
use openapp_style::{cascade_with_accessibility, AccessibilityPreferences};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, UiEvent, Widget};

// Heat 2 / U6-1: the date a `CalendarView` binds is the ONE civil family's
// `CalendarDate` (`openapp_civil`, also re-exported by openapp-i18n
// `format::date`), with its one day arithmetic (`add_days`, `weekday`,
// `days_in_month`) and `CalendarDate::today()`.
pub use openapp_civil::CalendarDate;

/// The first day of the month after `date`'s (December → January of the next
/// year). Total — the year step saturates at the `i32` extremes (CAL-1).
fn month_after(date: CalendarDate) -> CalendarDate {
    if date.month >= 12 {
        CalendarDate {
            year: saturating_year_step(date.year, 1),
            month: 1,
            day: 1,
        }
    } else {
        CalendarDate {
            year: date.year,
            month: date.month + 1,
            day: 1,
        }
    }
}

/// The first day of the month before `date`'s (January → December of the
/// previous year). Total — the year step saturates at the `i32` extremes
/// (CAL-1).
fn month_before(date: CalendarDate) -> CalendarDate {
    if date.month <= 1 {
        CalendarDate {
            year: saturating_year_step(date.year, -1),
            month: 12,
            day: 1,
        }
    } else {
        CalendarDate {
            year: date.year,
            month: date.month - 1,
            day: 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CalendarGeometry {
    page: CalendarDate,
    grid: Rect<openapp_geo::space::Local>,
    prev: Rect<openapp_geo::space::Local>,
    next: Rect<openapp_geo::space::Local>,
    cells: Vec<(CalendarDate, Rect<openapp_geo::space::Local>)>,
    rtl: bool,
}

/// A self-painting month-grid day-selection control
/// over a caller-owned [`Signal<CalendarDate>`].
///
/// The selection is signal-backed (caller-owned [`Signal<CalendarDate>`],
/// bound via [`Self::new`] / [`calendar_view`]); the
/// widget holds the signal handle, not a `CalendarDate` field, and all trait
/// methods take `&self`. `paint()` lays out a 6×7 grid by direct rect math
/// (the RadioGroup idiom — a selection leaf paints its own cells; NOT the
/// `Grid` container) and marks the cell whose date `== selected.get()`;
/// `handle()`'s MouseUp arm hit-tests the cached day-cell rects and writes
/// `selected.set(date)`.
///
/// Construct via [`calendar_view`] (free-fn shorthand) or
/// [`CalendarView::new`].
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct CalendarView {
    length_context: crate::typography::LengthContext,
    panel_style: Rc<openapp_widget::SurfaceChrome>,
    /// The TODAY mark part ([`Self::today_style`]).
    today_style: openapp_widget::SurfaceStyle,
    selected_day_style: openapp_widget::InkSurfaceStyle,
    sizing: openapp_widget::LayoutStyle,
    /// The selected day. State lives in a caller-owned
    /// `Signal<CalendarDate>`, NOT a widget field. This is the single source
    /// of truth — `paint()` reads it (which cell is marked) and `select()`
    /// writes the clicked day back to it. Mirrors [`RadioGroup`]'s `selected`.
    selected: openapp_signals::SignalBinding<CalendarDate>,

    /// Widget-LOCAL month the grid currently shows. Seeded from
    /// `selected`'s year/month (`.peek()` at construction) and reads it in
    /// `paint`; the header prev/next nav writes it.
    visible_month: Signal<CalendarDate>,
    /// Turns `visible_month` to the selected day's month when that day changes.
    _follow: openapp_signals::EffectHandle,

    geometry_bounds: openapp_widget::GeometryBounds,
    month_geometry: Rc<openapp_widget::PreparedGeometry<Rc<CalendarGeometry>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// **One-shot: a day was activated** (pointer click / keyboard select) —
    /// fired with the day on EVERY user-initiated selection, including a
    /// re-activation of the already-selected day (which the `selected` Signal
    /// cannot express — its value does not change). The selection itself is
    /// STATE: read the bound `selected` Signal. Minted lazily by
    /// [`Self::day_activated`].
    day_activated: crate::lazy_event::LazyEvent<CalendarDate>,
    day_confirmed: crate::lazy_event::LazyEvent<CalendarDate>,
    keyboard_confirmation: bool,

    /// The explicit locale of [`Self::locale`], or `None` to
    /// follow the format locale live.
    locale: Option<crate::Locale>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// The calendar's style declaration. Its panel, today mark and selected
    /// day are kind-typed parts (`panel_style`, `today_style`,
    /// `selected_day_style`), so it supports no box target or state slot; its
    /// inherited declarations reach the day and header text through the
    /// cascade, and the runtime reads its cursor and composition properties.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
}

impl CalendarView {
    fn paint_to_committed_rect_with_offset(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
        dx: f32,
        dy: f32,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        if self.month_geometry.is_reactive() {
            self.geometry_bounds
                .to_committed_rect_with_offset(rect, dx, dy)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_committed_rect_with_offset(rect, dx, dy)
        }
    }

    // The origin is still owner-local here. Both mounted and explicit
    // fragment transports lower into the same closed paragraph draw route.
    fn paint_text_local(
        &self,
        ctx: &mut PaintCtx<'_>,
        paragraph: &openapp_text::LaidOutParagraph,
        cell: Rect<openapp_geo::space::Local>,
        text_box: TextBox,
    ) {
        let origin = paragraph.origin_in(cell, text_box, Alignment::Center);
        let recorded = paragraph.recorded();
        if self.month_geometry.is_reactive() {
            ctx.with_local(&self.geometry_bounds, |paint| {
                paint.draw_paragraph(&recorded, origin)
            });
        } else {
            ctx.with_detached_local(|paint| paint.draw_paragraph(&recorded, origin));
        }
    }

    /// Override the calendar panel background, border, radius and shadow.
    /// Unset fields retain their defaults; supplied fields can be reactive.
    pub fn panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.panel_style = Rc::new(openapp_widget::SurfaceChrome::new(style));
        self
    }

    /// Style the TODAY mark — the faint fill on today's cell, under the
    /// selection mark — through the shared surface kind. Stock
    /// look: `defaults::calendar_today_fill()` (the `primary` role at
    /// `stock_literals::CALENDAR_TODAY_FILL_ALPHA`), the cell's `radius.lg`, no
    /// border, no shadow. Unset fields keep the stock values; every field is
    /// reactive. A [`FillStyle`](openapp_widget::FillStyle): the mark is its
    /// day cell, so the kind has no padding.
    pub fn today_style(mut self, style: openapp_widget::FillStyle) -> Self {
        self.today_style = style.into();
        self
    }

    /// Override the selected day's box and number through the shared ink-surface
    /// part. Unset fields keep the stock accent fill, paired ink and day type.
    /// Padding insets the number inside its existing cell; it never moves cells.
    pub fn selected_day_style(mut self, style: openapp_widget::InkSurfaceStyle) -> Self {
        self.selected_day_style = style;
        self
    }

    fn panel_insets(&self) -> openapp_geo::BoxInsets {
        self.panel_style.box_insets(
            openapp_geo::Insets::ZERO,
            openapp_style::Border::NONE,
            &self.length_context.cascade().spacing,
        )
    }

    fn calendar_geometry(
        bounds: Rect<openapp_geo::space::Local>,
        page: CalendarDate,
        insets: openapp_geo::BoxInsets,
        rtl: bool,
        locale: &Locale,
    ) -> CalendarGeometry {
        let grid = insets.content_rect(bounds);
        let rows = HEADER_ROWS as usize + GRID_ROWS;
        let prev = grid
            .grid_cell(GRID_COLS, rows, visual_column(0, rtl), 0)
            .unwrap_or_default();
        let next = grid
            .grid_cell(GRID_COLS, rows, visual_column(GRID_COLS - 1, rtl), 0)
            .unwrap_or_default();
        let first = CalendarDate {
            year: page.year,
            month: page.month,
            day: 1,
        };
        // The week starts on the format locale's first weekday (card `w5-116`).
        let leading = column_of(
            first.weekday().index_from_sunday(),
            openapp_i18n::format::date::first_weekday(locale),
        );
        let cells = (1..=first.days_in_month())
            .map(|day| {
                let slot = leading + day as usize - 1;
                (
                    CalendarDate {
                        year: page.year,
                        month: page.month,
                        day,
                    },
                    grid.grid_cell(
                        GRID_COLS,
                        rows,
                        visual_column(slot % GRID_COLS, rtl),
                        HEADER_ROWS as usize + slot / GRID_COLS,
                    )
                    .unwrap_or_default(),
                )
            })
            .collect();
        CalendarGeometry {
            page,
            grid,
            prev,
            next,
            cells,
            rtl,
        }
    }

    /// Construct a `CalendarView` bound to the caller-owned `selected` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (which
    /// cell is marked) and `handle()` writes the clicked day back to it. The
    /// widget-local `visible_month` starts at the selected day's month and
    /// turns to it again whenever that day changes, the app's writes included.
    pub fn new(selected: impl Into<openapp_signals::SignalBinding<CalendarDate>>) -> Self {
        let selected = selected.into();
        let month_of = |day: CalendarDate| CalendarDate { day: 1, ..day };
        let shown = Cell::new(selected.peek());
        let visible_month = Signal::new(month_of(shown.get()));
        let follow = {
            let (day, page) = (selected.read_only(), visible_month.clone());
            openapp_signals::guarded_root_effect(move || {
                let day = day.get();
                if shown.replace(day) != day {
                    page.set_if_changed(month_of(day));
                }
            })
        };
        Self {
            length_context: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            panel_style: Rc::new(openapp_widget::SurfaceChrome::default()),
            today_style: openapp_widget::SurfaceStyle::new(),
            selected_day_style: openapp_widget::InkSurfaceStyle::new(),
            selected,
            visible_month,
            _follow: follow,
            month_geometry: Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            geometry_bounds: Default::default(),
            day_activated: crate::lazy_event::LazyEvent::new(),
            day_confirmed: crate::lazy_event::LazyEvent::new(),
            keyboard_confirmation: false,
            locale: None,
            ax: openapp_widget::AxDecl::default(),
            slots: openapp_style::StyleSlots::default(),
        }
    }

    /// Observe the selection read-only: the app holds
    /// the writable signal it passed in, and a user commit writes THAT signal;
    /// this is a view of it, never a second writer.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<CalendarDate> {
        self.selected.read_only()
    }

    /// Pin an EXPLICIT, STATIC locale for this widget's formats
    /// (NumberField's rule): the explicit locale wins over the format
    /// locale and does NOT track it — a live locale or region change will not
    /// move the widget. A widget left WITHOUT this call follows the app-wide
    /// FORMAT locale live (en-US when no `LocaleService` is installed). Its
    /// Unicode extensions are kept (`-u-fw-mon` pins a Monday week start).
    pub fn locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// The locale this calendar formats in: the explicit one, else the format
    /// locale (subscribing — a paint that reads it repaints on a change).
    fn active_locale(&self) -> openapp_i18n::Locale {
        crate::format_locale::resolve(
            self.locale.as_ref(),
            Default::default,
            crate::format_locale::ReadMode::Tracked,
        )
    }

    /// Format `date` through openapp_i18n in this calendar's locale (total —
    /// a year beyond the calendar's range prints through
    /// `format_civil_date` too; the widget owns no date format of its own).
    fn format_date(
        &self,
        date: CalendarDate,
        style: openapp_i18n::format::date::DateStyle,
    ) -> String {
        openapp_i18n::format::value(
            &openapp_i18n::format::Value::date(date, style),
            &self.active_locale(),
        )
    }

    /// **One-shot event: a day was activated by the user** (pointer click or
    /// keyboard select), fired with that day — on EVERY activation, a
    /// re-activation of the already-selected day included. The chosen day
    /// itself is state (the bound `selected` Signal — observe it with an
    /// `effect`). This legacy event includes arrow navigation. Popup hosts
    /// use `day_confirmed` when only explicit selection should dismiss them.
    /// An `Event<T>`: subscribe and keep the
    /// [`openapp_signals::EventSubscription`] alive.
    pub fn day_activated(&self) -> Event<CalendarDate> {
        self.day_activated.get()
    }

    /// Explicit pointer, accessibility or enabled keyboard confirmation.
    /// Arrow navigation continues to update the bound date and `day_activated`
    /// but does not confirm. Reconfirming the same date emits this event.
    pub fn day_confirmed(&self) -> Event<CalendarDate> {
        self.day_confirmed.get()
    }

    /// Opt into Enter/Space confirmation of the selected date. Standalone
    /// calendars keep their existing arrow-only keyboard contract by default;
    /// DatePicker enables confirmation for its hosted calendar.
    pub fn keyboard_confirmation(mut self, enabled: bool) -> Self {
        self.keyboard_confirmation = enabled;
        self
    }

    /// Internal: perform one user selection of `date` — write it to the bound
    /// signal and fire [`Self::day_activated`]. Shared by the pointer
    /// (`MouseUp`) arm and the keyboard arm.
    ///
    /// **Load-bearing.** Reverting the `self.selected.set(date)` write
    /// below drives the selection round-trip behavioral test RED — the signal
    /// write is the real mechanism the test asserts.
    fn select(&self, date: CalendarDate, confirmed: bool) {
        // Re-selecting the current day is a no-op WRITE (the RadioGroup §6 /
        // Dropdown §12 `peek() == value` gate): the bound Signal is the change
        // channel and must not wake its observers for a value that did not
        // change. The activation ONE-SHOT still fires — a hosting popup
        // dismisses on a re-click (`DatePicker`).
        if self.selected.peek() != date {
            self.selected.set_if_changed(date);
        }
        self.day_activated.fire(date);
        if confirmed {
            self.day_confirmed.fire(date);
        }
    }

    /// Internal: advance the visible month one step forward through the
    /// production nav path — `visible_month.set(next_month)`. Shared by the
    /// header next-arrow pointer arm and [`Self::next_month_for_test`].
    ///
    /// **Load-bearing.** Reverting the `self.visible_month.set(..)` write
    /// drives `next_month_advances_visible_grid` RED — the visible-month signal
    /// write is the mechanism the re-laid grid observes.
    fn next_month(&self) {
        let next = month_after(self.visible_month.peek());
        self.visible_month.set(next);
    }

    /// Internal: step the visible month one step backward through the
    /// production nav path — `visible_month.set(prev_month)`. Shared by the
    /// header prev-arrow pointer arm and [`Self::prev_month_for_test`].
    fn prev_month(&self) {
        let prev = month_before(self.visible_month.peek());
        self.visible_month.set(prev);
    }

    /// Internal: keyboard roving move by `delta` DAYS, crossing month/year
    /// boundaries via `CalendarDate::add_days`. ArrowRight `+1`, ArrowLeft
    /// `-1`, ArrowDown `+7`, ArrowUp `-7`. Writes the moved day back through the
    /// SAME [`Self::select`] path the pointer arm uses (signal write)
    /// and re-pages `visible_month` to follow the moved day.
    ///
    /// **Write-coherence with header browsing (CAL-2).** The roving anchor is
    /// the day *shown on the grid*, not blindly `selected.peek()`. When the
    /// user has browsed the header (`visible_month`'s month differs from the
    /// selection's month — e.g. clicked next-arrow to April→July while the
    /// selection stays April 15), the move anchors INTO the displayed month
    /// (same day-of-month, projected onto `visible_month`) so the arrow moves
    /// within the browsed page and re-pages to follow it — it does NOT yank the
    /// grid back to the selection's original month, silently discarding the
    /// browse. When the page already shows the selection's month (the coherent
    /// common case), the anchor IS the selection, so plain day-stepping is
    /// unchanged.
    ///
    /// **Load-bearing.** Reverting the `self.select(adjacent)` write here
    /// drives `arrow_keys_move_selected_date` RED — the day stays put.
    fn move_selection(&self, delta: i64) {
        let cur = self.selected.peek();
        let page = self.visible_month.peek();
        // Anchor the move to the day the grid is actually showing. If the header
        // has been browsed away from the selection's month, project the
        // selection's day-of-month onto the displayed month (clamped to that
        // month's length) so the arrow rove stays within / pages from the
        // browsed month rather than snapping back to the selection.
        let anchor = if cur.year == page.year && cur.month == page.month {
            cur
        } else {
            let dim = page.days_in_month();
            CalendarDate {
                year: page.year,
                month: page.month,
                day: cur.day.min(dim).max(1),
            }
        };
        let adjacent = anchor.add_days(delta);
        // Keep the moved selection visible: re-page the grid to the moved
        // date's month when it leaves the currently-shown month.
        if adjacent.year != page.year || adjacent.month != page.month {
            self.visible_month.set(CalendarDate {
                year: adjacent.year,
                month: adjacent.month,
                day: 1,
            });
        }
        self.select(adjacent, false);
    }

    /// Test-only: synthesize a selection of `date` through the SAME production
    /// `select` path the pointer arm uses (writes the signal).
    /// Lets the round-trip test drive a selection without
    /// standing up the full event-dispatch pipeline (mirrors
    /// `RadioGroup::select_for_test`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn select_for_test(&self, date: CalendarDate) {
        self.select(date, true);
    }

    /// Test-only: advance the visible month one step forward through the SAME
    /// production `next_month` path the header next-arrow pointer arm uses
    /// (writes `visible_month`). Lets the nav behavioral test drive month
    /// navigation without standing up the full event-dispatch pipeline (mirrors
    /// `RadioGroup::arrow_move_for_test` — drive the production write, not a side
    /// door).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn next_month_for_test(&self) {
        self.next_month();
    }

    /// Test-only: step the visible month one step backward through the SAME
    /// production `prev_month` path the header prev-arrow pointer arm uses.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn prev_month_for_test(&self) {
        self.prev_month();
    }

    /// Test-only: drive a keyboard roving move through the production
    /// `move_selection` path. `delta` is in DAYS (ArrowRight `+1`, ArrowLeft
    /// `-1`, ArrowDown `+7`, ArrowUp `-7`). Lets the keyboard behavioral test
    /// assert day-based cross-month roving without the dispatch pipeline
    /// (mirrors `RadioGroup::arrow_move_for_test`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arrow_move_for_test(&self, delta: i64) {
        self.move_selection(delta);
    }

    /// Test-only: the current derived cell rect for `date`, or `None` if that day is not on the currently-shown month grid.
    /// Mirrors `RadioGroup::option_rects_for_test` (keyed by date here).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn day_cell_rect_for_test(
        &self,
        date: CalendarDate,
    ) -> Option<Rect<openapp_geo::space::Local>> {
        self.month_geometry
            .get()?
            .cells
            .iter()
            .find(|(d, _)| *d == date)
            .map(|(_, r)| *r)
    }
}

/// House free fn — equivalent to [`CalendarView::new`]. The documented
/// constructor surface, shipped per the house free-fn convention alongside
/// `CalendarView::new` (every shipped `openapp-widgets` widget ships a
/// lowercase free fn next to `Type::new` — `radio_group()`, `slider`,
/// `container()`).
pub fn calendar_view(
    selected: impl Into<openapp_signals::SignalBinding<CalendarDate>>,
) -> CalendarView {
    CalendarView::new(selected)
}

// Text stays local until the shared paragraph decision; template artwork
// keeps its icon placement recipe (not a paragraph-origin rule).
fn place_icon_on_grid(
    ctx: &PaintCtx<'_>,
    local_origin: Point<openapp_geo::space::Local>,
    outer: Rect<openapp_geo::space::Committed>,
) -> Point<openapp_geo::space::Committed> {
    Point::new(
        outer.origin.x + ctx.snap_edge(local_origin.x),
        outer.origin.y + ctx.snap_edge(local_origin.y),
    )
}

/// The grid column of weekday `weekday` (`0 = Sunday .. 6 = Saturday`, as
/// [`CalendarDate::weekday`]) when the week starts on `first`
/// (the locale's first weekday, from the region-keyed week data).
fn column_of(weekday: u8, first: openapp_i18n::format::date::Weekday) -> usize {
    ((weekday as usize + 7) - first.index_from_sunday() as usize) % 7
}

/// Step a civil year by `delta` (`+1` / `-1`) without overflowing `i32` at the
/// year extremes (CAL-1). The step is done in `i64` (so `i32::MAX + 1` /
/// `i32::MIN - 1` cannot overflow the `i32` arithmetic) and saturated back into
/// the `i32` year domain, so a year at the literal `i32` extreme degrades
/// gracefully (it stays pinned at the extreme) instead of panicking the debug
/// build or wrapping the release build into a corrupt grid. The civil
/// serial-day helpers themselves run in `i64`, so a saturated extreme year is
/// still a well-defined civil date.
fn saturating_year_step(year: i32, delta: i64) -> i32 {
    let stepped = year as i64 + delta;
    stepped.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

// ── Grid geometry (pure constants — no inlined color). ──
// Rows reserved at the top of the surface for the header (month/year nav) +
// the weekday-name row. p63-01 reserves the space; p63-02 fills the strings.
const HEADER_ROWS: f32 = 2.0;
// The month grid is always 6 weeks × 7 days.
const GRID_ROWS: usize = 6;
const GRID_COLS: usize = 7;
/// The VISUAL column (0 = leftmost) of logical column `col` (0 = the week's
/// first day; the previous-month arrow's end of the header). Under RTL the
/// column axis runs right to left: the week starts at the right edge and the
/// previous-month arrow — "back" — sits at the right. The ONE mapping the
/// header, the weekday row, the day cells and the arrow keys share.
fn visual_column(col: usize, rtl: bool) -> usize {
    (if rtl {
        openapp_geo::LayoutDirection::Rtl
    } else {
        openapp_geo::LayoutDirection::Ltr
    })
    .index(col, GRID_COLS)
}

/// The month-navigation glyphs: the one place to swap them.
const PREV_MONTH_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronLeft;
/// See [`PREV_MONTH_GLYPH`].
const NEXT_MONTH_GLYPH: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronRight;
// Inset of the selection fill inside its cell (logical px), so the selection
// mark is a distinct cell-sized fill, not the full cell edge-to-edge.
const SELECTION_INSET: f32 = 2.0;
// The comfortable NATURAL month extent — a square grid + the header/weekday
// rows. At this width a day column is `280 / 7 = 40px`.
const NATURAL_W: f32 = 280.0;
const NATURAL_H: f32 = 280.0;
// The READABLE floor for one day column (logical px). `paint` divides the
// surface by `GRID_COLS`, so a column narrower than this makes the two-digit
// day numbers collide and shrinks the header nav arrows (which occupy the
// first/last header columns) below a hittable size. Chosen against the
// natural `40px` column: `32px` still seats a two-digit day + the selection
// inset with air to spare, and keeps the whole month at a `224px` minimum —
// narrow enough to live in a real sidebar/popup, wide enough to READ.
const MIN_COL_W: f32 = 32.0;
// The month grid's HONEST minimum width: seven readable columns.
const MIN_MONTH_W: f32 = GRID_COLS as f32 * MIN_COL_W;
/// **The ONE month-width formula** (`Renderable::layout` and
/// `Widget::measure_context` both resolve through it — no two competing size
/// formulas).
///
/// `resolved` is the width the caller's constraints already picked. Above the
/// honest floor the calendar FOLLOWS it, so `paint`'s `bounds.width /
/// GRID_COLS` shrinks the columns gracefully to fit a narrow ancestor. Below
/// the floor the calendar reports [`MIN_MONTH_W`] instead — an HONEST overflow
/// the surface can see (and clip / scroll deliberately), rather than silently
/// crushing seven columns and the two nav arrows into an unreadable, unhittable
/// strip.
///
/// Total: `resolved` arrives from `BoxConstraints::constrain` (already
/// sanitized non-negative + non-NaN) or from a taffy measure ask; `f32::max`
/// additionally returns the floor for a `NaN` input, so the result is always a
/// finite readable width.
fn month_width(resolved: f32) -> f32 {
    resolved.max(crate::typography::for_text_size(MIN_MONTH_W))
}

/// The connected-tree measure: the size this calendar reports for a proposed
/// width budget. `None` is taffy's `MaxContent` ask (no budget ⇒ the natural
/// extent); `Some(0.0)` is its `MinContent` ask (⇒ the honest floor).
/// Width-DEPENDENT, and the SAME [`month_width`] formula `layout` resolves.
fn calendar_measure(proposed_width: Option<f32>) -> Size {
    // Mirror `BoxConstraints::loose(budget).constrain(natural)`.
    let resolved = match proposed_width {
        Some(w) if w.is_finite() => crate::typography::for_text_size(NATURAL_W).min(w.max(0.0)),
        _ => crate::typography::for_text_size(NATURAL_W),
    };
    Size {
        width: month_width(resolved),
        height: crate::typography::for_text_size(NATURAL_H),
    }
}

impl Renderable for CalendarView {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        // An INLINE calendar is decoration: its panel paints only when styled.
        // The DatePicker's popup is never this panel — it wraps the (unstyled)
        // calendar in `PopupPanel`, which always paints (w3-38).
        if self.panel_style.is_explicit() {
            self.panel_style
                .paint(ctx, bounds, openapp_style::Style::default());
        }

        let outer = bounds;
        let clip = self.panel_style.content_clip(
            outer,
            0.0,
            openapp_style::Border::NONE,
            &ctx.theme.radius,
        );
        ctx.painter.save();
        ctx.painter.clip_rrect(clip.band, clip.corner_radius);
        let geometry = self
            .month_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        let bounds = self.paint_to_committed_rect_with_offset(ctx, geometry.grid, 0.0, 0.0);
        let (prepared_prev, prepared_next, prepared_cells) =
            (geometry.prev, geometry.next, &geometry.cells);
        // §3.2 read-tracking — read the shown month + the selection via the
        // subscribing `get()` so the widget auto-subscribes: an external write
        // to either signal re-paints this widget next frame. THIS is the
        // load-bearing controlled-binding read.
        let page = geometry.page;
        let selected_val = self.selected.get();

        // Cascaded theme colors (ARCH §8.4.1) — NEVER inlined literals.
        let prefs = AccessibilityPreferences::signal().get();
        let base = openapp_style::Style::default();
        let computed = cascade_with_accessibility(&ctx.theme, &base, prefs);
        let font_size = computed.font_size;
        // The day-number ink reads the cascaded foreground color.
        let ink = computed.ink(ctx.app_theme());
        // The selected day is the `primary` role — a solid accent mark with its
        // number in the paired `on_primary` ink (legible by the role contract)
        // — and today the DECLARED faint `primary` fill of the today part.
        // ROLES, never the inherited text ink: a declaring site's `.color(..)`
        // recolors the numbers, not the marks.
        let (selection_fill, selected_ink, today_fill) = {
            let theme = ctx.app_theme();
            (
                self.selected_day_style
                    .resolve_background(openapp_style::defaults::calendar_selected_fill(), theme),
                self.selected_day_style
                    .resolve_color(openapp_style::defaults::calendar_selected_ink(), theme),
                self.today_style
                    .resolve_background(openapp_style::defaults::calendar_today_fill(), theme),
            )
        };

        // ── Grid geometry by direct rect math (the RadioGroup idiom). ──
        let total_rows = HEADER_ROWS + GRID_ROWS as f32;
        let cell_w = bounds.size.width / GRID_COLS as f32;
        let cell_h = bounds.size.height / total_rows;
        // Header (month/year nav) occupies row 0; the weekday-name row occupies
        // row 1; the day grid begins below both reserved rows. The rows are laid
        // out in the content rect in the widget's LOCAL space: every text origin
        // is computed there before the shared paragraph-origin decision.
        let local = self.panel_insets().content_rect(Rect {
            origin: Point::ZERO,
            size: outer.size,
        });

        // ── Header row: prev arrow, the locale month/year label, next arrow. ──
        // p63-02: the prev/next hit-rects are cached for `handle()`'s nav arm,
        // and the month/year label is a LOCALE-aware string from the existing
        // public `openapp_i18n::format::date::format`. The arrows occupy the
        // first and last columns of the header row; the label spans the middle.
        let rtl = geometry.rtl;
        // Draw the prev/next arrow glyphs (decorative, theme ink) — template
        // icons on the icon ink ladder (card glyph-icons), centred in their
        // hit rects, mirrored under RTL so "back" points toward its edge.
        // Their artwork centres retain the icon placement recipe.
        for (glyph, r) in [
            (PREV_MONTH_GLYPH, prepared_prev),
            (NEXT_MONTH_GLYPH, prepared_next),
        ] {
            let centre = place_icon_on_grid(
                ctx,
                Point::new(
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                ),
                outer,
            );
            crate::glyph_icon::draw_glyph_icon(
                ctx.painter,
                ctx.scale_factor,
                glyph,
                centre,
                crate::glyph_icon::glyph_side(font_size),
                ink,
                rtl,
            );
        }

        // The month/year label, centered across the header row's middle span.
        // The page's title is year + month (card `w5-116`), not a full date.
        let locale = self.active_locale();
        let header_label =
            openapp_i18n::format::value(&openapp_i18n::format::Value::year_month(page), &locale);
        let label_para =
            crate::typography::paragraph(&ctx.theme, ctx.direction, &header_label, font_size, ink);
        let header_band = Rect {
            origin: local.origin,
            size: Size {
                width: local.size.width,
                height: cell_h,
            },
        };
        self.paint_text_local(ctx, &label_para, header_band, TextBox::CapBand);

        // ── Weekday-name row (row 1) — locale display strings, decorative. ──
        // Column 0 is the format locale's first weekday (card `w5-116`), drawn
        // at its `visual_column` — the right edge under RTL; the names are the
        // locale's (`weekday_names`, Sunday first). These are NOT day cells —
        // they never register in `day_cells`, so `day_cell_rect_for_test` never
        // returns one.
        let names = openapp_i18n::format::date::weekday_names(&locale);
        let first = openapp_i18n::format::date::first_weekday(&locale).index_from_sunday() as usize;
        for col in 0..GRID_COLS {
            let name = &names[(first + col) % 7];
            let para =
                crate::typography::paragraph(&ctx.theme, ctx.direction, name, font_size, ink);
            let weekday_cell = Rect {
                origin: Point::new(
                    local.origin.x + visual_column(col, rtl) as f32 * cell_w,
                    local.origin.y + cell_h,
                ),
                size: Size {
                    width: cell_w,
                    height: cell_h,
                },
            };
            self.paint_text_local(ctx, &para, weekday_cell, TextBox::CapBand);
        }

        // Today — derived once per paint; the today-highlight is painted on the
        // matching cell when today is in the visible month (a DISTINCT paint
        // pass from the selection fill so the op-stream can tell them apart).
        let today = CalendarDate::today();

        for &(date, local_cell) in prepared_cells.iter() {
            let cell = self.paint_to_committed_rect_with_offset(ctx, local_cell, 0.0, 0.0);
            let day = date.day;
            // Today-highlight — a faint distinct fill on today's cell (drawn
            // BEFORE the selection fill so the selection mark sits on top).
            // Decorative; a separate paint pass + alpha from the selection.
            if date == today {
                let radius = ctx.app_theme().radius.lg;
                self.today_style.paint_box_with_border(
                    ctx,
                    cell,
                    &today_fill,
                    radius,
                    openapp_style::Border::NONE,
                );
            }

            // Selection fill — a distinct cell-sized fill at the selected day's
            // cell. Inset so it is the day-cell mark, not an edge-to-edge band.
            if date == selected_val {
                let mark = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        cell.origin.x + SELECTION_INSET,
                        cell.origin.y + SELECTION_INSET,
                    ),
                    size: Size {
                        width: (cell.size.width - 2.0 * SELECTION_INSET).max(0.0),
                        height: (cell.size.height - 2.0 * SELECTION_INSET).max(0.0),
                    },
                };
                let radius = ctx.app_theme().radius.lg;
                self.selected_day_style
                    .surface
                    .paint_box(ctx, mark, &selection_fill, radius);
            }

            // Day-number paragraph, centered-ish in the cell — on the selection
            // mark in its paired ink.
            // The day's figure through the one number formatter (card
            // `w5-116`: the locale's digits; ja's day FIELD "4日" is not a cell).
            let label = openapp_i18n::format::value(
                &openapp_i18n::format::Value::integer(day as i128, false),
                &locale,
            );
            let day_ink = if date == selected_val {
                selected_ink
            } else {
                ink
            };
            let (day_size, label_cell) = if date == selected_val {
                let part = &self.selected_day_style;
                let padding = part.resolve_padding(openapp_geo::Insets::ZERO, &ctx.theme.spacing);
                let cell = Rect::new(
                    local_cell.origin.x + padding.left,
                    local_cell.origin.y + padding.top,
                    (local_cell.size.width - padding.left - padding.right).max(0.0),
                    (local_cell.size.height - padding.top - padding.bottom).max(0.0),
                );
                (
                    crate::typography::part_font_size(
                        &ctx.theme,
                        ctx.theme.type_scale.body,
                        |step| part.resolve_font_size(step, &ctx.theme.type_scale),
                    ),
                    cell,
                )
            } else {
                (font_size, local_cell)
            };
            let paragraph =
                crate::typography::paragraph(&ctx.theme, ctx.direction, &label, day_size, day_ink);
            // A day number is a lone figure in a cell — a graphic, like a
            // badge count: its INK takes the centre.
            self.paint_text_local(ctx, &paragraph, label_cell, TextBox::Ink);
        }
        ctx.painter.restore();

        // focus-outline (T2) — the stock keyboard focus ring marks the thing
        // the arrow keys move: the day-cursor cell (the selected day — the
        // roving arrows write the selection). The prepared cells are already
        // RTL-mirrored, so the ring tracks the cursor in either direction. Drawn
        // just INSIDE the cell (neighbouring cells are contiguous); when the
        // cursor day is not on the shown page (header browsing) the ring falls
        // back to the inside of the whole calendar so focus stays visible.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(psr, ctx.app_theme());
        match prepared_cells
            .iter()
            .find(|(date, _)| *date == selected_val)
        {
            Some(&(_, local_cell)) => {
                let cell = self.paint_to_committed_rect_with_offset(ctx, local_cell, 0.0, 0.0);
                let radius = ctx.app_theme().radius.lg;
                openapp_widget::paint_outline_ring(ctx, cell, radius, ring.inside());
            }
            None => openapp_widget::paint_outline_ring(ctx, outer, 0.0, ring.inside()),
        }
    }
}

impl openapp_widget::Sizable for CalendarView {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for CalendarView {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl CalendarView {
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        if let openapp_a11y::AxItemAction::Click = action {
            let date = {
                let Some(geometry) = self.month_geometry.get() else {
                    return;
                };
                let cells = &geometry.cells;
                cells
                    .iter()
                    .find(|(date, _)| openapp_widget::ax_key(date) == key)
                    .map(|(date, _)| *date)
            };
            if let Some(date) = date {
                self.select(date, true);
            }
        }
        // ScrollIntoView + any future `#[non_exhaustive]` variant: no-op (a day
        // cell published as an item is already on the visible grid).
    }
}

/// The calendar's boxes are kind-typed parts, so every box target and state
/// slot is refused at the builder; its inherited declarations cascade onto its
/// text and the runtime reads its cursor and composition declarations.
impl openapp_style::Styleable for CalendarView {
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

impl Widget for CalendarView {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click))
    }

    /// The band's floor, `MIN_MONTH_W`, is the node's minimum: a
    /// declared `.width(..)` below it gets the floor (a `.min_width(..)` wins).
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        // w3-34b — the height twin: the grid's height is the minimum height.
        crate::flex_helper::floor_min_height(
            crate::flex_helper::floor_min_width(
                self.layout_style().resolve_spacing(&cascade.spacing),
                crate::typography::for_text_size(MIN_MONTH_W),
            ),
            crate::typography::for_text_size(NATURAL_H),
        )
    }

    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.panel_style.overflow(openapp_paint::Shadow::NONE)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.panel_style.ink_overflow()
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if ctx.detached_frame().is_some() && !self.month_geometry.is_reactive() {
            let local = ctx
                .detached_frame()
                .expect("transient calendar preparation requires a detached frame")
                .local();
            let insets = self.panel_style.box_insets(
                openapp_geo::Insets::ZERO,
                openapp_style::Border::NONE,
                &ctx.theme.spacing,
            );
            self.month_geometry
                .set_detached(Rc::new(Self::calendar_geometry(
                    local,
                    self.visible_month.get(),
                    insets,
                    ctx.direction.is_rtl(),
                    &self.active_locale(),
                )));
        }
        self.length_context.capture(ctx.theme);
        self.panel_style.prepare_box(
            ctx,
            bounds,
            self.panel_insets(),
            openapp_paint::Shadow::NONE,
        );
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let panel = self.panel_style.clone();
        let month = self.visible_month.clone();
        let locale = self.locale.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.month_geometry, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let style = inputs.style()?;
                            let rtl = inputs.direction()?.is_rtl();
                            let insets = panel.box_insets(
                                openapp_geo::Insets::ZERO,
                                openapp_style::Border::NONE,
                                &style.spacing,
                            );
                            let locale = crate::format_locale::resolve(
                                locale.as_ref(),
                                Default::default,
                                crate::format_locale::ReadMode::Tracked,
                            );
                            Some(Rc::new(Self::calendar_geometry(
                                Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height),
                                month.get(),
                                insets,
                                rtl,
                                &locale,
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

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            // Pointer activation — a primary-button release inside a day cell's
            // cached rect selects that day (the RadioGroup hit-test pattern).
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let Some(committed) = self.geometry_bounds.peek() else {
                    return EventResult::Ignored;
                };
                // Runtime events use committed coordinates; the prepared day
                // and header regions are local to this calendar.
                let pos = self.geometry_bounds.to_local(*pos);
                let b: Rect<openapp_geo::space::Local> = Rect {
                    origin: Point::ZERO,
                    size: committed.size,
                };
                if pos.x < b.origin.x
                    || pos.x > b.origin.x + b.size.width
                    || pos.y < b.origin.y
                    || pos.y > b.origin.y + b.size.height
                {
                    return EventResult::Ignored;
                }
                // Header nav: a click on the prev/next arrow rect advances the
                // widget-local `visible_month` (tested BEFORE the day cells).
                let geometry = self
                    .month_geometry
                    .get()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
                let prev = geometry.prev;
                if prev.contains(pos) {
                    self.prev_month();
                    return EventResult::Handled;
                }
                let next = geometry.next;
                if next.contains(pos) {
                    self.next_month();
                    return EventResult::Handled;
                }
                let cells = &geometry.cells;
                for (date, r) in cells.iter() {
                    if pos.x >= r.origin.x
                        && pos.x < r.origin.x + r.size.width
                        && pos.y >= r.origin.y
                        && pos.y < r.origin.y + r.size.height
                    {
                        let date = *date;
                        self.select(date, true);
                        return EventResult::Handled;
                    }
                }
                EventResult::Ignored
            }
            // Keyboard roving — Arrow keys move the bound selection day-based,
            // crossing month/year boundaries (the radio.rs roving-focus idiom).
            // ArrowRight / ArrowLeft step to the day DRAWN on that side — ±1
            // day, mirrored under RTL, where the week runs right to left.
            // ArrowDown +7, ArrowUp -7.
            UiEvent::KeyDown {
                key,
                repeat,
                modifiers,
                ..
            } => match key {
                Key::Enter | Key::Space
                    if !*repeat
                        && self.keyboard_confirmation
                        && *modifiers == openapp_platform::Modifiers::NONE =>
                {
                    self.select(self.selected.peek(), true);
                    EventResult::Handled
                }
                Key::ArrowRight | Key::ArrowLeft => {
                    let rightward = if matches!(key, Key::ArrowRight) {
                        1
                    } else {
                        -1
                    };
                    let mirror = if self
                        .geometry_bounds
                        .direction()
                        .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                        .is_rtl()
                    {
                        -1
                    } else {
                        1
                    };
                    self.move_selection(rightward * mirror);
                    EventResult::Handled
                }
                Key::ArrowDown => {
                    self.move_selection(7);
                    EventResult::Handled
                }
                Key::ArrowUp => {
                    self.move_selection(-7);
                    EventResult::Handled
                }
                _ => EventResult::Ignored,
            },
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "CalendarView"
    }

    /// **The connected-tree size hook (Mechanism B).**
    ///
    /// Without it `CalendarView` carries NO first-class size source at all (no
    /// `taffy_style_contribution`, no measure context, no children) and reaches
    /// the shadow reconciler's no-hook-custom-leaf fallback, which measures the
    /// leaf ONCE at the WINDOW viewport constraints and freezes a
    /// `Length × Length` (`flex_shrink 0`) node. Dropped into a narrow ancestor
    /// (a sidebar column, a popup panel) that frozen wide box paints past the
    /// ancestor's trailing edge and the last column — Saturday plus the
    /// next-month arrow that shares it — is silently clipped.
    ///
    /// With the closure the leaf is `Auto × Auto` and taffy measures it at the
    /// RESOLVED width: it shrinks to fit the ancestor (columns get narrower,
    /// nothing is lost) and reports `MIN_MONTH_W` as its min-content floor,
    /// so a flex/scroll ancestor sees the calendar's TRUE minimum instead of
    /// squeezing the grid into an unreadable strip.
    ///
    /// **Intrinsic-SSOT.** The floor makes this leaf width-DEPENDENT (its
    /// `Renderable::layout` follows the constrained width above the floor), so
    /// per the intrinsic-SSOT law it overrides `measure_context` ONLY and
    /// leaves [`Widget::intrinsic_size`] at its `None` default — overriding
    /// BOTH re-opens the two-formula drift. Both size paths resolve through the
    /// same `month_width` formula (via `calendar_measure` here), so the
    /// single-leaf driver and the connected tree agree by construction.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.length_context.capture(ctx.theme());
        let insets = self.panel_insets();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    let content_width = width.map(|width| {
                        insets
                            .content_rect(Rect::<openapp_geo::space::Local>::new(
                                0.0, 0.0, width, 0.0,
                            ))
                            .size
                            .width
                    });
                    insets.expand(calendar_measure(content_width))
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// CalendarView consents to keyboard activation — Arrow keys on a focused
    /// calendar drive the runtime's keyboard arm reaching
    /// [`Widget::handle`]'s KeyDown roving move. Same activation-consent
    /// contract as [`crate::RadioGroup`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// **The NS-tier container.** Publishes
    /// the EXISTING [`openapp_a11y::AxRole::ListBox`] variant (the closest
    /// shipped grid/listbox role — there is no `Grid` role) through
    /// `crate::collection_a11y::container_node`: `no` name (a declared name is
    /// folded by the runtime), never `selected`. The selected day is the one
    /// `ListBoxOption` day item ([`Self::accessibility_items`]) carrying
    /// `selected`, named with its weekday-bearing localized date.
    //
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(crate::collection_a11y::container_node(
            openapp_a11y::AxRole::ListBox,
            None,
        ))
    }

    /// **container-item-nodes (a11y-airtight) — synthetic per-day
    /// `ListBoxOption` children BY DEFAULT.** The month grid's DAY CELLS
    /// (`day_cells`, the leading/trailing pad EXCLUDED — the same cells `paint`
    /// materializes + the pointer hit-test reads) publish as `ListBoxOption`
    /// nodes, each NAMED with the weekday-bearing localized date readout
    /// (`DateStyle::Full` — "Wednesday, July 15, 2026"), carrying the live
    /// selected-day verdict and its 1-based position within the month. A
    /// VoiceOver user enumerates the days, hears which is selected + "15 of 31",
    /// and presses one to select it — the developer writes ZERO a11y code.
    ///
    /// - `total` = the day-cell count (days in the displayed month).
    /// - `position` = the cell's 0-based index in the grid's day sequence (so
    ///   the stamped `position_in_set` is the day-of-month ordinal among cells).
    /// - `key` = `ax_key(&date)` (a STABLE date identity —
    ///   the SAME day keeps its key regardless of grid layout, the toast
    ///   lesson), reused verbatim by the inbound [`openapp_a11y::AxItemAction`].
    ///
    /// Peeked (non-subscribing); the paint-side `selected.get()` / `visible_month.get()` own the
    /// republish edge, so a selection move OR a month-page repaints AND
    /// republishes these day items.
    ///
    /// **GEOMETRY.** Each day's [`openapp_a11y::AxItem::rect`] is its OWN
    /// painted grid cell — the derived day-cell rect `paint` computed from
    /// the month-grid layout and the pointer hit-test consumes — folded to
    /// widget-local by `crate::collection_a11y::item_rect_local`. Without it
    /// every day node is an `NSRect::ZERO` element the macOS accessibility
    /// cursor skips, Voice Control cannot click and the magnifier cannot track;
    /// with it the AT cursor box tracks the grid cell-for-cell.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let selected_val = self.selected.peek();
        let painted_bounds = self.geometry_bounds.local_peek().unwrap_or_default();
        // Heat 1 / U6-4: the day items are the month's days whether or not the
        // grid has been painted — the selected day item is where the choice
        // lives now that the container never names it. A never-painted
        // calendar publishes its days honestly frameless (the RadioGroup /
        // SegmentedControl rule); once prepared, each day carries its cell.
        let geometry = self.month_geometry.get();
        let page = self.visible_month.peek();
        let first = CalendarDate {
            year: page.year,
            month: page.month,
            day: 1,
        };
        let total = first.days_in_month() as usize;
        let items = (1..=first.days_in_month())
            .enumerate()
            .map(|(i, day)| {
                let date = CalendarDate {
                    year: page.year,
                    month: page.month,
                    day,
                };
                let cell = geometry.as_ref().and_then(|geometry| {
                    geometry
                        .cells
                        .iter()
                        .find(|(d, _)| *d == date)
                        .map(|(_, cell)| *cell)
                });
                openapp_a11y::AxItem::new(
                    openapp_widget::ax_key(&date),
                    i,
                    crate::collection_a11y::item_node_full(
                        openapp_a11y::AxRole::ListBoxOption,
                        Some(self.format_date(date, openapp_i18n::format::date::DateStyle::Full)),
                        date == selected_val,
                        None,
                        None,
                    ),
                )
                // The day's OWN frame, from the SAME grid cell paint drew the
                // day number in and the pointer hit-test selects.
                .with_rect(
                    cell.and_then(|cell| {
                        crate::collection_a11y::item_rect_local(painted_bounds, cell)
                    }),
                )
            })
            .collect();
        Some(openapp_a11y::AxItemCollection::new(total, items))
    }
}

impl CalendarView {
    /// Test-only: current header regions from the shared derived month layout.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn nav_rects_for_test(
        &self,
    ) -> (
        Rect<openapp_geo::space::Local>,
        Rect<openapp_geo::space::Local>,
    ) {
        let geometry = self
            .month_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        (geometry.prev, geometry.next)
    }
    /// Test-only: actual evaluations of the bound geometry derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
}

#[cfg(test)]
mod date_math_proptests {
    //! Property suite for the civil (proleptic-Gregorian) arithmetic the grid
    //! reads — the civil family's public `from_ymd` / `add_days` / `weekday` /
    //! `days_in_month` and this widget's private
    //! `month_after` / `month_before` paging, proved inline (the squiggle.rs
    //! inline-`proptest!` idiom). Pins the serial-day round-trip, the weekday
    //! modular advance, the `days_in_month` Gregorian leap rule + 365/366
    //! year-sum, the paging first-of-month inverse, the 6×7 grid-slot bound,
    //! AND the CAL-1 no-overflow-at-`i32`-extremes totality.
    use super::*;
    use proptest::prelude::*;

    /// Independent Gregorian leap-year oracle (NOT the widget's arithmetic) —
    /// the days_in_month property checks the widget against THIS, not itself.
    fn is_leap(year: i32) -> bool {
        (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
    }

    /// Reference month length from the independent leap oracle.
    fn ref_days_in_month(year: i32, month: u8) -> u8 {
        match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if is_leap(year) => 29,
            2 => 28,
            _ => unreachable!("month constrained to 1..=12"),
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2048))]

        // ── Serial-day round-trip: from_ymd(d) == d
        //    for every VALID civil date over a wide year range. ──
        #[test]
        fn civil_round_trip_is_identity(
            year in -9999i32..=9999,
            month in 1u8..=12,
        ) {
            let dim = ref_days_in_month(year, month);
            // day is bounded to the month's real length (a valid civil date).
            let day = 1u8 + (year.unsigned_abs() % dim as u32) as u8;
            let d = CalendarDate { year, month, day };
            let round = CalendarDate::from_ymd(year, month, day);
            prop_assert_eq!(round, d, "serial-day round-trip must be identity");
        }

        // ── weekday() ∈ 0..=6, and a +1-day step advances it modulo 7. ──
        #[test]
        fn weekday_in_range_and_advances_modularly(
            year in -9999i32..=9999,
            month in 1u8..=12,
        ) {
            let dim = ref_days_in_month(year, month);
            let day = 1u8 + (year.unsigned_abs() % dim as u32) as u8;
            let d = CalendarDate { year, month, day };
            let w = d.weekday().index_from_sunday();
            prop_assert!(w <= 6, "weekday must be a 0..=6 column index, got {}", w);
            let next = d.add_days(1).weekday().index_from_sunday();
            prop_assert_eq!(next, (w + 1) % 7, "a +1-day step advances weekday mod 7");
        }

        // ── days_in_month() matches the independent Gregorian leap oracle,
        //    is always 28..=31, and the twelve months sum to 365 or 366. ──
        #[test]
        fn days_in_month_matches_leap_oracle_and_year_sum(
            year in -9999i32..=9999,
        ) {
            let mut total: u32 = 0;
            for month in 1u8..=12 {
                let dim = CalendarDate { year, month, day: 1 }.days_in_month();
                prop_assert_eq!(
                    dim, ref_days_in_month(year, month),
                    "days_in_month({}, {}) must match the Gregorian leap rule", year, month
                );
                prop_assert!((28..=31).contains(&dim), "month length in 28..=31, got {}", dim);
                total += dim as u32;
            }
            let expected = if is_leap(year) { 366 } else { 365 };
            prop_assert_eq!(total, expected, "the twelve months sum to 365/366");
        }

        // ── next_month / prev_month are first-of-month inverses, and the
        //    leading-blank pad + month length never overflows the 6×7 grid. ──
        #[test]
        fn next_prev_inverse_and_grid_slot_bound(
            year in -9999i32..=9999,
            month in 1u8..=12,
        ) {
            let first = CalendarDate { year, month, day: 1 };
            // prev then next (and next then prev) return to this first-of-month.
            prop_assert_eq!(
                month_after(month_before(first)), first,
                "month_after(month_before(first)) is identity on a first-of-month"
            );
            prop_assert_eq!(
                month_before(month_after(first)), first,
                "month_before(month_after(first)) is identity on a first-of-month"
            );
            // The grid is GRID_ROWS×GRID_COLS slots; the leading blanks
            // (weekday of the 1st) plus the month's days must fit.
            let slots = first.weekday().index_from_sunday() as usize + first.days_in_month() as usize;
            prop_assert!(
                slots <= GRID_ROWS * GRID_COLS,
                "leading_blanks({}) + days_in_month({}) = {} must fit the 6×7 grid",
                first.weekday().index_from_sunday(), first.days_in_month(), slots
            );
        }
    }

    // ── CAL-1 totality (NOT randomized — the literal i32 extremes): the
    //    year-boundary arithmetic never panics (debug overflow-check) nor
    //    wraps into a bogus month length at i32::MIN/MAX. ──
    #[test]
    fn days_in_month_total_at_i32_extremes() {
        for &year in &[i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX] {
            for month in 1u8..=12 {
                let dim = CalendarDate {
                    year,
                    month,
                    day: 1,
                }
                .days_in_month();
                assert!(
                    (28..=31).contains(&dim),
                    "CAL-1 — days_in_month({year}, {month}) = {dim} must stay 28..=31 \
                     at the i32 year extremes (no overflow/wrap)"
                );
            }
        }
    }

    #[test]
    fn next_prev_month_total_at_i32_extremes() {
        // December at i32::MAX → next_month saturates (no overflow panic).
        let dec_max = CalendarDate {
            year: i32::MAX,
            month: 12,
            day: 1,
        };
        let n = month_after(dec_max);
        assert_eq!(
            n.month, 1,
            "CAL-1 — next_month from December saturates to January"
        );
        assert_eq!(
            n.year,
            i32::MAX,
            "CAL-1 — the year saturates at i32::MAX (no wrap)"
        );

        // January at i32::MIN → prev_month saturates (no underflow panic).
        let jan_min = CalendarDate {
            year: i32::MIN,
            month: 1,
            day: 1,
        };
        let p = month_before(jan_min);
        assert_eq!(
            p.month, 12,
            "CAL-1 — prev_month from January saturates to December"
        );
        assert_eq!(
            p.year,
            i32::MIN,
            "CAL-1 — the year saturates at i32::MIN (no wrap)"
        );
    }
}
