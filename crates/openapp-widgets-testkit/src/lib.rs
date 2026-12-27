//! Shared test helpers for `openapp-widgets` integration tests.
//! Reached from every test target as `crate::common` via `pub use openapp_widgets_testkit as common;`.
//! Shared test harness for `openapp-widgets` integration tests.
//!
//! Exposes thin helpers so the per-card tests don't repeat the same
//! Skia-surface + Painter + PaintCtx wiring. Foreign-type (`skia_safe::*`)
//! references are confined to this module — the widget tests themselves
//! never name a Skia type.
//!
//! # Thread-affinity routing
//!
//! `openapp-signals` enforces single-threaded access via a process-global
//! `OnceLock<ThreadId>`. `cargo test` runs tests in
//! parallel; without serialization the second test's thread fails the
//! debug-assert. [`on_main`] reroutes a closure onto a singleton worker
//! thread that is the only thread to touch the signals runtime. The queue is owned by the std-only
//! `openapp-test-worker` leaf; this adapter forwards headless failure names. Every test that constructs
//! a `Signal` / `SignalScope` / `Button` / reactive `Text` MUST route
//! through `on_main`.

#![forbid(unsafe_code)]
#![allow(dead_code)] // some helpers are used only by tests added in later cards
#![cfg(any(test, feature = "__test-support"))]

use std::thread;

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    test_support::{build_test_painter, drain_test_painter},
    Color, Paint, Painter,
};
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, WidgetArena};
use openapp_widgets::{Column, Divider, Row, Spacer};
use skia_safe::{surfaces, ImageInfo};

// P1.8.7: MockPainter / PaintCall promoted to
// `openapp_paint::test_support::mock` (single-source-of-truth per
// STAFF_GUIDE §8 mock-vs-real divergence). Re-export here so this
// crate's existing test files (`tests/spacer_divider.rs`,
// `tests/container_paint.rs`) keep building unchanged via
// `use common::{PaintCall, MockPainter, ...};`. Some test binaries
// in this crate include `mod common;` but only need a subset of the
// re-exports — `#[allow(unused_imports)]` keeps the compiler quiet
// for those.
#[allow(unused_imports)]
pub use openapp_paint::test_support::mock::{MockPainter, PaintCall};

// ─── P4.9.8 / P4.9.6 shared rendered-pixel sub-harnesses ───────────────
//
// `contrast_probe` is the P4.9.8 (D3) `region_contrast_ratio` application
// pattern; `focus_ring` is the P4.9.6 boundary-stroke focus-ring witness,
// which CITES `contrast_probe` for ring legibility (via `super::
// contrast_probe`). Declared here so `common::contrast_probe` /
// `common::focus_ring` resolve for the P4.9.6 seam tests. Both carry
// `#![allow(dead_code)]` (a given test binary exercises only a subset).
/// Gated fixture writers reached through the dev-only testkit.
pub mod carrier_probe;

pub use carrier_probe::{NumberFieldProbe, RichDocProbe, TimePickerProbe, TreeProbe};
pub mod consumer_apply;
pub mod contrast_probe;
/// Damage-rect pixel assertions (moved with the widget→widgets test relocation, 2026-09-03).
pub mod damage_assert;
pub mod drive;
pub mod editor_probe;
pub mod events;
pub use editor_probe::{EditorProbe, EditorProbeExt};
pub mod focus_ring;
/// A mounted list's rows, read through the runtime.
pub mod mounted_rows;
pub use mounted_rows::{mount_id, RowMounts};
pub mod harness_input;
/// Canonical widget fixture mounting.
pub mod mount;
/// Seed-reporting, shrinking and persistent property execution.
pub mod property;
pub mod random_walk;
/// Composed fixture-state reset ownership.
pub mod reset;
pub use openapp_widget::test_support::runtime_input;
pub mod runtime_probe;
pub use reset::reset_process_state;

// ─── Skia surface + render harness ─────────────────────────────────────

/// The stock Small row's pitch (Tree, TableView, ColumnView,
/// Menu, Combobox, Dropdown, SheetView, the ColorWell's none row,
/// SegmentedControl `Small`): the Small step of the stock type scale × the
/// regular density, through the one rule (`openapp_style::defaults::row_pitch`).
/// A witness reads the rule, never a restated pixel count.
pub fn stock_small_row() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().small,
        &openapp_style::Density::regular(),
    )
}

/// The stock Body row's pitch (ListView, VirtualList, the
/// CommandPalette's results, ReorderableColumn, SegmentedControl `Medium`, the
/// menu-bar strip): the Body step × the regular density, through the one rule.
pub fn stock_body_row() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().body,
        &openapp_style::Density::regular(),
    )
}

/// The parent of `node`, found by searching DOWN from the root
/// over `child_slots_untracked`: for test FIXTURES whose data has no parent
/// index (they were written against the removed `BasicTreeModel`, which had
/// no `parent`). It visits the whole tree — which a real model's
/// `TreeModel::parent_untracked` must never do (O(1), loads nothing: a Tree's
/// membership rests on it) — so it lives here, in a crate every workspace
/// member takes as a DEV-dependency only, unreachable from a non-test build.
/// A fixture that COUNTS its child loads (a lazy-load witness) implements its
/// own parent instead, or this search would inflate its count.
pub fn tree_parent_by_search<M: openapp_model::TreeNavigation>(
    model: &M,
    node: M::NodeId,
) -> Option<M::NodeId> {
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![model.root_untracked()];
    while let Some(parent) = stack.pop() {
        if !seen.insert(parent) {
            continue;
        }
        let children = model.children_untracked(parent);
        if children.contains(&node) {
            return Some(parent);
        }
        stack.extend(children);
    }
    None
}

/// **The line box for one line of text at `px`** — the height the text
/// engine gives a single line at that size: [`openapp_text::NORMALISED_LINE_HEIGHT`]
/// × `px`, snapped as the engine snaps, the same on every host and in every
/// font. A band a widget builds as "label line box + inset" (a
/// tab bar, a table header, a disclosure header, a trigger) is derived from
/// this in a witness, never pinned as a frozen pixel count.
pub fn line_box(px: f32) -> f32 {
    openapp_text::LaidOutParagraph::from_simple_string(
        "Ag",
        px,
        openapp_paint::Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    )
    .height()
}

/// **The line box at a DECLARED line height** — one line of text at `px`
/// shaped with the `multiplier` line height, snapped as the engine snaps. A
/// multi-line editor declares its line height through the one
/// cascade door ([`editor_line_height`]), so its row is this, never a frozen
/// `px × multiplier` pixel count.
pub fn line_box_at(px: f32, multiplier: f32) -> f32 {
    let ink = openapp_paint::Color::rgb(0, 0, 0);
    openapp_paint::Paragraph::intrinsic_size(
        &openapp_text::TextLayoutEngine::new().layout_with_paragraph_options(
            "Ag",
            &openapp_text::TextStyle::plain(px, ink),
            f32::INFINITY,
            openapp_text::ParagraphOptions::default().with_line_height(Some(multiplier)),
            openapp_geo::LayoutDirection::Ltr,
        ),
    )
    .height
}

/// The line height a multi-line editor of `role` declares under the stock
/// cascade (`openapp_style::defaults::line_height`, the one door) — `1.4` for prose, `1.5` for code.
pub fn editor_line_height(role: openapp_style::defaults::LineBoxRole) -> f32 {
    openapp_style::defaults::line_height(&openapp_style::ComputedStyle::root_default(), role)
        .expect("an editor role declares its line height")
}

/// **The one closed-field row around a `line`**: the stock row
/// ([`openapp_style::stock_literals::CLOSED_FIELD_ROW`]) plus
/// the line's growth over the Body line box, never under the stock row — the
/// height every closed field reports with its text on `line`.
pub fn closed_field_row(line: f32) -> f32 {
    let stock_row = openapp_style::stock_literals::CLOSED_FIELD_ROW;
    (line + (stock_row - line_box(openapp_style::DEFAULT_FONT_SIZE_BODY))).max(stock_row)
}

/// The stock ramp's Body step (`Theme::light()`), the size a control label
/// takes when nothing overrides it.
pub fn body_px() -> f32 {
    openapp_style::Theme::light().type_scale.body
}

/// Allocate a fresh Skia raster surface of the given dimensions.
pub fn new_skia_surface(width: u32, height: u32) -> skia_safe::Surface {
    let info = ImageInfo::new_n32_premul((width as i32, height as i32), None);
    surfaces::raster(&info, None, None).expect("raster surface allocation")
}

/// The fresh arena a DETACHED fixture paints (or prepares geometry) over,
/// with the one pseudo-state bit the mounted runtime always produces for a
/// lone root before geometry preparation and paint: `pseudo::DISABLED` from
/// the widget's own [`openapp_widget::Widget::disabled_source`] (paint no
/// longer writes it). Interaction bits (hover, focus, press) stay 0:
/// a fixture that needs them drives a real `Runtime`.
///
/// Returns the arena and the placeholder id the fixture addresses.
pub fn detached_arena(
    widget: &dyn openapp_widget::Widget,
) -> (impl std::ops::Deref<Target = WidgetArena>, WidgetId) {
    detached_arena_with_input(widget, 0)
}
fn detached_arena_with_input(
    widget: &dyn openapp_widget::Widget,
    bits: openapp_widget::PseudoBits,
) -> (impl std::ops::Deref<Target = WidgetArena>, WidgetId) {
    // Fixture id: inert identity in a fresh immutable paint-input view;
    // it is never inserted into or published by a live runtime.
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    (
        WidgetArena::for_detached_paint(widget_id, bits | produced_pseudo_state(widget)),
        widget_id,
    )
}

/// The pseudo-state bits the runtime produces for `widget` as a LONE root
/// before geometry preparation and paint: `pseudo::DISABLED` from
/// its own [`openapp_widget::Widget::disabled_source`]. Every detached fixture
/// entry ([`paint_prepared_fixture`], [`detached_arena`]) seeds it.
pub fn produced_pseudo_state(widget: &dyn openapp_widget::Widget) -> openapp_widget::PseudoBits {
    if widget.disabled_source().is_some_and(|source| source.get()) {
        openapp_widget::pseudo::DISABLED
    } else {
        0
    }
}

/// Paint a `Renderable` widget into the supplied surface holder.
///
/// Clears to opaque white first so successive frames render against a
/// known background — the golden harness then captures only the widget
/// pixels. Drives the painter via the `test_support` test-mode shim so
/// foreign Skia types stay out of the widget test bodies.
///
/// The surface is held inside an `Option` so we can `take()` it into the
/// painter (which consumes the surface for the frame) and put it back
/// afterwards. Skia's `Surface` is not trivially defaultable, so the
/// `Option` indirection keeps the swap safe.
pub fn render_one_frame(
    widget: &dyn openapp_widget::Widget,
    surface_slot: &mut Option<skia_safe::Surface>,
) {
    let owned = surface_slot
        .take()
        .expect("render_one_frame called with empty surface slot");
    let bounds = Rect::new(0.0, 0.0, owned.width() as f32, owned.height() as f32);
    let mut painter = build_test_painter(owned);
    painter.fill_rect(bounds, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    paint_prepared_fixture(
        (widget, bounds, &PaintFixture::new(&Theme::light())),
        &mut painter,
    );
    *surface_slot = Some(
        drain_test_painter(painter)
            .expect("test-mode painter must return its surface for readback"),
    );
}

// ─── P1.8 layout-helper harness (PLAN §8.2 widgets #3) ────────────────

/// Layout result from [`lay_out_column`] / [`lay_out_row`]. Mirrors the
/// shape the card's verbatim test sketch expects: `layout.child_rects()`
/// returns a `Vec<Rect>` of per-child resolved bounds in the flex
/// container's content-box coordinate frame.
pub struct ColumnRowLayout {
    /// Resolved parent (flex container) size.
    pub size: Size,
    /// Per-child rectangles in declaration order.
    pub rects: Vec<Rect>,
}

impl ColumnRowLayout {
    /// Per-child rectangles in declaration order.
    pub fn child_rects(&self) -> &[Rect] {
        &self.rects
    }
}

/// Compute the resolved layout (parent size + per-child rects) for a
/// `Column`. **Production-path harness.** Drives
/// the connected-tree PRODUCTION solve (`Runtime::layout` → the per-window
/// `WidgetBounds` sidecar) instead of the retired bridge's test-only
/// `compute_with_child_rects_for_test` (which survives only as the
/// ephemeral `compute_flex_inner` solve, NOT the persistent path). The
/// `ColumnRowLayout { size, child_rects }` return shape is preserved so
/// the downstream consumers read the GENUINE production bounds with no further edit. `c.max` is the
/// viewport (the root column fills it via `tight(viewport)`); child rects
/// are root-relative (root at origin (0,0), so absolute == content-box).
pub fn lay_out_column(col: impl FnOnce() -> Column, c: BoxConstraints) -> ColumnRowLayout {
    lay_out_flex_via_production_built(move || Box::new(col()), c)
}

/// Compute the resolved layout (parent size + per-child rects) for a
/// `Row`. Production-path harness — see [`lay_out_column`].
pub fn lay_out_row(row: impl FnOnce() -> Row, c: BoxConstraints) -> ColumnRowLayout {
    lay_out_flex_via_production_built(move || Box::new(row()), c)
}

/// Shared production-path layout driver for [`lay_out_column`] /
/// [`lay_out_row`]. Mounts the flex container as a `Runtime` root, runs
/// the connected solve at viewport `c.max`, and reads the root's resolved
/// size + each declared child's resolved rect from
/// `bounds_for_test_support`.
fn lay_out_flex_via_production_built(
    container: impl FnOnce() -> Box<dyn openapp_widget::Widget>,
    c: BoxConstraints,
) -> ColumnRowLayout {
    use openapp_platform::WindowId;
    let mut runtime = openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let container = runtime.scope_run(container);
    let (root_id, _h) = runtime.arena_mut().insert_dyn(container);
    runtime.set_root(root_id);
    runtime.layout(c.max);

    let bounds = runtime.bounds_for_test_support();
    let size = bounds.get(root_id).map(|r| r.size).unwrap_or_default();
    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present")
        .children(&mut child_ids);
    let rects = child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect();
    ColumnRowLayout { size, rects }
}

// ─── Heat 3 / U5-1 b2 — one widget under the connected solve ───────────

/// What [`Solve::size`] solves one widget in: the constraints it is offered and
/// the window inputs a hand-built `LayoutCtx` used to carry (theme, base
/// direction, device scale). The successor of `lay_out_leaf` /
/// `lay_out_container` and of a test-built `LayoutCtx`, which went with
/// `Renderable::layout`: a widget's size is what the connected
/// production solve commits for it.
#[derive(Clone)]
pub struct Solve {
    constraints: BoxConstraints,
    theme: ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    scale_factor: f32,
    parent: SolveParent,
}

/// Where [`Solve::size`] places the widget.
#[derive(Clone, Copy, PartialEq)]
enum SolveParent {
    /// Content-sized on both axes: the widget's natural size.
    Natural,
    /// The one child of a viewport-filling row.
    Row,
    /// The one child of a viewport-filling column.
    Column,
}

impl Solve {
    /// Offer `constraints`; root-default theme, left-to-right, 1×.
    pub fn new(constraints: BoxConstraints) -> Self {
        Self {
            constraints,
            theme: ComputedStyle::root_default(),
            direction: openapp_geo::LayoutDirection::Ltr,
            scale_factor: 1.0,
            parent: SolveParent::Natural,
        }
    }

    /// Solve under `theme` (the window's root computed style).
    pub fn theme(mut self, theme: &ComputedStyle) -> Self {
        self.theme = theme.clone();
        self
    }

    /// Solve in a window of base `direction`.
    pub fn direction(mut self, direction: openapp_geo::LayoutDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Solve at device `scale`.
    pub fn scale_factor(mut self, scale: f32) -> Self {
        self.scale_factor = scale;
        self
    }

    /// Solve the widget as the one child of a row filling the offered
    /// maximum: the row's main axis offers its free space, its cross axis
    /// stretches (a vertical rule, a grow leaf).
    pub fn in_row(mut self) -> Self {
        self.parent = SolveParent::Row;
        self
    }

    /// Solve the widget as the one child of a column filling the offered
    /// maximum: the column's cross axis stretches the widget to the width (a
    /// field that fills its row, a horizontal rule).
    pub fn in_column(mut self) -> Self {
        self.parent = SolveParent::Column;
        self
    }

    /// The size the connected production solve commits for the widget `build`
    /// returns, in a fresh [`Runtime`](openapp_widget::Runtime) whose viewport
    /// is the offered maximum (an unbounded axis solves in a 100 000 px
    /// viewport). Offered TIGHT constraints (`min == max` on both axes), the
    /// widget fills a definite slot of that size — a fixed cell. Otherwise it
    /// takes its natural size (content-sized parents on both axes, so neither
    /// a grow nor a cross-axis stretch applies; [`Self::in_row`] /
    /// [`Self::in_column`] place it in a filling row / column instead): a
    /// loose maximum is only available space (the widget may overflow a
    /// crushing one, as the solve lets it), and a non-zero minimum floors the
    /// answer.
    pub fn size<W: openapp_widget::Widget + 'static>(&self, build: impl FnOnce() -> W) -> Size {
        let c = self.constraints;
        let (runtime, id) = self.solve(build);
        let natural = runtime
            .bounds_for_test_support()
            .get(id)
            .map(|r| r.size)
            .unwrap_or_default();
        Size {
            width: natural.width.max(c.min.width),
            height: natural.height.max(c.min.height),
        }
    }

    /// The content extent the connected solve commits for every `ScrollArea`
    /// under the widget `build` returns (each one's separate content root —
    /// what its controller's `content_size` receives), solved as
    /// [`Self::size`] places it.
    pub fn scroll_content<W: openapp_widget::Widget + 'static>(
        &self,
        build: impl FnOnce() -> W,
    ) -> Vec<Size> {
        let (runtime, _) = self.solve(build);
        runtime
            .shadow_scroll_content_extents_for_test()
            .into_iter()
            .map(|(_, extent)| extent)
            .collect()
    }

    /// Mount the widget `build` returns as [`Self::size`] describes, lay the
    /// window out once, and return the runtime with the widget's id.
    fn solve<W: openapp_widget::Widget + 'static>(
        &self,
        build: impl FnOnce() -> W,
    ) -> (openapp_widget::Runtime, WidgetId) {
        use openapp_platform::WindowId;
        openapp_text::install_default_text_model_registry_factory();
        let c = self.constraints;
        let finite = |v: f32| if v.is_finite() { v } else { 100_000.0 };
        let viewport = Size {
            width: finite(c.max.width),
            height: finite(c.max.height),
        };
        let tight = c.min == c.max && c.max.width.is_finite() && c.max.height.is_finite();
        let parent = self.parent;
        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        runtime.set_theme(self.theme.clone());
        runtime.set_headless_scale_factor(Some(self.scale_factor));
        runtime.set_direction_for_test(self.direction);
        let root = runtime.scope_run(|| {
            // `into_boxed_widget`, not `Box::new`: a builder that returns a
            // `Box<dyn Widget>` must not be boxed again — the outer box's
            // blanket impl forwards no size declaration (contribution, door,
            // layout style), so the solve would see an undeclared leaf.
            let widget: Box<dyn openapp_widget::Widget> = if tight {
                Box::new(SolveSlot {
                    inline: Some(openapp_widget::Widget::into_boxed_widget(build())),
                    child: None,
                    size: c.max,
                })
            } else {
                openapp_widget::Widget::into_boxed_widget(build())
            };
            match parent {
                // Column → row → column → widget: the outer column gives the
                // row its content height, the row gives the inner column its
                // content width, so the widget's grow and stretch have no
                // free space to take.
                SolveParent::Natural => {
                    Box::new(openapp_widgets::column().child(
                        openapp_widgets::row().child(openapp_widgets::column().child(widget)),
                    )) as Box<dyn openapp_widget::Widget>
                }
                SolveParent::Row => Box::new(openapp_widgets::row().child(widget)),
                SolveParent::Column => Box::new(openapp_widgets::column().child(widget)),
            }
        });
        let (root_id, _h) = runtime.insert_dyn_scoped(root);
        runtime.set_root(root_id);
        runtime.layout(viewport);
        let child = |runtime: &openapp_widget::Runtime, id: WidgetId| {
            let mut out: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(id)
                .expect("solved node present")
                .children(&mut out);
            *out.first().expect("the solved node has its one child")
        };
        let depth = if parent == SolveParent::Natural { 3 } else { 1 };
        let mut id = root_id;
        for _ in 0..depth {
            id = child(&runtime, id);
        }
        if tight {
            id = child(&runtime, id);
        }
        (runtime, id)
    }
}

/// [`Solve`]'s slot for tight constraints: a full-bleed single-child box of a
/// definite size, which the solved widget fills.
struct SolveSlot {
    inline: Option<Box<dyn openapp_widget::Widget>>,
    child: Option<WidgetId>,
    size: Size,
}

impl Renderable for SolveSlot {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for SolveSlot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "SolveSlot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline.take() {
            self.child = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::fill().with_full_bleed_child(true))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.size.width))
            .with_height(openapp_widget::Dimension::Px(self.size.height))
    }
}

/// [`Solve::new`]`(constraints).`[`size`](Solve::size)`(build)` — root-default
/// theme, left-to-right, 1×.
pub fn solved_size<W: openapp_widget::Widget + 'static>(
    constraints: BoxConstraints,
    build: impl FnOnce() -> W,
) -> Size {
    Solve::new(constraints).size(build)
}

// ─── MockPainter — re-exported from openapp-paint::test_support::mock ────

// P1.8.7: the canonical MockPainter / PaintCall now live in
// `openapp_paint::test_support::mock` (cross-crate test surface per
// SA33 atomic foldback). Re-exported above; the per-crate definition
// is gone.

/// **Real paint-content predicate** (shared by the bare-cell content
/// witnesses in the pseudo-state suites).
///
/// Returns `true` iff the paint body emitted ≥1 *visible drawing primitive*
/// that lands within `bounds` — a non-empty text paragraph, a non-zero-area
/// fill/stroke rect (overlapping the widget bounds), or a drop shadow. This
/// is the widget's OWN ink, captured through MockPainter vector capture —
/// NOT a `read_pixels().ok()` smoke (a false green), and NOT a
/// bare `mock.calls` non-empty check (transform bookkeeping like
/// `save()`/`translate()` is recorded as `PaintCall::Other` and does NOT
/// count). A widget whose paint body is a no-op — a revert mutation
/// (early `return` before any draw) — records zero drawing primitives →
/// `false`. (In `paint_into_mock` there is no harness backdrop fill, so
/// every recorded fill is the widget's own.)
pub fn painted_own_content(mock: &MockPainter, bounds: Rect) -> bool {
    let eps = 0.01_f32;
    // A draw rect counts only if it has non-zero area AND overlaps the
    // widget bounds (a degenerate / off-bounds artefact does not).
    let visible_rect = |r: Rect| -> bool {
        if r.size.width <= eps || r.size.height <= eps {
            return false;
        }
        let ox = r.origin.x.max(bounds.origin.x);
        let oy = r.origin.y.max(bounds.origin.y);
        let ex = (r.origin.x + r.size.width).min(bounds.origin.x + bounds.size.width);
        let ey = (r.origin.y + r.size.height).min(bounds.origin.y + bounds.size.height);
        ex - ox > eps && ey - oy > eps
    };
    mock.calls.iter().any(|c| match c {
        PaintCall::DrawParagraph { intrinsic_size, .. } => {
            intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0
        }
        PaintCall::FillRect { rect, .. }
        | PaintCall::FillRrect { rect, .. }
        | PaintCall::StrokeRrect { rect, .. }
        // phase7.2-glass G4: `glass_rrect` paints a visible (frost/glass) rrect
        // covering `rect` — a drawing primitive, classified like FillRrect.
        | PaintCall::Material { rect, .. } => visible_rect(*rect),
        // A stroked path (the ProgressSpinner arc) is a visible drawing
        // primitive whenever its stroke has real width; the recorded path's
        // in-bounds-ness is the producer's concern (arcs are centered in
        // the widget box by construction).
        PaintCall::StrokePath { stroke, .. } => stroke.width > eps,
        PaintCall::DrawShadow { .. } => true,
        // Group-composite layer bookkeeping (Phase 5.8 group-opacity mock
        // variants) and the phase7.2-glass G1 overlay-phase boundary marker are
        // NOT visible drawing primitives — like `Other`, they record a
        // `save_layer`/`restore` bracket or a composite-boundary landmark, not
        // pixels.
        PaintCall::PushLayer { .. }
        | PaintCall::PopLayer
        | PaintCall::BeginOverlayPhase
        | PaintCall::Other => false,
    })
}

/// **Position-agnostic paint-content predicate.**
///
/// Like [`painted_own_content`] but does NOT constrain the draw rect to a
/// `bounds` overlap — it pins only that the paint body emitted ≥1 *visible
/// drawing primitive* (non-zero-area fill/stroke, non-empty paragraph, or a
/// shadow). Used for the Toast cell, whose pill/strip x-position is driven
/// by a non-deterministic 200ms slide-in animation (`Animated<f32>` from the
/// off-screen `start_x`), so a viewport-overlap check would flake on the
/// animated capture instant. The witness that matters there is "the toast
/// painted its OWN content (pill rrect + strip + glyph)" — the slide
/// position is the runtime animation's concern, not B1's. A no-op revert
/// (early `return`) records zero drawing primitives → `false`.
pub fn painted_any_visible_primitive(mock: &MockPainter) -> bool {
    let eps = 0.01_f32;
    mock.calls.iter().any(|c| match c {
        PaintCall::DrawParagraph { intrinsic_size, .. } => {
            intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0
        }
        PaintCall::FillRect { rect, .. }
        | PaintCall::FillRrect { rect, .. }
        | PaintCall::StrokeRrect { rect, .. }
        // phase7.2-glass G4: `glass_rrect` paints a visible (frost/glass) rrect
        // covering `rect` — a drawing primitive, classified like FillRrect.
        | PaintCall::Material { rect, .. } => rect.size.width > eps && rect.size.height > eps,
        // A stroked path (the ProgressSpinner arc) is a visible drawing
        // primitive whenever its stroke has real width.
        PaintCall::StrokePath { stroke, .. } => stroke.width > eps,
        PaintCall::DrawShadow { .. } => true,
        // Group-composite layer bookkeeping (Phase 5.8 group-opacity mock
        // variants) and the phase7.2-glass G1 overlay-phase boundary marker are
        // NOT visible drawing primitives — like `Other`, they record a
        // `save_layer`/`restore` bracket or a composite-boundary landmark, not
        // pixels.
        PaintCall::PushLayer { .. }
        | PaintCall::PopLayer
        | PaintCall::BeginOverlayPhase
        | PaintCall::Other => false,
    })
}

/// The standard `(10,10)-(210,90)` widget bounds the pseudo-state cells
/// paint into (the content witnesses reuse it).
pub fn b1_content_bounds() -> Rect {
    Rect {
        origin: Point::new(10.0, 10.0),
        size: Size {
            width: 200.0,
            height: 80.0,
        },
    }
}

/// Does the PRODUCTION painter degrade a `glass_rrect` with `params` to a FULLY
/// OPAQUE cover on the raster backend? Paints the op through a bare raster
/// Skia painter (no window state, so no composite destination: it never
/// engages the overlay phase) over a transparent surface and reads the
/// rrect's centre back.
///
/// This is where the opaque-cover floor lives (`Painter::glass_rrect`:
/// opaque frost unless the backend allows a backdrop blur — an answer apart
/// from "overlays paint onto a composite": the raster backend of a
/// window composites its overlays but keeps its frost), so a widget-level witness that
/// finds a recorded `PaintCall::Material` proves its cover through this
/// helper instead of detecting "unthemed" or "non-split" in the widget.
pub fn glass_degrade_is_opaque(params: &openapp_paint::BackdropMaterial) -> bool {
    const SIDE: i32 = 40;
    let info = ImageInfo::new_n32_premul((SIDE, SIDE), None);
    let mut surface = surfaces::raster(&info, None, None).expect("raster surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));
    let mut painter = build_test_painter(surface);
    assert!(
        !openapp_paint::__private::prepare_overlay_target(&mut painter) && !openapp_paint::__private::is_overlay_target(&painter),
        "a bare raster test painter has no composite destination: it never engages the overlay phase"
    );
    let rect = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: SIDE as f32,
            height: SIDE as f32,
        },
    };
    openapp_paint::__private::begin_composition(&mut painter, rect, 4.0, *params, None, false);
    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let read = ImageInfo::new(
        (1, 1),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let mut px = [0u8; 4];
    assert!(
        surface.read_pixels(&read, &mut px, 4, (SIDE / 2, SIDE / 2)),
        "read the glass centre back"
    );
    px[3] == 0xFF
}

/// A [`PaintCtx`] whose BOTH theme channels derive from ONE `theme`, exactly
/// as in a mounted window: the cascade root `ctx.theme` is
/// [`ComputedStyle::from_theme`] and `ctx.app_theme()` is `theme` itself.
///
/// Card `single-channel-roles`: colour roles are read from the theme only, so
/// a fixture that builds the two channels from different themes paints a state
/// no window produces. Build a themed paint fixture through this constructor.
pub fn themed_paint_ctx<'a>(
    painter: &'a mut dyn Painter,
    theme: &Theme,
    scale_factor: f32,
    widget_id: WidgetId,
    arena: &'a WidgetArena,
) -> PaintCtx<'a> {
    let mut ctx = PaintCtx::new(
        painter,
        ComputedStyle::from_theme(theme),
        scale_factor,
        widget_id,
        arena,
    );
    ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
    ctx
}

/// Inputs for the canonical detached paint fixture. Both theme channels start
/// from one Theme; inherited declarations are explicit edits to that root.
#[derive(Clone)]
pub struct PaintFixture {
    app_theme: Theme,
    inherited: ComputedStyle,
    scale_factor: f32,
    pseudo_state: openapp_widget::PseudoBits,
    direction: openapp_geo::LayoutDirection,
}
impl PaintFixture {
    pub fn new(theme: &Theme) -> Self {
        Self {
            app_theme: theme.clone(),
            inherited: ComputedStyle::from_theme(theme),
            scale_factor: 1.0,
            pseudo_state: 0,
            direction: openapp_geo::LayoutDirection::Ltr,
        }
    }
    pub fn computed_style(&self) -> &ComputedStyle {
        &self.inherited
    }
    pub fn theme(&self) -> &Theme {
        &self.app_theme
    }
    /// Coherent context for low-level paint-mechanism probes that intentionally
    /// own an arena; general rendering goes through paint_prepared_fixture.
    pub fn context<'a>(
        &self,
        painter: &'a mut dyn Painter,
        widget_id: WidgetId,
        arena: &'a WidgetArena,
    ) -> PaintCtx<'a> {
        let mut ctx = themed_paint_ctx(
            painter,
            &self.app_theme,
            self.scale_factor,
            widget_id,
            arena,
        );
        ctx.theme = self.inherited.clone();
        ctx.direction = self.direction;
        ctx
    }
    pub fn inherited(mut self, declare: impl FnOnce(&mut ComputedStyle)) -> Self {
        declare(&mut self.inherited);
        self
    }
    pub fn pseudo_state(mut self, bits: openapp_widget::PseudoBits) -> Self {
        self.pseudo_state = bits;
        self
    }
    pub fn scale_factor(mut self, scale: f32) -> Self {
        self.scale_factor = scale;
        self
    }
    pub fn direction(mut self, direction: openapp_geo::LayoutDirection) -> Self {
        self.direction = direction;
        self
    }
}

/// One ordinary widget declaration for detached fixture sampling.
pub enum PaintFixtureTarget<'a> {
    Widget(&'a dyn openapp_widget::Widget),
}
impl<'a, W: openapp_widget::Widget> From<&'a W> for PaintFixtureTarget<'a> {
    fn from(widget: &'a W) -> Self {
        Self::Widget(widget)
    }
}
impl<'a> From<&'a dyn openapp_widget::Widget> for PaintFixtureTarget<'a> {
    fn from(widget: &'a dyn openapp_widget::Widget) -> Self {
        Self::Widget(widget)
    }
}

/// A detached frame supplies one fixture and bounds. A mounted frame retains
/// the Runtime's authoritative theme, cascade, focus, geometry and popup state.
pub enum PaintFixtureFrame<'a> {
    Detached {
        target: PaintFixtureTarget<'a>,
        bounds: Rect,
        fixture: &'a PaintFixture,
    },
    Mounted(&'a mut openapp_widget::Runtime),
}
impl<'a, T: Into<PaintFixtureTarget<'a>>> From<(T, Rect, &'a PaintFixture)>
    for PaintFixtureFrame<'a>
{
    fn from((target, bounds, fixture): (T, Rect, &'a PaintFixture)) -> Self {
        Self::Detached {
            target: target.into(),
            bounds,
            fixture,
        }
    }
}
impl<'a> From<&'a mut openapp_widget::Runtime> for PaintFixtureFrame<'a> {
    fn from(runtime: &'a mut openapp_widget::Runtime) -> Self {
        Self::Mounted(runtime)
    }
}

/// Prepare then paint through the existing detached or mounted runtime protocol.
/// Detached frames sample one node's own body at `(widget, bounds, &fixture)`;
/// composite subtrees take the mounted `&mut Runtime` frame. Animation time remains caller-owned in both cases.
/// Do not register/drain inline children before a detached frame. For a boxed
/// widget pass `.as_ref()` so declarations belong to the actual node.
/// Interaction probes bind their geometry explicitly; painting preserves sources.
pub fn paint_prepared_fixture<'a>(
    frame: impl Into<PaintFixtureFrame<'a>>,
    painter: &mut dyn Painter,
) {
    let (target, bounds, fixture) = match frame.into() {
        PaintFixtureFrame::Mounted(runtime) => {
            runtime.paint(painter);
            return;
        }
        PaintFixtureFrame::Detached {
            target,
            bounds,
            fixture,
        } => (target, bounds, fixture),
    };
    let bounds = match &target {
        PaintFixtureTarget::Widget(widget) => {
            openapp_widget::resolve_leaf_fixture_allocation(*widget, bounds)
        }
    };
    // Fixture id: inert fixture identity for a test-owned pseudo sidecar;
    // never published or resolved against an actual arena widget.
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // Card w3-05: plus the DISABLED bit the runtime produces for a lone root
    // from the widget's own `.disabled(..)` input (paint no longer writes it).
    let produced = match &target {
        PaintFixtureTarget::Widget(widget) => produced_pseudo_state(*widget),
    };
    let arena = WidgetArena::for_detached_paint(widget_id, fixture.pseudo_state | produced);
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = {
        let __geometry_ctx_migration_0_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = openapp_geo::Rect::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        );
        let __geometry_ctx_migration_0_theme: &openapp_style::ComputedStyle = &fixture.inherited;
        let __geometry_ctx_migration_0_app_theme: &openapp_style::Theme = &fixture.app_theme;
        let __geometry_ctx_migration_0_arena: &openapp_widget::WidgetArena = &arena;
        let __geometry_ctx_migration_0_widget_id: openapp_geo::WidgetId = widget_id;
        let __geometry_ctx_migration_0_scale_factor: f32 = fixture.scale_factor;
        let __geometry_ctx_migration_0_direction: openapp_geo::LayoutDirection = fixture.direction;
        openapp_widget::GeometryCtx::new_detached(
            __geometry_ctx_migration_0_theme,
            __geometry_ctx_migration_0_app_theme,
            __geometry_ctx_migration_0_arena,
            __geometry_ctx_migration_0_widget_id,
            __geometry_ctx_migration_0_viewport,
            __geometry_ctx_migration_0_scale_factor,
            __geometry_ctx_migration_0_direction,
        )
    };
    match &target {
        PaintFixtureTarget::Widget(widget) => geometry.prepare_detached(*widget, bounds),
    }
    openapp_signals::SignalRuntime::settle_derived();
    let mut ctx = fixture.context(painter, widget_id, &arena);
    // The test owns this explicit allocation. Authorize its paint scope without
    // installing a geometry binding into the transient template. An unrelated
    // existing binding must still fail the normal owner check.
    let owner =
        openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
            Signal::new(Some(bounds)).read_only(),
            Signal::new(fixture.direction).read_only(),
        ));
    match target {
        PaintFixtureTarget::Widget(widget) => with_node_layer(&mut ctx, widget, |ctx| {
            owner.paint_leaf(ctx, widget);
        }),
    }
}

/// **Paint `widget` as the runtime paints a node**: its own
/// `paint` inside the ONE layer `paint_subtree` composites it in
/// ([`openapp_widget::node_layer_opacity`] — its group opacity × its state
/// rung for the bits seeded on `ctx.widget_id`). A widget paints no state dim
/// of its own, so a hand-rolled harness that calls `widget.paint` directly
/// shows a disabled widget undimmed; route a direct paint through this.
pub fn paint_node(ctx: &mut PaintCtx<'_>, widget: &dyn openapp_widget::Widget, bounds: Rect) {
    let owner =
        openapp_widget::DetachedPaintFixture::new(openapp_widget::GeometryBinding::detached(
            Signal::new(Some(bounds)).read_only(),
            Signal::new(ctx.direction).read_only(),
        ));
    with_node_layer(ctx, widget, |ctx| owner.paint_body(ctx, widget));
}

/// Run `paint` inside the ONE layer the runtime composites the
/// root `widget` in ([`openapp_widget::node_layer_opacity`] — its group
/// opacity × its state-rung opacity for the seeded bits), exactly as
/// `paint_subtree` does. A widget paints no dim of its own, so a detached
/// fixture without this would paint a disabled widget undimmed. Resolving to
/// `1.0` pushes no layer (byte-identical to the bare paint).
fn with_node_layer(
    ctx: &mut PaintCtx<'_>,
    widget: &dyn openapp_widget::Widget,
    paint: impl FnOnce(&mut PaintCtx<'_>),
) {
    let bits = ctx.arena.pseudo_state_bits(ctx.widget_id());
    let alpha = openapp_widget::node_layer_opacity(widget, ctx.app_theme(), bits);
    if alpha < 1.0 {
        ctx.painter.push_layer(alpha);
    }
    paint(ctx);
    if alpha < 1.0 {
        ctx.painter.pop_layer();
    }
}

/// Drive a widget's paint into a [`MockPainter`] within full-surface
/// bounds. Used by `tests/container_paint.rs` and
/// `tests/spacer_divider.rs`.
///
/// **Prepares interaction geometry first** (via [`refresh_widget_geometry`]),
/// so a fixture can NEVER observe an unprepared widget through this seam: the
/// mounted runtime always runs `prepare_geometry` before it paints, and this
/// helper mirrors that ordering. Card D6 removed the per-widget silent
/// origin-zero paint fallbacks (SegmentedControl/RadioGroup/TabPanel band
/// recompute-in-paint), which those fixtures relied on; the preparation here is
/// what keeps them green — the geometry-implementation report's own remedy for
/// detached fixtures (docs/geometry-implementation-report.md:66-68). A bare
/// `w.paint(..)` WITHOUT this helper now trips the loud unprepared-query guard
/// in debug (the D6 witness).
pub fn paint_into_mock(w: &dyn openapp_widget::Widget, bounds: Rect) -> MockPainter {
    refresh_widget_geometry(w, bounds);
    let theme = Theme::light();
    let mut painter = MockPainter::new();
    // P3.7b: same arena+id seed pattern as `render_one_frame` — stand-
    // alone paint tests get a fresh arena (interaction bits 0; see Pitfall
    // 6) carrying the runtime-produced DISABLED bit (card w3-05).
    let (arena, widget_id) = detached_arena(w);
    {
        let mut ctx = themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        paint_node(&mut ctx, w, bounds);
    }
    painter
}

/// [`paint_into_mock`] with the node FOCUSED (its `pseudo::FOCUS` bit set in
/// the detached arena): an editor paints its caret only while it has the focus,
/// so a fixture that reads the painted caret bar paints the focused state.
pub fn paint_into_mock_focused(w: &dyn openapp_widget::Widget, bounds: Rect) -> MockPainter {
    refresh_widget_geometry(w, bounds);
    let theme = Theme::light();
    let mut painter = MockPainter::new();
    let (arena, widget_id) = detached_arena_with_input(w, openapp_widget::pseudo::FOCUS);
    {
        let mut ctx = themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        paint_node(&mut ctx, w, bounds);
    }
    painter
}

// ─── TestBox — fixed-size leaf widget for proptest layout coverage ────

/// Tiny leaf widget with a configurable intrinsic size; used by the
/// PLAN §8.2 widgets #3 proptest as a stand-in for arbitrary children.
/// Reports its fixed size from `layout`; paints nothing.
pub struct TestBox {
    /// Intrinsic width in logical pixels.
    pub width: f32,
    /// Intrinsic height in logical pixels.
    pub height: f32,
}

impl TestBox {
    /// Construct a `TestBox` with the given intrinsic size.
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

impl openapp_widget::Renderable for TestBox {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for TestBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "TestBox"
    }

    /// **Leaf contract** — `TestBox`
    /// is the test stand-in for an INTRINSIC leaf, so it exposes the same
    /// width→`Size` measure context a real intrinsic leaf (`Text`,
    /// `Button`) carries on the connected tree: an `Auto`-sized node whose
    /// measure returns its FIXED intrinsic size at any proposed width
    /// (mirroring the witness reference's `ref_measure`, which returns the
    /// intrinsic when no definite width is `known`). Without this, a
    /// `TestBox` placed by a FILL container's direct rect placement
    /// (`Container` / `SelectableRow`) — which allocates NO bridge taffy
    /// node, so capture-from-bridge yields nothing — would collapse to
    /// `0×0` on the shadow tree. A `TestBox` reports a fixed size
    /// independent of width, so the measure is width-agnostic.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.width, self.height);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                openapp_geo::Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }
}

/// Construct a `TestBox` widget.
pub fn test_box(w: f32, h: f32) -> TestBox {
    TestBox::new(w, h)
}

// Suppress dead-code warnings for the helpers consumed across multiple
// integration tests. The tests in this card use a subset; subsequent
// cards may exercise the rest.
#[allow(dead_code)]
fn _suppress_dead_warnings(_: Spacer, _: Divider) {}

// ─── Singleton worker thread (P1.1 / P1.3 / P1.5 pattern) ──────────────

/// Run `f` on the singleton worker thread and propagate panics back.
///
/// Required for any test body that touches the `openapp-signals` runtime
/// (`Signal::new`, `SignalScope::run`, `derived(...)`,
/// `SignalRuntime::flush()`, `MaybeSignal::get` on a `Signal` variant,
/// or any widget paint/handle/layout call when the content is reactive).
/// Static-only paths technically don't touch the runtime but routing
/// through this worker keeps the OnceLock capture deterministic
/// regardless of test ordering.
pub fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let test_name = thread::current().name().map(str::to_owned);
    openapp_test_worker::on_main(move || {
        openapp_platform::headless::set_test_name(test_name);
        f()
    })
}

// ─── Harness mount ──────────────────────────────────────────────────────

/// Build `root` inside a fresh [`WidgetApp`](openapp_widget::WidgetApp), wrap
/// it in a [`HeadlessHarness`](openapp_platform::headless::HeadlessHarness) of `size`, and run frames until the window is
/// idle ([`HeadlessHarness::tick_until_idle`](openapp_platform::headless::HeadlessHarness::tick_until_idle)). The text-model registry
/// factory is installed first, so editable text widgets mount without the
/// per-test `install_default_text_model_registry_factory()` line.
///
/// `root` runs inside the app's build scope (the same closure
/// `WidgetApp::new` takes), so builders that need the build context —
/// `paint_build`, handles minted from a builder — work as they do
/// in a hand-written mount.
pub use mount::{mount, Capture, MountSpec};

/// **One bare wheel notch through the real dispatcher.** The wheel is
/// the runtime's (a declared scroll viewport, `MountCtx::scroll_viewport`), so
/// a wheel witness mounts its widget ([`mount()`]) and dispatches here — never
/// `Widget::handle` directly, which no longer moves any offset. `ScrollPhase::Moved`
/// with no surrounding gesture: per-event chaining, no latch. Ticks once so the
/// scrolled frame is committed.
pub fn wheel(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    pos: openapp_geo::Point,
    delta_x: f32,
    delta_y: f32,
) -> openapp_widget::EventResult {
    let result = h.dispatch_event(&openapp_platform::UiEvent::Scroll {
        pos,
        delta_x,
        delta_y,
        modifiers: openapp_platform::Modifiers::NONE,
        phase: openapp_platform::ScrollPhase::Moved,
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    result
}

/// **A key through the real dispatcher.** The viewport keys are the
/// engine's (`ScrollViewport::keyboard()`, applied when the focused path
/// leaves the key `Ignored`), so a key witness mounts its widget and presses
/// here — never `Widget::handle` directly, which no longer moves any offset.
/// Returns the KeyDown's result (`Handled` when the engine took it); ticks once
/// so the scrolled frame is committed.
pub fn key_down(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    key: openapp_platform::Key,
) -> openapp_widget::EventResult {
    let result = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: openapp_platform::Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    result
}

/// A focusable leaf of a fixed size that takes no key itself — the focused
/// descendant a viewport-key witness leaves its keys to.
struct KeyedLeaf(Size);
impl Renderable for KeyedLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for KeyedLeaf {
    // Heat 3 / U5-1 c — its fixed size through the one door.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.0))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "KeyedLeaf"
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

/// **A `viewport`-sized ScrollArea over a focused `content`-sized
/// leaf**, mounted at the window's top-left ([`mount_at`]) and settled, with
/// the offset at 0: the fixture a viewport-key witness presses [`key_down`]
/// into. Returns the harness and the area's controller.
pub fn mount_keyed_scroll_area(
    viewport: Size,
    content: Size,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_widgets::ScrollController,
) {
    let controller = openapp_widgets::ScrollController::new();
    let area_controller = controller.clone();
    let window = Size {
        width: viewport.width.max(600.0),
        height: viewport.height.max(600.0),
    };
    let mut h = mount_at(window, viewport, move || {
        openapp_widgets::scroll_area(KeyedLeaf(content)).with_controller(area_controller)
    });
    let window_id = h.window_id();
    let id = h
        .app_mut()
        .runtime_mut(window_id)
        .expect("the harness window's runtime")
        .find(openapp_platform::query::Query::type_name("KeyedLeaf"))[0];
    // The app's programmatic focus door (the w5-130 roster's `set_focus`).
    h.app_mut()
        .runtime_mut(window_id)
        .expect("the harness window's runtime")
        .set_focus(Some(id));
    h.tick_until_idle();
    controller.scroll_to_top();
    h.tick_until_idle();
    (h, controller)
}

/// **Paint the mounted window's WHOLE frame into `painter`** (a
/// recording painter), through the runtime's own paint walk. A declared viewport's bar is
/// the runtime's (it paints it in the node's after-children slot), so an
/// overlay witness records THIS, never a widget's `paint_over_children`.
pub fn paint_frame_into(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    painter: &mut dyn Painter,
) {
    let window = h.window_id();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("the harness window's runtime");
    runtime.mark_window_paint_dirty_for_test();
    runtime.paint(painter);
}

/// **Mount `widget` at `size` in the window's top-left corner** (a
/// `size`-tall, `size`-wide box in a `window`-sized app), so a wheel witness
/// addresses it at known window coordinates.
pub fn mount_at<W: openapp_widget::Widget + 'static>(
    window: Size,
    size: Size,
    widget: impl FnOnce() -> W + 'static,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    use openapp_widget::Sizable;
    mount(window, move || {
        openapp_widgets::column().child(
            openapp_widgets::container()
                .width(size.width)
                .height(size.height)
                .body(widget()),
        )
    })
}

/// **Assert two identical headless runs paint identical frames.**
///
/// Mounts `build()` twice (a fresh [`WidgetApp`](openapp_widget::WidgetApp)
/// each, via [`mount()`]), runs the same `script` on each, and compares the two
/// runs' final [`snapshot`](openapp_platform::headless::HeadlessHarness::snapshot)
/// byte-for-byte AND their id-sorted widget-bounds snapshot
/// ([`annotations`](openapp_platform::headless::HeadlessHarness::annotations)
/// `.bounds`). Panics naming the first differing physical pixel — its logical
/// position and the `hit_chain` under it — when the frames diverge, or
/// naming the first divergent widget when the bounds diverge.
///
/// This pins the invariant that a headless run is a pure function of its input:
/// no wall-clock leak (the synthetic clock does not move under bare ticks), no
/// hash-iteration-order leak, no uninitialised-state leak. A widget whose paint
/// depends on `HashMap` iteration order or an un-seeded RNG fails it.
///
/// `build` is called once per run, so it must construct FRESH state each time
/// (a captured `Signal` shared across both runs would couple them and hide a
/// real nondeterminism). `script` drives input through the harness and is
/// likewise run once per run; keep it coordinate-/key-based (no captured
/// per-instance `WidgetId`s) so it replays identically against both mounts.
pub fn assert_deterministic<W, B, S>(size: Size, build: B, script: S)
where
    W: openapp_widget::Widget + 'static,
    B: Fn() -> W,
    S: Fn(&mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>),
{
    // id-sorted `(WidgetId, Rect)` bounds of a mounted app's MAIN window.
    fn sorted_bounds(
        h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    ) -> Vec<(WidgetId, openapp_geo::Rect)> {
        let mut v = h.annotations().bounds;
        v.sort_by_key(|(id, _)| id.raw().get());
        v
    }

    // First run — capture its frame + bounds, then DROP it, so only ONE app is
    // ever live at a time (no cross-app interference through process-global
    // signal/registry state).
    let (frame_a, bounds_a) = {
        let mut a = mount(size, &build);
        script(&mut a);
        (a.snapshot(), sorted_bounds(&a))
    };

    // Second run — kept ALIVE through the comparison so `hit_chain` can explain
    // WHERE a divergence lands.
    let mut b = mount(size, &build);
    script(&mut b);
    let frame_b = b.snapshot();
    let bounds_b = sorted_bounds(&b);

    // ── Pixel comparison — byte-for-byte. ──
    if frame_a != frame_b {
        assert_eq!(
            (frame_a.width(), frame_a.height()),
            (frame_b.width(), frame_b.height()),
            "assert_deterministic: the two runs produced different-SIZED frames \
             ({}x{} vs {}x{}) — a layout nondeterminism, before any pixel could \
             be compared",
            frame_a.width(),
            frame_a.height(),
            frame_b.width(),
            frame_b.height(),
        );
        let width = frame_a.width();
        let scale = frame_a.scale_factor();
        let first = frame_a
            .rgba()
            .chunks_exact(4)
            .zip(frame_b.rgba().chunks_exact(4))
            .enumerate()
            .find(|(_, (pa, pb))| pa != pb);
        if let Some((i, (pa, pb))) = first {
            let x = (i as u32) % width;
            let y = (i as u32) / width;
            let lx = x as f32 / scale;
            let ly = y as f32 / scale;
            let chain = b.hit_chain(openapp_geo::Point::new(lx, ly));
            panic!(
                "assert_deterministic: two identical runs painted different \
                 frames — first differing physical pixel ({x}, {y}) (logical \
                 ({lx:.1}, {ly:.1})): run A = {pa:?}, run B = {pb:?}; hit_chain \
                 under that point: {chain:?}"
            );
        }
    }

    // ── Bounds comparison — id-sorted `(WidgetId, Rect)`, compared by mint
    // order: widget ids are process-unique, so run B's ids follow run A's, but
    // identical runs mint in the same order and lay out the same rects. ──
    if !same_layout(&bounds_a, &bounds_b) {
        let divergence = bounds_a
            .iter()
            .zip(bounds_b.iter())
            .zip(
                mint_offsets(&bounds_a)
                    .iter()
                    .zip(mint_offsets(&bounds_b).iter()),
            )
            .find(|(_, (oa, ob))| oa != ob)
            .map(|((a, b), ((off_a, _), (off_b, _)))| {
                format!("run A {a:?} (mint offset {off_a}) vs run B {b:?} (mint offset {off_b})")
            })
            .unwrap_or_else(|| {
                format!(
                    "run A has {} laid-out widgets, run B has {}",
                    bounds_a.len(),
                    bounds_b.len()
                )
            });
        panic!(
            "assert_deterministic: the two runs' id-sorted widget bounds diverge \
             — {divergence}"
        );
    }
}

/// Like [`mount()`] but pins the harness to `scale_factor` device pixels per
/// logical point (via
/// [`HeadlessHarness::with_scale_factor`](openapp_platform::headless::HeadlessHarness::with_scale_factor)).
/// Used by [`assert_scale_parity`] to mount the SAME tree at two scales; every
/// other setup step (text-registry factory, `tick_until_idle`) matches
/// [`mount()`] exactly.
fn mount_scaled<W: openapp_widget::Widget + 'static>(
    size: Size,
    scale_factor: f32,
    root: impl FnOnce() -> W,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    let app = openapp_widget::WidgetApp::new_once(|| openapp_widget::WidgetApp::root(root()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
        let __w606_mount_scale = scale_factor;
        crate::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.tick_until_idle();
    h
}

/// **Assert a tree lays out scale-independently.**
///
/// Mounts `build()` twice — once pinned to device scale `1.0`, once to `2.0`
/// (each a fresh [`WidgetApp`](openapp_widget::WidgetApp), via
/// `mount_scaled`) — runs the same `script` on each, and asserts:
///
/// - the two runs' id-sorted logical widget bounds
///   ([`annotations`](openapp_platform::headless::HeadlessHarness::annotations)
///   `.bounds`) are IDENTICAL — a widget that folds the device scale into a
///   logical dimension diverges here, and the panic names the first divergent
///   [`WidgetId`] plus both rects; and
/// - the `2×` framebuffer's physical dimensions are EXACTLY twice the `1×`
///   framebuffer's in each axis.
///
/// Pixel parity is deliberately NOT claimed: text and hairlines rasterise
/// differently at 2×, so only the LOGICAL layout and the frame's physical
/// dimensions are pinned.
///
/// `build` is called once per run, so it must construct FRESH state each time
/// (a captured behavioural `Signal` shared across both runs would couple them);
/// `script` is likewise run once per run, so keep it coordinate-/key-based (no
/// captured per-instance `WidgetId`s) — logical input coordinates are
/// scale-independent, so the same script drives both mounts identically.
///
/// Uses the scale pin ([`set_headless_scale_factor`](openapp_platform::App::set_headless_scale_factor),
/// installed by `with_scale_factor`); it does NOT touch
/// `set_scale_factor_provider`,
/// which would release the pin.
pub fn assert_scale_parity<W, B, S>(size: Size, build: B, script: S)
where
    W: openapp_widget::Widget + 'static,
    B: Fn() -> W,
    S: Fn(&mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>),
{
    // id-sorted `(WidgetId, Rect)` LOGICAL bounds of a mounted app's MAIN
    // window (`annotations().bounds` is window-logical, scale-independent).
    fn sorted_bounds(
        h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    ) -> Vec<(WidgetId, openapp_geo::Rect)> {
        let mut v = h.annotations().bounds;
        v.sort_by_key(|(id, _)| id.raw().get());
        v
    }

    // 1.0 run — capture its physical frame dims + logical bounds, then DROP it,
    // so only ONE app is ever live at a time (no cross-app interference through
    // process-global signal/registry state; matches `assert_deterministic`).
    let (dims_1x, bounds_1x) = {
        let mut a = mount_scaled(size, 1.0, &build);
        script(&mut a);
        let frame = a.snapshot();
        ((frame.width(), frame.height()), sorted_bounds(&a))
    };

    // 2.0 run.
    let (dims_2x, bounds_2x) = {
        let mut b = mount_scaled(size, 2.0, &build);
        script(&mut b);
        let frame = b.snapshot();
        ((frame.width(), frame.height()), sorted_bounds(&b))
    };

    // ── Logical-bounds parity — id-sorted `(WidgetId, Rect)`, exact, compared
    // by mint order (ids are process-unique; the two runs mint alike). ──
    if !same_layout(&bounds_1x, &bounds_2x) {
        let divergence = bounds_1x
            .iter()
            .zip(bounds_2x.iter())
            .zip(
                mint_offsets(&bounds_1x)
                    .iter()
                    .zip(mint_offsets(&bounds_2x).iter()),
            )
            .find(|(_, (oa, ob))| oa != ob)
            .map(|(((id_a, r_a), (id_b, r_b)), ((off_a, _), (off_b, _)))| {
                format!(
                    "first divergent widget: scale 1.0 {id_a:?} {r_a:?} (mint offset \
                     {off_a}) vs scale 2.0 {id_b:?} {r_b:?} (mint offset {off_b})"
                )
            })
            .unwrap_or_else(|| {
                format!(
                    "scale 1.0 laid out {} widgets, scale 2.0 laid out {}",
                    bounds_1x.len(),
                    bounds_2x.len()
                )
            });
        panic!(
            "assert_scale_parity: logical widget bounds are not \
             scale-independent — {divergence}"
        );
    }

    // ── Frame-dimension parity — the 2× frame is exactly 2× the 1× frame. ──
    assert_eq!(
        dims_2x,
        (dims_1x.0 * 2, dims_1x.1 * 2),
        "assert_scale_parity: the 2× framebuffer must be exactly twice the 1× \
         framebuffer in each axis — 1× was {dims_1x:?} physical px, 2× was \
         {dims_2x:?}"
    );
}

/// The harness window's [`Runtime`](openapp_widget::Runtime) of a mounted app
/// — the window the app stands for (`MAIN` unless built with
/// `WidgetApp::new_as`).
pub fn main_runtime(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> &openapp_widget::Runtime {
    h.app()
        .runtime(h.window_id())
        .expect("HeadlessHarness always provisions its window's runtime")
}

/// **A mounted widget's accessibility node AS PUBLISHED**: what the
/// runtime hands assistive technology for `id` — the widget's own
/// `Widget::accessibility()` with its DECLARED role and name folded in
/// (`Accessible::accessibility_role` / `accessibility_label`, explicit wins)
/// and the disabled bit applied. The published tree is the contract: a test
/// whose subject is a node's name or role reads it here, never through
/// `Widget::accessibility()` on the widget, which does not see the declared
/// name. `None` when `id` publishes no node.
pub fn published_node(
    rt: &openapp_widget::Runtime,
    id: WidgetId,
) -> Option<openapp_widget::AccessibilityNode> {
    rt.ax_hits()
        .into_iter()
        .find(|hit| hit.target == openapp_platform::AxTarget::Widget(id))
        .map(|hit| hit.node)
}

/// **The published node of a mounted app's ROOT** ([`published_node`]
/// of the window's root widget): a stateful witness mounts once ([`mount()`]),
/// drives its signals, ticks, and reads the root's node as published again.
pub fn published_root(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> Option<openapp_widget::AccessibilityNode> {
    let rt = main_runtime(h);
    published_node(rt, rt.root()?)
}

/// **The published node of `root`, mounted alone** (a 640 × 480
/// window, four frames, then [`published_node`] of the window's root). For a
/// witness whose subject is a single widget's published name / role. Fixed
/// frames, not [`mount()`]'s run-until-idle: a continuously animating widget (an
/// indeterminate progress bar) never idles, and its node is published from the
/// first frame.
pub fn published_root_node<W: openapp_widget::Widget + 'static>(
    root: impl FnOnce() -> W,
) -> Option<openapp_widget::AccessibilityNode> {
    published_root(&mount_fixed(root))
}

/// **Every node the window publishes with `root` mounted alone**, in
/// reading order (the mount of [`published_root_node`]). For a WRAPPER whose
/// node is its child's (a `FontPicker` publishes its `Combobox`'s, an
/// `InlineFilePicker` its `Tree`'s): the wrapper itself publishes nothing once
/// mounted, so a witness finds the delegated node here.
pub fn published_tree<W: openapp_widget::Widget + 'static>(
    root: impl FnOnce() -> W,
) -> Vec<openapp_widget::AccessibilityNode> {
    mount_fixed(root)
        .ax_walk()
        .into_iter()
        .map(|hit| hit.node)
        .collect()
}

/// `root` mounted alone in a 640 × 480 window, four fixed frames.
fn mount_fixed<W: openapp_widget::Widget + 'static>(
    root: impl FnOnce() -> W,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    let app = openapp_widget::WidgetApp::new_once(|| openapp_widget::WidgetApp::root(root()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 640.0,
            height: 480.0,
        };
        crate::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// The `Action` labels, in row order, of the `Menu` inside the topmost
/// mounted popup; `None` when no popup is open or its content is not a menu.
pub fn popup_menu_labels(rt: &openapp_widget::Runtime) -> Option<Vec<String>> {
    let popup_id = rt.popup_stack_topmost_id()?.widget_id();
    let popup = rt.widget::<openapp_widget::Popup>(popup_id)?;
    let mut kids = Vec::new();
    openapp_widget::Widget::children(&*popup, &mut kids);
    drop(popup);
    let menu = rt.widget::<openapp_widgets::Menu>(*kids.first()?)?;
    Some(
        menu.items()
            .iter()
            .filter(|item| item.is_item())
            .filter_map(|item| item.label())
            .collect(),
    )
}

/// Assert that enabled, real-widget controls with focusable AX roles accept
/// an inbound accessibility `Focus` action in the MAIN window.
///
/// Walks [`ax_walk`](openapp_platform::headless::HeadlessHarness::ax_walk),
/// routes Focus through the production action router, and checks
/// [`focused_widget`](openapp_platform::headless::HeadlessHarness::focused_widget).
/// Disabled nodes and synthetic collection items (`AxTarget::Item`) are skipped.
///
/// This checks focus only. It does not verify activation, editing, adjustment,
/// selection, or collection-item actions. Test those with `ax_press` or
/// `ax_set_value` and assert the resulting application state; enqueue success
/// alone does not prove that a control performed an action.
///
/// # Panics
///
/// Panics if no enabled focusable widget controls are published, or names the
/// first control that does not accept focus.
pub fn assert_focusable_via_accessibility(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) {
    use openapp_platform::{App, AxGesture, AxTarget};

    // Snapshot the focusable widget controls up-front (target + name) so the
    // borrow is released before we start mutating focus.
    let controls: Vec<(AxTarget, openapp_geo::WidgetId, String)> = h
        .ax_walk()
        .into_iter()
        .filter(|hit| !hit.node.state.disabled && openapp_a11y::role_is_focusable(hit.node.role))
        .filter_map(|hit| match hit.target {
            AxTarget::Widget(id) => {
                let name = hit
                    .announced_label
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", hit.target));
                Some((hit.target, id, name))
            }
            // v0.1 items are Click/ScrollIntoView-operable, not Focus targets.
            AxTarget::Item { .. } => None,
        })
        .collect();

    assert!(
        !controls.is_empty(),
        "assert_focusable_via_accessibility: the tree publishes no focusable \
         widget control to check — did you tick after mounting?"
    );

    let window = h.window_id();
    for (target, id, name) in controls {
        let enqueued = h.app_mut().ax_perform(window, target, AxGesture::Focus);
        let _ = h.tick();
        assert!(
            enqueued,
            "assert_focusable_via_accessibility: the inbound Focus request for \
             {name:?} was not even enqueued — the app does not route \
             screen-reader actions"
        );
        assert_eq!(
            h.focused_widget(),
            Some(id),
            "assert_focusable_via_accessibility: focusable control {name:?} is NOT \
             reachable by a screen-reader Focus action — focus did not land on \
             it"
        );
    }
}

// ─── Owner ruling #1 (audit 2026-09, A6-15) — Signal change spies ───────
//
// The `on_change(closure)` builders are gone: a widget WRITES its bound
// `Signal` and a consumer observes it with an `effect`. The behavioral
// witnesses that used a closure spy (`.on_change(move |v| seen.push(v))`)
// re-point to this helper — the house effect idiom over the bound Signal —
// and assert the same value sequence, after a `SignalRuntime::flush()` per
// step (effect delivery is flush-driven, not synchronous).

/// Each widget's mint offset from its run's first (lowest) id, paired with
/// its rect, in id-sorted order. Widget ids are process-unique, so a second
/// identical run's ids follow the first run's; the offsets they were minted
/// at, not their values, are what two runs share.
fn mint_offsets(list: &[(WidgetId, openapp_geo::Rect)]) -> Vec<(u64, openapp_geo::Rect)> {
    let base = list.first().map(|(id, _)| id.raw().get()).unwrap_or(0);
    list.iter()
        .map(|(id, r)| (id.raw().get() - base, *r))
        .collect()
}

/// Two id-sorted bound lists describe the same layout: the same number of
/// widgets, each widget at the same mint offset, and pairwise the same rect.
/// Comparing the offsets as well as the rects keeps a run that mints a
/// different widget set (with the same ordered rects) from passing.
fn same_layout(a: &[(WidgetId, openapp_geo::Rect)], b: &[(WidgetId, openapp_geo::Rect)]) -> bool {
    mint_offsets(a) == mint_offsets(b)
}

/// Record every value `sig` takes AFTER this call (the effect's registration
/// run is skipped, so the seed value is not recorded), in write order, one
/// entry per flush in which it was written. Returns the recorded values and
/// the owning [`EffectHandle`](openapp_signals::EffectHandle) — bind it
/// (`let (seen, _watch) = watch_changes(&sig);`): dropping it stops the spy.
///
/// Source signals are not memoized, so a same-value write IS recorded — the
/// spy therefore also witnesses a widget's "no-op writes are skipped" gate.
/// Consecutive writes without a flush between them coalesce into ONE entry
/// (the latest value), exactly as any effect observer would see them: flush
/// between the steps whose individual values you assert.
pub fn watch_changes<T: Clone + 'static>(
    sig: &(impl Clone + Into<openapp_signals::ReadSignal<T>>),
) -> (
    std::rc::Rc<std::cell::RefCell<Vec<T>>>,
    openapp_signals::EffectHandle,
) {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = std::rc::Rc::clone(&seen);
    let sig: openapp_signals::ReadSignal<T> = sig.clone().into();
    let first = std::cell::Cell::new(true);
    let handle = openapp_signals::guarded_effect(move || {
        let v = sig.get();
        if first.replace(false) {
            return;
        }
        sink.borrow_mut().push(v);
    });
    (seen, handle)
}

/// Count how many times `sig` is written AFTER this call (one per flush in
/// which it was written). The `usize`-payload sibling of [`watch_changes`]
/// for spies that only asserted a fire COUNT. Bind the handle.
pub fn count_changes<T: Clone + 'static>(
    sig: &(impl Clone + Into<openapp_signals::ReadSignal<T>>),
) -> (
    std::rc::Rc<std::cell::Cell<usize>>,
    openapp_signals::EffectHandle,
) {
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let sink = std::rc::Rc::clone(&count);
    let sig: openapp_signals::ReadSignal<T> = sig.clone().into();
    let first = std::cell::Cell::new(true);
    let handle = openapp_signals::guarded_effect(move || {
        let _ = sig.get();
        if first.replace(false) {
            return;
        }
        sink.set(sink.get() + 1);
    });
    (count, handle)
}

// ─── Owner ruling #1 (A6-15, W3) — the dialog family's close notification ──
//
// `ModalDialog` / `NotificationBanner` / `Toast` have no `on_dismiss`: a close
// IS the bound `visible` Signal going `true -> false`, on every path. The
// witnesses that counted `on_dismiss` invocations count that falling edge
// instead — the SAME "exactly once per close, never on open, never on a
// non-dismissing click" assertions over the reactive channel.

/// A `true -> false` transition counter over a `Signal<bool>` (the reactive
/// successor of an `on_dismiss` invocation counter). Returned by
/// [`count_falling_edges`]; owns the spy effect (dropping it stops the spy).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct FallingEdges {
    count: std::rc::Rc<std::cell::Cell<u32>>,
    _watch: openapp_signals::EffectHandle,
}

impl FallingEdges {
    /// The number of `true -> false` transitions observed so far. Flushes the
    /// signal runtime first, so a close a dispatch arm performed synchronously
    /// (`visible.set(false)` from the Esc / outside-click arm) is observed
    /// without the caller threading a `tick`/`flush` between the dispatch and
    /// the assertion — effect delivery is flush-driven, not synchronous.
    pub fn get(&self) -> u32 {
        openapp_signals::SignalRuntime::flush();
        self.count.get()
    }
}

/// Count every `true -> false` transition `visible` takes AFTER this call.
/// Same-value re-asserts (`visible.set(false)` while already `false`) are NOT
/// counted — the spy pins TRANSITIONS, which is exactly the "one close, one
/// notification" contract. Optionally runs `on_edge` on every falling edge
/// (e.g. an adversarial re-show writing `visible := true` back).
pub fn count_falling_edges(visible: &openapp_signals::Signal<bool>) -> FallingEdges {
    count_falling_edges_with(visible, || {})
}

/// [`count_falling_edges`] with a per-edge hook.
pub fn count_falling_edges_with(
    visible: &openapp_signals::Signal<bool>,
    on_edge: impl Fn() + 'static,
) -> FallingEdges {
    let count = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let sink = std::rc::Rc::clone(&count);
    let sig = visible.clone();
    let prev = std::cell::Cell::new(sig.peek());
    let watch = openapp_signals::guarded_effect(move || {
        let now = sig.get();
        let was = prev.replace(now);
        if was && !now {
            sink.set(sink.get() + 1);
            on_edge();
        }
    });
    FallingEdges {
        count,
        _watch: watch,
    }
}

/// A fire counter over an [`Event<T>`](openapp_signals::Event) — the reactive
/// successor of a `.on_xxx(move || count += 1)` spy for the one-shots that
/// survived as events (`FormDialog::applied` / `cancelled`, `Wizard::finished`
/// / `cancelled`, `TabPanel::closed` / `detached`). Returned by
/// [`count_fires`]; owns the `Subscription` (dropping it stops the spy).
pub struct Fires {
    count: std::rc::Rc<std::cell::Cell<u32>>,
    _sub: openapp_signals::EventSubscription,
}

impl Fires {
    /// The number of deliveries so far. Flushes the signal runtime first —
    /// one-shots deliver in the flush's effect phase, not synchronously at
    /// the `fire`.
    pub fn get(&self) -> u32 {
        openapp_signals::SignalRuntime::flush();
        self.count.get()
    }
}

/// Count every delivery of `ev` AFTER this call (see [`Fires`]).
pub fn count_fires<T: 'static>(ev: &openapp_signals::Event<T>) -> Fires {
    let count = std::rc::Rc::new(std::cell::Cell::new(0u32));
    let sink = std::rc::Rc::clone(&count);
    let sub = ev.subscribe(move |_| sink.set(sink.get() + 1));
    Fires { count, _sub: sub }
}

/// Explicit painter-independent preparation for a detached widget fixture.
/// Returns the test-owned source so repeated bounds changes can be published
/// without rebinding. Production mounted widgets receive the runtime's source.
/// Call this before paint or direct interaction queries; paint helpers do not
/// secretly establish interaction geometry.
pub fn prepare_widget_geometry(
    widget: &mut dyn openapp_widget::Widget,
    bounds: Rect,
) -> openapp_signals::Signal<Option<Rect>> {
    let source = openapp_signals::Signal::new(Some(bounds));
    if let Some(declaration) = widget.geometry() {
        let theme = std::rc::Rc::new(Theme::light());
        let style = Signal::new(Some(ComputedStyle::from_theme(&theme)));
        let app_theme = Signal::new_shared_payload(Some(theme));
        let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
        let pseudo = Signal::new(produced_pseudo_state(widget));
        let _ = declaration.bind(openapp_widget::GeometryBinding::detached_with_theme(
            source.read_only(),
            direction.read_only(),
            style.read_only(),
            app_theme.read_only(),
            pseudo.read_only(),
        ));
    }
    openapp_signals::SignalRuntime::settle_derived();
    refresh_widget_geometry(widget, bounds);
    source
}

/// **One detached fixture widget's geometry source, bound ONCE**. A mounted widget's geometry handles bind once per mount — a
/// second bind while bound panics in debug builds — so a fixture that paints
/// one widget frame after frame binds it on the first frame and publishes
/// every later frame's bounds through the SAME source. Keep one per widget
/// instance (a rebuilt widget gets a fresh one).
#[derive(Default)]
pub struct FixtureGeometry {
    paint_fixture: Option<openapp_widget::DetachedPaintFixture>,
    source: Option<openapp_signals::Signal<Option<Rect>>>,
    style: Option<Signal<Option<ComputedStyle>>>,
    direction: Option<Signal<openapp_geo::LayoutDirection>>,
    app_theme: Option<Signal<Option<std::rc::Rc<Theme>>>>,
    pseudo: Option<Signal<openapp_widget::PseudoBits>>,
}

impl FixtureGeometry {
    /// Observe this fixture's authoritative published allocation, without
    /// subscribing or copying it into another geometry owner.
    pub fn bounds(&self) -> Option<Rect> {
        self.source.as_ref()?.peek()
    }

    /// Publish `bounds` into the widget's geometry: the first call binds the
    /// widget's declaration to a fixture-owned source, every later call sets
    /// that source. No preparation — for fixtures that prepare with their own
    /// context.
    pub fn publish(&mut self, widget: &dyn openapp_widget::Widget, bounds: Rect) {
        self.publish_inputs(
            widget,
            bounds,
            None,
            None,
            openapp_geo::LayoutDirection::Ltr,
            produced_pseudo_state(widget),
        );
    }

    /// Explicit geometry inputs matching the fixture's actual paint cascade.
    pub fn publish_with_style(
        &mut self,
        widget: &dyn openapp_widget::Widget,
        bounds: Rect,
        style: ComputedStyle,
        direction: openapp_geo::LayoutDirection,
    ) {
        self.publish_inputs(
            widget,
            bounds,
            Some(style),
            None,
            direction,
            produced_pseudo_state(widget),
        );
    }

    /// Full actual detached cascade and state inputs for state-dependent geometry.
    pub fn publish_with_theme(
        &mut self,
        widget: &dyn openapp_widget::Widget,
        bounds: Rect,
        style: ComputedStyle,
        app_theme: std::rc::Rc<Theme>,
        direction: openapp_geo::LayoutDirection,
        pseudo: openapp_widget::PseudoBits,
    ) {
        self.publish_inputs(
            widget,
            bounds,
            Some(style),
            Some(app_theme),
            direction,
            pseudo,
        );
    }

    fn publish_inputs(
        &mut self,
        widget: &dyn openapp_widget::Widget,
        bounds: Rect,
        style: Option<ComputedStyle>,
        app_theme: Option<std::rc::Rc<Theme>>,
        direction: openapp_geo::LayoutDirection,
        pseudo: openapp_widget::PseudoBits,
    ) {
        if let Some(source) = &self.source {
            source.set_if_changed(Some(bounds));
            if let Some(style) = style {
                self.style.as_ref().unwrap().set_if_changed(Some(style));
            }
            self.direction.as_ref().unwrap().set_if_changed(direction);
            if let Some(theme) = app_theme {
                self.app_theme.as_ref().unwrap().set_if_changed(Some(theme));
            }
            self.pseudo.as_ref().unwrap().set_if_changed(pseudo);
        } else {
            let source = Signal::new(Some(bounds));
            let style = Signal::new(style);
            let direction = Signal::new(direction);
            let app_theme = Signal::new_shared_payload(app_theme);
            let pseudo = Signal::new(pseudo);
            let paint_fixture = openapp_widget::DetachedPaintFixture::new(
                openapp_widget::GeometryBinding::detached_with_theme(
                    source.read_only(),
                    direction.read_only(),
                    style.read_only(),
                    app_theme.read_only(),
                    pseudo.read_only(),
                ),
            );
            if let Some(declaration) = widget.geometry() {
                let _ = declaration.bind(paint_fixture.binding());
            }
            self.paint_fixture = Some(paint_fixture);
            self.source = Some(source);
            self.style = Some(style);
            self.direction = Some(direction);
            self.app_theme = Some(app_theme);
            self.pseudo = Some(pseudo);
        }
    }

    /// Own-node paint with the exact persistent geometry/paint key. No inline
    /// child recursion is implied, unlike `paint`'s transient subtree mode.
    pub fn paint_body(&self, ctx: &mut PaintCtx<'_>, widget: &dyn openapp_widget::Widget) {
        self.paint_fixture
            .as_ref()
            .expect("paint fixture has not published geometry")
            .paint_body(ctx, widget);
    }

    /// Record this prepared fixture's own-node ink under its existing owner.
    /// Inputs come from the same publication used by geometry; nothing rebinds.
    /// Requires `prepare` or a full `publish_with_theme` publication first.
    /// Like the standalone mock helper, this records at scale1.0; custom-scale
    /// fixtures pass their own context to `paint_body`.
    pub fn paint_into_mock(&self, widget: &dyn openapp_widget::Widget) -> MockPainter {
        let theme = self
            .app_theme
            .as_ref()
            .and_then(Signal::peek)
            .expect("fixture paint requires its published application theme");
        let style = self
            .style
            .as_ref()
            .and_then(Signal::peek)
            .expect("fixture paint requires its published computed style");
        let direction = self
            .direction
            .as_ref()
            .expect("fixture direction not published")
            .peek();
        let pseudo = self
            .pseudo
            .as_ref()
            .expect("fixture pseudo state not published")
            .peek();
        // Use the exact published input in a new immutable fixture view.
        // No state is copied back into the runtime that produced it.
        // Fixture id: inert identity in an isolated paint-input view.
        let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        let arena = WidgetArena::for_detached_paint(id, pseudo);
        let mut painter = MockPainter::new();
        {
            let mut ctx = themed_paint_ctx(&mut painter, &theme, 1.0, id, &arena);
            ctx.theme = style;
            ctx.direction = direction;
            with_node_layer(&mut ctx, widget, |ctx| self.paint_body(ctx, widget));
        }
        painter
    }

    /// Paint using the exact key installed by this fixture's initial binding.
    /// Publication changes values, never authority; painting never rebinds.
    pub fn paint(&self, ctx: &mut PaintCtx<'_>, widget: &dyn openapp_widget::Widget) {
        self.paint_fixture
            .as_ref()
            .expect("paint fixture has not published geometry")
            .paint(ctx, widget);
    }

    /// [`Self::publish`] then the testkit's detached preparation — the
    /// rebind-free form of [`prepare_widget_geometry`] for a widget painted
    /// more than once.
    pub fn prepare(&mut self, widget: &mut dyn openapp_widget::Widget, bounds: Rect) {
        let app_theme = std::rc::Rc::new(Theme::light());
        self.publish_with_theme(
            widget,
            bounds,
            ComputedStyle::from_theme(&app_theme),
            app_theme,
            openapp_geo::LayoutDirection::Ltr,
            produced_pseudo_state(widget),
        );
        openapp_signals::SignalRuntime::settle_derived();
        refresh_widget_geometry(widget, bounds);
    }
}

/// Refresh an already bound detached fixture after state or bounds changes.
/// The caller publishes bounds through the source returned by
/// `prepare_widget_geometry`; this function does not replace that binding.
pub fn refresh_widget_geometry(widget: &dyn openapp_widget::Widget, bounds: Rect) {
    openapp_signals::SignalRuntime::settle_derived();
    let app_theme = openapp_style::Theme::light();
    let theme = ComputedStyle::from_theme(&app_theme);
    // Detached geometry preparation over a FRESH arena carrying only the
    // runtime-produced DISABLED bit (card w3-05, [`detached_arena`]) — the
    // text family resolves its disabled rung while preparing geometry.
    let (arena, widget_id) = detached_arena(widget);
    let ctx = {
        let __geometry_ctx_migration_1_viewport: openapp_geo::space::Rect<
            openapp_geo::space::Window,
        > = openapp_geo::Rect::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        );
        let __geometry_ctx_migration_1_theme: &openapp_style::ComputedStyle = &theme;
        let __geometry_ctx_migration_1_app_theme: &openapp_style::Theme = &app_theme;
        let __geometry_ctx_migration_1_arena: &openapp_widget::WidgetArena = &arena;
        let __geometry_ctx_migration_1_widget_id: openapp_geo::WidgetId = widget_id;
        let __geometry_ctx_migration_1_scale_factor: f32 = 1.0;
        let __geometry_ctx_migration_1_direction: openapp_geo::LayoutDirection =
            openapp_geo::LayoutDirection::Ltr;
        openapp_widget::GeometryCtx::new_detached(
            __geometry_ctx_migration_1_theme,
            __geometry_ctx_migration_1_app_theme,
            __geometry_ctx_migration_1_arena,
            __geometry_ctx_migration_1_widget_id,
            __geometry_ctx_migration_1_viewport,
            __geometry_ctx_migration_1_scale_factor,
            __geometry_ctx_migration_1_direction,
        )
    };
    ctx.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
}

mod disabled_pixel_capture;

/// Sample one RGBA8888 **Premul** pixel from the fixed disabled-paint fixture.
///
/// The fixture has width 220, a light theme, scale 1, origin (0, 0), sentinel
/// clear (0x10, 0xfe, 0xdc, 0xff), and widget id 1. Height is explicit because
/// the original RadioGroup fixture uses 48 while the other controls use 40. The
/// caller supplies an in-bounds sample and already-produced pseudo bits; this
/// standalone oracle does not implement runtime disabled propagation.
///
/// `build` runs on the shared worker inside a fresh SignalScope after the
/// existing style cache reset. Construct reactive widgets inside the closure.
/// The return order is RGBA with premultiplied channels, never Unpremul.
/// Optional OPENAPP_W413_CAPTURE_DIR / OPENAPP_W413_CAPTURE_LEG diagnostics
/// preserve the complete Premul frame for the card's G1/G2 comparison.
pub fn sample_disabled_pixel_rgba8888_premul<F>(
    surface_height: i32,
    sample: (i32, i32),
    bits: openapp_widget::PseudoBits,
    build: F,
) -> (u8, u8, u8, u8)
where
    F: FnOnce(&mut PaintCtx<'_>, Rect) + Send + 'static,
{
    const SURFACE_W: i32 = 220;
    assert!(
        surface_height > 0,
        "disabled fixture height must be positive"
    );
    assert!(
        (0..SURFACE_W).contains(&sample.0) && (0..surface_height).contains(&sample.1),
        "disabled fixture sample must be inside its surface"
    );
    let full_bounds = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: SURFACE_W as f32,
            height: surface_height as f32,
        },
    };
    let capture_name = std::thread::current()
        .name()
        .unwrap_or("unnamed-disabled-sample")
        .to_owned();
    on_main(move || {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let theme = Theme::light();
            let info = ImageInfo::new_n32_premul((SURFACE_W, surface_height), None);
            let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
            let mut painter = build_test_painter(surface);
            painter.fill_rect(
                full_bounds,
                &Paint::Solid(Color::rgba(0x10, 0xFE, 0xDC, 0xFF)),
            );

            let computed = (theme).clone();
            // Fixture id: preserve the original tests' inert id in this fresh,
            // fixture-only pseudo sidecar; never publish it to a live runtime arena.
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            // Card w3-05: the RUNTIME produces `pseudo::DISABLED` from the
            // `.disabled(..)` input before paint (paint no longer writes it);
            // this standalone harness has no runtime, so the caller passes the
            // bits the runtime produces for the frame's root.
            let arena = WidgetArena::for_detached_paint(widget_id, bits);

            {
                let mut ctx = themed_paint_ctx(
                    &mut painter as &mut dyn Painter,
                    &computed,
                    1.0,
                    widget_id,
                    &arena,
                );
                build(&mut ctx, full_bounds);
            }

            let mut painted =
                drain_test_painter(painter).expect("test-mode painter must yield surface");
            let canonical = ImageInfo::new(
                (SURFACE_W, surface_height),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let row_bytes = (SURFACE_W as usize) * 4;
            let mut bytes = vec![0u8; (SURFACE_W as usize) * (surface_height as usize) * 4];
            let ok = painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
            assert!(ok, "Surface::read_pixels failed");
            disabled_pixel_capture::record_rgba8888_premul(
                &capture_name,
                surface_height,
                sample,
                bits,
                &bytes,
            );

            let idx = ((sample.1 as usize) * (SURFACE_W as usize) + (sample.0 as usize)) * 4;
            (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
        })
    })
}

/// Count RGBA8888 **Unpremul** pixels matching a predicate in the explicit
/// width-by-height readback from the surface origin. Predicate calls retain
/// row-major order and straight channels; the surface is not repainted.
///
/// Dimensions are supplied by each existing fixture, rather than silently
/// replaced with the allocation's full size. Readback failure panics, matching
/// the original test helpers. This is distinct from the Premul disabled sampler.
pub fn count_surface_rgba8888_unpremul(
    surface: &mut skia_safe::Surface,
    w: i32,
    h: i32,
    pred: impl Fn(u8, u8, u8, u8) -> bool,
) -> u32 {
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let row_bytes = (w as usize) * 4;
    let mut buf = vec![0u8; (h as usize) * row_bytes];
    assert!(
        surface.read_pixels(&info, &mut buf, row_bytes, (0, 0)),
        "read_pixels failed"
    );
    let mut n = 0;
    for y in 0..h {
        for x in 0..w {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            if pred(buf[i], buf[i + 1], buf[i + 2], buf[i + 3]) {
                n += 1;
            }
        }
    }
    n
}

/// Enqueue a raw AT request on the same window router used by the platform.
/// The next harness tick performs delivery; this helper never invokes a binding.
pub fn queue_ax_request(rt: &mut openapp_widget::Runtime, request: accesskit::ActionRequest) {
    struct Sink;
    impl openapp_widget::AdapterBackendSeal for Sink {}
    impl openapp_widget::adapter_handle::AdapterBackend for Sink {
        fn update_if_active(&self, _: openapp_widget::AxTreeUpdate) {}
    }
    let router = std::sync::Arc::new(openapp_widget::register_action_handler(|_| {}));
    rt.set_adapter_handle(openapp_widget::adapter_handle::AdapterHandle::new(
        Box::new(Sink),
        router.clone(),
    ));
    router.at_thread_send(request);
}

/// Resolve logical run indices through the actual published window owner map.
/// An absent run uses an unmapped wire node; the production decoder refuses it.
pub fn queue_ax_selection(
    rt: &mut openapp_widget::Runtime,
    owner: WidgetId,
    anchor: openapp_a11y::AxTextPosition,
    focus: openapp_a11y::AxTextPosition,
) {
    let _ = rt.publish_full_ax_tree().into_accesskit();
    let run = |position: openapp_a11y::AxTextPosition| {
        let state = rt.ax_state_for_test();
        accesskit::TextPosition {
            node: state
                .ax_text_run_nodes()
                .get(&owner)
                .and_then(|runs| runs.get(position.run))
                .copied()
                .unwrap_or(accesskit::NodeId(u64::MAX)),
            character_index: position.character,
        }
    };
    let selection = accesskit::TextSelection {
        anchor: run(anchor),
        focus: run(focus),
    };
    queue_ax_request(
        rt,
        accesskit::ActionRequest {
            action: accesskit::Action::SetTextSelection,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(owner.raw().get()),
            data: Some(accesskit::ActionData::SetTextSelection(selection)),
        },
    );
}

/// A real mounted root for tests formerly calling the retired ctx-less hooks.
/// Its only inbound operation queues the production AT protocol.
pub struct AxFixture {
    harness: openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
}
impl AxFixture {
    pub fn new(widget: impl openapp_widget::Widget + 'static) -> Self {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        Self {
            harness: mount_fixed(|| widget),
        }
    }
    pub fn selection(
        &mut self,
        anchor: openapp_a11y::AxTextPosition,
        focus: openapp_a11y::AxTextPosition,
    ) {
        let window = self.harness.window_id();
        let rt = self.harness.app_mut().runtime_mut(window).unwrap();
        let root = rt.root().unwrap();
        queue_ax_selection(rt, root, anchor, focus);
        {
            let __w606_frame_count: u64 = 2;
            let _ = self.harness.now();
            for _ in 0..__w606_frame_count {
                let _ = self.harness.tick();
            }
        };
    }
    pub fn text(&self) -> Option<openapp_a11y::AxTextContent> {
        let rt = self
            .harness
            .app()
            .runtime(self.harness.window_id())
            .unwrap();
        rt.arena().get(rt.root().unwrap())?.accessibility_text()
    }
    pub fn item(&mut self, key: u64, action: accesskit::Action) {
        let window = self.harness.window_id();
        let rt = self.harness.app_mut().runtime_mut(window).unwrap();
        let _ = rt.publish_full_ax_tree().into_accesskit();
        let target = rt
            .ax_state_for_test()
            .ax_item_nodes()
            .get(&(rt.root().unwrap(), key))
            .copied()
            .expect("fixture must publish the requested item");
        queue_ax_request(
            rt,
            accesskit::ActionRequest {
                action,
                target_tree: accesskit::TreeId::ROOT,
                target_node: target,
                data: None,
            },
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = self.harness.now();
            for _ in 0..__w606_frame_count {
                let _ = self.harness.tick();
            }
        };
    }
}

/// The declared toolbar items, preserving their arena ids and declaration order.
/// The toolbar's one resident overflow chip is not a declared item: it is
/// excluded, and asserted present exactly once.
pub fn toolbar_declared_children(arena: &WidgetArena, toolbar: WidgetId) -> Vec<WidgetId> {
    let widget = arena.get(toolbar).expect("toolbar is arena resident");
    assert_eq!(
        widget.type_name(),
        "Toolbar",
        "fixture owner must be a Toolbar"
    );
    let mut children = Vec::new();
    widget.children(&mut children);
    let mut internal = 0;
    children.retain(|id| {
        if arena
            .get(*id)
            .expect("toolbar child is arena resident")
            .type_name()
            == "ToolbarOverflowChip"
        {
            internal += 1;
            false
        } else {
            true
        }
    });
    assert_eq!(
        internal, 1,
        "nonempty fixture has exactly one resident overflow chip"
    );
    children
}

#[cfg(test)]
mod retained_fixture_paint_controls {
    use super::*;
    struct Owner(openapp_widget::GeometryBounds);
    impl Renderable for Owner {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect) {
            ctx.with_local(&self.0, |p| {
                p.fill_local_rect(
                    openapp_geo::space::Rect::new(1.0, 2.0, 3.0, 4.0),
                    Color::rgb(0, 0, 0),
                )
            });
        }
    }
    impl openapp_widget::Widget for Owner {
        // Heat 3 / U5-1 c — no size of its own.
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
            Some(openapp_widget::GeometryMount::bounds(&self.0))
        }
    }
    #[test]
    fn retained_mock_paint_preserves_source_and_refuses_another_widget_owner() {
        on_main(|| {
            let mut a = Owner(openapp_widget::GeometryBounds::default());
            let mut b = Owner(openapp_widget::GeometryBounds::default());
            let mut fixture_a = FixtureGeometry::default();
            let mut fixture_b = FixtureGeometry::default();
            let bounds = Rect::new(11.0, 17.0, 60.0, 40.0);
            fixture_a.prepare(&mut a, bounds);
            fixture_b.prepare(&mut b, bounds);
            let source = fixture_a.source.as_ref().unwrap().id();
            assert!(!fixture_a.paint_into_mock(&a).calls.is_empty());
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || fixture_b.paint_into_mock(&a)
                ))
                .is_err(),
                "paint helper must not adopt or rebind another widget's geometry"
            );
            fixture_a.prepare(&mut a, Rect::new(19.0, 23.0, 80.0, 50.0));
            assert!(!fixture_a.paint_into_mock(&a).calls.is_empty());
            assert_eq!(
                fixture_a.source.as_ref().unwrap().id(),
                source,
                "same source after repeated preparation and paint"
            );
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    FixtureGeometry::default().paint_into_mock(&a)
                }))
                .is_err(),
                "unpublished fixture cannot create inputs while painting"
            );
        });
    }
    struct PseudoWitness(std::rc::Rc<std::cell::Cell<openapp_widget::PseudoBits>>);
    impl Renderable for PseudoWitness {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect) {
            self.0.set(ctx.arena.pseudo_state_bits(ctx.widget_id()));
        }
    }
    impl openapp_widget::Widget for PseudoWitness {
        // Heat 3 / U5-1 c — no size of its own.
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size::default()))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    #[test]
    fn retained_mock_paint_uses_the_published_focus_pseudo_state() {
        on_main(|| {
            let seen = std::rc::Rc::new(std::cell::Cell::new(0));
            let widget = PseudoWitness(seen.clone());
            let mut fixture = FixtureGeometry::default();
            let theme = std::rc::Rc::new(Theme::light());
            let style = ComputedStyle::from_theme(&theme);
            let bounds = Rect::new(11.0, 17.0, 60.0, 40.0);
            let focused = openapp_widget::pseudo::FOCUS;
            fixture.publish_with_theme(
                &widget,
                bounds,
                style.clone(),
                theme.clone(),
                openapp_geo::LayoutDirection::Ltr,
                focused,
            );
            fixture.paint_into_mock(&widget);
            assert_eq!(seen.get(), focused);
            fixture.publish_with_theme(
                &widget,
                bounds,
                style,
                theme,
                openapp_geo::LayoutDirection::Ltr,
                0,
            );
            fixture.paint_into_mock(&widget);
            assert_eq!(seen.get(), 0, "focus does not stick after republication");
        });
    }
}

/// Captured-frame evidence, with no warmup or implicit clock advance.
pub mod dump;
pub use dump::dump;
pub use openapp_paint::test_support::golden::GoldenUpdate;

/// Measured shared structural recipes.
pub mod fixtures;
/// Named image comparisons and complete runtime sheets.
pub mod sheet;

/// Mounted ColumnView scene observations (U4-9).
pub mod column_fixture;

pub mod strip_fixture;

/// Complete native-window protocol observations through the runtime binding.
pub use openapp_widget::test_support::{RecordingWindowSink, WindowSinkEvent};

/// **The name of the ITEM that carries a collection's
/// selection.** The NS-tier container (`collection_a11y::container_node`)
/// never names or selects the choice; the choice lives on exactly one item of
/// `widget.accessibility_items()` — a tab's / row's / day's / option's
/// `selected`, or a radio option's `checked == Some(On)`. Returns that item's
/// name (`None` when no item carries the selection or the widget publishes no
/// items). Reads the widget directly (no mount), like `Widget::accessibility`.
pub fn selected_item_name(widget: &dyn openapp_widget::Widget) -> Option<String> {
    widget
        .accessibility_items()?
        .items
        .into_iter()
        .find(|item| {
            item.node.state.selected
                || item.node.state.checked == Some(openapp_widget::AxToggle::On)
        })
        .and_then(|item| item.node.name)
}
