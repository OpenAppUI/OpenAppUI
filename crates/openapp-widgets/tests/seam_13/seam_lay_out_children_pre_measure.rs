//! Seam — container child-placement conformance (P1.9.2 SA32 lineage;
//! P4.15.14-a2 driver-agnostic re-anchor).
//!
//! **Producer:** the parent widget's child-placement conformance — on
//! the still-bridged world the (retiring) SA32 `__lay_out_children`
//! pre-measure contract; post-P4.15.14-a the ADR §(e) replacement-hook
//! shape (children contributed through `Widget::children`, placed by
//! the connected solve).
//! **Consumer:** on the bridged world the old runtime's
//! `layout_subtree_children` debug assertion; post-deletion the
//! connected reconcile + tree-completeness (every registered child ↔
//! a real connected node + committed bounds).
//!
//! The SA32-era contract: implementations had to call `child.layout(ctx,
//! child_constraints)` AND `ctx.record_pre_measure(child_id)` for every
//! child whose bounds appeared in the returned `Vec<Rect>`. Failure
//! produced the SA32 silent-skip class (the `ScrollArea`-inside-
//! `Container` regression target — `controller.content_size` stays
//! `Size::default()`, wheel events scroll to nothing). The §(e)
//! successor: the child-registration seam + the connected solve.
//!
//! # Two regression-target tests (P4.15.14-b behavioral re-anchor)
//!
//! 1. **Random nested compositions get COMPLETE committed bounds.**
//!    Generates random nested `Container` / `Column` / `Row` trees with
//!    `Text` leaves; drives `Runtime::layout`; asserts every widget in
//!    the composition (root + every descendant) gets committed bounds
//!    from the connected solve — population completeness, the genuine
//!    no-silent-drop intent SA32 guarded (the prior "absence of panic"
//!    is vacuous once the debug-assert is deleted).
//!
//! 2. **The `BadContainer` §(e) conformance leg.** Post-deletion 14-a
//!    re-anchored `BadContainer` (in `openapp_widget::test_support`) to
//!    the ADR §(e) replacement-hook conformance fixture: a well-formed
//!    external container whose single child the connected solve places
//!    (a real node + committed bounds). The dead bridged-world panic arm
//!    is removed (the SA32 debug-assert no longer exists).
//!
//! Together the two tests close the loop on the connected tree:
//! production shapes always place every child, and the conformance
//! fixture's child is genuinely placed (an orphaned node is exactly the
//! silent-skip the tree-completeness successor catches).
//!
//! # Why a separate proptest file (not `seam_layout_parity.rs`)
//!
//! `seam_layout_parity.rs` (P1.8.7 seam #3) asserts byte-equivalence
//! between helper and production rects under random Column children.
//! This file asserts the SA32 invariant — a different shape:
//! "production never trips the contract assertion" + "the deliberate-
//! violation fixture trips it on demand." The two tests share no
//! body; folding them would conflate two seams.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{event::EventResult, UiEvent, WindowId};
use openapp_signals::SignalScope;

// `BadContainer` is the ADR §(e) replacement-hook conformance fixture
// (P4.15.14-a re-anchor). Its conformance leg
// (`p1_9_2_bad_container_conforms_to_replacement_hook`) runs in both
// debug + release builds now (no debug-assert dependency — the retired
// SA32 panic is gone), so the import is no longer `cfg`-gated.
use openapp_widget::test_support::BadContainer;

use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{column, container, row, text};
use proptest::prelude::*;

// ── Singleton worker (mirrors `seam_layout_parity.rs`) ──────────────

use openapp_widgets_testkit::on_main;

// ── Strategy: random compositions of production widgets ──────────────

/// Wrapper widget that holds a `Box<dyn Widget>` so the strategy
/// builder can recursively compose mixed children inside `column()` /
/// `row()` / `container()` builders that accept `impl Widget +
/// 'static` (no `child_dyn` accessor exists in v0.1; the wrapper
/// elides the gap by being a single `impl Widget` that delegates).
///
/// All trait method bodies forward to the boxed inner widget — same
/// shape as the canonical "newtype delegates" pattern. The wrapper
/// itself supplies NO placement source of its own, so its presence
/// in the tree is transparent to the conformance under test (the
/// inner widget's placement semantics are what the runtime checks).
struct DynBox(Box<dyn Widget>);

impl Renderable for DynBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.paint(ctx, bounds)
    }
}

impl Widget for DynBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.0.handle(ctx, event)
    }

    fn type_name(&self) -> &'static str {
        "DynBox"
    }
    // Heat 3 / U5-1 c — the leaf doors forward (deref first: the blanket
    // `impl Widget for Box<dyn Widget>` forwards no size declaration).
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        (*self.0).intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        (*self.0).measure_context(ctx)
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.0.children(out);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // `self.0` is `Box<dyn Widget>`. After the hook-removal forwarder
        // was deleted, a bare `self.0.register_children(arena)` would bind
        // the `impl Widget for Box<dyn Widget>` no-op DEFAULT and silently
        // truncate the wrapped subtree. Deref to the inner `&mut dyn Widget`
        // first (mirrors the `(*child).register_children(self)` driver).
        (*self.0).register_children(arena);
    }
}

/// Recursive widget-tree spec. Each variant maps to a real production
/// container (each a first-class connected-tree placement contributor;
/// formerly each overrode the retired `__lay_out_children`):
/// - `Leaf` → `Text` (no placement source; a measured leaf).
/// - `Col` → `Column` with N children.
/// - `Rw` → `Row` with N children.
/// - `Cont` → `Container` with a single child.
#[derive(Debug, Clone)]
enum TreeSpec {
    Leaf,
    Col(Vec<TreeSpec>),
    Rw(Vec<TreeSpec>),
    Cont(Box<TreeSpec>),
}

fn spec_strategy(depth: u32) -> BoxedStrategy<TreeSpec> {
    if depth == 0 {
        Just(TreeSpec::Leaf).boxed()
    } else {
        prop_oneof![
            // Skew toward leaves so trees stay shallow + cheap.
            5 => Just(TreeSpec::Leaf),
            2 => prop::collection::vec(spec_strategy(depth - 1), 1..=3)
                .prop_map(TreeSpec::Col),
            2 => prop::collection::vec(spec_strategy(depth - 1), 1..=3)
                .prop_map(TreeSpec::Rw),
            1 => spec_strategy(depth - 1).prop_map(|c| TreeSpec::Cont(Box::new(c))),
        ]
        .boxed()
    }
}

fn build_widget(spec: &TreeSpec) -> Box<dyn Widget> {
    match spec {
        TreeSpec::Leaf => Box::new(text("leaf")),
        TreeSpec::Col(children) => {
            let mut col = column();
            for child_spec in children {
                col = col.child(DynBox(build_widget(child_spec)));
            }
            Box::new(col)
        }
        TreeSpec::Rw(children) => {
            let mut rw = row();
            for child_spec in children {
                rw = rw.child(DynBox(build_widget(child_spec)));
            }
            Box::new(rw)
        }
        TreeSpec::Cont(child_spec) => {
            let c = container().body(DynBox(build_widget(child_spec)));
            Box::new(c)
        }
    }
}

/// Count the widgets in a `spec` tree (root + every descendant) — the
/// population the connected solve must place a node + commit bounds for.
fn spec_widget_count(spec: &TreeSpec) -> usize {
    match spec {
        TreeSpec::Leaf => 1,
        TreeSpec::Col(children) | TreeSpec::Rw(children) => {
            1 + children.iter().map(spec_widget_count).sum::<usize>()
        }
        TreeSpec::Cont(child) => 1 + spec_widget_count(child),
    }
}

/// Drive `Runtime::layout` over a random composition and return
/// `(expected_widget_count, committed_bounds_count)`.
///
/// **P4.15.14-b re-anchor.** Pre-`-a` the SA32 debug assertion fired
/// inline if a `__lay_out_children` override returned a child rect
/// without pre-measuring it; "reaching the return without a panic" was
/// the (now-vacuous, the assertion is deleted) observable. The genuine
/// behavioral intent SA32 guarded — the production walk NEVER silently
/// drops a child's bounds (the `ScrollArea`-inside-`Container` regression
/// class) — is re-anchored to the connected tree's POPULATION
/// COMPLETENESS: every widget in the composition (root + every
/// descendant, registered via `Widget::children`) gets committed bounds
/// from the single solve (the tree-completeness successor the INDEX names
/// for the SA32 mechanism, `inv_p415_tree_completeness.rs`). The caller
/// asserts `committed == expected`.
fn drive_layout_for_spec(spec: TreeSpec, viewport: Size) -> (usize, usize) {
    let expected = spec_widget_count(&spec);
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7).unwrap()));
        let body = runtime.scope_run(|| build_widget(&spec));
        let (_root_id, _h) = runtime.insert_dyn_scoped(body);
        runtime.set_root(_root_id);
        // Two layout passes — verifies the population is stable
        // frame-over-frame (no child dropped on the warm pass).
        runtime.layout(viewport);
        runtime.layout(viewport);
        let committed = runtime.bounds_snapshot_for_test().len();
        (expected, committed)
    })
}

// ── Property test: production compositions never trip the assertion ──

proptest! {
    #![proptest_config(ProptestConfig {
        // Smaller case count than `seam_layout_parity.rs` (32) — each
        // case here drives a full Runtime::layout pass which is more
        // expensive than the helper-vs-production rect comparison the
        // parity test runs. Default 32 keeps wall-clock < 5s on
        // reference hardware.
        cases: 32,
        ..ProptestConfig::default()
    })]

    /// SA32 regression target (P4.15.14-b behavioral re-anchor) — every
    /// widget in a random production composition gets committed bounds
    /// from the connected solve. NO child is silently dropped (the SA32
    /// `ScrollArea`-inside-`Container` regression class, now witnessed as
    /// connected-tree population completeness rather than the retired
    /// debug-assert's absence-of-panic).
    #[test]
    fn p1_9_2_pre_measure_contract_holds_for_random_compositions(
        spec in spec_strategy(3),
        viewport_w in 100.0f32..800.0,
        viewport_h in 100.0f32..600.0,
    ) {
        let viewport = Size { width: viewport_w, height: viewport_h };
        let (expected, committed) =
            on_main(move || drive_layout_for_spec(spec, viewport));
        // The connected solve committed bounds for EVERY widget in the
        // composition (Container / Column / Row / mixed depths 1..=3).
        // A silent child drop (the SA32 regression) would leave
        // `committed < expected`. Mutation-resistance: dropping any child
        // from a container's `children()` registration leaves its node
        // uncommitted and reds this assertion.
        prop_assert_eq!(committed, expected,
            "connected solve committed {} bounds, expected {} (every widget \
             in the composition must be placed — no silent SA32-class drop)",
            committed, expected);
    }
}

// ── Static smoke: known-good production composition ─────────────────

/// Static regression: the canonical
/// `column().child(container().child(scroll_area-equivalent))`
/// shape from the P1.9.2 ScrollArea-inside-Container bug report.
/// We use a synthetic Container-wrapped Text in lieu of ScrollArea
/// to avoid pulling Skia into this proptest's link surface (the
/// integration test in `tests/phase1_8_demo_apps_ship_gate.rs`
/// covers the ScrollArea-specific surface).
#[test]
fn p1_9_2_static_pre_measure_contract_column_container_text() {
    let viewport = Size {
        width: 400.0,
        height: 300.0,
    };
    let (expected, committed) = on_main(move || {
        // Column → Container → Text: 3 widgets (the canonical SA32
        // ScrollArea-inside-Container shape, ScrollArea elided to avoid
        // pulling Skia into this proptest's link surface).
        let spec = TreeSpec::Col(vec![TreeSpec::Cont(Box::new(TreeSpec::Leaf))]);
        drive_layout_for_spec(spec, viewport)
    });
    assert_eq!(
        committed, expected,
        "static SA32 conformance: the connected solve must commit bounds for \
         all {expected} widgets (Column + Container + Text); got {committed}. \
         A short count is the silent-child-drop SA32 regression."
    );
}

// ── ADR §(e) conformance: BadContainer is placed by the solve ───────

/// P1.9.2 SA32 §(e) replacement-hook conformance — the `BadContainer`
/// fixture in `openapp_widget::test_support` is now the well-formed ADR
/// §(e) replacement-hook conformance shape (P4.15.14-a retired the
/// bridged-world SA32 debug-assert). It contributes its single child
/// through `Widget::children`, and the connected solve places that
/// child: a real connected node plus committed bounds. Nothing panics
/// — in debug or release.
///
/// Without this test, `p1_9_2_pre_measure_contract_holds_for_random_
/// compositions` could pass vacuously (e.g., if the conformance hook
/// were silently bypassed). This leg closes the loop: a fixture that
/// contributes a child must have that child connected + bounded by the
/// solve. An orphaned child — a silently-dropped node — is exactly the
/// SA32 silent-skip class, caught in miniature here and by the
/// tree-completeness successor (`inv_p415_tree_completeness.rs`).
///
/// The leg runs in both debug and release: the §(e) conformance it
/// asserts is a genuine observable (node connectivity + committed
/// bounds), not a `debug_assert!`-gated panic, so there is no
/// build-profile gate.
#[test]
fn p1_9_2_bad_container_conforms_to_replacement_hook() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let body = BadContainer::new(text("victim"));
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            // ── P4.15.14-b PURE §(e) CONFORMANCE (re-derived from the a2
            //    world-discriminated leg). The P4.15.14-a deletion landed;
            //    the bridged-world SA32 debug-assert is GONE, so the dead
            //    `Err`/panic arm the a2 leg carried is removed. `BadContainer`
            //    is now the ADR §(e) replacement-hook conformance fixture (a
            //    well-formed external container): it contributes its single
            //    child through `Widget::children`, and the connected solve
            //    places that child — a real connected node + committed bounds.
            //    An orphaned child (a silently-dropped node) is exactly the
            //    SA32 silent-skip class, now caught by the tree-completeness
            //    successor (`inv_p415_tree_completeness.rs`) this asserts in
            //    miniature.
            runtime.layout(Size {
                width: 200.0,
                height: 100.0,
            });
            let mut kids = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("BadContainer root present")
                .children(&mut kids);
            assert_eq!(
                kids.len(),
                1,
                "ADR §(e) conformance: BadContainer must contribute exactly \
                 its one child through Widget::children"
            );
            let child = kids[0];
            assert!(
                runtime.shadow_contains_node_for_test(child),
                "ADR §(e) conformance: the child contributed through \
                 Widget::children must hold a node in the connected per-window \
                 tree (an orphaned child is exactly the silent-skip violation \
                 the tree-completeness successor catches)"
            );
            assert!(
                runtime.bounds_for_test_support().get(child).is_some(),
                "ADR §(e) conformance: the connected solve must commit bounds \
                 for the registered child"
            );
        });
    });
}
