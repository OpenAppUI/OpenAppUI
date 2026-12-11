//! [`SegmentedControl<T>`] — a row of mutually exclusive segments.
//!
//! ## Indicator slide — `Animated<Rect<Visual>>`
//!
//! The selected-segment indicator slides between segments via a
//! [`openapp_widget::Animated<Rect<Visual>>`] field. Pause-on-occluded and
//! power-notification inherit transparently from `Runtime::advance_animations`. The
//! widget itself does NOT participate in pause handling — the
//! pause is a transitive property of the `Animated<T>` primitive
//! (`animation.rs`).
//!
//! The indicator's first-paint snap-vs-animate edge case is handled
//! via a `snapped_initial` flag: the first paint pass calls
//! [`Animated::snap_to`] to land the indicator at the initial
//! selected-segment rect without firing a spurious slide from
//! `Rect::ZERO`. Subsequent `selected` changes call
//! [`Animated::animate_to`] for the ~150ms ease-out slide.
//!
//! ## Theme cascade
//!
//! `paint()` reads `ctx.theme.*` for the container background +
//! selected-segment indicator fill + per-segment label color.
//! No hardcoded palette anchors.
//!
//! ## Motion timing
//!
//! The indicator's slide reads the `Feedback` role of the cascade's
//! `MotionScale` (150 ms stock), so there is no segment-specific
//! duration field.

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]

use openapp_signals::SignalBinding;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Point, Rect, Visual};
use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_paint::{Color, Paragraph, ParagraphPlacement as _, TextBox};
#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::ReadSignal;
#[cfg(test)]
use openapp_signals::Signal;
use openapp_style::{
    palette, AccessibilityPreferences, PseudoStates, StyleProps, StyleSlots, StyleTarget, Styleable,
};

use openapp_widget::{
    motion_animated, Animated, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent,
    Widget,
};

/// The size step every sized control takes (re-exported here beside
/// [`SegmentedControl::size`]). For a segmented control it scales the
/// intrinsic height and the per-segment base width: `Small` is the Small type
/// step × the density (23 px at the stock scale, regular density), `Medium`
/// (the default) the Body step (25 px), `Large` the Title step (29 px). A size
/// is the BAND's size, not the type's: the labels paint at the body face at
/// every size. A size's height is the control's minimum and its height when
/// the parent gives none; a stretching parent wins.
pub use openapp_style::ControlSize;

/// A segmented control's metrics for one [`ControlSize`].
trait SegmentMetrics {
    /// `(type step, per-segment base width)` — the step on `scale`.
    fn step(self, scale: &openapp_style::TypeScale) -> (f32, f32);
    /// `(height, per-segment base width)` under `theme`.
    fn metrics(self, theme: &openapp_style::ComputedStyle) -> (f32, f32);
    /// The metrics at the stock scale and the regular density.
    fn theme_blind_metrics(self) -> (f32, f32);
}

impl SegmentMetrics for ControlSize {
    fn step(self, scale: &openapp_style::TypeScale) -> (f32, f32) {
        self.select((scale.small, 72.0), (scale.body, 80.0), (scale.title, 96.0))
    }

    /// `(height, per-segment base width)` under `theme`: the
    /// height is the size's type step, resolved, × the density.
    fn metrics(self, theme: &openapp_style::ComputedStyle) -> (f32, f32) {
        let (step, width) = self.step(&theme.type_scale);
        (
            crate::typography::row(theme, step, crate::typography::RowType::Declared(None)).pitch,
            width,
        )
    }

    /// [`Self::metrics`] at the stock scale and the regular density — the
    /// theme-blind intrinsic.
    fn theme_blind_metrics(self) -> (f32, f32) {
        let (step, width) = self.step(&openapp_style::TypeScale::baseline());
        (
            openapp_style::defaults::row_pitch(step, &openapp_style::Density::regular()),
            width,
        )
    }
}

/// One segment in a [`SegmentedControl`]. Hold the bound value, the
/// display label, and the optional accessibility-label override.
#[non_exhaustive]
pub struct Segment<T: Clone + Eq + 'static> {
    /// The value to write to the bound `Signal<T>` when this segment
    /// is selected.
    pub value: T,
    /// Display label rendered inside the segment cell (an optional icon
    /// rides in [`Self::icon`]). Reactive: read where measured and painted, so
    /// a live language change re-labels the segment.
    pub label: openapp_widget::MaybeSignal<String>,
    /// Optional accessibility name override, live (read with `get()`
    /// in the control's tracked publish, so a live language change renames the
    /// segment's item). When `None`, AT clients fall back to [`Self::label`].
    /// A segment is an ITEM of its control, not a widget, so it keeps its own
    /// builder (the named exception to the shared accessibility builders).
    pub accessibility_label: Option<openapp_widget::MaybeSignal<String>>,
    /// Optional leading glyph for this segment. `Some(icon)` ⇒ the
    /// segment paints the rasterized
    /// [`openapp_paint::Icon`] resource LEADING of the centered label
    /// (the label/content block shifts right by `icon_box + gap`,
    /// reserved in the segment's content measurement); `None` ⇒
    /// byte-identical to the pre-icon-sweep text-only paint. Owned by
    /// value (moved in at construct) so the `Icon`-is-not-`Clone`
    /// constraint is respected — no clone needed.
    pub icon: Option<openapp_paint::Icon>,
}

impl<T: Clone + Eq + 'static> Segment<T> {
    /// Construct a text-label segment.
    pub fn new(value: T, label: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self {
            value,
            label: label.into(),
            accessibility_label: None,
            icon: None,
        }
    }

    /// Override the accessibility name (a live string is read at every
    /// publish).
    pub fn accessibility_label(
        mut self,
        label: impl Into<openapp_widget::MaybeSignal<String>>,
    ) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }
}

/// Apple-HIG-style segment picker. Caller binds a `Signal<T>` that
/// holds the currently-selected segment's value; the widget's
/// indicator overlay slides to the matching segment when the signal
/// changes.
///
/// See module rustdoc for the indicator slide (`Animated<Rect<Visual>>`) +
/// pause-on-occluded inheritance contract.
pub struct SegmentedControl<T: Clone + Eq + 'static> {
    sizing: openapp_widget::LayoutStyle,
    /// focus-outline — the retained outline reach (armed + last painted
    /// ring) `paint_overflow` reads, so partial repaint draws AND erases it.
    effects: openapp_widget::SurfacePaintState,
    /// Segment list, immutable after construction; to change the segments,
    /// construct a new `SegmentedControl`.
    segments: Vec<Segment<T>>,
    /// Caller-bound selection.
    selected: SignalBinding<T>,
    /// **`Animated<Rect<Visual>>` indicator slide.** Wrapped in
    /// `Rc<RefCell<Option<...>>>` so it is lazily constructed inside
    /// the FIRST paint pass (which the runtime always runs inside its
    /// animation scope). Pre-construction the widget
    /// has no animated state — the FIRST paint snaps to the initial
    /// rect via `Animated::snap_to`.
    indicator: Rc<RefCell<Option<Animated<Rect<Visual>>>>>,
    /// Last-selected-value snapshot for change detection in paint().
    /// `Rc<RefCell<...>>` so `&self` `paint()` can mutate.
    last_selected: Rc<RefCell<Option<T>>>,
    /// **The last indicator TARGET rect.** The destination most recently
    /// handed to the `Animated<Rect<Visual>>` (via `snap_to` / `animate_to`). Paint
    /// compares the freshly-resolved `target_rect` against this: a SELECTION
    /// change eases (`animate_to`), but a pure LAYOUT change — the control
    /// moved or resized while the selection held — must re-target RIGIDLY
    /// (`snap_to`), because a layout change is not a user-visible transition
    /// and a 150ms slide chasing a continuous drag would both look like a bug
    /// and accumulate ease lag. Without this the indicator would strand at the
    /// rect captured under the OLD geometry (the only re-target path was the
    /// selection-change branch). `Cell` (`Rect: Copy`) — `&self` paint mutates.
    last_target: Cell<Option<Rect<Visual>>>,
    /// Cached per-segment rects from the most recent layout pass.
    /// Indexed by segment position. Written by `paint()`.
    prepared_segments: Rc<openapp_widget::PreparedGeometry<Rc<Vec<Rect<Visual>>>>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
    /// The segment band under the live pointer (`MouseMove` hit-test), or
    /// `None` when the pointer is outside / unknown. Scopes the
    /// hover/pressed wash to ONE segment instead of the whole control; a
    /// Signal so the wash tracks pointer movement across bands (paint
    /// subscribes via `.get()`).
    items: openapp_widget::ItemPointerState<usize>,
    /// Whether the indicator has been initial-snapped. Pre-snap, the
    /// next paint calls `snap_to` (no slide); post-snap, paint calls
    /// `animate_to` on `selected` change.
    snapped_initial: Cell<bool>,
    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// **`ControlSize` (default [`ControlSize::Medium`]).**
    /// Scales the control's intrinsic height + per-segment base width.
    control_size: ControlSize,
    /// Flat-toolbar styling — the ONE [`StyleSlots`] carrier behind the
    /// shared [`Styleable`] surface. Any explicitly-set slot opts the
    /// CONTAINER out of the hardcoded palette chrome (bg + hover/press wash
    /// + focus ring) and renders via
    /// [`resolve_style_slots`](openapp_style::resolve_style_slots) over the
    /// palette-derived fallback (the styled-paint contract;
    /// explicit-wins makes this the per-widget escape hatch inside a
    /// `with_theme` scope). Default-empty ⇒ the byte-identical fast path.
    slots: StyleSlots<StyleProps>,
    /// **Disabled state (reactive).** A `.disabled(true)` control IGNORES
    /// all activation — pointer AND keyboard — and paints the 0.5 disabled
    /// dim. The signal folds into the paint READ-side
    /// (`psr.disabled || is_disabled.get()`, the Chip shape) — never written
    /// into the pseudo-state sidecar, whose DISABLED bit stays runtime-owned.
    /// Mirrors the sibling `RadioGroup::is_disabled`
    /// (radio.rs) / `Chip::is_disabled` / `Button`'s
    /// `impl Into<MaybeSignal<bool>>` surface. Default
    /// `MaybeSignal::value(false)`.
    is_disabled: MaybeSignal<bool>,
}

fn segment_geometry(
    count: usize,
    direction: openapp_geo::LayoutDirection,
    bounds: Rect<Local>,
) -> Vec<Rect<Visual>> {
    (0..count)
        .map(|index| {
            direction.visual(
                bounds,
                bounds.grid_cell(count, 1, index, 0).unwrap_or_default(),
            )
        })
        .collect()
}

impl<T: Clone + Eq + 'static> SegmentedControl<T> {
    fn segment_regions(&self) -> Rc<Vec<Rect<Visual>>> {
        self.prepared_segments
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    fn current_target(&self) -> Option<Rect<Visual>> {
        let selected = self.selected.get();
        let index = self
            .segments
            .iter()
            .position(|segment| segment.value == selected)
            .unwrap_or(0);
        self.segment_regions().get(index).copied()
    }

    /// Reconcile the retained presentation animation at the existing explicit
    /// preparation boundary. Current geometry itself is a read-only derivation.
    /// `motion` is the preparing cascade's scale; a selection
    /// change eases over its `Feedback` role.
    fn prepare_state(&self, motion: openapp_style::MotionScale) {
        let rects = self.segment_regions();
        if rects.is_empty() {
            return;
        }
        let selected_val = self.selected.get();
        let target_rect = self.current_target().expect("nonempty segment target");

        // Construct the presentation animation on first preparation.
        let mut indicator_slot = self.indicator.borrow_mut();
        if indicator_slot.is_none() {
            let a = motion_animated::<Rect<Visual>>(target_rect);
            // Snap to the initial target so paint sees the right
            // rect immediately (no spurious slide from Rect::ZERO).
            a.snap_to(target_rect);
            *indicator_slot = Some(a);
            self.snapped_initial.set(true);
            *self.last_selected.borrow_mut() = Some(selected_val.clone());
            self.last_target.set(Some(target_rect));
        } else {
            // Subsequent preparations: detect selected-change and kick
            // animate_to. Compare against the last-seen value.
            let same_as_last = self
                .last_selected
                .borrow()
                .as_ref()
                .map(|prev| prev == &selected_val)
                .unwrap_or(false);
            if !same_as_last {
                // SELECTION change → ease to the new segment over the
                // `Feedback` motion role (card `w3-25`; the cascade's scale).
                if let Some(a) = indicator_slot.as_ref() {
                    a.animate_to_with(
                        target_rect,
                        openapp_style::defaults::motion(
                            &motion,
                            openapp_style::defaults::MotionRole::Feedback,
                        ),
                    );
                }
                *self.last_selected.borrow_mut() = Some(selected_val.clone());
                self.last_target.set(Some(target_rect));
            } else {
                // G68 — SELECTION held, but a pure LAYOUT change (the control
                // was moved or resized) can have shifted `target_rect` off the
                // rect the animation is parked on. The old code only re-
                // targeted on a selection change, so the indicator stranded at
                // the OLD geometry forever (`settle` never converged it). Re-
                // target RIGIDLY here: a layout change is not a user-visible
                // transition, and snapping (rather than sliding) keeps a
                // continuous drag lag-free and native-feeling. No-op when the
                // target is unchanged, so a static control never re-snaps.
                let target_moved = self
                    .last_target
                    .get()
                    .map(|prev| prev != target_rect)
                    .unwrap_or(true);
                if target_moved {
                    if let Some(a) = indicator_slot.as_ref() {
                        a.snap_to(target_rect);
                    }
                    self.last_target.set(Some(target_rect));
                }
            }
        }
    }

    /// **The intrinsic size.** The UNCONSTRAINED intrinsic
    /// size: 80px per segment (min 1) × 28px. Theme- and width-independent
    /// (constants × the segment count), so it is the pre-measure both
    /// [`Renderable::layout`] (then `c.constrain`'d) and the leaf-size door
    /// ([`Widget::intrinsic_size`], via the themed size) read.
    fn natural_size(&self) -> Size {
        // Phase 6.2 (icon-sweep B, card p62-09) — each segment carrying a
        // leading glyph reserves an extra `icon_box + gap` so the glyph
        // never clips the centered label (the P3.5.1 clip-class invariant:
        // reserve, do not overlap). A text-only segment is unchanged (80px).
        //
        // segmented_control-2 FIX (two coupled defects):
        //
        //  (1) Smearing — `paint()` distributes the control width UNIFORMLY
        //      (`seg_width = bounds.size.width / count`, no variable rects),
        //      so reserving only `icon_reservation * icon_segments` (the
        //      total) split the per-icon reservation `M/N` across ALL
        //      segments: an icon segment received only `icon_reservation*M/N`
        //      of the `icon_reservation` it needs, and its centered
        //      `icon_box + gap + label` block could still overflow its cell
        //      (spilling the glyph LEFT past the segment edge). Because the
        //      distribution is uniform, the reservation must be uniform too:
        //      reserve `icon_reservation` on EVERY segment whenever ANY
        //      segment carries an icon, so that after the even split each
        //      cell clears the worst-case icon block.
        //
        //  (2) Constant mismatch — `paint()` sizes the real glyph from
        //      `button_icon_box(ctx.theme.font_size)`, and the default
        //      `ComputedStyle.font_size` / `Theme.font_size_body` is `14.0`
        //      (computed.rs:111). The old `button_icon_box(13.0)` under-
        //      reserved by exactly 1px/segment at the default theme. Use the
        //      same `14.0` the paint loop resolves to so intrinsic and paint
        //      agree (`intrinsic_size` cannot read `ctx`; `14.0` is the
        //      design default, and the gap is the baseline ramp's — the
        //      themed measure below reads the cascade's ramp).
        let any_icon = self.segments.iter().any(|s| s.icon.is_some());
        let icon_reservation = if any_icon {
            crate::button::button_icon_box(14.0)
                + openapp_style::defaults::icon_label_gap(&openapp_style::SpacingScale::baseline())
        } else {
            0.0
        };
        // WIDGETS.md §35 `size` (ControlSize) scales the height + per-segment
        // base width (card `w3-24`: the height is the size's type step × the
        // density; here at the stock scale and the regular density).
        let (seg_height, base_width) = self.control_size.theme_blind_metrics();
        Size {
            width: (base_width + icon_reservation) * self.segments.len().max(1) as f32,
            height: seg_height,
        }
    }

    fn themed_intrinsic_size(&self, theme: &openapp_style::ComputedStyle) -> Size {
        let mut floor = self.natural_size();
        // Card `w3-24` — the band is the size's type step × the cascade's
        // density; a label taller than the band still fits (its own height,
        // not its padding, is the floor — the density decides the breathing
        // room, as on every row host).
        floor.height = self.control_size.metrics(theme).0;
        let font_size = crate::typography::font_size(theme, theme.type_scale.body, None);
        let mut max_width: f32 = 0.0;
        for seg in &self.segments {
            let label = crate::typography::label_size(theme, &seg.label.get(), font_size);
            let icon = if seg.icon.is_some() {
                crate::button::button_icon_box(font_size) + crate::button::icon_label_gap(theme)
            } else {
                0.0
            };
            let padding = openapp_geo::ContentInsets::new(
                openapp_style::defaults::segment_padding(&theme.spacing),
            );
            let width = label.width + icon + padding.horizontal();
            max_width = max_width.max(width);
            // Card `w3-24` — the label alone floors the band; the band is
            // the size's step × the density.
            floor.height = floor.height.max(label.height);
        }
        floor.width = floor.width.max(max_width * self.segments.len() as f32);
        floor
    }

    /// Construct an empty SegmentedControl bound to `selected`.
    /// Append segments via [`Self::segment`].
    pub fn new(selected: impl Into<SignalBinding<T>>) -> Self {
        let selected: SignalBinding<T> = selected.into();
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            segments: Vec::new(),
            selected,
            indicator: Rc::new(RefCell::new(None)),
            last_selected: Rc::new(RefCell::new(None)),
            last_target: Cell::new(None),
            prepared_segments: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            items: openapp_widget::ItemPointerState::new(),
            snapped_initial: Cell::new(false),
            geometry_bounds: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            control_size: ControlSize::Medium,
            slots: StyleSlots::default(),
            is_disabled: MaybeSignal::value(false),
        }
    }

    /// Access the authoritative selection signal; clones share the same state.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> ReadSignal<T> {
        self.selected.read_only()
    }

    /// Disable the control (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive), mirroring `RadioGroup::disabled` (radio.rs) /
    /// `Chip::disabled` / `Button::disabled`. A `.disabled(true)` control
    /// IGNORES all activation (pointer + keyboard) and paints the 0.5
    /// disabled dim. Returns `self` for chaining.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Append a segment with the given value + label.
    pub fn segment(
        mut self,
        value: T,
        label: impl Into<openapp_widget::MaybeSignal<String>>,
    ) -> Self {
        self.segments.push(Segment::new(value, label));
        self
    }

    /// Append a fully-constructed [`Segment`] (with optional
    /// accessibility-label override).
    pub fn segment_full(mut self, seg: Segment<T>) -> Self {
        self.segments.push(seg);
        self
    }

    /// Append a segment with a leading glyph AND a text label. The `icon`
    /// paints LEADING of the
    /// centered label; the segment's content measurement reserves
    /// `icon_box + gap` so the glyph never clips the label. Mirrors the
    /// documented surface. The `Icon` is moved in by value
    /// (it is `Debug`-but-NOT-`Clone`).
    pub fn segment_with_icon(
        mut self,
        value: T,
        icon: impl Into<openapp_paint::Icon>,
        label: impl Into<openapp_widget::MaybeSignal<String>>,
    ) -> Self {
        let mut seg = Segment::new(value, label);
        seg.icon = Some(icon.into());
        self.segments.push(seg);
        self
    }

    /// Append an icon-only segment.
    /// The visual label is empty; `accessibility_label` is set so the
    /// segment stays named for AT clients (the icon is a visual
    /// affordance on top of an already-labeled segment). Mirrors the
    /// documented surface.
    pub fn segment_icon_only(
        mut self,
        value: T,
        icon: impl Into<openapp_paint::Icon>,
        accessibility_label: impl Into<openapp_widget::MaybeSignal<String>>,
    ) -> Self {
        let mut seg = Segment::new(value, "");
        seg.icon = Some(icon.into());
        seg.accessibility_label = Some(accessibility_label.into());
        self.segments.push(seg);
        self
    }

    //
    // The surviving WIDGETS.md §35 size signature remains spelled verbatim
    // for the c78 source-presence guard in spec_red_widgets-catalog-controls_4:
    //   pub fn size (self , size : ControlSize) -> Self;    // Small, Medium, Large

    /// **The `size` builder.** Set the [`ControlSize`]
    /// (`Small` / `Medium` / `Large`); scales the control's intrinsic height
    /// + per-segment base width. Returns `self` for chaining.
    pub fn size(mut self, size: ControlSize) -> Self {
        self.control_size = size;
        self
    }

    /// Number of segments currently configured.
    ///
    /// **Crate-private.** The widget's own `layout` + `paint` bodies read
    /// `self.segments.len()` directly; a crate-local `#[cfg(test)] mod
    /// tests` unit test below witnesses the structural append contract via
    /// this accessor. The `#[allow(dead_code)]` is because the only
    /// same-crate caller is the test-mode mod; a lib-mode build sees no
    /// caller.
    #[allow(dead_code)]
    pub(crate) fn segment_count(&self) -> usize {
        self.segments.len()
    }

    /// Cached indicator rect for tests — returns the indicator's
    /// signal value at this moment. Returns `None` before the first
    /// paint pass.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn indicator_rect_for_test(&self) -> Option<Rect<Visual>> {
        self.indicator
            .borrow()
            .as_ref()
            .map(|a| a.value_signal().peek())
    }

    /// Test-only — clone the shared `Rc` handle to the lazily-constructed
    /// [`Animated<Rect<Visual>>`] indicator slot.
    ///
    /// The indicator is constructed inside the first `paint()` pass and
    /// stored behind an `Rc<RefCell<Option<..>>>`, so a test that consumes
    /// the `SegmentedControl` into a [`openapp_widget::WidgetApp`] (moving
    /// it into the arena) loses its `&self` handle. Cloning the shared `Rc`
    /// BEFORE the move lets a through-runtime / `HeadlessHarness` test read
    /// the SAME animated rect the production paint path drives — needed by
    /// the app-draw-seam regression witness that the paint-created
    /// `Animated` actually rides `Runtime::advance_animations`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn indicator_handle_for_test(&self) -> Rc<RefCell<Option<Animated<Rect<Visual>>>>> {
        Rc::clone(&self.indicator)
    }

    /// Is the indicator currently animating? Returns `false` pre-
    /// construction (before the first paint).
    /// Test observer, not app API.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn indicator_is_animating(&self) -> bool {
        self.indicator
            .borrow()
            .as_ref()
            .map(|a| a.is_animating())
            .unwrap_or(false)
    }

    /// Index of the currently-selected segment — the one whose `value ==
    /// selected.peek()` — or `0` when the bound value matches no segment
    /// (mirrors the arrow-roving seed convention of `RadioGroup`). Non-
    /// subscribing (`peek`): the selection path registers no subscription
    /// edge (paint owns the repaint edge via `selected.get()`).
    fn current_index(&self) -> usize {
        let cur = self.selected.peek();
        self.segments
            .iter()
            .position(|s| s.value == cur)
            .unwrap_or(0)
    }

    /// Select segment `idx` through the shared no-op-gated write path (the
    /// RadioGroup convention, radio.rs). Out-of-range `idx` and re-
    /// selecting the already-selected segment are BOTH no-ops (no
    /// `selected.set`). `peek()` (non-subscribing) for the
    /// current-value read — the selection path must register no subscription
    /// edge (paint owns the repaint edge via `selected.get()`).
    ///
    /// **Load-bearing.** Both the `MouseUp` and `KeyDown` arms of
    /// [`Widget::handle`] (and [`Self::select_for_test`]) funnel through this
    /// single write; it is the one `self.selected.set_if_changed(..)` the pointer +
    /// keyboard selection witnesses observe.
    fn select_index(&self, idx: usize) {
        let Some(seg) = self.segments.get(idx) else {
            return;
        };
        let new_value = seg.value.clone();
        if self.selected.peek() == new_value {
            return;
        }
        self.selected.set_if_changed(new_value.clone());
    }

    /// Test-only: synthesize a click on segment `idx`. Used to
    /// drive the indicator-slide without going through
    /// the full event-dispatch pipeline. Delegates to the shared no-op-gated
    /// `Self::select_index` path the production arms use.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn select_for_test(&self, idx: usize) {
        self.select_index(idx);
    }

    /// Test-only — clone the shared `Rc` handle to the per-segment layout
    /// rects vector, mirroring [`Self::indicator_handle_for_test`]. A test
    /// that consumes the control into a [`openapp_widget::WidgetApp`] loses
    /// its `&self`, so the layout-relocation witnesses clone this handle
    /// BEFORE the move to read the SAME segment geometry the paint path
    /// resolves each frame (the live oracle the indicator must track).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn segment_rects_handle_for_test(&self) -> Rc<dyn Fn() -> Option<Rc<Vec<Rect<Visual>>>>> {
        let prepared = self.prepared_segments.clone();
        Rc::new(move || prepared.get())
    }

    /// Cached segment rect for tests. Returns the rect from the most
    /// recent layout pass.
    ///
    /// **cfg-gated __test-support API.** Name literally ends
    /// `_for_test`; the framework's `#[cfg(any(test, feature = "__test-support"))]`
    /// convention applies.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn segment_rect_for_test(&self, idx: usize) -> Option<Rect<Committed>> {
        // The accessor's contract is the WINDOW-SPACE band paint drew (the rect
        // the pointer hit-test resolves against). The internal `segment_rects`
        // cache is stored widget-LOCAL (origin zero) since b46801d00, so fold in
        // the committed origin here to reconstruct the window-space rect callers
        // expect. D6 — folds the committed origin when bound; an UNBOUND control
        // folds origin zero (its `segment_rects` are already local), preserving
        // the "None before the first paint" contract. The R2 `cached_bounds`
        // origin fallback was removed; a test asserting window-space rects for a
        // non-zero-origin control must `common::prepare_widget_geometry` first.
        let _committed = self.geometry_bounds.peek()?;
        self.prepared_segments
            .get()?
            .get(idx)
            .map(|r| self.geometry_bounds.to_committed_visual_rect(*r))
    }
}

/// Shorthand free fn — equivalent to [`SegmentedControl::new`].
pub fn segmented_control<T: Clone + Eq + 'static>(
    selected: impl Into<SignalBinding<T>>,
) -> SegmentedControl<T> {
    let selected: SignalBinding<T> = selected.into();
    SegmentedControl::new(selected)
}

impl<T: Clone + Eq + 'static> Renderable for SegmentedControl<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let count = self.segments.len();
        if count == 0 {
            return;
        }
        let style = self.paint_style(ctx);
        self.paint_fill(ctx, bounds, &style);
        self.paint_ring(ctx, bounds, &style);

        // ── 2. Compute per-segment rects ────────────────────────
        // Every segment keeps its equal grid_cell share of the control width;
        // preparation mirrors those same bands for RTL before caching them.
        //
        // D6 — the prepared band cache is owned by `prepare_geometry` (which
        // also drives the indicator animation via `prepare_state`). The mounted
        // runtime ALWAYS runs `prepare_geometry` before it paints (revision-
        // gated on the signal clock, so a `selected` write re-walks and the
        // animation re-targets); the testkit's `paint_into_mock` prepares first
        // too. The R2 paint-time recompute (`self.prepare_state(..)`) was a
        // production-dead, fixture-live fallback that quietly hid an unprepared
        // paint — it is removed. Paint now READS the prepared cache and is LOUD
        // in debug when it is empty for a non-empty control (a raw
        // `Renderable::paint` that skipped preparation).
        let regions = self.segment_regions();
        assert_eq!(
            regions.len(),
            count,
            "segment geometry must match declarations"
        );
        let rects: Vec<_> = regions
            .iter()
            .map(|rect| {
                crate::prepared_paint::visual_rect(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_segments.is_reactive(),
                    *rect,
                )
            })
            .collect();
        self.paint_wash(ctx, bounds, &rects, &style);
        let selected_idx = self.paint_mark(ctx, bounds, &rects, &style);
        self.paint_label(ctx, &rects, selected_idx, &style);
    }
}

/// The segmented control paint body's resolved cascade.
struct SegmentedPaintStyle {
    /// The stock pack (the ring's armed reach reads it).
    fallback: openapp_style::StyleSlots,
    /// The whole control: its fill, radius, ring and inactive label ink.
    track: openapp_style::ComputedStyle,
    /// The segment under a LIVE pointer (`None` while idle).
    washed: Option<openapp_style::ComputedStyle>,
    /// The selected segment's pill and its label ink.
    pill: openapp_style::ComputedStyle,
    disabled: bool,
}

// Card `w3-28c` — the layers `Renderable::paint` runs, in order (the
// paint-body convention: style → fill → ring → wash → mark → label).
impl<T: Clone + Eq + 'static> SegmentedControl<T> {
    /// The paint body's cascade (the paint-body convention's
    /// `paint_style`). OWNS the ONE pseudo-state read and the ONE item
    /// resolution (track, pointer wash, selected pill).
    fn paint_style(&self, ctx: &PaintCtx<'_>) -> SegmentedPaintStyle {
        // OWNER RULING #3 (A3-03) — ONE pseudo-state view for the whole paint
        // body: palette, dim layer and `chrome_overlay` wash suppression read
        // the same bits. DISABLED is the runtime's (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor, produced before paint).
        let psr = crate::pseudo_state_paint::read_pseudo_state(ctx);
        // P4.22 §3.4 AP#15 BINDING (HOVER/PRESSED) + AP#11 (FOCUS/DISABLED) —
        // THE resolved pseudo state for this paint body.
        let disabled = psr.disabled();
        let pointer = self.items.pointer_signal().get();
        // ── 1. Container background ─────────────────────────────
        // styleable-adoption family 1 — ONE path. The control used to keep a
        // bespoke palette chrome beside the resolver and switch between them
        // on `declares_painted_style()`; the stock pack
        // (`defaults::segmented_control_slots`) now IS that chrome, so every
        // control resolves, styled or not.
        //
        // A segmented control paints THREE surfaces whose states differ, so it
        // resolves each reading once (the `Checkbox` / `Switch` pattern):
        //
        // * `track`  — the whole control: its fill, its radius, its focus ring
        //              and the group opacity `:disabled` resolves to. NO
        //              pointer state: a hover belongs to ONE segment.
        // * `washed` — the segment under the LIVE pointer, resolved only while
        //              a pointer state is live.
        // * `pill`   — the SELECTED segment, resolved through the `selected`
        //              slot. This is what retired `indicator_style`.
        //
        // The split is the ONE item resolver every item host shares
        // (`openapp_widget::ItemSurfaces`, family 4).
        let fallback = openapp_style::defaults::segmented_control_slots(ctx.app_theme());
        // `active` and `pressed` are DIFFERENT arena bits — the held-pointer
        // axis the resolver's `:active` slot consumes, and the button-down
        // axis. Collapsing them makes `.active_style(..)` a silent no-op under
        // a real press, which is what the end-to-end slot sweep is for.
        let openapp_widget::ItemSurfaces {
            base: track,
            pointer: washed,
            selected: pill,
            ..
        } = openapp_widget::ItemSurfaces::resolve(
            &ctx.theme,
            &self.slots,
            &fallback,
            AccessibilityPreferences::default(),
            PseudoStates::new()
                .with_hover(pointer.hovered.is_some() && !disabled)
                .with_focus(psr.focused())
                .with_focus_visible(psr.focus_ring())
                .with_active(pointer.active.is_some() && !disabled)
                .with_disabled(disabled)
                .with_pressed(pointer.active.is_some() && psr.pressed() && !disabled),
        );
        SegmentedPaintStyle {
            fallback,
            track,
            washed,
            pill,
            disabled,
        }
    }

    /// Disabled dims the WHOLE control (track, pill, labels) in ONE layer
    /// — the runtime's state layer (`state_opacity` below),
    /// not a bracket in this body.
    /// THE resolved-surface sequence — the track's own box.
    /// No border: this control rejects `StyleTarget::Border` and its pack
    /// declares none, so the sequence emits the single fill it always did.
    ///
    /// `paint_fill`: the track's own box.
    fn paint_fill(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<Committed>,
        style: &SegmentedPaintStyle,
    ) {
        let track = &style.track;
        openapp_widget::paint_resolved_surface(
            ctx,
            bounds,
            track.corner_radius,
            &openapp_widget::ResolvedSurface::of(track, ctx.app_theme()).without_border(),
        );
    }

    /// focus-outline — the resolved slot stack's ring (its `focus` slot
    /// falls back to the stock keyboard ring through the pack).
    ///
    /// `paint_ring`: painted right after the track fill, under
    /// the wash and the pill (this widget's own order).
    fn paint_ring(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<Committed>,
        style: &SegmentedPaintStyle,
    ) {
        let track = &style.track;
        let fallback = &style.fallback;
        self.effects.paint_outline(
            ctx,
            bounds,
            track.corner_radius,
            track.outline(ctx.app_theme()),
            openapp_style::armed_outline_reach(&self.slots, fallback),
        );
    }

    /// HOVER/PRESSED wash, scoped to the segment under the
    /// live ItemHost pointer. A pseudo bit without an item produces no wash.
    ///
    /// styleable-adoption family 1: the wash is now the resolved `hover` /
    /// `active` slot's own background, so a caller's `.hover_style(..)`
    /// REPLACES the stock wash instead of painting underneath it — and it
    /// shades the hovered SEGMENT, which is what the coordinator's ruling
    /// calls the per-segment resolve.
    ///
    /// The pointer wash (the convention's fill layer, kept
    /// apart because this widget paints it OVER its ring). OWNS the paint
    /// SUBSCRIPTION on the hovered segment band.
    fn paint_wash(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<Committed>,
        rects: &[openapp_geo::space::Rect<Committed>],
        style: &SegmentedPaintStyle,
    ) {
        let pointer = self.items.peek();
        let surfaces = openapp_widget::ItemSurfaces::new(
            style.track.clone(),
            style.washed.clone(),
            style.pill.clone(),
        );
        for (index, rect) in rects.iter().enumerate() {
            let (hovered, active) = pointer.of(&index);
            // The animated pill remains the selection marker; this door owns its pointer band.
            openapp_widget::paint_item(
                ctx,
                *rect,
                style.track.corner_radius,
                openapp_widget::ItemState::default()
                    .with_hovered(hovered && !style.disabled)
                    .with_active(active && !style.disabled)
                    .with_disabled(style.disabled),
                &surfaces,
                |_| {},
            );
        }
    }

    /// ── 4. Paint indicator overlay ─────────────────────────
    /// styleable-adoption family 1 — the pill IS the `selected` slot: its
    /// fill and its radius come out of the resolve above, so
    /// `.selected_style(..)` reaches both. The slide animation + 2px inset
    /// are presentation-invariant.
    /// Slight inset so the indicator doesn't touch the
    /// container's outer edge.
    ///
    /// `paint_mark`: the selection pill at the animated
    /// indicator rect. OWNS the paint SUBSCRIPTIONS on `selected` and on the
    /// indicator animation; returns the selected segment's index.
    fn paint_mark(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<Committed>,
        rects: &[openapp_geo::space::Rect<Committed>],
        style: &SegmentedPaintStyle,
    ) -> usize {
        let pill = &style.pill;
        // ── 3. Indicator (D2 — Animated<Rect<Visual>>) ────────────────
        // fix61 #3 (HIGH) — read via `.get()` so the painting widget's
        // tracking entry (pushed by `paint_subtree`) registers a PaintOnly
        // subscription edge on `selected`. Pre-fix this was `.peek()`, so an
        // external / programmatic `selected.set_if_changed(..)` did NOT mark the control
        // paint-dirty and the indicator was left stale at the previously-
        // painted segment. Mirrors the combobox #REACT-2 fix (combobox.rs:302)
        // and every sibling radio/checkbox/switch which reads its bound state
        // via `.get()`.
        let selected_val = self.selected.get();
        let selected_idx = self
            .segments
            .iter()
            .position(|segment| segment.value == selected_val)
            .unwrap_or(0);
        let target_rect = rects.get(selected_idx).copied().unwrap_or(bounds);
        let indicator_slot = self.indicator.borrow();
        // Read the current animated indicator rect — this is the
        // load-bearing subscription that makes the widget re-paint
        // on every animation tick.
        let indicator_rect = indicator_slot
            .as_ref()
            .map(|a| {
                crate::prepared_paint::visual_rect(
                    ctx,
                    &self.geometry_bounds,
                    self.prepared_segments.is_reactive(),
                    a.value_signal().get(),
                )
            })
            .unwrap_or(target_rect);
        drop(indicator_slot);

        let inset_indicator = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(
                indicator_rect.origin.x + 2.0,
                indicator_rect.origin.y + 2.0,
            ),
            size: Size {
                width: (indicator_rect.size.width - 4.0).max(0.0),
                height: (indicator_rect.size.height - 4.0).max(0.0),
            },
        };
        openapp_widget::paint_resolved_surface(
            ctx,
            inset_indicator,
            pill.corner_radius,
            &openapp_widget::ResolvedSurface::of(pill, ctx.app_theme()).without_border(),
        );
        selected_idx
    }

    /// `paint_label`: each segment's label (+ optional leading
    /// glyph) in the ink of the surface it sits on. OWNS the segment labels'
    /// paint SUBSCRIPTIONS.
    fn paint_label(
        &self,
        ctx: &mut PaintCtx<'_>,
        rects: &[openapp_geo::space::Rect<Committed>],
        selected_idx: usize,
        style: &SegmentedPaintStyle,
    ) {
        let SegmentedPaintStyle {
            ref track,
            ref pill,
            ..
        } = *style;
        let font_size = crate::typography::font_size(&ctx.theme, ctx.theme.type_scale.body, None);
        // styleable-adoption family 1 — each segment's label takes the ink of
        // the surface it actually sits on: the SELECTED one sits on the pill,
        // every other one on the track. Pre-card both read the track's ink,
        // which is why a theme with a coloured `secondary` track (white
        // `on_secondary`) painted the selected label white ON the white pill —
        // an unreadable selection nobody could override, because the ink was
        // not a slot. The stock themes ink both roles identically, so no stock
        // pixel moves.
        let selected_ink = pill.ink(ctx.app_theme());
        let inactive_ink = track.ink(ctx.app_theme());
        for (i, seg) in self.segments.iter().enumerate() {
            let label_color = if i == selected_idx {
                selected_ink
            } else {
                inactive_ink
            };
            let r = rects[i];
            let paragraph = crate::typography::paragraph(
                &ctx.theme,
                ctx.direction,
                &seg.label.get(),
                font_size,
                label_color,
            );
            let intr = paragraph.intrinsic_size();

            // Phase 6.2 (icon-sweep B, card p62-09) — per-segment leading
            // glyph. When `seg.icon` is `Some`, the centered content block
            // becomes `icon_box + gap + label_width`: the glyph paints at
            // the block's left edge and the label shifts right by
            // `icon_box + gap`. The combined block is centered so the
            // glyph never clips the label (the segment width already
            // reserves `icon_box + gap` in `intrinsic_size`). When `None`,
            // the label paints centered exactly as before — byte-identical.
            // Mirrors `Button::icon`'s rasterize → `draw_image` →
            // label-shift idiom (button.rs:1668-1707).
            if let Some(icon) = seg.icon.as_ref() {
                let icon_box = crate::button::button_icon_box(font_size);
                let gap = crate::button::icon_label_gap(&ctx.theme);
                let block_w = icon_box + gap + intr.width;
                let block_x = r.origin.x + (r.size.width - block_w) * 0.5;
                let icon_dest = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        block_x,
                        r.origin.y + (r.size.height - icon_box) * 0.5,
                    ),
                    size: Size {
                        width: icon_box,
                        height: icon_box,
                    },
                };
                if let Some(image) = icon.rasterized_image_or_tinted(
                    icon_box,
                    icon_box,
                    ctx.scale_factor,
                    openapp_paint::IconInk::inherited(label_color),
                ) {
                    ctx.painter.draw_image(&image, icon_dest);
                }
                let label_x = block_x + icon_box + gap;
                let band = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(label_x, r.origin.y),
                    size: Size {
                        width: (r.origin.x + r.size.width - label_x).max(0.0),
                        height: r.size.height,
                    },
                };
                ctx.painter.draw_paragraph(
                    &paragraph,
                    paragraph.origin_in(band, TextBox::CapBand, Alignment::CenterLeft),
                );
            } else {
                ctx.painter.draw_paragraph(
                    &paragraph,
                    paragraph.origin_in(r, TextBox::CapBand, Alignment::Center),
                );
            }
        }
    }
}

/// Flat-toolbar styling — `SegmentedControl` adopts the shared [`Styleable`]
/// surface (`.style()` / `.hover_style()` / `.focus_style()` /
/// `.active_style()` / `.selected_style()` / `.disabled_style()` write the
/// widget's one [`StyleSlots`] carrier), resolved over
/// [`openapp_style::defaults::segmented_control_slots`].
///
/// The slots are read PER SURFACE, which is what retired the two domain parts
/// this control used to carry: `.selected_style(..)` is the sliding PILL (it
/// replaced `indicator_style`), the base slot's `color` is the non-selected
/// label ink (it replaced `inactive_label_style`), and `.hover_style(..)` /
/// `.active_style(..)` shade the ONE segment under the pointer.
impl<T: Clone + Eq + 'static> Styleable for SegmentedControl<T> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Its track fill, corner radius and focus ring, in every pseudo-state
        // — the persistent ON state included, which is this control's sliding
        // PILL (card `styleable-adoption`); no padding, border band or shadow
        // of its own.
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Border | StyleTarget::Shadow
        )
    }
}

impl<T: Clone + Eq + 'static> openapp_widget::Sizable for SegmentedControl<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<T: Clone + Eq + 'static> openapp_widget::Accessible for SegmentedControl<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<T: Clone + Eq + 'static> SegmentedControl<T> {
    fn item_rects(&self) -> Rc<[openapp_geo::space::Rect<Committed>]> {
        self.segment_regions()
            .iter()
            .map(|rect| self.geometry_bounds.to_committed_visual_rect(*rect))
            .collect::<Vec<_>>()
            .into()
    }
}

impl<T: Clone + Eq + 'static> crate::item_choice::ItemChoice for SegmentedControl<T> {
    fn pointer(&self) -> &openapp_widget::ItemPointerState<usize> {
        &self.items
    }
    fn count(&self) -> usize {
        self.segments.len()
    }
    fn rects(&self) -> Rc<[openapp_geo::space::Rect<Committed>]> {
        self.item_rects()
    }
    fn disabled(&self) -> bool {
        self.is_disabled.get()
    }
    fn axis(&self) -> openapp_geo::Orientation {
        openapp_geo::Orientation::Horizontal
    }
    fn current(&self) -> usize {
        self.current_index()
    }
    fn choose(&self, index: usize) {
        self.select_index(index);
    }
    fn wraps(&self) -> bool {
        false
    }
}

impl<T: Clone + Eq + 'static> Widget for SegmentedControl<T> {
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
        // A pointer rung's BACKGROUND is the hovered / pressed SEGMENT's band
        // (resolved for that part in paint); its OPACITY is the node's — the
        // whole control composites at it while a segment is under the
        // pointer, as it does for focus and disabled. Before this the node
        // saw focus + disabled only, and a declared hover / active opacity
        // reached nothing.
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::segmented_control_slots(theme),
            crate::pseudo_state_paint::selected_states(state, false),
        )
    }

    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        if ctx.detached_frame().is_some() {
            if !self.prepared_segments.is_reactive() {
                self.prepared_segments
                    .set_detached(Rc::new(segment_geometry(
                        self.segments.len(),
                        ctx.direction,
                        Rect::<Local> {
                            origin: Point::ZERO,
                            size: bounds.size,
                        },
                    )));
            }
            self.prepare_state(ctx.theme.motion);
        } else {
            self.prepare_state(ctx.theme.motion);
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let count = self.segments.len();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.prepared_segments, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            let bounds = bounds.get()?;
                            let direction = inputs.direction()?;
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            Some(Rc::new(segment_geometry(
                                count,
                                direction,
                                Rect::<Local> {
                                    origin: Point::ZERO,
                                    size: bounds.size,
                                },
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
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        crate::item_choice::handle(self, ctx, event)
    }

    fn is_focusable(&self) -> bool {
        true
    }

    /// SegmentedControl consents to keyboard activation — Space/Enter (and the
    /// Arrow/Home/End roving keys handled in [`Widget::handle`]) on a focused
    /// control drive the runtime's keyboard pressed state (visual) AND reach
    /// the KeyDown arm (the selection move). Same activation-consent contract as
    /// [`crate::Button`] / [`crate::RadioGroup`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// Its band is `[intrinsic, intrinsic]`: the segments' own width
    /// is the floor (a declared `.width(..)` below it gets the floor; a
    /// `.min_width(..)` wins) and the preferred width; a stretching parent
    /// fills it.
    ///
    /// The height twin: its size's height (Standard 28) is the
    /// minimum height.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let own = self.themed_intrinsic_size(cascade);
        crate::flex_helper::floor_min_height(
            crate::flex_helper::floor_min_width(
                self.layout_style().resolve_spacing(&cascade.spacing),
                own.width,
            ),
            own.height,
        )
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "SegmentedControl"
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// The control's intrinsic (80px ×
    /// segment count × 28px, widened to its labels) sources its first-class
    /// connected-tree size from a width-independent measure. It is its width
    /// when the parent gives none and its MINIMUM (`layout_style_resolved`);
    /// a stretching or tight parent at or above it fills the control.
    // U5-17: a width-independent leaf declares only the constant shorthand.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(self.themed_intrinsic_size(ctx.theme()).into())
    }

    /// **fix61 #6 — DAMAGE-COMPLETE paint-overflow outset.** The keyboard
    /// focus ring sits OUTSIDE the container (focus-outline). The retained
    /// outline reach (armed with every ring the control can paint, unioned
    /// with the ring painted last frame — `SurfacePaintState::paint_outline`)
    /// re-covers the ring band on every focus change, so a blur leaves no
    /// stale ghost under partial repaint.
    fn paint_overflow(&self) -> Insets {
        self.effects.outline_reach()
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        self.effects.painted_outline_reach()
    }

    /// **`AxRole::TabList` container, NS-tier.** Built by
    /// `crate::collection_a11y::container_node` and published by default (a
    /// segmented control is a collection; its per-segment `Tab` items realize
    /// through it): no name — a declared `.accessibility_label(..)` is folded
    /// by the runtime — and never `selected`; the selected segment is the one
    /// `Tab` item ([`Self::accessibility_items`]) carrying `selected`, named
    /// from its [`Segment::accessibility_label`] (else its visual label). The
    /// disabled bit is folded by the runtime. The opt-out is
    /// `.accessibility_hidden()`.
    //
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(crate::collection_a11y::container_node(
            openapp_a11y::AxRole::TabList,
            None,
        ))
    }

    /// **container-item-nodes (a11y-airtight) — per-segment `Tab` children BY
    /// DEFAULT.** Each segment publishes as a `Tab` node carrying the live
    /// selected verdict + its 1-based position within the set, so a VoiceOver
    /// user enumerates the segments, hears which is selected + "2 of 3", and
    /// presses one to switch — the developer writes ZERO a11y code (the item
    /// name comes from the segment's `accessibility_label` override, else its
    /// visual label). `key` = `position` = the segment's declaration index (the
    /// position-keyed `Self::select_index` path the pointer/keyboard arms
    /// use). Peeked (non-subscribing).
    ///
    /// The container always publishes ([`Self::accessibility`]), so the items
    /// attach for every non-empty control.
    ///
    /// **GEOMETRY.** Each segment's [`openapp_a11y::AxItem::rect`] is its OWN
    /// painted band — the equal-share `Self::prepared_segments` entry prepared
    /// by the geometry pass and read by paint and hit-testing —
    /// folded to widget-local by `crate::collection_a11y::item_rect_local`.
    /// Without it every segment node is an `NSRect::ZERO` element the macOS
    /// accessibility cursor skips, Voice Control cannot click and the magnifier
    /// cannot track. A never-painted control publishes honestly frameless.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        if self.segments.is_empty() {
            return None;
        }
        let selected = self.selected.get();
        let selected_idx = self
            .segments
            .iter()
            .position(|segment| segment.value == selected);
        let frame = self.geometry_bounds.local_peek().unwrap_or_default();
        let bands = self.prepared_segments.get();
        crate::item_choice::accessibility_items(self.segments.len(), |index| {
            let segment = &self.segments[index];
            let name = segment
                .accessibility_label
                .as_ref()
                .map_or_else(|| segment.label.get(), openapp_widget::MaybeSignal::get);
            let node = crate::collection_a11y::item_node_full(
                openapp_a11y::AxRole::Tab,
                (!name.is_empty()).then_some(name),
                selected_idx == Some(index),
                None,
                None,
            );
            let rect = bands
                .as_ref()
                .and_then(|bands| bands.get(index))
                .and_then(|band| {
                    crate::collection_a11y::item_rect_local(
                        self.geometry_bounds.visual(frame, frame),
                        *band,
                    )
                });
            (node, rect)
        })
    }
}

// Suppress unused-warnings during initial development if palette is
// not consumed; current uses are inline above. Note: palette
// reference kept for theme-source consistency.
#[allow(dead_code)]
fn _palette_reachability() -> Color {
    palette::NEUTRAL_TEXT_BLACK
}

// ---------------------------------------------------------------------
// P4.14-fix2 — crate-local `#[cfg(test)] mod tests` unit-test for the
// `pub(crate)` `segment_count` accessor (Sub-deliverable B disposition
// C closure). Lives inside the same source file so the visibility-
// demoted accessor has a same-crate caller; integration tests in
// `crates/openapp-widgets/tests/` are external crates and cannot
// reach `pub(crate)` items.
// ---------------------------------------------------------------------
#[cfg(test)]
mod p4_14_fix2_unit_tests {
    use super::*;

    #[test]
    fn segment_count_returns_appended_segment_total() {
        let sel: Signal<i32> = Signal::new(0);
        let ctrl: SegmentedControl<i32> = SegmentedControl::new(sel)
            .segment(0, "A")
            .segment(1, "B")
            .segment(2, "C");
        assert_eq!(
            ctrl.segment_count(),
            3,
            "segment_count() returns the count of segments appended via \
             .segment(...) / .segment_full(...). This is the pub(crate) \
             same-crate caller that closes the P4.14-fix2 Sub-deliverable B \
             disposition C visibility-demotion path."
        );
    }
}

#[cfg(test)]
mod derived_segment_work_controls {
    use super::*;
    #[test]
    fn current_target_is_live_while_animation_history_changes_only_at_reconciliation() {
        crate::test_worker::on_main(|| {
            openapp_widget::build_arena::detached_build(|| {
                let selected = Signal::new(0usize);
                let ctrl = segmented_control(selected.clone())
                    .segment(0, "A")
                    .segment(1, "B");
                let bounds = Signal::new(Some(Rect::<Committed>::new(100.0, 200.0, 200.0, 40.0)));
                let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
                let _binding =
                    ctrl.geometry()
                        .unwrap()
                        .bind(openapp_widget::GeometryBinding::detached(
                            bounds.read_only(),
                            direction.read_only(),
                        ));
                openapp_signals::SignalRuntime::settle_derived();
                ctrl.prepare_state(openapp_style::MotionScale::baseline());
                let first = ctrl.segment_regions();
                let history = ctrl.last_target.get();
                let work = ctrl.geometry_evaluations.get();
                for _ in 0..32 {
                    let read = ctrl.segment_regions();
                    assert!(Rc::ptr_eq(&first, &read));
                    assert_eq!(first.as_ptr(), read.as_ptr());
                    let _ = ctrl.current_target();
                }
                let _ = ctrl.items.peek();
                selected.set_if_changed(1);
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(ctrl.geometry_evaluations.get(), work);
                assert_eq!(ctrl.current_target(), Some(first[1]));
                assert_eq!(
                    ctrl.last_target.get(),
                    history,
                    "pure current target reads do not write presentation history"
                );
                selected.set_if_changed(0);
                bounds.set(Some(Rect::new(100.0, 200.0, 400.0, 40.0)));
                direction.set(openapp_geo::LayoutDirection::Rtl);
                openapp_signals::SignalRuntime::settle_derived();
                let target = ctrl.current_target().unwrap();
                assert_eq!(target.origin.x, 200.0);
                assert_eq!(target.size.width, 200.0);
                assert_eq!(ctrl.last_target.get(), history);
                assert_eq!(ctrl.geometry_evaluations.get(), work + 1);
                ctrl.prepare_state(openapp_style::MotionScale::baseline());
                assert_eq!(ctrl.last_target.get(), Some(target));
                assert_eq!(ctrl.indicator_rect_for_test(),Some(target),"same selection plus layout change snaps retained indicator at explicit reconciliation");
                bounds.set_if_changed(bounds.peek());
                direction.set_if_changed(direction.peek());
                openapp_signals::SignalRuntime::settle_derived();
                assert_eq!(ctrl.geometry_evaluations.get(), work + 1);
            })
        });
    }
}
