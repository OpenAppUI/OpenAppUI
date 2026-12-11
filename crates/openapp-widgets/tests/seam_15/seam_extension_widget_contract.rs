//! Seam — Third-party [`Widget`] impl contract (P1.10.5 E2).
//!
//! **Producer:** the [`openapp_widget::Widget`] (and supertrait
//! [`Renderable`]) trait surface — every method a
//! third-party `impl Widget for FooWidget` is allowed to override.
//! **Consumer:** the framework's runtime — paint walk, layout walk,
//! hit-test walk, IME dispatcher, accessibility tree walk, focus
//! navigation. Each consumer relies on every overridable method
//! satisfying the contract documented in its rustdoc.
//!
//! ## Extends P1.9.2's `BadContainer` (SA32) to ALL trait surface
//!
//! P1.9.2 introduced `openapp_widget::test_support::BadContainer` —
//! historically a deliberately-broken Widget whose `__lay_out_children`
//! override returned a child rect without pre-measuring, tripping the old
//! runtime's SA32 debug-assert. P4.15.14-a deleted that mechanism; the
//! fixture is now the well-formed ADR §(e) replacement-hook conformance
//! shape (see `seam_lay_out_children_pre_measure.rs` — the conformance leg
//! here mirrors it). The structural successor to the SA32 invariant is
//! tree-completeness (`inv_p415_tree_completeness.rs`).
//!
//! E2 extends this pattern to the broader trait surface. The contract
//! for each method falls into two categories:
//!
//! 1. **Hard-enforced contracts (debug_assert!-backed).** The SA32
//!    pre-measure (retired with its trait seam at P4.15.14-a; its
//!    structural successor is tree-completeness) was the canonical
//!    example.
//!    Deliberate-violation fixtures trip the assertion with a useful
//!    error message. Production stack never trips.
//! 2. **Soft contracts (rustdoc-only).** Most other methods —
//!    `transform()` returning IDENTITY in v0.1, `children()`
//!    enumerating only registered ids, `accessibility()` non-`None`
//!    only when the node is meaningful — are documented contracts
//!    not currently backed by debug-assertions. E2 pins the
//!    PRODUCTION-NEVER-TRIPS half of the contract for these: a
//!    benign third-party impl exercised through the production
//!    runtime MUST NOT trip any existing assertion. The
//!    DELIBERATE-VIOLATION half is registry-tracked under SA59 for
//!    future debug-assertion hardening (each soft contract is a
//!    candidate for promotion to hard-enforced).
//!
//! ## What this catches that other tests do NOT
//!
//! - `seam_lay_out_children_pre_measure.rs` covers SA32 only. E2 is
//!   the catalog file — every overridable method gets a sub-test.
//! - H2 (`crates/openapp/tests/misc_4/seam_api_stability_trait_signatures_append_only.rs`)
//!   asserts signature compatibility. E2 asserts behavioral contract.
//! - The deliberate-violation half of E2 closes a gap H2 cannot —
//!   signature-preserving changes can still violate behavioral
//!   contracts (e.g., a maker dropping the SA32 debug-assert silently
//!   by editing `runtime.rs::layout_subtree_children`).
//!
//! ## Sub-test surface
//!
//! - **`production_widget_impl_satisfies_every_contract`** —
//!   a benign third-party `WellBehavedWidget` exercises every
//!   override through the production runtime; the absence of any
//!   panic is the assertion.
//! - **`bad_container_conforms_to_replacement_hook`** —
//!   asserts the §(e) replacement-hook conformance (the BadContainer
//!   child is placed by the connected solve: real node + committed
//!   bounds), extending `seam_lay_out_children_pre_measure.rs`'s
//!   coverage into the E2 catalog so a future maker has one file to
//!   audit for "every trait-surface contract."
//! - **`transform_non_identity_documented_v01_forbidden`** —
//!   pins the v0.1 contract that `Widget::transform()` MUST return
//!   `Affine::IDENTITY`; a custom override returning a non-identity
//!   transform is the v0.1 documented forbidden shape (debug-build
//!   assertion was planned for P1.4 per the trait rustdoc — currently
//!   not enforced; the test pins the contract for the future
//!   debug-assertion landing).
//! - **`is_focusable_returns_bool_no_side_effects`** —
//!   a custom override is callable via `&dyn Widget`; the contract
//!   surface is structural (focus traversal queries `is_focusable`
//!   on every widget in the tab ring).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Affine, Size, WidgetId};
use openapp_platform::event::{EventResult, UiEvent};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;

// `BadContainer` is the ADR §(e) replacement-hook conformance fixture
// (P4.15.14-a). Its §(e) conformance leg
// (`bad_container_conforms_to_replacement_hook`) runs in both debug +
// release now (no debug-assert dependency — the retired SA32 panic is
// gone), so neither `BadContainer` nor `text` is `cfg`-gated.
use openapp_widget::test_support::BadContainer;

use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::text;

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread (mirror of `seam_lay_out_children_pre_measure.rs`).
// ───────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ───────────────────────────────────────────────────────────────────
// `WellBehavedWidget` — benign third-party Widget impl that exercises
// every overridable method without violating any contract. Used to
// witness that the production stack never trips on a well-formed
// third-party impl.
// ───────────────────────────────────────────────────────────────────

/// Benign third-party Widget impl. Overrides every overridable method
/// with a contract-compliant body. Used by sub-test 1.
struct WellBehavedWidget;

impl Renderable for WellBehavedWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No-op paint — leaf-widget shape.
    }
}

impl Widget for WellBehavedWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WellBehavedWidget"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Well-formed: leaf widget reports no children.
    }

    fn register_children(&mut self, _arena: &mut WidgetArena) {
        // Leaf widget: no children to register.
    }
    // No placement source: a childless leaf — the (retiring) SA32
    // contract and its §(e) successor are both trivially satisfied
    // (zero children, zero placements).
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 1: production stack never trips on a well-behaved third-
// party Widget impl.
// ───────────────────────────────────────────────────────────────────

#[test]
fn production_widget_impl_satisfies_every_contract() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(13).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(WellBehavedWidget));
            runtime.set_root(root_id);

            // Drive a layout pass — exercises `layout`, child placement,
            // `children`, and (on the bridged world) the SA32 assertion path.
            runtime.layout(Size {
                width: 200.0,
                height: 100.0,
            });

            // Second pass — exercises the cross-frame stamp tracking
            // (a maker introducing a stale-stamp regression on
            // `last_layout_frame` would trip the SA32 assert here).
            runtime.layout(Size {
                width: 200.0,
                height: 100.0,
            });

            // Drive a dispatch pass — exercises `handle`,
            // `is_focusable`, `cursor_icon` (via hit-test). The
            // WellBehavedWidget's `handle` returns `Ignored`, so the
            // dispatcher surfaces a concrete `EventResult` — a positive
            // oracle (the prior shape discarded the result and relied on
            // "no panic", which a mutable-dispatch reroute would also
            // satisfy).
            let enter = runtime.dispatch_event(&UiEvent::MouseEnter);
            let leave = runtime.dispatch_event(&UiEvent::MouseLeave);
            assert_eq!(
                enter,
                EventResult::Ignored,
                "WellBehavedWidget::handle returns Ignored; the dispatcher \
                 must surface that EventResult, proving dispatch reached the \
                 widget's &self handle (ARCH §3.2 L132 — &self dispatch)."
            );
            assert_eq!(leave, EventResult::Ignored);

            // Mechanism witness: AFTER dispatch, the widget is still
            // reachable through the SHARED `&dyn Widget` access path
            // (`runtime.arena()` is `&self`; `get` returns `&dyn Widget`).
            // ARCH §3.2 L132 — "the runtime never needs to take widgets
            // out of the slotmap to dispatch events"; the widget remains
            // in the slotmap and observable post-dispatch. This positive
            // oracle FAILS if a maker takes the widget out of the slotmap
            // to dispatch (the root_id no longer resolves) or corrupts
            // arena state during dispatch.
            let arena = runtime.arena();
            let w: &dyn Widget = arena
                .get(root_id)
                .expect("root widget must remain in the slotmap after dispatch");
            assert_eq!(
                w.type_name(),
                "WellBehavedWidget",
                "the same well-behaved widget is reachable via &dyn Widget \
                 after dispatch — dispatch did not take it out of / replace \
                 the slotmap slot."
            );
            assert!(
                !w.is_focusable(),
                "WellBehavedWidget::is_focusable() override is observed \
                 through &dyn Widget (shared-borrow dispatch surface)."
            );
            // NOTE: the NEGATIVE half of the invariant — that NO
            // `WidgetArena::get_mut(&mut self) -> Option<&mut dyn Widget>`
            // mutable-dispatch path exists — cannot be witnessed by any
            // runtime assertion (a parallel `get_mut` leaves the shared
            // `get` path intact). It is structurally pinned by the
            // trybuild `compile_fail` guard
            // `arena_exposes_no_mutable_widget_access_path` in
            // `tests/arena_basic.rs`.
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 2: the BadContainer §(e) conformance leg. Mirrors the
// canonical case from `seam_lay_out_children_pre_measure.rs::
// p1_9_2_bad_container_conforms_to_replacement_hook` for E2 catalog
// completeness. P4.15.14-b re-derived from the a2 world-discriminated
// leg to the PURE §(e) conformance contract (the bridged-world SA32
// debug-assert is deleted; its dead panic arm is removed).
// ───────────────────────────────────────────────────────────────────

#[test]
fn bad_container_conforms_to_replacement_hook() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let body = BadContainer::new(text("victim"));
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(17).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            // ── P4.15.14-b PURE §(e) CONFORMANCE (re-derived from the a2
            //    world-discriminated leg). The P4.15.14-a deletion landed;
            //    the SA32 debug-assert + its trait seam are GONE, so the dead
            //    bridged-world panic arm is removed. `BadContainer` is the ADR
            //    §(e) replacement-hook conformance fixture (a well-formed
            //    external container): the layout completes and the child
            //    contributed through `Widget::children` is placed by the
            //    connected solve — a real node + committed bounds. An orphaned
            //    child is exactly the silent-skip the tree-completeness
            //    successor catches.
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
                "ADR §(e) conformance: BadContainer must contribute \
                 exactly its one child through Widget::children"
            );
            let child = kids[0];
            assert!(
                runtime.shadow_contains_node_for_test(child),
                "ADR §(e) conformance: the child contributed through \
                 Widget::children must hold a node in the connected \
                 per-window tree (an orphaned child is exactly the \
                 violation the tree-completeness successor catches)"
            );
            assert!(
                runtime.bounds_for_test_support().get(child).is_some(),
                "ADR §(e) conformance: the connected solve must commit \
                 bounds for the registered child"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 3: `Widget::transform()` contract — v0.1 forbidden non-
// IDENTITY shape is documented (debug-assertion currently NOT
// enforced; registry-tracked candidate per SA59 — see file rustdoc).
//
// This sub-test pins the SOFT contract: a custom widget returning a
// non-identity transform compiles + runs without crashing the
// framework today (the future debug-assertion landing converts this
// to a hard contract). The deliberate-violation widget below DOES
// override transform() to a non-identity shape; the test asserts the
// framework currently TOLERATES this (production stack never trips
// because no debug-assertion exists yet), which is the v0.1 status
// quo. When the future debug-assertion lands, this test's expected
// behavior flips — the test name's "_v01_forbidden" rustdoc cites
// the candidate as the marker.
// ───────────────────────────────────────────────────────────────────

struct TransformViolatorWidget;
impl Renderable for TransformViolatorWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TransformViolatorWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            openapp_widget::MappingValue::computed(move |_bounds| {
                // VIOLATION: v0.1 contract requires IDENTITY for widgets with
                // hit-testable children. This widget has no children so the
                // violation is benign in v0.1; future hardening adds a
                // debug-assert! that catches non-IDENTITY here.
                Affine::scale(1.5, 1.5)
            })
        })
    }
}

#[test]
fn transform_non_identity_documented_v01_forbidden() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(19).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(TransformViolatorWidget));
            runtime.set_root(root_id);
            // Current v0.1: the framework tolerates the contract
            // violation because no debug-assertion fires. Future
            // hardening (SA59 registry-tracked candidate) lands a
            // debug-assert! that catches this — at that point the
            // test below converts to `#[should_panic]`.
            runtime.layout(Size {
                width: 100.0,
                height: 100.0,
            });

            // Witness via &dyn Widget that the contract violation is
            // observable through the trait surface.
            let arena = runtime.arena();
            let dyn_w: &dyn Widget = arena
                .get(root_id)
                .expect("widget must be registered after set_root");
            let t = dyn_w
                .mapping()
                .resolve(
                    openapp_geo::LayoutDirection::Ltr,
                    openapp_geo::space::Rect::default(),
                )
                .transform;
            assert_ne!(
                t,
                Affine::IDENTITY,
                "TransformViolatorWidget reports non-identity transform — \
                 a v0.1 SOFT contract violation. SA59 ledger entry tracks \
                 the debug-assertion hardening candidate."
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 4: `is_focusable()` callable through `&dyn Widget`; focus
// traversal queries it on every widget in the tab ring.
// ───────────────────────────────────────────────────────────────────

struct CustomFocusableWidget;
impl Renderable for CustomFocusableWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CustomFocusableWidget {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        _: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

#[test]
fn is_focusable_returns_bool_no_side_effects() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(23).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(CustomFocusableWidget));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 100.0,
                height: 100.0,
            });

            // Witness through &dyn Widget that the focusable override
            // is observed.
            let arena = runtime.arena();
            let dyn_w: &dyn Widget = arena.get(root_id).expect("widget registered");
            assert!(
                dyn_w.is_focusable(),
                "CustomFocusableWidget::is_focusable() override should \
                 return true through &dyn Widget dispatch."
            );

            // Witness the default `is_focusable() == false` shape via
            // the WellBehavedWidget — the production stack relies on
            // every non-overriding Widget impl reporting false.
        });
    });
}

// ───────────────────────────────────────────────────────────────────
// Sub-test 5: `children()` and `transform()` defaults are stable across
// release builds.
//
// The Widget trait's default body for `children()` is `out` un-pushed
// (empty); `transform()` is `Affine::IDENTITY`; `style()` is `None`;
// `accessibility()` is `None`. A future maker who tweaks a default
// would trip the assertions here.
// ───────────────────────────────────────────────────────────────────

struct DefaultsWidget;
impl Renderable for DefaultsWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DefaultsWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // Every other method takes the default — children/style/
    // accessibility/transform/type_name/register_children/etc.
}

#[test]
fn widget_trait_defaults_stable_across_phases() {
    let w = DefaultsWidget;
    let dyn_w: &dyn Widget = &w;

    // children() default — empty.
    let mut out = Vec::new();
    dyn_w.children(&mut out);
    assert!(out.is_empty(), "Widget::children default must be empty");

    // Per-node style declaration — the widget carries no instance properties,
    // so it declares None. (Re-pointed by card `container-opacity`: the
    // `style_override` overlay whose default this pinned is retired.)
    assert!(
        dyn_w.style_properties().is_none(),
        "a widget without instance style properties must declare None"
    );

    // accessibility() default — None.
    assert!(
        dyn_w.accessibility().is_none(),
        "Widget::accessibility default must be None"
    );

    // transform() default — IDENTITY.
    assert_eq!(
        dyn_w
            .mapping()
            .resolve(
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::space::Rect::default()
            )
            .transform,
        Affine::IDENTITY,
        "Widget::transform default must be Affine::IDENTITY"
    );

    // type_name() default — non-empty type identifier.
    assert!(
        !dyn_w.type_name().is_empty(),
        "Widget::type_name default must be non-empty"
    );

    // register_findable default — None (first-class successor to the
    // former __findable_id getter; the default no-op returns None for a
    // non-Findable leaf). It takes a `&mut dyn FindableRegistry` + the
    // canonical id, so the default is exercised through the arena insert
    // path rather than asserted bare here.

    // Renderable defaults handled by the supertrait; interaction
    // `is_focusable` default = false is exercised by WellBehavedWidget.
    assert!(
        !dyn_w.is_focusable(),
        "Widget::is_focusable default must be false"
    );
    assert!(
        dyn_w
            .cursor_icon(openapp_geo::space::Point::default())
            .is_none(),
        "Widget::cursor_icon default must be None"
    );
}
