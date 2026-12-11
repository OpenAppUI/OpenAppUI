//! INTENTIONAL RED — phase5.8-StyleCascade `cascade-sole-resolver`.
//!
//! Re-pointed by card `container-opacity`: the parent declares its inherited
//! override as `StyleProps.color` (the `Styled::color` property, surfaced by
//! `Widget::style_properties`); the `Widget::style_override` overlay the
//! narrative below describes is retired. The contract is unchanged.
//!
//! ╔════════════════════════════════════════════════════════════════════╗
//! ║ EXPECTED TO FAIL until phase5.8-StyleCascade `cascade-sole-resolver` ║
//! ╚════════════════════════════════════════════════════════════════════╝
//!
//! **What this witnesses.** The PRODUCTION runtime paint walk
//! (`Runtime::paint` → `paint_subtree`) must resolve a PER-NODE style
//! cascade so a child whose parent overrides an INHERITED field
//! (`color`) reads the parent's cascaded value through `ctx.theme`, NOT
//! the single root `ComputedStyle`. ARCH §8.3 documents a top-down
//! per-widget cascade; today that cascade does not exist as a runtime
//! reality (`docs/build/phase5.8-StyleCascade/INVESTIGATION.md` §4 — the
//! "one root `ComputedStyle` threaded unchanged through the whole paint
//! tree" finding).
//!
//! **Band-aid-immune observable (AP#15).** A recording `Painter`
//! (`RecordingPainter`) installed into the real `Runtime::paint`
//! captures EVERY `fill_rect`'s `Paint::Solid` color tuple. The tree is
//! a `StyledParent` that overrides `fn style() -> Some(&Style{ color:
//! Some(Color::rgb(0xAB,0xCD,0xEF)), .. })` with a single `ColorLeaf`
//! child whose paint body is `fill_rect(bounds,
//! &Paint::Solid(ctx.theme.ink(ctx.app_theme())))`. After `Runtime::layout` +
//! `Runtime::paint`, the witness asserts the recorded CHILD fill color
//! tuple `== (0xAB, 0xCD, 0xEF)`. This is a REAL recorded pixel-fill
//! color through the production paint walk — not a return value, not a
//! trace span, not a `NextWake` proxy. A "value reaches consumer" /
//! existence-only test cannot satisfy it: the assertion pins the
//! SEMANTIC color the child paints.
//!
//! **Why it is RED today (the gap).** `paint_subtree`
//! (`crates/openapp-widget/src/runtime.rs:9305`) overwrites only
//! `ctx.widget_id = id` per recursion frame
//! (`crates/openapp-widget/src/runtime.rs:9358`) and NEVER touches
//! `ctx.theme`; it never calls `widget.style_override()`. The root paint entry
//! borrows ONE root `ComputedStyle`
//! (`crates/openapp-widget/src/runtime.rs:6602-6611`:
//! `theme_rc = Rc::clone(&self.theme)` →
//! `theme_borrow = theme_rc.borrow()` →
//! `PaintCtx::new_with_damage(painter, &theme_borrow, ...)`) and threads
//! it unchanged into every paint frame via the single root
//! `paint_subtree` call (`crates/openapp-widget/src/runtime.rs:6821`).
//! There is ZERO per-node cascade. The child therefore reads the ROOT
//! `ComputedStyle::color` (seeded by `set_theme` here to a DISTINCT
//! sentinel — `ROOT_SENTINEL_COLOR`, NOT the parent's override), so the
//! recorded child fill is the sentinel and the
//! `== (0xAB,0xCD,0xEF)` assertion FAILS at the genuine downstream
//! comparison.
//!
//! `cascade()` itself (`crates/openapp-style/src/cascade.rs:36`) already
//! resolves `color` as an INHERITED field (`local.color.unwrap_or(
//! parent.color)`); the gap is purely that the runtime never INVOKES it
//! per node.
//!
//! **Greenability — how the wiring greens it.** The
//! `cascade-sole-resolver` card makes `paint_subtree` the SOLE runtime
//! cascade resolver: take a `parent_computed: &ComputedStyle` parameter
//! (root call seeds it from the borrowed root `ComputedStyle`); at the
//! TOP of each frame resolve
//! `node_computed = match widget.style_override() { None => pass parent through,
//! Some(local) => cascade(parent_computed, local) }`; save the owned
//! `ctx.theme`, set `ctx.theme = node_computed`, recurse into children
//! with `&node_computed` as their parent, restore on exit. The owned
//! `PaintCtx.theme` (delivered by the sibling `paintctx-theme` card —
//! the `&'a` borrow type at `crates/openapp-widget/src/paint.rs:65`
//! makes the field-swap `E0597` today) enables the save/restore.
//! `surface`/`error` are root-pinned by the sibling `surface-error`
//! card and a dark-discriminator preserves the root `background` for
//! `is_dark_cascade` (cascade.rs resets `background` to TRANSPARENT for
//! every non-root node — the third blocking hazard, handled atomically
//! by this card). Once that lands, the child's `ctx.theme.color` at its
//! OWN paint frame is the parent-cascaded `0xABCDEF`, the recorded
//! child fill becomes `(0xAB,0xCD,0xEF)`, and this witness flips GREEN.
//!
//! **AP#18 revert-replay.** Reverting the per-node cascade (restoring
//! the single-root thread — i.e. removing the
//! `match widget.style_override() { .. cascade(..) }` per-frame resolve +
//! `ctx.theme` save/restore in `paint_subtree`) re-REDs this witness:
//! the child reverts to reading the ROOT `ComputedStyle::color`
//! (`ROOT_SENTINEL_COLOR`), so the recorded child fill is the sentinel
//! and the `== (0xAB,0xCD,0xEF)` assertion fails again.
//!
//! ───────────────────────────────────────────────────────────────────
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or
//! invert its assertions. It is a committed, un-ignored AP#15 RED
//! acceptance gate and is EXPECTED to fail until the
//! `cascade-sole-resolver` production wiring lands. Flip it GREEN ONLY
//! by landing that wiring — never by editing the test. See the planning
//! guide §"RED tests on `main` are the point".
//! ───────────────────────────────────────────────────────────────────
//!
//! Registry: `docs/build/phase5.8-StyleCascade/INDEX.md`
//! (RED-test registry — entry `cascade-sole-resolver`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ══════════════════════════════════════════════════════════════════════
// Singleton-worker-thread routing (signal-runtime thread affinity).
//
// Every `Signal::new` / `SignalRuntime` op must run on the thread that
// initialized the runtime. Mirrors the singleton-worker idiom used by
// `tests/seam_xwindow_theme_propagation.rs` +
// `tests/damage_engaged_removal_erases_vacated_region.rs`.
// ══════════════════════════════════════════════════════════════════════

use openapp_test_worker::on_main;

// ══════════════════════════════════════════════════════════════════════
// Geometry / colors.
// ══════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// The parent-local rect the child leaf is placed at.
const CHILD_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 20.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

/// The INHERITED `color` the parent overrides via `style()`. The child's
/// `fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())))` must record THIS
/// tuple once the per-node cascade lands — `color` inherits from the
/// parent (cascade.rs:39).
const PARENT_OVERRIDE_COLOR: Color = Color::rgb(0xAB, 0xCD, 0xEF);

/// A DISTINCT sentinel seeded as the ROOT `ComputedStyle::color` via
/// `Runtime::set_theme`. Deliberately NOT `PARENT_OVERRIDE_COLOR` and
/// NOT a palette default, so the RED-vs-GREEN discrimination is sharp:
/// today the child reads THIS (the root color, threaded unchanged); once
/// the per-node cascade lands the child reads `PARENT_OVERRIDE_COLOR`.
const ROOT_SENTINEL_COLOR: Color = Color::rgb(0x12, 0x34, 0x56);

// ══════════════════════════════════════════════════════════════════════
// Recording painter — the band-aid-immune observable.
//
// Captures every `fill_rect`'s `Paint::Solid` color tuple. The child's
// paint body fills exactly one solid rect with `ctx.theme.color`, so the
// recorded `fills` vec carries the EXACT color the child painted through
// the production walk. (The `StyledParent` paints nothing — it is a pure
// composition node — so the child's fill is the sole recorded entry.)
// ══════════════════════════════════════════════════════════════════════

struct RecordingPainter {
    /// Every recorded `Paint::Solid` fill color, in paint order.
    fills: Vec<Color>,
}

impl RecordingPainter {
    fn new() -> Self {
        Self { fills: Vec::new() }
    }
}

impl openapp_paint::PainterSealForTest for RecordingPainter {}
impl Painter for RecordingPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        if let Paint::Solid(c) = paint {
            self.fills.push(*c);
        }
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ══════════════════════════════════════════════════════════════════════
// Widgets.
// ══════════════════════════════════════════════════════════════════════

/// Leaf that paints ONE solid rect using the cascaded `ctx.theme.color`.
/// The whole witness keys on the color this records: it is the value the
/// per-node cascade is meant to deliver to a child via `ctx.theme`.
struct ColorLeaf;

impl Renderable for ColorLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // BAND-AID-IMMUNE READ: the child reads `ctx.theme.color` — the
        // per-node cascaded value the card must thread. Today this is the
        // ROOT color (single-root thread); post-wiring it is the parent's
        // overridden `PARENT_OVERRIDE_COLOR`.
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())));
    }
}

impl Widget for ColorLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(CHILD_RECT.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ColorLeaf"
    }
}

/// Parent that OVERRIDES the inherited `color` field via `fn style()`,
/// placing its one `ColorLeaf` child at `CHILD_RECT`. It paints nothing
/// itself (pure composition node) so the child's fill is the only
/// recorded entry. Carries a fixed Px/Px size in its `Style` so layout
/// is deterministic.
struct StyledParent {
    props: openapp_widget::StyleProps,
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl StyledParent {
    fn new() -> Self {
        Self {
            props: openapp_widget::StyleProps::default()
                // The INHERITED-field override under witness. The child
                // must read this `color` through `ctx.theme` once the
                // per-node cascade resolves the child's frame against
                // this parent.
                .with_color(openapp_style::ThemeColor::from(PARENT_OVERRIDE_COLOR)),
            sizing: LayoutStyle::default()
                // Fixed size so the parent does not flex to the viewport
                // in a way that perturbs the child's placement; this is
                // layout hygiene, not load-bearing for the color read.
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![Box::new(ColorLeaf) as Box<dyn Widget>],
            ids: Vec::new(),
        }
    }
}

impl Renderable for StyledParent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Pure composition node — paints nothing. The child's fill is the
        // SOLE recorded entry, so the witness needs no index bookkeeping.
    }
}

impl Widget for StyledParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "StyledParent"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // Enroll in the post-solve structural-placement pass (the
        // driver-independent successor to the retired
        // `__lay_out_children` Vec — same idiom as
        // `damage_engaged_removal_erases_vacated_region.rs`'s `Root`).
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Place the single child at the explicit `CHILD_RECT` so it gets
        // committed bounds and therefore actually paints.
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, CHILD_RECT))
                .collect(),
        ))
    }
}

// ══════════════════════════════════════════════════════════════════════
// Fixture.
// ══════════════════════════════════════════════════════════════════════

/// Root `ComputedStyle` whose `color` is the DISTINCT `ROOT_SENTINEL_COLOR`.
/// A fresh `Runtime::new` does NOT subscribe to a theme signal, so this
/// `set_theme` persists across the paint frame (flush won't overwrite it).
fn theme_with_sentinel_color() -> ComputedStyle {
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default()
            .with_color(openapp_style::ThemeColor::from(ROOT_SENTINEL_COLOR)),
    )
}

/// Build a `Runtime` rooted at a `StyledParent` (which registers its one
/// `ColorLeaf` child). Returns `(runtime, root_id)`.
fn build_runtime(raw: u64) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_sentinel_color());
    let parent = StyledParent::new();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(parent) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, root_id)
}

fn child_ids(runtime: &Runtime, root_id: WidgetId) -> Vec<WidgetId> {
    let mut kids: Vec<WidgetId> = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    kids
}

// ══════════════════════════════════════════════════════════════════════
// THE WITNESS.
// ══════════════════════════════════════════════════════════════════════

/// SEAM-TEST-TAXONOMY: cell=D1×L8; kind=mechanism-witness;
/// mechanism=runtime-per-node-cascade-child-inherits-parent-color
/// (production `Runtime::paint` walk resolves a per-node cascade so a
/// child reads the parent's overridden inherited `color` through
/// `ctx.theme`; band-aid-immune recorded `fill_rect` color tuple).
///
/// RED until phase5.8-StyleCascade `cascade-sole-resolver` lands the
/// per-node cascade in `paint_subtree`. See file banner.
#[test]
fn seam_p58_runtime_paint_resolves_per_node_cascade_child_inherits_parent_color() {
    on_main(|| {
        let scope = SignalScope::new();
        let (recorded_child_fill, root_color_at_build) = scope.run(|| {
            let (mut runtime, root_id) = build_runtime(1);

            // Sanity: the tree shape is parent → exactly one child leaf.
            let kids = child_ids(&runtime, root_id);
            assert_eq!(
                kids.len(),
                1,
                "fixture: StyledParent must register exactly one ColorLeaf child"
            );

            // Drive the PRODUCTION layout + paint through a recording
            // painter. The child's paint body fills one solid rect with
            // `ctx.theme.color`.
            let mut painter = RecordingPainter::new();
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);

            // The StyledParent paints nothing → the child's fill is the
            // SOLE recorded entry.
            assert_eq!(
                painter.fills.len(),
                1,
                "fixture: exactly one solid fill must be recorded (the child's); \
                 the StyledParent paints nothing. recorded fills = {:?}. If this \
                 is 0, the child never reached paint (layout/placement broke, NOT \
                 the cascade gap); if >1, the parent unexpectedly painted.",
                painter
                    .fills
                    .iter()
                    .map(|c| (c.r(), c.g(), c.b(), c.a()))
                    .collect::<Vec<_>>()
            );

            (painter.fills[0], ROOT_SENTINEL_COLOR)
        });

        let child = recorded_child_fill;
        let child_tuple = (child.r(), child.g(), child.b());
        let parent_tuple = (
            PARENT_OVERRIDE_COLOR.r(),
            PARENT_OVERRIDE_COLOR.g(),
            PARENT_OVERRIDE_COLOR.b(),
        );
        let root_tuple = (
            root_color_at_build.r(),
            root_color_at_build.g(),
            root_color_at_build.b(),
        );

        eprintln!(
            "[p58 per-node cascade] recorded child fill = {child_tuple:?}; \
             expected (parent override) = {parent_tuple:?}; \
             root sentinel (single-root thread) = {root_tuple:?}"
        );

        // ── THE GENUINE DOWNSTREAM ASSERTION (band-aid-immune). ──────────
        //
        // The child paints `Paint::Solid(ctx.theme.ink(ctx.app_theme()))`. With the
        // per-node cascade, the child's `ctx.theme.color` is the parent's
        // overridden (inherited) color `PARENT_OVERRIDE_COLOR`, so the
        // recorded fill tuple equals `(0xAB,0xCD,0xEF)`.
        //
        // RED TODAY: `paint_subtree` threads ONE root `ComputedStyle`
        // unchanged (runtime.rs:6602-6611,6821,9358) — never calling
        // `widget.style_override()` nor touching `ctx.theme` — so the child reads
        // the ROOT color (`ROOT_SENTINEL_COLOR`) and this assertion fails
        // with `(0x12,0x34,0x56) != (0xAB,0xCD,0xEF)`.
        assert_eq!(
            child_tuple, parent_tuple,
            "RED until phase5.8-StyleCascade `cascade-sole-resolver`: the child's \
             recorded fill color (from `fill_rect(bounds, \
             &Paint::Solid(ctx.theme.ink(ctx.app_theme())))`) MUST equal the parent's overridden \
             inherited color {parent_tuple:?}. The PRODUCTION `Runtime::paint` walk \
             must resolve a per-node cascade — the parent's declared inherited \
             `StyleProps` overlaid on its parent's value, threaded via the owned \
             `ctx.theme` — so the child inherits the parent's `color`. A walk that \
             threads ONE root ComputedStyle unchanged leaves the child reading the \
             ROOT color {root_tuple:?}. Recorded = {child_tuple:?}. \
             AP#18: reverting the per-node cascade re-REDs this (child reverts to the \
             root color)."
        );

        // Anti-vacuity guard: the sentinel and the override MUST differ,
        // else a single-root thread would pass this witness trivially.
        // (Compile-time-stable; asserted at runtime for an explicit
        // failure message if the constants are ever edited to collide.)
        assert_ne!(
            parent_tuple, root_tuple,
            "anti-vacuity: PARENT_OVERRIDE_COLOR and ROOT_SENTINEL_COLOR must differ, \
             otherwise the single-root thread would satisfy this witness without any \
             per-node cascade. Do NOT edit the constants to collide."
        );
    });
}
