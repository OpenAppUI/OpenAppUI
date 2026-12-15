//! Phase 4.13 COVERAGE probe — **a runtime-mounted popup/overlay that
//! OVERLAPS underlying content should WIN the hit-test for a point inside
//! the overlap region** (POSITIVE-PATH / z-order correctness;
//! GREEN-if-the-feature-works, RED if the overlay leaks through).
//!
//! # Gap this fills (DEDUP)
//!
//! The two existing reverse-iteration topmost-wins tests
//! (`hit_test.rs::tests::later_declared_sibling_wins_on_overlap`,
//! `hit_test_deep_nesting_overlap_proptest.rs::
//! deterministic_overlap_reverse_picks_topmost_not_forward`) prove that on
//! a tree of SYNTHETIC, hand-placed SIBLING rects under one parent, the
//! later-declared sibling wins an overlap point — i.e. the generic
//! recursion's reverse child iteration is correct. NO test covers the
//! production z-order question that actually ships: a real popup mounted by
//! the runtime (`Popup::__p4_3_mount` → `Runtime::push_popup` →
//! popup-stack) whose resolved rect is written into the SAME `WidgetBounds`
//! sidecar the public hit-test reads (the popup overlay paint pass at
//! `runtime.rs:5936` does `self.bounds.insert(widget_id, resolved)`),
//! overlapping an underlying content leaf. `probe_p413_cov_layout_hit_test_
//! real_layout_bounds_route_to_leaf.rs` routes against real layout bounds
//! but for DISJOINT sibling leaves — never an OVERLAPPING overlay. This
//! probe closes that loop.
//!
//! # Seam
//!
//! Producer: the production popup overlay paint pass,
//! `Runtime::paint` @ `runtime.rs:5841-5940`. For each entry on the
//! per-window `popup_stack` (pushed by `Popup::__p4_3_mount`), the pass
//! measures the popup (`popup_widget.layout`), resolves its rect via
//! `resolve_anchor(anchor, target_bounds, popup_size, viewport)`, calls
//! `self.set_popup_bounds(popup_id, resolved)` (the dispatch-arm
//! content_bounds) AND `self.bounds.insert(widget_id, resolved)`
//! (`runtime.rs:5936` — the WidgetBounds sidecar the public hit-test
//! reads). The content leaf's rect is produced by the ordinary
//! `Runtime::layout` flex pass.
//!
//! Consumer: [`openapp_widget::test_support::hit_test`] (`lib.rs:374` →
//! `crate::hit_test::hit_test`, `hit_test.rs:134`). It walks the arena's
//! REAL `Widget::children` tree from `root` (reverse-iterated for
//! topmost-wins) and looks each visited id's rect up by id in the same
//! `WidgetBounds`. Its `Vec<WidgetId>` path tail is the innermost hit.
//!
//! # What this probe pins (the TRUE observable; band-aid-immune, non-vacuous)
//!
//! Tree (one `Runtime::layout` over a roomy viewport, then one
//! `Runtime::paint` to run the overlay pass):
//!
//! ```text
//! root  = Container (background) covering the whole viewport  ← CONTENT
//!         (a single opaque leaf that owns the overlap region)
//! popup = Popup  mounted via __p4_3_mount,
//!         anchored AtPoint so its resolved rect lands STRICTLY
//!         INSIDE the content leaf's rect (full overlap)
//! ```
//!
//! After the paint pass writes the popup's resolved rect into the
//! `WidgetBounds` sidecar, the probe:
//!   * confirms (precondition) BOTH the content leaf's stored rect and the
//!     popup widget's stored rect are present and that the chosen probe
//!     point lies inside BOTH (a genuine overlap, so the z-order question
//!     is real — not a disjoint-rect tautology);
//!   * calls `test_support::hit_test(arena, bounds, root, overlap_point)`
//!     and asserts the resolved path's TAIL is INSIDE the POPUP subtree
//!     (the popup wrapper id OR its arena-migrated content child id), NOT
//!     the underlying content leaf.
//!
//! EXPECTED (correct z-order): the popup (topmost / later-painted overlay)
//! occludes the content for hit purposes → the path tail is inside the
//! popup subtree → GREEN.
//!
//! # Post arena-migration contract (Phase 7.3 straggler, debt Entry 2)
//!
//! Since the Popup arena-content migration, the popup WRAPPER is a
//! transparent node whose content is DRAINED into the arena as a real
//! `Widget::children` child (`register_children` → `insert_dyn`), and the
//! overlay pass commits per-DESCENDANT bounds into the same `WidgetBounds`
//! sidecar. The deepest hit at an overlap point is therefore the popup's
//! drained CONTENT child (whose committed rect contains the probe point),
//! not the wrapper itself — the documented v0.2 benefit ("richer hit-test
//! routing for nested focusable widgets inside the popup body"). The
//! load-bearing occlusion-of-document property is unchanged: the resolved
//! path must root at the popup, never at the document content/root.
//!
//! This is band-aid-immune: it asserts a measured `WidgetId` equality at a
//! point proven (by the same `WidgetBounds` rects) to be inside both rects.
//! It is NOT vacuous: were the assertion trivially true, an implementation
//! that returned the CONTENT leaf (the underlying widget) would still pass
//! — but it does not, because the assertion demands the POPUP id, and a
//! mismatch carries the actual resolved tail in its message.
//!
//! NOTE on the architectural tension (the reason this is a real coverage
//! gap, not a foregone GREEN): the popup is a DETACHED overlay — it is a
//! standalone arena widget, NOT a `Widget::children` descendant of `root`.
//! The generic `hit_test` recursion only visits ids reachable from `root`
//! through the children walk. Popups are routed in production by a SEPARATE
//! dispatch intercept (the popup-stack arm at `runtime.rs:3404/3920`), not
//! by the spatial recursion. So whether `test_support::hit_test` alone can
//! prioritize a runtime-mounted popup over the content it overlaps is
//! genuinely unverified. If the overlay wins → GREEN (the sidecar +
//! recursion DO model overlay z-order). If the content leaks through (the
//! recursion never visits the detached popup) → a HONEST RED witness: the
//! public hit-test cannot, on its own, route an overlap point to a
//! runtime-mounted popup. Either outcome is a legitimate committed probe;
//! the RED is kept honest (NOT fixed, NOT weakened, NOT `#[ignore]`d).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{
    test_support, PaintCtx, Popup, PopupAnchor, PopupDismissReason, Renderable, Runtime, Widget,
};
use openapp_widgets::{container, spacer};

// ── Singleton main-thread worker (P1.1 thread-affinity routing) ───────
//
// The Runtime + arena + popup machinery is `!Send`/thread-affine, so
// every body runs on ONE dedicated worker thread. Same shape as
// `popup_anchor_and_dismiss.rs` / `seam_bounds_to_paint.rs`.

use openapp_widgets_testkit::on_main;

// ── A deterministic fixed-size popup content leaf ─────────────────────
//
// The owned popup root sizes this leaf through its explicit intrinsic
// declaration. Renderable::layout retains the same standalone arithmetic.
// A fixed size makes the resolved AtPoint rect exact, so the overlap
// region is host-independent (no font shaping involved).

const POPUP_W: f32 = 120.0;
const POPUP_H: f32 = 80.0;

struct FixedLeaf;
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: POPUP_W,
                height: POPUP_H,
            }
            .into(),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
}

/// Roomy viewport so the content leaf fills it and the AtPoint-anchored
/// popup rect fits without clamping (so its origin is exactly the anchor
/// point — see `resolve_anchor`'s `AtPoint` arm at `popup.rs:254`).
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// The popup's anchor point — chosen so the resolved popup rect
/// `(ANCHOR, POPUP_W × POPUP_H)` lands STRICTLY inside the full-viewport
/// content leaf. Far enough from every viewport edge that no clamp
/// engages.
const ANCHOR: openapp_geo::Point = openapp_geo::space::Point::new(300.0, 250.0);

/// The overlap probe point — the center of the popup's resolved rect,
/// which (by construction) is also well inside the content leaf.
fn overlap_point() -> Point {
    openapp_geo::space::Point::new(ANCHOR.x + POPUP_W * 0.5, ANCHOR.y + POPUP_H * 0.5)
}

/// POSITIVE-PATH z-order probe — a point inside the popup×content overlap
/// must resolve to the POPUP, not the underlying content leaf.
#[test]
fn popup_overlay_wins_hit_test_over_overlapping_content() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Content: a Container that fills the whole viewport (the
            //    underlying widget that owns the overlap region). The
            //    `spacer()` child lets it stretch to fill; the Container's
            //    OWN resolved rect (read by root_id) is the full viewport,
            //    which is what the overlap point falls inside. ──
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let content = runtime.scope_run(|| container().body(spacer()));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(content));
            runtime.set_root(root_id);

            // ── Insert the POPUP WIDGET itself (a `Popup`,
            //    carrying the anchor signal the overlay paint pass reads
            //    via `popup_anchor_for_overlay_paint`) as a STANDALONE
            //    arena widget — NOT a child of root. Popups are detached
            //    overlays: this is the production shape. ──
            let popup: Popup = Popup::new(FixedLeaf)
                .anchor(PopupAnchor::AtPoint(ANCHOR))
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true);

            // ── Mount the popup via the canonical `Runtime::push_popup<W>`
            //    wrapper (popup-unification PU-1). The wrapper OWNS the arena
            //    `insert_dyn` (the popup value moves into it) and returns the
            //    `PopupId`; recover the arena widget id via `.widget_id()`.
            //    Semantics preserved: the popup is in the arena AND on the
            //    per-window popup stack, with less setup code — the overlay
            //    paint pass reads its anchor from the arena widget. ──
            let popup_id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            let popup_widget_id = popup_id.widget_id();

            // ── Producer step 1: ordinary layout populates the content
            //    leaf's rect in the WidgetBounds sidecar. ──
            runtime.layout(VIEWPORT);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "precondition: popup registered on the stack (depth 1). Fix SETUP, not \
                 the assertion."
            );

            // ── Producer step 2: the popup overlay paint pass writes the
            //    popup's resolved rect into self.bounds (runtime.rs:5936). ─
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // ── Resolve the content leaf id via the arena children walk. ─
            let mut content_children: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut content_children);
            // The content leaf is root's first (and effectively the
            // overlap-owning) descendant; the Container itself also owns
            // the full-viewport rect, so we treat EITHER root or its
            // child as "the underlying content" for the leak check.
            let content_leaf = content_children.first().copied();

            // ── Read REAL stored rects from the canonical accessor. ──
            let bounds = runtime.bounds_for_test_support();
            let content_rect = bounds.get(root_id).unwrap_or_else(|| {
                panic!(
                    "[P4.13 cov popup-overlay-z] root content rect MISSING from the \
                     WidgetBounds sidecar after Runtime::layout({VIEWPORT:?}). \
                     (Setup/precondition failure, not the z-order assertion.)"
                )
            });
            let popup_rect = bounds.get(popup_widget_id).unwrap_or_else(|| {
                panic!(
                    "[P4.13 cov popup-overlay-z] popup rect (widget id {}) MISSING from \
                     the WidgetBounds sidecar after Runtime::paint ran the overlay paint \
                     pass. The pass at runtime.rs:5841-5940 should have inserted the \
                     resolved rect at runtime.rs:5936. (Setup/precondition failure.)",
                    popup_widget_id.raw().get(),
                )
            });

            // The AtPoint resolution must have placed the popup exactly at
            // ANCHOR with the fixed content size (no clamp engaged). A
            // precondition: prove this so the overlap point is meaningful.
            assert_eq!(
                (popup_rect.origin.x, popup_rect.origin.y),
                (ANCHOR.x, ANCHOR.y),
                "[P4.13 cov popup-overlay-z] expected the AtPoint-anchored popup to \
                 resolve to origin {ANCHOR:?} (resolve_anchor AtPoint arm, popup.rs:254) \
                 but the sidecar holds origin {:?}. A clamp/anchor-fallback engaged — \
                 the overlap geometry would be unverified. (Setup/precondition failure.)",
                popup_rect.origin,
            );
            assert!(
                popup_rect.size.width > 0.0 && popup_rect.size.height > 0.0,
                "[P4.13 cov popup-overlay-z] popup resolved to a degenerate rect \
                 {popup_rect:?}; its center probe point would be meaningless. \
                 (Setup/precondition failure.)"
            );

            // ── Precondition: the probe point lies inside BOTH rects (a
            //    GENUINE overlap, so the z-order question is real). ──
            let p = overlap_point();
            assert!(
                content_rect.contains(p),
                "[P4.13 cov popup-overlay-z] overlap probe point {p:?} is NOT inside the \
                 content rect {content_rect:?}; the test geometry is wrong (no overlap to \
                 contest). (Setup/precondition failure.)"
            );
            assert!(
                popup_rect.contains(p),
                "[P4.13 cov popup-overlay-z] overlap probe point {p:?} is NOT inside the \
                 popup rect {popup_rect:?}; the test geometry is wrong. \
                 (Setup/precondition failure.)"
            );

            // ── Consumer: public hit-test at the overlap point. ──
            let path = test_support::hit_test(
                &runtime.arena(),
                runtime.bounds_for_test_support(),
                root_id,
                // Explicit identity placement fixture: native and canonical probes coincide.
                openapp_geo::Point::new(p.x, p.y),
            );

            // ── Resolve the popup's arena-migrated CONTENT CHILD id via the
            //    mounted wrapper's Widget::children walk (post-migration the
            //    wrapper drains its content into the arena as a real child;
            //    the overlay pass commits the child's bounds too). ──
            let mut popup_children: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(popup_widget_id)
                .expect("popup wrapper present in the arena")
                .children(&mut popup_children);
            let content_child_id = popup_children.first().copied().unwrap_or_else(|| {
                panic!(
                    "[P4.13 cov popup-overlay-z] the mounted Popup wrapper (id {}) reports \
                     NO Widget::children — the arena-migrated content child was not \
                     drained/registered. (Setup/precondition failure, not the z-order \
                     assertion.)",
                    popup_widget_id.raw().get(),
                )
            });

            // ── LOAD-BEARING z-order assertion: the popup overlay (the
            //    topmost / later-painted widget) must WIN the overlap
            //    point; the underlying content must be occluded for hit
            //    purposes. Post arena-migration the wrapper is transparent
            //    with a drained content child whose committed bounds also
            //    contain the probe point, so the deepest hit is INSIDE the
            //    popup subtree: the TAIL must be the popup wrapper id OR
            //    its content child id — and NEVER the document content /
            //    root (that would be the occlusion leak this probe pins). ──
            let tail = path.last().copied();
            assert!(
                tail == Some(popup_widget_id) || tail == Some(content_child_id),
                "[P4.13 cov popup-overlay-z] Z-ORDER: a point {p:?} inside BOTH the \
                 mounted popup's resolved rect {popup_rect:?} AND the underlying content \
                 rect {content_rect:?} hit-tested to path {path:?} (tail {tail:?}), but the \
                 POPUP subtree (topmost overlay: wrapper id {} or its arena-migrated \
                 content child id {}) should WIN the overlap. The popup's rects ARE in \
                 the WidgetBounds sidecar (overlay paint pass commits wrapper + \
                 descendant bounds), yet the public test_support::hit_test resolved \
                 {leak}. If the tail is the content leaf / root, the popup overlay \
                 leaked through — the occlusion-of-document property is violated. \
                 NOT fixed, NOT weakened.",
                popup_widget_id.raw().get(),
                content_child_id.raw().get(),
                leak = match tail {
                    Some(t) if Some(t) == content_leaf =>
                        format!("the underlying CONTENT LEAF (id {})", t.raw().get()),
                    Some(t) if t == root_id =>
                        "the ROOT content container (the popup leaked through)".to_string(),
                    Some(t) => format!("some other widget (id {})", t.raw().get()),
                    None => "NOTHING (empty path)".to_string(),
                },
            );

            // ── Cleanup: tear down the popup-stack entry we registered via
            //    the canonical by-id teardown (popup-surface-tier migration —
            //    the old bare `pop_popup` is now private find-bar plumbing).
            //    This is post-assertion cleanup, so the fuller teardown
            //    (on_dismiss / scope removal / arena reclaim) is harmless. ──
            let _ = runtime.dismiss_popup(popup_id, PopupDismissReason::Programmatic);
        });
    })
}
