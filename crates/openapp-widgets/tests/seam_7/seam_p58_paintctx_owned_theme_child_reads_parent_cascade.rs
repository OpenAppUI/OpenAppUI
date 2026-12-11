//! INTENTIONAL RED — Phase 5.8 StyleCascade `paintctx-theme`.
//!
//! Re-pointed by card `container-opacity`: the parent declares its inherited
//! override as `StyleProps.color` (the `Styled::color` property, surfaced by
//! `Widget::style_properties`); the `Widget::style_override` overlay the
//! narrative below describes is retired. The contract is unchanged.
//!
//! EXPECTED TO FAIL until phase5.8-StyleCascade <card: owned-PaintCtx.theme +
//! per-node cascade in `paint_subtree`>. This witness is COMMITTED to `main`
//! UN-`#[ignore]`'d and STAYS RED until the execution phase wires the
//! production code that greens it. A RED status here is the entire mechanism,
//! NOT a CI failure to be "fixed" by editing the test.
//!
//! ## What this witness proves (the documented-but-fictional cascade)
//!
//! `docs/ARCHITECTURE.md` §8.3:2976 states the cascade "runs top-down … Each
//! widget receives its parent's ComputedStyle, applies its own Style, and
//! passes the result to its children." Today that is DOC-FICTION: the runtime
//! threads exactly ONE root `ComputedStyle` (`Rc<RefCell<ComputedStyle>>`,
//! `crates/openapp-widget/src/runtime.rs:197`) UNCHANGED into every paint
//! frame. `paint_subtree` overwrites only `ctx.widget_id` per recursion frame
//! (`crates/openapp-widget/src/runtime.rs:9358`); it NEVER re-cascades
//! `ctx.theme`. A child therefore reads the ROOT cascade color, never its
//! parent's per-node cascaded color.
//!
//! This test drives the PRODUCTION runtime paint walk (`Runtime::layout` →
//! `Runtime::paint` → `paint_subtree`) over a CUSTOM parent that overrides
//! [`openapp_widget::Widget::style_override`] to return `Some(&Style { color:
//! Some(SENTINEL), .. })` and registers a CUSTOM spy child via
//! `register_children`. The spy child's `paint()` body records the ACTUAL
//! `ctx.theme.ink(ctx.app_theme())` value it consumes into a shared `Cell<Option<Color>>`.
//!
//! ## The band-aid-immune observable (AP#15)
//!
//! The assertion reads the real `ComputedStyle.color` VALUE the child consumed
//! through the LIVE `ctx.theme` field — captured in a spy `Cell` from inside
//! the production paint body. It is NEVER a return value, a trace span, or a
//! `NextWake` proxy. The host theme is forced to `Theme::dark()` so the three
//! discriminator colors are mutually distinct:
//!
//!   * `SENTINEL`                          = `Color::rgb(0x12,0x34,0x56)`
//!       — the parent's `style().color`, i.e. the per-node cascaded color the
//!         child MUST read once the wiring lands.
//!   * root cascade color (`from_theme`)   = `Theme::dark().on_background`
//!                                         = `NEUTRAL_SURFACE_WHITE` (`#FFFFFF`)
//!       — what the child reads TODAY (the single root `ComputedStyle`).
//!   * `root_default().color`              = `NEUTRAL_TEXT_BLACK` (`#000000`)
//!       — the framework default, distinct from both above.
//!
//! The witness asserts the child's observed color `== SENTINEL` AND
//! `!= root_cascade_color` AND `!= root_default().color`. The two inequalities
//! DISCRIMINATE the rejected param-threading mechanism: a mechanism that
//! threads the cascaded value as a `paint_subtree` PARAMETER (proven in the
//! investigation's SPIKE A) but leaves `ctx.theme` pinned to the root borrow
//! still leaves the child reading the root cascade color → `== root_cascade`,
//! `!= SENTINEL` → STAYS RED. Only the design's owned-`PaintCtx.theme`
//! mechanism (where the child reads the cascaded value THROUGH `ctx.theme`)
//! turns it GREEN.
//!
//! ## Why it is RED today (the genuine gap)
//!
//! `crates/openapp-widget/src/paint.rs:65` — `pub theme: &'a ComputedStyle`.
//! `crates/openapp-widget/src/runtime.rs:9358` — only `ctx.widget_id = id`
//! changes per recursion frame; there is ZERO per-node cascade of `ctx.theme`.
//! So the spy child observes the ROOT cascade color
//! (`Theme::dark().on_background` = white), NOT the parent's `SENTINEL` —
//! `assert_eq!(observed, SENTINEL)` FAILS at the genuine downstream assertion.
//!
//! ## Production mechanism that greens it
//!
//!   * Change `PaintCtx.theme` from `&'a ComputedStyle` to an OWNED
//!     `ComputedStyle` (`crates/openapp-widget/src/paint.rs:65` →
//!     `ComputedStyle` by value), root-constructed by cloning
//!     `theme_rc.borrow()` (`crates/openapp-widget/src/runtime.rs:6602-6606`).
//!   * In `paint_subtree` (`crates/openapp-widget/src/runtime.rs:9305`), before
//!     the paint body (around `:9393`), resolve
//!     `cascade_with_accessibility(&ctx.theme, widget.style_override()-or-default,
//!     prefs)`, `std::mem::replace` it INTO `ctx.theme` (saving the parent's),
//!     and RESTORE the parent's value AFTER the child-recursion loop (the
//!     bracket around `:9461-9463`). Widgets keep reading `ctx.theme`; the
//!     child now reads the parent's per-node cascaded `ComputedStyle`.
//!
//! ## AP#18 revert-replay note
//!
//! Reverting the per-node `cascade` + `mem::replace` save/restore in
//! `paint_subtree` (so `ctx.theme` is the single root value again) re-REDs this
//! witness: the child reads the root cascade color (white) instead of
//! `SENTINEL`. The witness flips GREEN ONLY when the genuine owned-theme
//! per-node cascade wiring lands.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` this test
//!
//! Per `docs/build/WORKFLOW_PLANNING_GUIDE.md` ("RED tests on `main` are the
//! point"): do NOT add `#[ignore]`, delete the test, comment it out, or
//! weaken/invert its assertions. Flip it GREEN ONLY by landing the real
//! production wiring the card specifies.
//!
//! ## Registry
//!
//! `docs/build/phase5.8-StyleCascade/INDEX.md` — entry `paintctx-theme`.
//!
//! ## SEAM-TEST-TAXONOMY
//!
//! `cell=paintctx-theme × arch-s8.3; kind=mechanism-witness (INTENTIONAL RED);
//!  mechanism=a custom child reads its parent's per-node cascaded
//!  ComputedStyle.color THROUGH ctx.theme during the production
//!  Runtime::paint → paint_subtree walk (owned-PaintCtx.theme + per-node
//!  cascade_with_accessibility mem::replace save/restore); AP#18=reverting the
//!  per-node cascade re-REDs (child reads the single root color)`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, TaffyStyleContribution, UiEvent, Widget, WidgetArena,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The parent's per-node cascaded foreground color — a unique sentinel
/// distinct from every framework palette value, from `Theme::dark()
/// .on_background` (white), and from `root_default().color` (black). This is
/// the value the spy child MUST observe through `ctx.theme.ink(ctx.app_theme())` once the
/// owned-`PaintCtx.theme` per-node cascade lands.
const SENTINEL: Color = Color::rgb(0x12, 0x34, 0x56);

/// A LEAF spy widget. Its `paint()` body records the ACTUAL `ctx.theme.ink(ctx.app_theme())`
/// value it consumes into the shared spy `Cell`, then draws a fill so the body
/// is genuine paint output (not a no-op the runtime could elide). Reports a
/// fixed intrinsic size so the FILL parent gives it non-zero in-viewport
/// bounds (so `paint_subtree`'s `skip_self` is false and the body runs).
struct SpyChild {
    /// Captures the `ctx.theme.ink(ctx.app_theme())` value seen in the production paint body.
    observed: Rc<Cell<Option<Color>>>,
    /// Captured intrinsic size (small, well inside the viewport).
    w: f32,
    h: f32,
}

impl Renderable for SpyChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // ── THE OBSERVABLE ──────────────────────────────────────────────
        // Record the REAL ComputedStyle.color the child consumes through the
        // live `ctx.theme` field. Band-aid-immune: this is a struct-field
        // VALUE read on the production paint path, not a return value / trace
        // span / NextWake proxy.
        self.observed.set(Some(ctx.theme.ink(ctx.app_theme())));
        // Real ink so the body is genuine paint output.
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(ctx.theme.ink(ctx.app_theme())));
    }
}

impl Widget for SpyChild {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "P58SpyChild"
    }

    /// Intrinsic-leaf measure context (the `TestBox` shape) so the connected
    /// tree assigns this leaf its fixed size at any proposed width — giving it
    /// real non-zero bounds under the FILL parent.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A single-child FILL parent that declares a per-node `color = SENTINEL`
/// through its `StyleProps` (`Widget::style_properties`), and registers its inline spy child into
/// the arena via `register_children` (the Container pattern). Its
/// [`TaffyStyleContribution::FillContainer`] gives the registered child real
/// bounds through `Runtime::layout`.
struct CascadeParent {
    /// The per-node style overlay the runtime's per-node cascade must apply.
    props: openapp_widget::StyleProps,
    /// Inline spy child, drained into the arena by `register_children`.
    child: Option<Box<dyn Widget>>,
    /// Post-registration arena id of the spy child (None until registered).
    child_id: Option<WidgetId>,
}

impl CascadeParent {
    fn new(child: SpyChild) -> Self {
        Self {
            props: openapp_widget::StyleProps::default()
                .with_color(openapp_style::IntoThemeColor::into_theme_color(SENTINEL)),
            child: Some(Box::new(child)),
            child_id: None,
        }
    }
}

impl Renderable for CascadeParent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The FILL parent paints no chrome of its own; the runtime walks into
        // the registered child via `children()` → `paint_subtree`.
    }
}

impl Widget for CascadeParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "P58CascadeParent"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child_id {
            out.push(id);
        }
    }

    // The override at the heart of this witness: the parent declares a
    // per-node `color = SENTINEL` overlay. The documented cascade must thread
    // this into the child's `ctx.theme.ink(ctx.app_theme())`.

    /// `Container`-shape single-child FILL contribution, so `Runtime::layout`
    /// assigns the registered child real, in-viewport bounds.
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child_box) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child_box);
            self.child_id = Some(id);
        }
    }
}

/// Mint a per-test single-window `Runtime` (no-op repaint), seeded for
/// isolation under the shared `on_main` worker.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

// SEAM-TEST-TAXONOMY: cell=paintctx-theme × arch-s8.3; kind=mechanism-witness (INTENTIONAL RED); mechanism=a custom child reads its parent's per-node cascaded ComputedStyle.color THROUGH ctx.theme during the production Runtime::paint → paint_subtree walk (owned-PaintCtx.theme + per-node cascade_with_accessibility mem::replace save/restore); AP#18=reverting the per-node cascade re-REDs
#[test]
fn child_reads_parent_per_node_cascaded_color_through_ctx_theme() {
    on_main(|| {
        // ── Discriminator colors (mutually distinct under Theme::dark()). ──
        let dark_root = ComputedStyle::from_theme(&Theme::dark());
        let root_cascade_color = dark_root.ink(&Theme::dark()); // = on_background = white.
        let root_default_color = ComputedStyle::root_default().ink(&Theme::light()); // = black.

        // Setup invariant: the three colors must be pairwise distinct, else the
        // SENTINEL assertion and the two discriminators would not be
        // independent. (Under Theme::light(), on_background == black ==
        // root_default — which is WHY this witness forces the dark theme.)
        assert_ne!(
            root_cascade_color, root_default_color,
            "[P5.8 paintctx-theme] setup invariant — the dark theme root cascade \
             color ({root_cascade_color:?}) must differ from root_default().color \
             ({root_default_color:?}); if equal, force a theme whose on_background \
             is neither black nor the sentinel."
        );
        assert_ne!(
            SENTINEL, root_cascade_color,
            "[P5.8 paintctx-theme] setup invariant — SENTINEL must differ from the \
             root cascade color so the GREEN/RED discrimination is real."
        );
        assert_ne!(
            SENTINEL, root_default_color,
            "[P5.8 paintctx-theme] setup invariant — SENTINEL must differ from \
             root_default().color."
        );

        // ── Build the custom parent → spy child tree. ──────────────────────
        let observed: Rc<Cell<Option<Color>>> = Rc::new(Cell::new(None));
        let child = SpyChild {
            observed: Rc::clone(&observed),
            w: 40.0,
            h: 24.0,
        };
        let parent = CascadeParent::new(child);

        // ── Mount through the PRODUCTION runtime path. ─────────────────────
        let mut runtime = make_runtime(0x0058_C0DE);
        // Seed the per-window cascade ROOT with the dark theme so the root
        // ComputedStyle.color is `on_background` (white) — distinct from both
        // SENTINEL and root_default's black.
        runtime.set_theme(dark_root.clone());
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(parent));
        runtime.set_root(root_id);

        let viewport = Size {
            width: 200.0,
            height: 120.0,
        };
        runtime.layout(viewport);

        // ── Resolve the spy child's arena id via the canonical children walk. ─
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root CascadeParent must be in the arena after layout")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            1,
            "[P5.8 paintctx-theme] CascadeParent must enumerate exactly ONE \
             registered child after Runtime::layout; found {found}. If 0, \
             register_children did not migrate the spy child to the arena.",
            found = child_ids.len(),
        );
        let child_id = child_ids[0];

        // Sanity: the child has real, in-viewport bounds (so its paint body is
        // NOT damage-skipped). This is a SETUP precondition, not the witnessed
        // contract — a 0-size / off-viewport child would make the RED below
        // ambiguous (a skip, not a cascade gap).
        let child_rect = runtime
            .bounds_for_test_support()
            .get(child_id)
            .unwrap_or_else(|| {
                panic!(
                    "[P5.8 paintctx-theme] spy child (id {id}) has NO entry in the \
                     WidgetBounds sidecar after Runtime::layout({viewport:?}); the \
                     FILL parent placement did not reach it.",
                    id = child_id.raw().get(),
                )
            });
        assert!(
            child_rect.size.width > 1.0 && child_rect.size.height > 1.0,
            "[P5.8 paintctx-theme] setup precondition — the spy child must have \
             non-zero bounds so its paint body runs (not damage-skipped). Got \
             {child_rect:?}."
        );

        // ── Drive the production paint walk into a MockPainter. ─────────────
        // `Runtime::paint` → `paint_subtree(root)` → `paint_subtree(child)`
        // (the recursive `children()` walk). On a fresh runtime the damage set
        // is empty → whole-tree paint (Phase 1.x compat), so the spy child's
        // body runs.
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        // ── The child must have painted (so the spy actually captured). ────
        let observed_color = observed.get().unwrap_or_else(|| {
            panic!(
                "[P5.8 paintctx-theme] spy child's paint() body did NOT run during \
                 Runtime::paint — the spy Cell is still None. The runtime did not \
                 reach the child via paint_subtree's recursive children() walk; this \
                 is a SETUP failure, not the cascade gap."
            )
        });

        // ── THE WITNESSED CONTRACT (band-aid-immune). ──────────────────────
        // The child must read its PARENT's per-node cascaded color (SENTINEL)
        // through the live `ctx.theme.ink(ctx.app_theme())` — NOT the single root cascade
        // color, and NOT the framework default.
        //
        // TODAY: RED. `paint_subtree` threads ONE root ComputedStyle unchanged
        // (runtime.rs:9358 sets only `ctx.widget_id`); the child reads
        // `root_cascade_color` (white). `assert_eq!(observed, SENTINEL)` FAILS.
        //
        // The two `assert_ne!`s discriminate the rejected param-threading
        // mechanism: it would leave `ctx.theme` at the root → observed ==
        // root_cascade_color → those assertions ALSO fire → stays RED. Only the
        // owned-`PaintCtx.theme` per-node cascade greens all three.
        assert_eq!(
            observed_color, SENTINEL,
            "[P5.8 paintctx-theme] EXPECTED-RED until the owned-PaintCtx.theme \
             per-node cascade lands.\n\
             \n\
             The spy child read ctx.theme.ink(ctx.app_theme()) = {observed_color:?}, but it must \
             read its PARENT's per-node cascaded color SENTINEL = {SENTINEL:?}.\n\
             \n\
               observed (ctx.theme.ink(ctx.app_theme())) : {observed_color:?}\n\
               expected (parent cascade)  : {SENTINEL:?}\n\
               root cascade color (today) : {root_cascade_color:?}\n\
               root_default().color       : {root_default_color:?}\n\
             \n\
             GAP: crates/openapp-widget/src/paint.rs:65 (`theme: &'a ComputedStyle`) \
             + crates/openapp-widget/src/runtime.rs:9358 (paint_subtree overwrites \
             only `ctx.widget_id`, never re-cascades `ctx.theme`). The documented \
             top-down cascade (ARCHITECTURE.md §8.3:2976) is doc-fiction; the \
             runtime threads ONE root ComputedStyle unchanged. See the file banner \
             for the green-on wiring + the AP#18 revert-replay note."
        );
        assert_ne!(
            observed_color, root_cascade_color,
            "[P5.8 paintctx-theme] the child read the single ROOT cascade color \
             ({root_cascade_color:?}) — exactly the symptom of NO per-node cascade \
             (and of the rejected param-threading mechanism that leaves ctx.theme \
             pinned to the root). It must read the parent's per-node SENTINEL \
             instead."
        );
        assert_ne!(
            observed_color, root_default_color,
            "[P5.8 paintctx-theme] the child read root_default().color \
             ({root_default_color:?}) rather than the parent's per-node cascaded \
             SENTINEL."
        );

        // Keep the parent's child_rect / child_id referenced so a future
        // tightening (e.g. a pixel sub-assert sampling SENTINEL ink) has them.
        let _ = (child_rect, Point::new(0.0, 0.0));
    });
}
