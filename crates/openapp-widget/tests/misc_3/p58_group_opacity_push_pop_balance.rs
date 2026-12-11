//! INTENTIONAL RED — group-opacity push/pop bracket balance witness.
//!
//! ════════════════════════════════════════════════════════════════════
//!  EXPECTED TO FAIL until phase5.8-StyleCascade <opacity-composite card>
//! ════════════════════════════════════════════════════════════════════
//!
//! **Phase 5.8 — entry `opacity-composite` (group opacity + CrossFade).**
//!
//! This is an AP#15 band-aid-immune RED witness on `main`. It asserts the
//! spec-mandated downstream observable — the REAL recorded paint-op
//! stream (`MockPainter.calls`) — never a return value, a trace event, or
//! a `NextWake` proxy. It STAYS RED until the execution phase lands the
//! group-opacity bracket in `Runtime::paint_subtree`.
//!
//! # The gap (re-derived against HEAD `97a9d48d`)
//!
//! `paint_subtree` (`crates/openapp-widget/src/runtime.rs:9305`) walks
//! the tree painting each node's body (`widget.paint(ctx, rect)` at
//! `runtime.rs:9393`, inside the `!skip_self` arm) and then recursing
//! into `widget.children()` (`runtime.rs:9461`). It does NOT read
//! `widget.style_override()` / `cascade(...)` and does NOT bracket the
//! body+children in `push_layer(opacity)` / `pop_layer()`. There is
//! ZERO group-opacity composite anywhere in the runtime today — opacity
//! is a per-element alpha fold baked into individual leaf widgets
//! (`button.rs`, `text_field.rs`, the `image.rs` leaf precedent), which
//! dims a widget's own background only, never its descendant subtree.
//!
//! Concretely the witness mounts `Root → OpacityBox(opacity 0.5) →
//! OpacityLeaf`. The middle node (`OpacityBox`) overrides
//! `Widget::style_override()` to return `Some(Style { opacity: Some(0.5), .. })`.
//! For a correct group composite the runtime must, at the OpacityBox
//! recursion frame, resolve `cascade(parent_computed,
//! widget.style_override()).opacity == 0.5`, emit ONE `push_layer(0.5)` BEFORE the
//! OpacityBox's own body draw AND before the OpacityLeaf's body draw,
//! then emit ONE matching `pop_layer()` AFTER the child recursion — so
//! the OpacityBox body, the OpacityLeaf body, and any scroll-clipped
//! content composite as a single half-opaque unit (no double-blend on
//! overlapping children; the label/glyph fade WITH the background).
//!
//! # Why it is RED today (the genuine downstream failure)
//!
//! Because `paint_subtree` never calls `push_layer`/`pop_layer` around a
//! styled subtree, the recorded `MockPainter.calls` stream contains ZERO
//! `PaintCall::PushLayer` entries. The first load-bearing assertion —
//! "exactly one `PushLayer { opacity: 0.5 }` is recorded" — fails at the
//! `0 != 1` count check. This is the genuine spec-mandated effect being
//! absent, NOT a compile/setup/proxy error: the fixtures mount, lay out,
//! and paint cleanly; the leaf's `FillRect` body draw IS recorded
//! (proving the production paint path ran end-to-end); only the
//! group-opacity bracket is missing.
//!
//! # Production mechanism it greens on
//!
//! `paint_subtree` (`runtime.rs:~9378` body / `~9461` child loop) gains a
//! `push_layer`-before-body / `pop_layer`-after-child-loop bracket that
//! reads `cascade(parent_computed, widget.style_override()).opacity` (clamped to
//! `[0.0, 1.0]`) and brackets the subtree when `opacity < 1.0`. The mock
//! records the bracket via the `PaintCall::PushLayer { opacity }` /
//! `PaintCall::PopLayer` recording variants (`openapp-paint`
//! `src/test_support/mock.rs` — the canonical cross-crate recorder).
//!
//! # AP#18 revert-replay
//!
//! Once the bracket lands and this flips GREEN, reverting the
//! `push_layer`/`pop_layer` bracket in `paint_subtree` (or the
//! `cascade(...).opacity` read that feeds it) must re-RED this witness:
//! with no bracket the recorded stream loses its `PushLayer`/`PopLayer`
//! pair and the count assertion fails again. The witness is therefore a
//! falsifiable acceptance gate for the wiring, not a proxy.
//!
//! Re-pointed by card `container-opacity`: the fixture declares its group
//! opacity as `StyleProps.opacity` (the `Styled::opacity` property), the one
//! channel the runtime reads; the `Widget::style_override` overlay is retired.
//!
//! # DO NOT delete / DO NOT `#[ignore]` this test.
//! Its RED status on `main` is the entire mechanism (a falsifiable,
//! executable acceptance gate tracking the group-opacity gap). It flips
//! GREEN only when the real `paint_subtree` bracket lands — never by
//! editing, ignoring, weakening, or inverting the assertions. See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point".
//!
//! # Registry
//! `docs/build/phase5.8-StyleCascade/INDEX.md` (RED-test registry, entry
//! `opacity-composite`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Marker colors — make each node's body fill identifiable in the
//    recorded paint stream by its solid color, independent of declaration
//    order or rect geometry. ────────────────────────────────────────────

/// The middle (group-opacity) node's body fill color.
const BOX_FILL: u32 = 0xFF_00_00_FF; // opaque red
/// The leaf child's body fill color.
const LEAF_FILL: u32 = 0x00_FF_00_FF; // opaque green

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

// ── Fixtures (inline so the assertions stay inside `openapp-widget`'s
//    dependency graph — the upstream Container/Column impls live in
//    `openapp-widgets`, which depends on THIS crate; putting fixtures
//    there would invert the dep direction — mirrors
//    `tests/children_traversal.rs` + `tests/damage_set_from_dirtied_tree_seam.rs`). ─

/// The CHILD leaf of the group-opacity subtree. Paints one `fill_rect`
/// body draw in its marker color so the recorded stream carries a
/// distinguishable "leaf body" entry. Carries NO opacity override.
struct OpacityLeaf;

impl Renderable for OpacityLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(LEAF_FILL)));
    }
}
impl Widget for OpacityLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OpacityLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: 80.0,
        }))
    }
}

/// The MIDDLE node — the group whose opacity (0.5) the runtime must
/// resolve and bracket. Declares its group opacity `StyleProps { opacity: 0.5 }`
/// through `Widget::style_properties()`, holds one inline child drained on
/// insert, paints its OWN `fill_rect` body in its marker color, and
/// contributes a single-child FILL so its child lays out under it.
struct OpacityBox {
    props: openapp_widget::StyleProps,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl OpacityBox {
    fn new(opacity: f32, child: impl Widget + 'static) -> Self {
        Self {
            props: openapp_widget::StyleProps::default().with_opacity(opacity),
            inline: vec![Box::new(child)],
            ids: Vec::new(),
        }
    }
}
impl Renderable for OpacityBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(BOX_FILL)));
    }
}
impl Widget for OpacityBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "OpacityBox"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

/// The ROOT — fixed viewport size so the dirty cascade stops here; holds
/// the OpacityBox as its single child. Carries NO opacity override (the
/// group is the MIDDLE node, per the witness contract).
struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![Box::new(child)],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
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
}

// ── Stream helpers — read the REAL recorded paint-op stream. ───────────

/// First index in `calls` of a `FillRect` whose solid color is `want`.
fn fill_index(calls: &[PaintCall], want: u32) -> Option<usize> {
    calls.iter().position(|c| {
        c.fill_paint()
            .and_then(|p| match p {
                Paint::Solid(col) => Some(col.to_rgba_u32() == want),
                _ => None,
            })
            .unwrap_or(false)
    })
}

#[test]
fn group_opacity_brackets_subtree_with_one_balanced_push_pop_at_resolved_opacity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Mount Root → OpacityBox(0.5) → OpacityLeaf. ────────────
            let leaf = OpacityLeaf;
            let middle = OpacityBox::new(0.5, leaf);
            let root = Root::new(middle);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // Resolve the three-node chain (Root → middle → leaf) via the
            // arena so the test is over real, registered structure.
            let mut root_kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut root_kids);
            assert_eq!(
                root_kids.len(),
                1,
                "test setup: Root has exactly one child (the OpacityBox)"
            );
            let middle_id = root_kids[0];
            let mut middle_kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(middle_id)
                .expect("OpacityBox present")
                .children(&mut middle_kids);
            assert_eq!(
                middle_kids.len(),
                1,
                "test setup: OpacityBox has exactly one child (the OpacityLeaf)"
            );

            // ── Drive the production paint path: Runtime::paint(spy). ──
            runtime.layout(VIEWPORT);
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);
            let calls = &spy.calls;

            // ── Setup sanity: the production paint path ran end-to-end.
            //    Both body fills must be present in the recorded stream —
            //    this proves the failure below is the MISSING bracket, not
            //    a fixture that never painted.
            let box_body = fill_index(calls, BOX_FILL).unwrap_or_else(|| {
                panic!(
                    "test setup: the OpacityBox body fill (color {BOX_FILL:#010x}) must be \
                     recorded — the production paint path must reach the middle node. \
                     Recorded calls: {calls:?}"
                )
            });
            let leaf_body = fill_index(calls, LEAF_FILL).unwrap_or_else(|| {
                panic!(
                    "test setup: the OpacityLeaf body fill (color {LEAF_FILL:#010x}) must be \
                     recorded — the production paint path must reach the leaf. \
                     Recorded calls: {calls:?}"
                )
            });

            // ── LOAD-BEARING ASSERTION #1 (the RED point): exactly ONE
            //    PushLayer is recorded, at the resolved opacity 0.5.
            let push_indices: Vec<usize> = calls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.is_push_layer().then_some(i))
                .collect();
            assert_eq!(
                push_indices.len(),
                1,
                "group-opacity: paint_subtree must record EXACTLY ONE push_layer for the \
                 OpacityBox subtree (opacity 0.5). Got {} PushLayer call(s). RED today: \
                 paint_subtree has no group-opacity bracket — it never reads \
                 its own `StyleProps.opacity` nor calls push_layer/pop_layer. \
                 Recorded calls: {calls:?}",
                push_indices.len()
            );
            let push_idx = push_indices[0];
            let opacity = calls[push_idx]
                .push_layer_opacity()
                .expect("the PushLayer call carries an opacity");
            assert!(
                (opacity - 0.5).abs() < 1e-6,
                "group-opacity: the recorded push_layer opacity must equal the cascaded \
                 OpacityBox opacity (0.5). Got {opacity}. The runtime must bracket the \
                 subtree at its own `StyleProps.opacity`."
            );

            // ── LOAD-BEARING ASSERTION #2: the PushLayer PRECEDES both
            //    the middle node's body AND the child's body (the bracket
            //    OPENS before the whole subtree paints).
            assert!(
                push_idx < box_body,
                "group-opacity: push_layer (idx {push_idx}) must PRECEDE the OpacityBox's own \
                 body fill (idx {box_body}) — the layer opens before the group node paints."
            );
            assert!(
                push_idx < leaf_body,
                "group-opacity: push_layer (idx {push_idx}) must PRECEDE the OpacityLeaf child's \
                 body fill (idx {leaf_body}) — the layer must wrap the descendant subtree."
            );

            // ── LOAD-BEARING ASSERTION #3: exactly ONE PopLayer is
            //    recorded, AFTER all subtree body draws (the bracket
            //    CLOSES after the child loop) — push/pop balanced + nested.
            let pop_indices: Vec<usize> = calls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| c.is_pop_layer().then_some(i))
                .collect();
            assert_eq!(
                pop_indices.len(),
                1,
                "group-opacity: paint_subtree must record EXACTLY ONE pop_layer to balance the \
                 single push_layer. Got {} PopLayer call(s). Recorded calls: {calls:?}",
                pop_indices.len()
            );
            let pop_idx = pop_indices[0];
            assert!(
                pop_idx > push_idx,
                "group-opacity: pop_layer (idx {pop_idx}) must follow push_layer (idx \
                 {push_idx}) — the bracket is correctly nested (open before close)."
            );
            assert!(
                pop_idx > box_body && pop_idx > leaf_body,
                "group-opacity: pop_layer (idx {pop_idx}) must follow BOTH the OpacityBox body \
                 (idx {box_body}) AND the OpacityLeaf child body (idx {leaf_body}) — the layer \
                 closes only AFTER the entire subtree has composited into it. A pop before the \
                 child body would tear the half-opaque group."
            );

            // ── LOAD-BEARING ASSERTION #4: the body draws are NESTED
            //    strictly INSIDE the [push, pop] bracket (push < body < pop
            //    for every body draw in the subtree). This is the precise
            //    "correctly nested around the subtree" claim.
            assert!(
                push_idx < box_body && box_body < pop_idx,
                "group-opacity: the OpacityBox body (idx {box_body}) must lie strictly between \
                 push_layer (idx {push_idx}) and pop_layer (idx {pop_idx})."
            );
            assert!(
                push_idx < leaf_body && leaf_body < pop_idx,
                "group-opacity: the OpacityLeaf body (idx {leaf_body}) must lie strictly between \
                 push_layer (idx {push_idx}) and pop_layer (idx {pop_idx})."
            );
        });
    });
}
