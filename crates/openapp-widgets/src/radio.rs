//! [`RadioGroup`] — a generic, mutually exclusive selection control.
//!
//! `RadioGroup<T>` is a signal-backed interactive leaf control built on the
//! same controls paint preamble [`Button`](crate::Button) /
//! [`Checkbox`](crate::Checkbox) use. Like `SegmentedControl<T>` it is
//! generic over the option value `T`, and it caches each option's hit rect
//! the same way.
//!
//! # State model (state lives in signals)
//!
//! The selection is held in a caller-owned [`SignalBinding<T>`] handle, **not** a
//! `T`/`Cell<T>` widget field — all three trait methods take `&self` and
//! the widget never mutates its own selection field (state lives in signals,
//! not widget fields). The bound signal IS the single source of truth:
//!
//! - **Selection read (paint).** Each option `i` paints its dot filled iff
//!   `option_value_i == selected.get()` (decidable via the `T: Eq` bound).
//!   `paint()` reads the selection via the subscribing [`SignalBinding::get`] so
//!   an external write to `selected` re-paints the group with the new dot
//!   position next frame — no explicit repaint call.
//! - **Selection write (interaction).** On a user click / activating key on
//!   option `i`, `handle()` (a) writes `selected.set_if_changed(value_i)` — the single
//!   source of truth (the Signal write IS the change notification; observe
//!   `selected` with an `effect`). The signal write is what schedules the redraw
//!   (the signal-write dirty queue). Re-selecting the already-selected
//!   option is a no-op (gated by `T: Eq`): no `selected.set`, no spurious
//!   notification.
//!
//! # Interaction
//!
//! - **Pointer.** A primary-button click inside an option's rect selects
//!   that option (clicking the dot or its label both hit the option's full
//!   row/column cell). The whole group is one widget; `handle()` maps the
//!   click position to the option under it via the per-option rects cached
//!   in `paint()` (the `SegmentedControl` hit-test pattern). A disabled
//!   group ignores the click.
//! - **Keyboard (roving focus).** The group is a single tab stop
//!   ([`Widget::is_focusable`] returns `true`). Arrow keys move the
//!   selection among options honoring [`Orientation`] — Down/Right select
//!   the next option, Up/Left the previous (in a classic radio group,
//!   arrow-move IS the selection: it writes the signal). Space/Enter
//!   re-confirm the focused selection. A disabled
//!   group ignores keys.
//!
//! # Disabled state
//!
//! The canonical paint-body preamble (`pseudo_state_bits` and
//! `cascade_with_accessibility`) applies: a disabled group paints the disabled
//! overlay and ignores pointer/key selection. The `.disabled(..)` builder's
//! `is_disabled: MaybeSignal<bool>` field is the input the runtime produces the
//! arena DISABLED bit from (the runtime's disabled layer dims the group), the
//! first-statement gate in `handle` (no pointer/key selection), and the
//! `AxState.disabled` carry in `accessibility` — mirroring `Checkbox` /
//! `Switch` / `Slider`.
//!
//! # Accessibility — a structural `AxRole::RadioGroup` container + per-option items
//!
//! The container publishes a structural [`openapp_a11y::AxRole::RadioGroup`]
//! node (→ `NSAccessibilityRadioGroupRole`): named only by an EXPLICIT
//! `.accessibility_label(..)`, carrying NO `state.selected`. The live
//! selection travels in the per-option [`openapp_a11y::AxRole::RadioButton`]
//! item nodes ([`RadioGroup::accessibility_items`]), each with its own
//! `selected` verdict + position — so a VoiceOver user hears "radio group",
//! enumerates the options, and hears "`<label>`, selected, N of M" on the
//! chosen one. (The container is never a `RadioButton` itself: that would be
//! a radio button containing radio buttons.) The disabled flag flows via
//! `AxState.disabled`.
//!
//! # Construct
//!
//! Via [`radio_group`] (free-fn shorthand, e.g. `radio_group(size.clone())`) or
//! [`RadioGroup::new`]:
//!
//! ```ignore
//! use openapp_widgets::{radio_group, RadioGroup, Orientation};
//! use openapp_signals::Signal;
//!
//! #[derive(Clone, PartialEq, Eq)]
//! enum Size { Small, Medium, Large }
//!
//! let size = Signal::new(Size::Medium);
//! radio_group(size.clone())
//!     .option(Size::Small, "Small")
//!     .option(Size::Medium, "Medium")
//!     .option(Size::Large, "Large")
//!     .orientation(Orientation::Horizontal);
//! ```

use openapp_signals::SignalBinding;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point as SpacePoint, Rect as SpaceRect};
use openapp_geo::{Alignment, Size};
type Rect = SpaceRect<Local>;
use openapp_paint::solid_of;
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};
// Phase 4.6 (P4.6.3) — RadioGroup's selection lives in a `Signal<T>`
// per ARCH §3.2 (state in signals, not widget fields).

#[cfg(test)]
use openapp_signals::Signal;

#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::ReadSignal;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, PseudoStates, StyleProps, StyleSlots,
    StyleTarget, Styleable,
};

use openapp_widget::{
    motion_animated, Animated, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent,
    Widget,
};

// Phase 4.6 (D6) — the shared, crate-root `Orientation { Horizontal,
// Vertical }` exported by P4.6.0. RadioGroup CONSUMES this one shared type
// for `.orientation` (§6 L293); it does NOT define its own copy
// (D6 BINDING — avoids a divergent per-widget enum).
use crate::Orientation;

/// One option in a [`RadioGroup`]: the bound value + its display label.
///
/// `value` is written to the bound `Signal<T>` when this option is
/// selected; `label` is the reactive text rendered beside the dot.
struct RadioOption<T> {
    /// The value to write to the bound `Signal<T>` when this option is
    /// selected (and compared against `selected.get()` to decide which dot
    /// paints filled).
    value: T,
    /// Reactive label text. `impl Into<MaybeSignal<String>>`
    /// — static (`"Small"`) or a reactive
    /// `Signal<String>` label.
    label: MaybeSignal<String>,
}

/// A mutually-exclusive selection control over a
/// generic value type `T`.
///
/// The selection is signal-backed (caller-owned [`SignalBinding<T>`], bound via
/// [`Self::new`] / [`radio_group`]); the widget
/// holds the signal handle, not a `T` field, and all trait methods take
/// `&self`. See the module docs for the state model, the
/// pointer/keyboard interaction, the [`Orientation`] layout, and the
/// `AxRole::RadioGroup` / `RadioButton` a11y publish.
///
/// `T: Clone + Eq + 'static`:
/// `Eq` makes "which option is selected" decidable; `Clone` lets each
/// `.option(value, …)` own its `T` and lets the handler receive `&T`.
///
/// Construct via [`radio_group`] (free-fn shorthand) or [`RadioGroup::new`]:
///
/// ```ignore
/// use openapp_widgets::{radio_group, RadioGroup};
/// use openapp_signals::Signal;
///
/// let choice = Signal::new(1u8);
/// let rg = radio_group(choice).option(1, "One").option(2, "Two");
/// let rg2 = RadioGroup::new(choice).option(1, "One");
/// ```
pub struct RadioGroup<T: Clone + Eq + 'static> {
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: openapp_widget::SurfacePaintState,
    // ── Immutable config — set via the builder, never changed. ──
    /// The options, in declaration order. Immutable post-construction
    /// (each `.option(..)` appends).
    options: Vec<RadioOption<T>>,

    /// The selected value. State lives in a
    /// caller-owned `Signal<T>`, NOT a `T`/`Cell<T>` widget field. This is
    /// the single source of truth — `paint()` reads it and `handle()`
    /// writes the chosen option's value back to it, so any other reader of
    /// the same signal observes each change.
    selected: SignalBinding<T>,

    /// The layout axis (`Horizontal` /
    /// `Vertical`). The shared, crate-root [`Orientation`] — NOT a
    /// radio-private copy. Default [`Orientation::Vertical`] (radio lists
    /// are conventionally vertical; this
    /// overrides the shared enum's own `Horizontal` default for this
    /// control's field).
    orientation: Orientation,

    /// One immutable logical Local bundle shared by paint, hit and AX readers.
    prepared_options: Rc<openapp_widget::PreparedGeometry<Rc<RadioGeometry>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,

    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,

    /// Whether the group is disabled (`.disabled(..)`),
    /// the `impl Into<MaybeSignal<bool>>` builder mirroring
    /// `Checkbox::is_disabled` (checkbox.rs:153) / `Switch` / the `Slider`
    /// sibling. Default `MaybeSignal::value(false)`.
    ///
    /// This field is the live disabled-state source, consulted by all three
    /// disabled consumers:
    ///   (C1, paint) the runtime produces the arena DISABLED bit from it
    ///       → the runtime's disabled layer dims the group;
    ///   (C2, handle) `RadioGroup::handle` early-returns
    ///       `EventResult::Ignored` when `self.is_disabled.get()` is true, so a
    ///       disabled group ignores pointer + keyboard selection;
    ///   (C3, AxState carry) `RadioGroup::accessibility` sets
    ///       `disabled: self.is_disabled.get()` so the published
    ///       `AccessibilityNode` carries the disabled state.
    is_disabled: MaybeSignal<bool>,

    /// THE one style storage: `paint` resolves this carrier over
    /// [`openapp_style::defaults::radio_slots`] through the ONE resolver, and
    /// the picked option's accent mark is the `selected` slot — the same rung
    /// `Checkbox` and `Switch` light up on.
    slots: StyleSlots<StyleProps>,

    /// The option band under the LIVE pointer, so the hover / pressed wash
    /// shades ONE option instead of the whole group (the `SegmentedControl::
    /// hovered_segment` pattern, segmented_control/mod.rs). Written by the
    /// `MouseMove` arm of `handle` — an EVENT path, never by `paint`.
    items: openapp_widget::ItemPointerState<usize>,

    /// Selection pop-in animation: the inner dot of a newly-selected option
    /// scales from 0 to full radius (the `Feedback` motion role). Lazily
    /// minted on the first user selection (the `DisclosureGroup::
    /// ensure_animated` idiom — `animated()` needs the active animation
    /// scope, which exists on the event/paint paths but not necessarily at
    /// construction). `None` until then; `paint` treats `None` as fully
    /// grown, so the initial render and external signal writes draw the dot
    /// at full size with no pop. `animate_to` itself honors reduce-motion
    /// (snaps to the target).
    select_pop: RefCell<Option<Animated<f32>>>,
    /// The motion scale of the cascade this widget sits in,
    /// stamped on the layout pass; its transitions read their role from it
    /// (`openapp_style::defaults::motion`). Reduce motion arrives as the
    /// `instant` scale.
    motion: Cell<openapp_style::MotionScale>,
}

#[derive(PartialEq)]
struct RadioGeometry {
    rects: Vec<Rect>,
    line_height: f32,
}

fn radio_geometry(
    labels: &[MaybeSignal<String>],
    orientation: Orientation,
    theme: &openapp_style::ComputedStyle,
    bounds: Size,
    font_size: f32,
    line_height: f32,
) -> RadioGeometry {
    let (sizes, line_h) = radio_cell_sizes(labels, theme, font_size, line_height);
    let option_gap = openapp_style::defaults::radio_option_gap(&theme.spacing);
    let mut cursor = 0.0;
    let rects = sizes
        .into_iter()
        .map(|size| {
            let rect = match orientation {
                Orientation::Horizontal => {
                    Rect::new(cursor, 0.0, size.width, bounds.height.max(size.height))
                }
                Orientation::Vertical => {
                    Rect::new(0.0, cursor, bounds.width.max(size.width), size.height)
                }
            };
            cursor += match orientation {
                Orientation::Horizontal => size.width,
                Orientation::Vertical => size.height,
            } + option_gap;
            rect
        })
        .collect();
    RadioGeometry {
        rects,
        line_height: line_h,
    }
}

fn radio_cell_sizes(
    labels: &[MaybeSignal<String>],
    theme: &openapp_style::ComputedStyle,
    font_size: f32,
    line_height: f32,
) -> (Vec<Size>, f32) {
    let line_h = font_size * line_height;
    let dot = line_h * DOT_DIAMETER_FRAC;
    let gap = font_size * DOT_LABEL_GAP_FRAC;
    let mut sizes = Vec::with_capacity(labels.len());
    for label in labels {
        let label = label.get();
        // This is a size-only query; the measuring door produces no
        // direction-bearing paragraph that could escape into painting.
        let label_size = crate::typography::label_size(theme, &label, font_size);
        let cell_line = label_size.height.max(line_h);
        sizes.push(option_insets(&theme.spacing).expand(Size {
            width: dot + gap + label_size.width,
            height: cell_line,
        }));
    }
    (sizes, line_h)
}

impl<T: Clone + Eq + 'static> RadioGroup<T> {
    fn paint_option_rect(&self, ctx: &PaintCtx<'_>, rect: Rect) -> SpaceRect<Committed> {
        if self.prepared_options.is_reactive() {
            let region = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            self.geometry_bounds
                .to_committed_visual_rect(self.geometry_bounds.visual(region, rect))
        } else {
            let frame = ctx
                .detached_frame()
                .expect("transient radio paint requires a detached frame");
            frame.to_committed_visual_rect(ctx.direction.visual(frame.local(), rect))
        }
    }

    fn option_geometry(
        &self,
        theme: &openapp_style::ComputedStyle,
        bounds: Size,
        font_size: f32,
        line_height: f32,
    ) -> RadioGeometry {
        let labels: Vec<_> = self
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect();
        radio_geometry(
            &labels,
            self.orientation,
            theme,
            bounds,
            font_size,
            line_height,
        )
    }

    fn option_regions(&self) -> Rc<RadioGeometry> {
        self.prepared_options
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    /// Construct a `RadioGroup` bound to the caller-owned `selected` signal.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (which
    /// option's dot is filled) and `handle()` writes the chosen option's
    /// value back to it. Append options via [`Self::option`].
    pub fn new(selected: impl Into<SignalBinding<T>>) -> Self {
        let selected: SignalBinding<T> = selected.into();
        Self {
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            options: Vec::new(),
            selected,
            // Radio lists are conventionally vertical (the §6 card default).
            orientation: Orientation::Vertical,
            prepared_options: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            geometry_bounds: Default::default(),
            is_disabled: MaybeSignal::value(false),
            // GAPS G14 — no AT-name override by default (selected label names it).
            slots: StyleSlots::default(),
            items: openapp_widget::ItemPointerState::new(),
            // Lazily minted on first user selection (needs the animation scope).
            select_pop: RefCell::new(None),
            motion: Cell::new(openapp_style::MotionScale::baseline()),
        }
    }

    /// Access the authoritative selection signal; clones share the same state.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> ReadSignal<T> {
        self.selected.read_only()
    }

    /// Set the disabled state
    /// (`impl Into<MaybeSignal<bool>>`, static or reactive), mirroring
    /// `Checkbox::disabled` (checkbox.rs:235) / `Switch::disabled` / the
    /// `Slider` sibling. A disabled group paints dimmed (the theme's
    /// `disabled_opacity`), ignores
    /// pointer + keyboard selection, and publishes its disabled state into
    /// `AxState` (consulted by `paint`/`handle`/`accessibility`).
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Append an option with the given `value` + display `label`.
    ///
    /// `value` is written to the bound `Signal<T>` when the user selects
    /// this option, and is compared (via `T: Eq`) against `selected.get()`
    /// to decide which option's dot paints filled. `label` is
    /// `impl Into<MaybeSignal<String>>` so callers pass `"Small"` (static)
    /// or a reactive `Signal<String>`.
    pub fn option(mut self, value: T, label: impl Into<MaybeSignal<String>>) -> Self {
        self.options.push(RadioOption {
            value,
            label: label.into(),
        });
        self
    }

    /// Set the layout axis. The shared, crate-root [`Orientation`] —
    /// `Horizontal` flows options left-to-right; `Vertical` (the default)
    /// stacks them top-to-bottom.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Internal: perform one user selection of option `idx` — if it is NOT
    /// already the selected value, write it to the bound signal (the Signal
    /// write IS the change notification). Re-selecting the current option is a
    /// no-op (no signal write), gated by `T: Eq`. Shared by
    /// the pointer (`MouseUp`) and keyboard (Arrow / Space / Enter) arms of
    /// [`Widget::handle`].
    ///
    /// **Load-bearing.** Reverting the `self.selected.set_if_changed(value)`
    /// write below drives the selection round-trip behavioral
    /// tests RED — the signal write is the real mechanism the tests assert.
    fn select(&self, idx: usize) {
        let Some(opt) = self.options.get(idx) else {
            return;
        };
        // `peek` (non-subscribing) for the current-value read — paint already
        // registers the repaint edge via `selected.get()`; the selection path
        // must not register a spurious subscription. Re-selecting the current
        // value is a no-op (no spurious write), per the §6 convention.
        if self.selected.peek() == opt.value {
            return;
        }
        let value = opt.value.clone();
        self.selected.set_if_changed(value.clone());
        // Pop the newly-selected inner dot: restart the scale at 0 and ease
        // out to full. Every user-initiated selection path (pointer, arrow
        // keys, AT item Click) funnels here, so they all animate; the
        // re-select no-op gate above means an unchanged selection never
        // re-pops. Reduce-motion is honored inside `animate_to` (snaps).
        {
            let mut pop = self.select_pop.borrow_mut();
            let anim = pop.get_or_insert_with(|| motion_animated(1.0));
            anim.snap_to(0.0);
            anim.animate_to_with(
                1.0,
                openapp_style::defaults::motion(
                    &self.motion.get(),
                    openapp_style::defaults::MotionRole::Feedback,
                ),
            );
        }
    }

    /// Index of the currently-selected option (the one whose `value ==
    /// selected.peek()`), or `None` if no option matches the bound value.
    /// Non-subscribing (`peek`) — call sites that need the paint-repaint
    /// edge use `selected.get()` directly.
    fn selected_index(&self) -> Option<usize> {
        let cur = self.selected.peek();
        self.options.iter().position(|o| o.value == cur)
    }

    /// Test-only: prepared option boxes in the owner's Committed frame.
    /// No native-window mapping is implied. An unprepared empty cache returns
    /// empty; a nonempty cache without its owner is an invalid fixture.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn option_rects_for_test(&self) -> Vec<SpaceRect<Committed>> {
        let Some(geometry) = self.prepared_options.get() else {
            return Vec::new();
        };
        let rects = &geometry.rects;
        let local = self
            .geometry_bounds
            .local()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        rects
            .iter()
            .map(|r| {
                self.geometry_bounds
                    .to_committed_visual_rect(self.geometry_bounds.visual(local, *r))
            })
            .collect()
    }

    /// Test-only: synthesize a selection of option `idx` through the SAME
    /// production `select` path the pointer/keyboard arms use (writes the
    /// signal, with the re-select no-op gate). Lets the
    /// round-trip tests drive a selection without standing up
    /// the full event-dispatch pipeline (mirrors
    /// `SegmentedControl::select_for_test`).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn select_for_test(&self, idx: usize) {
        self.select(idx);
    }

    /// Test-only: drive a roving-focus arrow move through the production
    /// shared `step_selection` path. `delta` is `+1` (next) / `-1` (previous).
    /// Lets the keyboard behavioral test assert arrow-move semantics +
    /// `orientation` honoring without the dispatch pipeline.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn arrow_move_for_test(&self, delta: isize) {
        crate::item_choice::step(
            self,
            if delta < 0 {
                crate::row_cursor::RowStep::Previous
            } else {
                crate::row_cursor::RowStep::Next
            },
        );
    }

    /// Test-only: whether the selection pop-in animation is currently
    /// running (launched by a user selection through `select`, not yet
    /// completed). `false` before any user selection — the animation is
    /// lazily minted by the first real selection.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn pop_animating_for_test(&self) -> bool {
        self.select_pop
            .borrow()
            .as_ref()
            .is_some_and(|a| a.is_animating())
    }
}

/// Shorthand free fn — equivalent to [`RadioGroup::new`]:
/// `radio_group(size.clone())` binds the group to the caller's selection
/// signal. Every catalog widget ships a lowercase free fn next to
/// `Type::new`.
pub fn radio_group<T: Clone + Eq + 'static>(
    selected: impl Into<SignalBinding<T>>,
) -> RadioGroup<T> {
    let selected: SignalBinding<T> = selected.into();
    RadioGroup::new(selected)
}

// The radio dot (outer ring) is sized to this fraction of the option
// cell's line-box height; the inner filled dot (selected) is a fraction of
// the outer ring. Pure geometry — no inlined color.
const DOT_DIAMETER_FRAC: f32 = 0.62;
const INNER_DOT_FRAC: f32 = 0.5;
// Gap between the dot and its label, as a fraction of the font size.
const DOT_LABEL_GAP_FRAC: f32 = 0.4;
// Card `padding-defaults`: the inter-option gap (between adjacent option
// cells; retired `OPTION_GAP`, 8) is `defaults::radio_option_gap`.
// Card `padding-defaults`: the per-option padding around the dot + label
// (retired `OPTION_PAD`, an off-ramp 3, snapped to `sm`) is
// `defaults::radio_option_padding`.

impl<T: Clone + Eq + 'static> RadioGroup<T> {
    /// Compute each option's intrinsic cell size (dot + gap + label) under
    /// the current theme. Shared by `layout` (to sum the group's intrinsic
    /// size) and `paint` (to place each cell). Returns the per-option cell
    /// sizes in declaration order plus the per-cell line height.
    fn option_cell_sizes(
        &self,
        theme: &openapp_style::ComputedStyle,
        font_size: f32,
        line_height: f32,
    ) -> (Vec<Size>, f32) {
        let labels: Vec<_> = self
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect();
        radio_cell_sizes(&labels, theme, font_size, line_height)
    }

    /// **Intrinsic size.** The group's UNCONSTRAINED
    /// intrinsic — the stacked/flowed `option_cell_sizes` + inter-option
    /// gaps per orientation. Theme-derived (each cell shapes its label) and
    /// width-INDEPENDENT (the cell extents sum; nothing reflows on the
    /// proposed width). Shared by `Renderable::layout` (then `c.constrain`'d)
    /// and the `measure_context` closure so the live measure and the
    /// first-class style source never drift.
    fn radio_intrinsic(
        &self,
        theme: &openapp_style::ComputedStyle,
        font_size: f32,
        line_height: f32,
    ) -> Size {
        let (sizes, _line_h) = self.option_cell_sizes(theme, font_size, line_height);
        let option_gap = openapp_style::defaults::radio_option_gap(&theme.spacing);
        if sizes.is_empty() {
            return Size {
                width: 0.0,
                height: 0.0,
            };
        }
        match self.orientation {
            Orientation::Horizontal => {
                let width: f32 = sizes.iter().map(|s| s.width).sum::<f32>()
                    + option_gap * (sizes.len().saturating_sub(1)) as f32;
                let height = sizes.iter().map(|s| s.height).fold(0.0_f32, f32::max);
                Size { width, height }
            }
            Orientation::Vertical => {
                let height: f32 = sizes.iter().map(|s| s.height).sum::<f32>()
                    + option_gap * (sizes.len().saturating_sub(1)) as f32;
                let width = sizes.iter().map(|s| s.width).fold(0.0_f32, f32::max);
                Size { width, height }
            }
        }
    }
}

impl<T: Clone + Eq + 'static> Renderable for RadioGroup<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let style = self.paint_style(ctx);

        let font_size = style.resting.font_size;
        // D6 — the prepared option-cell geometry + line height are owned by
        // `prepare_geometry`. The mounted runtime always runs it before paint
        // (revision-gated); the testkit's `paint_into_mock` prepares first too.
        // The R2 paint-time recompute was a production-dead, fixture-live
        // fallback that quietly hid an unprepared paint — it is removed. Paint
        // READS the prepared cache and is LOUD in debug when it is stale/empty
        // for a non-empty group (a raw `Renderable::paint` that skipped
        // preparation would otherwise OOB the per-option `rects[i]` loop).
        let geometry = self.option_regions();
        assert_eq!(
            geometry.rects.len(),
            self.options.len(),
            "radio geometry must match declarations"
        );
        let line_h = geometry.line_height;
        let dot = line_h * DOT_DIAMETER_FRAC;
        let gap = font_size * DOT_LABEL_GAP_FRAC;

        let rects = &geometry.rects;
        // P4.9.6 (form-focus-3) — capture the focus-ring target: the
        // (center, outer_radius) of the focused option's dot. The focused
        // option is the selected one; if nothing is selected yet, the ring
        // falls on the first option's dot (keyboard focus lands on the
        // group, which presents its current/first choice). Stroked AFTER
        // the loop so the ring overlays the dot.
        let mut focus_dot: Option<(SpacePoint<Committed>, f32)> = None;
        for (i, opt) in self.options.iter().enumerate() {
            let logical_cell = rects[i];
            let cell = self.paint_option_rect(ctx, logical_cell);
            let content = option_insets(&ctx.theme.spacing).content_rect(logical_cell);
            self.paint_fill(ctx, i, cell, &style);
            let (dot_center, outer_r, is_selected) =
                self.paint_mark(ctx, opt, content, logical_cell, dot, &style);
            // P4.9.6 (form-focus-3) — record the focus-ring target dot:
            // the selected option's dot (or the first option's if nothing
            // is selected yet).
            if is_selected || (focus_dot.is_none() && i == 0) {
                focus_dot = Some((dot_center, outer_r));
            }
            self.paint_label(
                ctx,
                opt,
                content,
                logical_cell,
                (dot, gap, font_size),
                style.ink,
            );
        }
        self.paint_ring(ctx, focus_dot, &style);
    }
}

/// The radio group paint body's resolved cascade (one per paint).
struct RadioPaintStyle<T> {
    /// The resting reading: the hollow, the quiet ring, the label ink.
    resting: openapp_style::ComputedStyle,
    /// The reading under a LIVE pointer (`None` while idle).
    surfaces: openapp_widget::ItemSurfaces,
    disabled: bool,
    /// The option band the pointer is over, while a pointer state is live.

    /// The stock pack (the ring's armed reach reads it).
    fallback: openapp_style::StyleSlots,
    selected_val: T,
    /// The selection pop-in fraction (1.0 when idle).
    pop_scale: f32,
    accent: openapp_paint::Color,
    ink: openapp_paint::Color,
    outline: openapp_paint::Color,
    surface: openapp_paint::Color,
}

// Card `w3-28c` — the layers `Renderable::paint` runs, in order (the
// paint-body convention; per option: fill → mark → label, then the ring).
impl<T: Clone + Eq + 'static> RadioGroup<T> {
    /// The paint body's cascade (the paint-body convention's
    /// `paint_style`). OWNS the paint SUBSCRIPTIONS (the pseudo bits, the
    /// prefs, `selected`, the pop-in fraction, the hovered option band) and
    /// ONE slot resolution per reading (resting, lit, washed-while-live).
    fn paint_style(&self, ctx: &PaintCtx<'_>) -> RadioPaintStyle<T> {
        // ── Paint-body preamble (ARCH §8.4.1) ── the runtime produces
        // `pseudo::DISABLED` before paint (card w3-05: the own `.disabled(..)`
        // input OR a disabled ancestor), so this body only READS the bits.
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        let disabled = psr.disabled();
        let pointer = self.items.pointer_signal().get();
        // P4.9.6 (form-focus-3) — WCAG 2.4.7 (Focus Visible): the keyboard
        // focus ring is painted after the option loop (`default_focus_ring`).

        // P3.7b M1 — read accessibility prefs through P3.6's auto-tracking
        // pipeline. `.get()` (NOT `.peek()`) registers the paint-only edge
        // so a prefs write re-cascades this widget on the next frame.
        let prefs = AccessibilityPreferences::signal().get();

        // §3.2 read-tracking — read the selected value via the subscribing
        // `get()` so the widget auto-subscribes; a write (in `handle`)
        // marks this widget paint-dirty. THIS is the load-bearing
        // controlled-binding read: which dot is filled reflects
        // `selected.get()`.
        let selected_val = self.selected.get();

        // Selection pop-in scale for the inner dot: the animated 0→1
        // fraction while a fresh user selection grows in, else 1.0 (idle,
        // or no user selection yet — initial render / external signal
        // writes draw at full size). Subscribing `get()` so each animation
        // tick re-paints the group.
        let pop_scale = self
            .select_pop
            .borrow()
            .as_ref()
            .map(|a| a.value_signal().get().clamp(0.0, 1.0))
            .unwrap_or(1.0);

        // styleable-adoption family 1 — the group's look now comes out of the
        // ONE resolver over the stock pack, so `.style(..)` / `.hover_style(..)`
        // / `.selected_style(..)` reach pixels that nothing could reach before.
        // The resolver runs `cascade_with_accessibility` internally, so the dot
        // + label sizes still scale with the accessibility text-scale pref (the
        // M1 contract Button/Checkbox honor).
        //
        // A radio group paints THREE surfaces whose states differ, so — like
        // `Checkbox` / `Switch` — it resolves each reading once instead of
        // resolving once and branching:
        //
        // * `resting` — the hollow of an unselected dot, the quiet ring, the
        //   label ink, and the group's disabled opacity;
        // * `lit`     — the PICKED option's mark (stock: the `primary` accent
        //   through the `selected` slot, which is what this body used to read
        //   from `app_theme().primary` directly);
        // * `washed`  — the option under the LIVE pointer, resolved only while
        //   a pointer state is actually live so an idle group paints no cell
        //   surface at all.
        let fallback = openapp_style::defaults::radio_slots(ctx.app_theme());
        // `active` and `pressed` are DIFFERENT arena bits — the held-pointer
        // axis the resolver's `:active` slot consumes, and the button-down
        // axis. Collapsing them makes `.active_style(..)` a silent no-op under
        // a real press, which is what the end-to-end slot sweep is for.
        let states = |pointer: bool, selected: bool| {
            PseudoStates::new()
                .with_hover(pointer && self.items.peek().hovered.is_some() && !disabled)
                .with_focus(psr.focused())
                // Focus-visible discipline: the ring is keyboard-only.
                .with_focus_visible(psr.focus_ring())
                .with_active(pointer && self.items.peek().active.is_some() && !disabled)
                .with_disabled(disabled)
                .with_pressed(
                    pointer && self.items.peek().active.is_some() && psr.pressed() && !disabled,
                )
                .with_selected(selected)
        };
        let resting = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &fallback,
            prefs,
            states(false, false),
        );
        let lit = resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &fallback,
            prefs,
            states(false, true),
        );
        let washed = (pointer.hovered.is_some() && !disabled).then(|| {
            resolve_style_slots(
                &ctx.theme,
                &self.slots,
                &fallback,
                prefs,
                states(true, false),
            )
        });
        // The option band under the pointer, so the wash shades ONE option and
        // not the whole group. Read through the subscribing `get()` so a band
        // change re-paints.
        let surfaces = openapp_widget::ItemSurfaces::new(resting.clone(), washed, lit.clone());
        // Disabled dims the whole group per ARCH §8.4 — the runtime's ONE
        // state layer (`state_opacity` below, card w3-03), never a per-colour
        // alpha here.
        // The PICKED dot (its ring + its inner disk): the `selected` slot's
        // border ink — stock the theme's BRAND ACCENT role (`radio_slots`), the
        // same role `Dial`/`Button`/`Checkbox` paint their lit state with.
        // Heat 1 / U6-10: read whatever the declared width (the dot's geometry
        // is its own), so a zero-width `.selected_style(..)` border still inks
        // the dot.
        let accent = lit.border(ctx.app_theme()).color;
        // The label keeps the resolved foreground — it is TEXT, not chrome.
        let ink = resting.ink(ctx.app_theme());
        // The UNSELECTED ring: the resolved `border` ink, stock the framework's
        // ≥ 3:1 silhouette ink (`radio_slots`), whatever the declared width —
        // chrome is not text (`selection_ink_does_not_ride_the_inherited_text_ink`).
        // Heat 1 / U5-5: was a last resort of the inherited TEXT ink at 55 %.
        let outline = resting.border(ctx.app_theme()).color;
        // The surface the ring sits on (the hollow interior of an unselected
        // dot): the resolved background, stock the `surface` role. A resolved
        // background that is not an opaque solid falls back to the opaque
        // surface floor (heat 1 / U5-5).
        let surface = solid_of(&resting.fill(ctx.app_theme()))
            .filter(|c| c.a() != 0)
            .unwrap_or_else(|| crate::surface_fallback::surface_floor(ctx.app_theme()));
        RadioPaintStyle {
            resting,
            surfaces,
            disabled,
            fallback,
            selected_val,
            pop_scale,
            accent,
            ink,
            outline,
            surface,
        }
    }

    /// ── The pointer wash, scoped to the option under the pointer ──
    /// The wash is the `hover` /
    /// `active` slot's own background, so a caller's `.hover_style(..)`
    /// REPLACES it rather than painting beneath it.
    ///
    /// `paint_fill`: the option CELL's pointer wash, only on
    /// the option under a live pointer.
    fn paint_fill(
        &self,
        ctx: &mut PaintCtx<'_>,
        index: usize,
        cell: SpaceRect<Committed>,
        style: &RadioPaintStyle<T>,
    ) {
        let (hovered, active) = self.items.peek().of(&index);
        let radius = style
            .surfaces
            .pointer
            .as_ref()
            .map_or(style.resting.corner_radius, |surface| surface.corner_radius);
        // The popped dot remains the selection marker; ItemHost owns its pointer band.
        openapp_widget::paint_item(
            ctx,
            cell,
            radius,
            openapp_widget::ItemState::default()
                .with_hovered(hovered && !style.disabled)
                .with_active(active && !style.disabled)
                .with_disabled(style.disabled),
            &style.surfaces,
            |_| {},
        );
    }

    /// `paint_mark`: the option's dot (the outer ring disk, the
    /// hollow, and the popped-in inner dot when selected). Returns the dot's
    /// centre, its outer radius and whether the option is the selected one.
    fn paint_mark(
        &self,
        ctx: &mut PaintCtx<'_>,
        opt: &RadioOption<T>,
        content: Rect,
        logical_cell: Rect,
        dot: f32,
        style: &RadioPaintStyle<T>,
    ) -> (SpacePoint<Committed>, f32, bool) {
        let RadioPaintStyle {
            ref selected_val,
            pop_scale,
            accent,
            outline,
            surface,
            ..
        } = *style;
        // ── Radio dot — outer ring + inner filled dot iff selected. ──
        let is_selected = opt.value == *selected_val;
        let dot_band = self.paint_option_rect(
            ctx,
            Rect::new(
                content.origin.x,
                logical_cell.origin.y,
                dot,
                logical_cell.size.height,
            ),
        );
        let dot_center = SpacePoint::<Committed>::new(
            dot_band.origin.x + dot * 0.5,
            dot_band.origin.y + dot_band.size.height * 0.5,
        );
        let outer_r = dot * 0.5;
        // Outer ring: a disk, then a surface-colored interior disk (a
        // hollow ring). The ring adopts the ACCENT once this option is
        // selected and the subdued outline while it is not, so the picked
        // option is the only brand-colored mark in the group. All colors
        // from the cascaded theme.
        let ring_color = if is_selected { accent } else { outline };
        ctx.painter
            .fill_circle(dot_center, outer_r, &Paint::Solid(ring_color));
        let ring_w = (outer_r * 0.22).max(1.0);
        ctx.painter.fill_circle(
            dot_center,
            (outer_r - ring_w).max(0.0),
            &Paint::Solid(surface),
        );
        if is_selected {
            // Selected → inner accent dot fills the ring interior,
            // scaled by the pop-in fraction (1.0 when idle).
            ctx.painter.fill_circle(
                dot_center,
                outer_r * INNER_DOT_FRAC * pop_scale,
                &Paint::Solid(accent),
            );
        }
        (dot_center, outer_r, is_selected)
    }

    /// `paint_label`: the option's label beside its dot. OWNS
    /// the option label's paint SUBSCRIPTION (`opt.label`).
    fn paint_label(
        &self,
        ctx: &mut PaintCtx<'_>,
        opt: &RadioOption<T>,
        content: Rect,
        logical_cell: Rect,
        (dot, gap, font_size): (f32, f32, f32),
        ink: openapp_paint::Color,
    ) {
        // ── Label paragraph beside the dot. ──
        let label_text = opt.label.get();
        let paragraph =
            crate::typography::paragraph(&ctx.theme, ctx.direction, &label_text, font_size, ink);
        let label_x = content.origin.x + dot + gap;
        let band = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(label_x, logical_cell.origin.y),
            size: Size {
                width: (content.origin.x + content.size.width - label_x).max(0.0),
                height: logical_cell.size.height,
            },
        };
        let band = self.paint_option_rect(ctx, band);
        let align = if ctx.direction.is_rtl() {
            Alignment::CenterRight
        } else {
            Alignment::CenterLeft
        };
        let label_origin = paragraph.origin_in(band, TextBox::CapBand, align);
        ctx.painter.draw_paragraph(&paragraph, label_origin);
    }

    /// The focus ring around the focused option's
    /// dot, through the one painter. corner == radius keeps the ring a
    /// circle.
    ///
    /// styleable-adoption family 1: the ring is the RESOLVED outline, not
    /// the slot-blind `default_focus_ring` this body used to call. That
    /// helper answered from the pseudo-state alone, so a declared
    /// `.outline(..)` was accepted by the builder and then never painted —
    /// exactly the silent-ignore class `supports` exists to kill, and
    /// `behav_style_target_soundness` caught it here. The stock pack's
    /// `focus` slot still supplies the keyboard-only stock ring, so an
    /// undeclared group's pixels do not move.
    fn paint_ring(
        &self,
        ctx: &mut PaintCtx<'_>,
        focus_dot: Option<(SpacePoint<Committed>, f32)>,
        style: &RadioPaintStyle<T>,
    ) {
        let resting = &style.resting;
        let fallback = &style.fallback;
        let ring = resting.outline(ctx.app_theme());
        let armed = openapp_style::armed_outline_reach(&self.slots, fallback);
        if let Some((center, outer_r)) = focus_dot {
            let dot_box = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(center.x - outer_r, center.y - outer_r),
                size: Size {
                    width: outer_r * 2.0,
                    height: outer_r * 2.0,
                },
            };
            self.effects
                .paint_outline(ctx, dot_box, outer_r, ring, armed);
        }
    }
}

/// `RadioGroup` adopts the shared [`Styleable`] surface: its ring, its hollow
/// and its lit dot resolve from its style storage, so a caller's declaration
/// reaches them.
///
/// Field → surface: `background` is the WASH behind the hovered / pressed
/// option cell, `border.color` is the dot's ring (and, through the `selected`
/// slot, its filled mark), `color` is the label ink, `corner_radius` the wash's
/// silhouette and `outline` the keyboard focus ring.
impl<T: Clone + Eq + 'static> Styleable for RadioGroup<T> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Everything it paints, in every pseudo-state — the persistent ON
        // state included, which is this control's PICKED option.
        //
        // The three rejections are things it does not paint. Its option cells
        // are laid out from the spacing scale (no `padding`) and it casts no
        // shadow. `corner_radius` is rejected because every surface a radio
        // paints is a CIRCLE: the only rounded rectangle is the pointer wash,
        // whose silhouette is the widget's own chrome and comes from the pack.
        // Accepting it would store a declaration that moves no pixel.
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Shadow | StyleTarget::CornerRadius
        )
    }
}

impl<T: Clone + Eq + 'static> openapp_widget::Sizable for RadioGroup<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<T: Clone + Eq + 'static> RadioGroup<T> {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<T: Clone + Eq + 'static> openapp_widget::Accessible for RadioGroup<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<T: Clone + Eq + 'static> RadioGroup<T> {
    fn item_rects(&self) -> Rc<[openapp_geo::space::Rect<Committed>]> {
        {
            let frame = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            self.option_regions()
                .rects
                .iter()
                .map(|rect| {
                    self.geometry_bounds
                        .to_committed_visual_rect(self.geometry_bounds.visual(frame, *rect))
                })
                .collect::<Vec<_>>()
                .into()
        }
    }
}

impl<T: Clone + Eq + 'static> crate::item_choice::ItemChoice for RadioGroup<T> {
    fn pointer(&self) -> &openapp_widget::ItemPointerState<usize> {
        &self.items
    }
    fn count(&self) -> usize {
        self.options.len()
    }
    fn rects(&self) -> Rc<[openapp_geo::space::Rect<Committed>]> {
        self.item_rects()
    }
    fn disabled(&self) -> bool {
        self.is_disabled.get()
    }
    fn axis(&self) -> openapp_geo::Orientation {
        self.orientation
    }
    fn current(&self) -> usize {
        self.selected_index().unwrap_or(0)
    }
    fn choose(&self, index: usize) {
        self.select(index);
    }
    fn wraps(&self) -> bool {
        true
    }
    fn accepts_empty_keys(&self) -> bool {
        true
    }
}

impl<T: Clone + Eq + 'static> Widget for RadioGroup<T> {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        crate::item_choice::mount(self, mount);
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        crate::item_choice::actions(self, target)
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        // A pointer rung's BACKGROUND is the hovered / pressed OPTION's cell
        // (resolved for that part in paint); its OPACITY is the node's — the
        // whole group composites at it while an option is under the pointer,
        // as it does for focus and disabled (the SegmentedControl rule).
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::radio_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: SpaceRect<Committed>,
    ) {
        if ctx.detached_frame().is_some() {
            if self.prepared_options.is_reactive() {
                return;
            }
            let computed = openapp_style::resolve_style_slots_for_layout(
                ctx.theme,
                &self.slots,
                &openapp_style::defaults::radio_slots(ctx.app_theme),
                AccessibilityPreferences::signal().get(),
                PseudoStates::default(),
            );
            self.prepared_options
                .set_detached(Rc::new(self.option_geometry(
                    &computed,
                    bounds.size,
                    computed.font_size,
                    ctx.theme.line_height,
                )));
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let labels: Vec<_> = self
            .options
            .iter()
            .map(|option| option.label.clone())
            .collect();
        let slots = self.slots.clone();
        let orientation = self.orientation;
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_options, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            let bounds = bounds.get()?;
                            let cascade = inputs.style()?;
                            let theme = inputs.app_theme()?;
                            let computed = openapp_style::resolve_style_slots_for_layout(
                                &cascade,
                                &slots,
                                &openapp_style::defaults::radio_slots(&theme),
                                AccessibilityPreferences::signal().get(),
                                PseudoStates::default(),
                            );
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            Some(Rc::new(radio_geometry(
                                &labels,
                                orientation,
                                &computed,
                                bounds.size,
                                computed.font_size,
                                cascade.line_height,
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

    /// focus-outline — the ring around the focused dot may overhang the bounds.
    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.effects.outline_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.effects.painted_outline_reach()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        crate::item_choice::handle(self, ctx, event)
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Stamp the cascade's motion scale for the transitions.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.motion.set(cascade.motion);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "RadioGroup"
    }

    /// **Intrinsic-SSOT.**
    /// The group's stacked/flowed cell intrinsic is width-INDEPENDENT
    /// (the extents sum), so it declares `Self::radio_intrinsic` — the
    /// same per-type formula `Renderable::layout` resolves — and lets the
    /// default `Widget::measure_context` derive the connected tree's
    /// measure closure (the intrinsic-SSOT law, widget.rs).
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let theme = ctx.theme();
        Some(
            self.radio_intrinsic(
                theme,
                crate::typography::font_size(theme, theme.type_scale.body, None),
                theme.line_height,
            )
            .into(),
        )
    }

    /// RadioGroup consents to keyboard activation — Arrow/Space/Enter on a
    /// focused group drive the runtime's transition arm (visual) AND
    /// reach [`Widget::handle`]'s KeyDown arm (the selection move).
    /// Same activation-consent contract as [`crate::Button`] /
    /// [`crate::Checkbox`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// **a11y-airtight NS-tier — the container is a STRUCTURAL
    /// [`openapp_a11y::AxRole::RadioGroup`], not a `RadioButton`.** The group
    /// used to publish `AxRole::RadioButton` with `state.selected` set and its
    /// AT `name` echoing the selected child's label — a radio button CONTAINING
    /// radio buttons, whose label duplicated the selected option, making
    /// VoiceOver double-announce it. The honest shape:
    /// - `role = AxRole::RadioGroup` — maps to `NSAccessibilityRadioGroupRole`;
    ///   the container groups the options, it is not itself a choosable button;
    /// - `name = the EXPLICIT `.accessibility_label(..)` if set, else `None`
    ///   (a structural grouping role carries no name requirement; nothing
    ///   echoes the selected child anymore);
    /// - `value = None` and **no `state.selected`** — the container is never
    ///   "selected". The live selection travels ONLY in the per-option
    ///   `RadioButton` item nodes ([`Self::accessibility_items`]), each carrying
    ///   its own `checked` verdict;
    /// - the disabled flag folded by the runtime (`pseudo::DISABLED`, which
    ///   covers the group's own `.disabled(true)`) — built by
    ///   `crate::collection_a11y::container_node`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // The NS-tier container door (heat 1 / U6-4): no name, never selected;
        // the runtime folds a declared name and the disabled bit.
        Some(crate::collection_a11y::container_node(
            openapp_a11y::AxRole::RadioGroup,
            None,
        ))
    }

    /// **Per-option `RadioButton`
    /// children BY DEFAULT.** A `RadioGroup` models its options INTERNALLY (a
    /// `Vec<RadioOption<T>>`, NOT one arena widget per option), so without this
    /// an AT would see a single node and could neither enumerate the choices nor hear
    /// which is checked. Each option publishes as a `RadioButton` node
    /// NAMED with its label, carrying the live verdict in `state.checked`
    /// (`AxToggle::On` for the chosen option, `Off` for the rest — the
    /// one "is this on" carry, emitted as `toggled`; no `selected`),
    /// plus its 1-based position, so a VoiceOver user
    /// enumerates the options, hears "One, selected, 1 of 3", and presses one to
    /// choose it — the developer writes ZERO a11y code.
    ///
    /// `key` = `position` = the option's declaration index (the position-keyed
    /// `Self::select` path the pointer/keyboard arms use). `total` =
    /// `options.len()`. Reads the option label via `.get()` (the group node's
    /// idiom; `MaybeSignal` has no `peek`), so a reactive label change
    /// republishes; the paint-side reads own the repaint edge.
    ///
    /// Attaches only when the container node publishes (the
    /// [`Self::accessibility`] gate — always `Some` for a non-empty group).
    ///
    /// **GEOMETRY (the live-VoiceOver finding).** Each option's
    /// [`openapp_a11y::AxItem::rect`] is its OWN painted cell — the
    /// `Self::prepared_options` entry `paint` recorded and the pointer hit-test
    /// consumes, folded to widget-local by
    /// `crate::collection_a11y::item_rect_local`. A frameless option node
    /// reports `NSRect::ZERO` on macOS, and that is EXACTLY the shape the live
    /// session hit: the radio options were enumerable yet the accessibility
    /// cursor's arrows skipped straight past them in Accessibility Inspector,
    /// Voice Control could not click them and the magnifier could not track
    /// them. The cells are theme-measured at paint time (the label shaping the
    /// a11y path has no `PaintCtx` to redo), so the paint cache IS the single
    /// geometry source; a never-painted group publishes honestly frameless.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        if self.options.is_empty() {
            return None;
        }
        let _ = self.selected.get();
        let selected_idx = self.selected_index();
        let frame = self.geometry_bounds.local_peek().unwrap_or_default();
        let geometry = self.prepared_options.get();
        crate::item_choice::accessibility_items(self.options.len(), |index| {
            let option = &self.options[index];
            let name = option.label.get();
            // Heat 1 / U6-2 — the chosen option is `checked: On` (the one "is
            // this on" carry → `toggled`), never `selected`.
            let mut node = crate::collection_a11y::item_node_full(
                openapp_a11y::AxRole::RadioButton,
                (!name.is_empty()).then_some(name),
                false,
                None,
                None,
            );
            node.state.checked = Some((selected_idx == Some(index)).into());
            node.state.disabled = self.is_disabled.get();
            let rect = geometry
                .as_ref()
                .and_then(|geometry| geometry.rects.get(index))
                .and_then(|band| {
                    crate::collection_a11y::item_rect_local(
                        self.geometry_bounds.visual(frame, frame),
                        self.geometry_bounds.visual(frame, *band),
                    )
                });
            (node, rect)
        })
    }
}

fn option_insets(spacing: &openapp_style::SpacingScale) -> openapp_geo::ContentInsets {
    openapp_geo::ContentInsets::new(openapp_geo::Insets::uniform(
        openapp_style::defaults::radio_option_padding(spacing),
    ))
}

#[cfg(test)]
mod derived_radio_work_controls {
    use super::*;
    #[test]
    fn shared_region_reads_and_direction_projection_do_not_remeasure_labels() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let label = Signal::new(String::from("A"));
                let radio = radio_group(Signal::new(0usize))
                    .option(0, label.clone())
                    .option(1, "B");
                let bounds =
                    Signal::new(Some(SpaceRect::<Committed>::new(100.0, 200.0, 200.0, 80.0)));
                let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
                let style = Signal::new(Some(openapp_style::ComputedStyle::root_default()));
                let theme =
                    Signal::new_shared_payload(Some(Rc::new(openapp_style::Theme::light())));
                let bits = Signal::new(0);
                let _binding = radio.geometry().unwrap().bind(
                    openapp_widget::GeometryBinding::detached_with_theme(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                        theme.read_only(),
                        bits.read_only(),
                    ),
                );
                openapp_signals::SignalRuntime::settle_derived();
                let first = radio.option_regions();
                let count = radio.geometry_evaluations.get();
                for _ in 0..32 {
                    let read = radio.option_regions();
                    assert!(Rc::ptr_eq(&first, &read));
                    assert_eq!(first.rects.as_ptr(), read.rects.as_ptr());
                    let _ = radio.accessibility_items();
                }
                let _ = radio.items.peek();
                direction.set(openapp_geo::LayoutDirection::Rtl);
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(
                    radio.geometry_evaluations.get(),
                    count,
                    "pointer axes/direction projection do not change logical label measurement"
                );
                style.set_if_changed(style.peek());
                bounds.set_if_changed(bounds.peek());
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(radio.geometry_evaluations.get(), count);
                label.set(String::from("A changed label"));
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(radio.geometry_evaluations.get(), count + 1);
                bounds.set(Some(SpaceRect::new(100.0, 200.0, 300.0, 100.0)));
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(radio.geometry_evaluations.get(), count + 2);
                assert_eq!(radio.option_regions().rects[0].size.width, 300.0);
            })
        });
    }
}
