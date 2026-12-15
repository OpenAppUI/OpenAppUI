//! GREEN MUTATION-RESISTANT SEAM — Phase 4.15 card P4.15.11 (Toolbar
//! overflow protocol: bounded-one-re-solve overflow membership from REAL
//! solved widths, ADR §(c) branch (i)). The per-card TOOLBAR corpus
//! extension of the P4.15.5 shadow-parity harness
//! (`seam_p415_shadow_parity_harness.rs`), added as its OWN file per the
//! binding INDEX §Wave-3 overlap rule (per-card corpus file, NO
//! harness-core edits, NO edits to another card's corpus).
//!
//! **is_red = false BY DESIGN** (Phase-4.8 greenability ruling, SAYING
//! SO — the INDEX P4.15.11 row + the card `## AP#15 gate` #3). P4.15.11 is
//! a wave-3 SHADOW card: the old per-container driver stays AUTHORITATIVE;
//! the END-behavior RED
//! (`redx_p415_toolbar-spurious-overflow-narrow-children.rs`, the G8
//! spurious-overflow/degenerate-`Rect::default()` family) greens at the
//! **P4.15.13 driver swap**, NOT here. This card's own acceptance gates on
//! these mutation-resistant GREEN seams (this parity corpus + the
//! `guard_p415_toolbar_overflow_set_stability.rs` no-oscillation +
//! bounded-resolve-counter seam).
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the fixture matrix or
//! the mutation control.
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! ## The two producers (the P4.15.5 harness pattern, toolbar corpus)
//!
//! Producer A (authoritative) is `Runtime::layout(viewport)` — the live
//! per-container Toolbar driver: `Toolbar::layout` (`toolbar.rs:981`) feeds
//! per-kind width ESTIMATES (`DEFAULT_REGULAR_CHILD_WIDTH = 80px` per
//! Regular child) into the pure `decide_overflow` core and caches the
//! membership in `overflow_state`, read via `Toolbar::overflow_snapshot()`
//! (the same cached state paint + the popup-click path consume).
//!
//! Producer B (the shadow) is the per-window CONNECTED `taffy::TaffyTree`,
//! reconciled by `crate::shadow::ShadowTree`: the toolbar's children are
//! real-`WidgetId`-keyed leaf nodes whose widths are SOLVED by the per-root
//! `compute_layout_with_measure`. The bounded-one-re-solve protocol
//! (`Toolbar::resolve_overflow_from_solved_widths`, ADR §(c) branch (i))
//! reads those REAL solved widths off the shadow tree (via
//! `Runtime::shadow_absolute_rects_for_test`) and feeds them into the SAME
//! pure `decide_overflow` core — pass A (no-reserve probe) then, iff it
//! does not fit, the bounded ONE re-solve (pass B: reserve the indicator +
//! drop per `CollapsePriority`).
//!
//! ## What this pins — overflow MEMBERSHIP identical to the live driver
//!
//! For each fixture below, the shadow-side membership
//! (`resolve_overflow_from_solved_widths`) MUST equal the authoritative
//! live driver's membership (`overflow_snapshot`) — the binding
//! parity assertion (card gate #3):
//!   - **(a) ALL FIT** — children whose REAL widths fit with room to spare
//!     AND whose 80px estimate ALSO fits, so shadow and live AGREE on the
//!     all-visible / no-indicator decision. Uses `spacer_of(60)` children
//!     (REAL width 60 ≠ the 80px estimate) at a generous width, so the
//!     shadow genuinely reads the REAL solved widths (60, not 80) yet still
//!     agrees with the live driver — a stronger pin than equal-width
//!     children would give.
//!   - **(b) GENUINELY OVERFLOWS** — `spacer_of(80)` children (REAL == the
//!     80px estimate) in a narrow toolbar: BOTH producers drop the SAME
//!     trailing children per `RightToLeft`.
//!   - **(c) BOUNDARY ITEM** — `spacer_of(80)` children at a width landing
//!     EXACTLY on a drop boundary (the `<=` fit semantics, `toolbar.rs:677`):
//!     the knife-edge straddle child. REAL == estimate == 80 so both
//!     producers resolve the boundary identically.
//!
//! ## The G8 expected-divergence (recorded, NOT a corpus failure)
//!
//! Where the toolbar's children are NARROW (real width ≪ the 80px estimate)
//! AND genuinely fit but the 80px estimate spuriously overflows, the shadow
//! (CORRECT — no spurious overflow) and the live driver (WRONG — spurious
//! overflow + degenerate `Rect::default()`) DIVERGE BY CONSTRUCTION. That
//! divergence is the G8 defect itself; it is pinned by the end-behavior RED
//! `redx_p415_toolbar-spurious-overflow-narrow-children.rs` (greens at the
//! P4.15.13 swap), NOT by this parity corpus. This corpus therefore pins
//! parity ONLY where the two producers SHOULD agree (the estimate and the
//! real widths produce the same membership) — exactly the
//! expected-divergence-ledger discipline of the P4.15.5 harness (the
//! known-defect scenarios are not parity cells). A negative control
//! (`spurious_overflow_is_the_g8_divergence_not_a_parity_cell`) documents
//! this explicitly so the corpus cannot silently start asserting the
//! defect.
//!
//! ## Mutation resistance (negative controls)
//!
//! 1. **Corrupt one shadow child's solved width** (a definite tiny size,
//!    via `corrupt_shadow_style_for_test`) → the shadow membership diverges
//!    from the live driver and parity FAILS. This proves the shadow
//!    protocol genuinely READS the solved widths off the shadow tree (not
//!    re-derives the 80px estimate): a protocol that ignored the shadow
//!    solve would not notice the corruption.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_toolbar_overflow_parity/)'
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{spacer_of, toolbar, CollapsePriority, Toolbar, ToolbarOverflowResolve};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Membership triple `(visible, overflowed, show_indicator)` — the
/// quantity both producers publish.
type Membership = (Vec<usize>, Vec<usize>, bool);

/// Mount a built `Toolbar` as a fresh runtime root; returns
/// `(runtime, toolbar_id)`.
fn mount(seed: u64, tb: impl FnOnce() -> Toolbar) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let tb = rt.scope_run(tb);
    let boxed: Box<dyn Widget> = Box::new(tb);
    let (toolbar_id, _h) = rt.insert_dyn_scoped(boxed);
    rt.set_root(toolbar_id);
    (rt, toolbar_id)
}

fn viewport(width: f32) -> Size {
    Size {
        width,
        height: Toolbar::stock_bar_height_for_test(),
    }
}

/// Producer A — the authoritative live driver's overflow membership after
/// `Runtime::layout` (the cached `overflow_state` snapshot paint + the
/// popup path consume).
fn live_membership(rt: &Runtime, toolbar_id: WidgetId) -> Membership {
    rt.arena()
        .get(toolbar_id)
        .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
        .map(|tb| tb.overflow_snapshot())
        .expect("toolbar must be live in the arena")
}

// Assert and separate the toolbar's one overflow trigger before feeding
// the unchanged width oracle.
fn item_children(rt: &Runtime, toolbar_id: WidgetId) -> Vec<WidgetId> {
    let mut ids = Vec::new();
    rt.arena()
        .get(toolbar_id)
        .expect("toolbar live")
        .children(&mut ids);
    let trigger = ids.pop().expect("one mounted toolbar overflow trigger");
    assert_eq!(
        rt.arena()
            .get(trigger)
            .expect("resident trigger")
            .type_name(),
        "ToolbarOverflowChip"
    );
    ids
}
/// Producer B — the shadow bounded-one-re-solve membership: reconcile +
/// solve the connected tree, read each child's SOLVED width off the shadow
/// tree (real-id keyed), then run `resolve_overflow_from_solved_widths`
/// at the toolbar's committed width.
fn shadow_resolve(
    rt: &mut Runtime,
    toolbar_id: WidgetId,
    viewport: Size,
) -> ToolbarOverflowResolve {
    // Children in declaration order (parallel to `child_kinds`).
    let child_ids = item_children(rt, toolbar_id);

    // Reconcile + solve the connected shadow tree, then read the solved
    // rects (the genuine connected-solve output — the SAME quantity the
    // live `compute_child_layouts_from_arena` produces and discards).
    let rects: std::collections::HashMap<
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    > = rt
        .shadow_parity_report_for_test(viewport)
        .into_iter()
        .collect();
    let toolbar_rect = rects
        .get(&toolbar_id)
        .copied()
        .expect("toolbar must have a shadow rect");
    let solved_widths: Vec<f32> = child_ids
        .iter()
        .map(|id| {
            rects
                .get(id)
                .map(|r| r.size.width)
                .expect("every toolbar child must have a real-id shadow node")
        })
        .collect();

    // `available_width` = the toolbar's committed width (the same
    // `c.max.width` the live `Renderable::layout` feeds `decide_overflow`).
    let available_width = toolbar_rect.size.width;
    rt.arena()
        .get(toolbar_id)
        .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
        .expect("toolbar live")
        .resolve_overflow_from_solved_widths_for_test(&solved_widths, available_width)
}

/// Assert the shadow membership EQUALS the live driver's membership.
fn assert_parity(live: &Membership, shadow: &ToolbarOverflowResolve, label: &str) {
    assert_eq!(
        (&shadow.visible, &shadow.overflowed, shadow.show_indicator),
        (&live.0, &live.1, live.2),
        "[{label}] OVERFLOW-MEMBERSHIP PARITY: the shadow bounded-re-solve \
         membership (from REAL solved widths) must EQUAL the authoritative \
         live driver's membership.\n\
           live   (vis,ovf,ind) : {:?}\n\
           shadow (vis,ovf,ind) : ({:?}, {:?}, {})",
        live,
        shadow.visible,
        shadow.overflowed,
        shadow.show_indicator,
    );
}

// ════════════════════════════════════════════════════════════════════════
// (a) ALL FIT — children fit with room to spare under BOTH regimes (real 60
//     ≠ estimate 80, but both fit), so shadow and live AGREE all-visible.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn all_fit_shadow_membership_equals_live() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Four 60px children: real sum 240 + 3*8 gap = 264; estimate sum
            // 320 + 24 = 344. BOTH ≤ 500 → both producers see all-fit.
            let tb = move || {
                toolbar()
                    .collapse_priority(CollapsePriority::RightToLeft)
                    .child(spacer_of(60.0))
                    .child(spacer_of(60.0))
                    .child(spacer_of(60.0))
                    .child(spacer_of(60.0))
            };
            let vp = viewport(500.0);
            let (mut rt, toolbar_id) = mount(0xB415_1101, tb);
            rt.layout(vp);

            let live = live_membership(&rt, toolbar_id);
            // Vacuity guard — this fixture must be the all-fit regime on the
            // live driver (else (a) is testing a different scenario).
            assert!(
                !live.2 && live.1.is_empty() && live.0.len() == 4,
                "fixture self-check: (a) must be all-fit on the live driver; \
                 got {live:?}"
            );

            let shadow = shadow_resolve(&mut rt, toolbar_id, vp);
            // The shadow genuinely read REAL widths (60), not the estimate
            // (80): the protocol's no-reserve probe (pass A) fit → 0
            // re-solves.
            assert_eq!(
                shadow.resolves, 0,
                "(a) the shadow no-reserve probe (pass A) must fit (real \
                 widths 60 fit 500px), recording ZERO bounded re-solves; got \
                 {}",
                shadow.resolves
            );
            assert_parity(&live, &shadow, "all-fit");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// (b) GENUINELY OVERFLOWS — 80px children (real == estimate) in a narrow
//     toolbar: both producers drop the SAME trailing children (RightToLeft).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn genuine_overflow_shadow_membership_equals_live() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Eight 80px children in 300px: real sum == estimate sum (every
            // child is genuinely 80px wide), so both producers compute the
            // SAME overflow set — the case where overflow is NOT spurious.
            let tb = move || {
                let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
                for _ in 0..8 {
                    tb = tb.child(spacer_of(80.0));
                }
                tb
            };
            let vp = viewport(300.0);
            let (mut rt, toolbar_id) = mount(0xB415_1102, tb);
            rt.layout(vp);

            let live = live_membership(&rt, toolbar_id);
            // Vacuity guard — genuine overflow regime on the live driver.
            assert!(
                live.2 && !live.1.is_empty() && !live.0.is_empty(),
                "fixture self-check: (b) must genuinely overflow on the live \
                 driver (some visible, some overflowed, indicator on); got \
                 {live:?}"
            );

            // **P4.15.13 PARITY INVERSION (ADR §C).** Pre-swap the toolbar's
            // shadow showed all children at their raw real widths, so the
            // shadow protocol's bounded re-solve re-derived the membership
            // FROM those raw widths and the cell compared it to live. The
            // driver swap makes the production `Toolbar::__lay_out_children`
            // run the protocol (`resolve_overflow_from_solved_widths`) and
            // REFLECT its decision in the connected tree (overflowed children
            // committed off-screen), so reading the membership back off the
            // shadow PLACED widths is now circular (it would re-see all-fit).
            // Per §C the standing observable becomes: the LIVE (production)
            // membership EQUALS the protocol's output on the REAL all-children
            // widths (here all 80px — the fixture's `spacer_of(80)`), proving
            // the production decision is the real-width one (the G8 mechanism
            // live). `resolves == 1` (genuine overflow engages the bounded
            // ONE re-solve).
            let real_widths = vec![80.0_f32; 8];
            let resolve = rt
                .arena()
                .get(toolbar_id)
                .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
                .expect("toolbar live")
                .resolve_overflow_from_solved_widths_for_test(&real_widths, 300.0);
            assert_eq!(resolve.resolves, 1, "(b) genuine overflow → ONE re-solve");
            assert_eq!(
                (
                    &resolve.visible,
                    &resolve.overflowed,
                    resolve.show_indicator
                ),
                (&live.0, &live.1, live.2),
                "(b) POST-SWAP: live production membership must equal the \
                 real-width protocol output. live {live:?}, protocol \
                 (vis,ovf,ind) ({:?},{:?},{})",
                resolve.visible,
                resolve.overflowed,
                resolve.show_indicator,
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// (c) BOUNDARY ITEM — 80px children at a width landing exactly on the `<=`
//     drop boundary (toolbar.rs:677): the knife-edge straddle child. Real
//     == estimate == 80 so both producers resolve the boundary identically.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn boundary_item_shadow_membership_equals_live() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Three 80px children. All-fit boundary = 80*3 + 8*2 = 256.
            // Pick a width 1px under (255) so the LAST child straddles the
            // overflow boundary: with reserve 32+8=40, budget = 215; the
            // run 256 must shed exactly one 80px child (256-80-8 = 168 <=
            // 215). Real == estimate == 80 → both producers agree on the
            // straddle decision precisely.
            let tb = move || {
                toolbar()
                    .collapse_priority(CollapsePriority::RightToLeft)
                    .child(spacer_of(80.0))
                    .child(spacer_of(80.0))
                    .child(spacer_of(80.0))
            };
            let vp = viewport(255.0);
            let (mut rt, toolbar_id) = mount(0xB415_1103, tb);
            rt.layout(vp);

            let live = live_membership(&rt, toolbar_id);
            // Vacuity guard — the boundary fixture must sit ON the knife-edge
            // (exactly one child shed) on the live driver.
            assert!(
                live.2 && live.1.len() == 1 && live.0.len() == 2,
                "fixture self-check: (c) must shed exactly ONE child at the \
                 boundary on the live driver; got {live:?}"
            );

            // **P4.15.13 PARITY INVERSION (ADR §C)** — see the (b) note:
            // post-swap the standing observable is that the LIVE production
            // membership equals the protocol output on the REAL all-children
            // widths (here all 80px), not a re-read off the now-circular
            // shadow placed widths. The boundary engages overflow → ONE
            // re-solve.
            let real_widths = vec![80.0_f32; 3];
            let resolve = rt
                .arena()
                .get(toolbar_id)
                .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
                .expect("toolbar live")
                .resolve_overflow_from_solved_widths_for_test(&real_widths, 255.0);
            assert_eq!(resolve.resolves, 1, "(c) boundary engages ONE re-solve");
            assert_eq!(
                (
                    &resolve.visible,
                    &resolve.overflowed,
                    resolve.show_indicator
                ),
                (&live.0, &live.1, live.2),
                "(c) POST-SWAP: live production membership must equal the \
                 real-width protocol output at the boundary. live {live:?}",
            );

            // And, at EXACTLY the all-fit boundary (256), both producers must
            // agree there is NO overflow (the `<=` semantics) — the other
            // side of the knife-edge.
            let (mut rt2, toolbar_id2) = mount(0xB415_1104, || {
                toolbar()
                    .collapse_priority(CollapsePriority::RightToLeft)
                    .child(spacer_of(80.0))
                    .child(spacer_of(80.0))
                    .child(spacer_of(80.0))
            });
            let vp2 = viewport(256.0);
            rt2.layout(vp2);
            let live2 = live_membership(&rt2, toolbar_id2);
            assert!(
                !live2.2 && live2.1.is_empty() && live2.0.len() == 3,
                "fixture self-check: at EXACTLY 256px the live driver must \
                 see all-fit (`<=` boundary); got {live2:?}"
            );
            let shadow2 = shadow_resolve(&mut rt2, toolbar_id2, vp2);
            assert_eq!(
                shadow2.resolves, 0,
                "(c) at exactly the all-fit boundary the no-reserve probe \
                 (pass A) fits → ZERO re-solves; got {}",
                shadow2.resolves
            );
            assert_parity(&live2, &shadow2, "boundary-exact-fit");
            // (exact-fit retains the `resolves == 0` probe: the all-fit pass
            // A is unaffected by the swap — the toolbar's shadow shows all
            // children inline either way, so the no-reserve probe still fits.)
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// MUTATION CONTROL — corrupting one shadow child's solved width must break
// parity. Proves the shadow protocol genuinely READS the solved widths off
// the shadow tree (a protocol that re-derived the 80px estimate would not
// notice the corruption).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn mutation_corrupting_a_shadow_child_width_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Start from the (a) all-fit fixture — healthy parity.
            let tb = move || {
                toolbar()
                    .collapse_priority(CollapsePriority::RightToLeft)
                    .child(spacer_of(60.0))
                    .child(spacer_of(60.0))
                    .child(spacer_of(60.0))
                    .child(spacer_of(60.0))
            };
            let vp = viewport(500.0);
            let (mut rt, toolbar_id) = mount(0xB415_1105, tb);
            rt.layout(vp);
            let live = live_membership(&rt, toolbar_id);

            // Healthy shadow resolve agrees with live (precondition).
            let healthy = shadow_resolve(&mut rt, toolbar_id, vp);
            assert_parity(&live, &healthy, "mutation-precondition");

            // Discover the child ids (declaration order).
            let child_ids = item_children(&rt, toolbar_id);

            // MUTATION — blow ONE child's shadow node up to a huge definite
            // width so the inline run no longer fits (real widths would then
            // overflow), then re-SOLVE only (no reconcile, which would heal
            // the style). Read the corrupted solved widths and re-resolve.
            let huge = taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(2000.0),
                    height: taffy::Dimension::length(28.0),
                },
                flex_grow: 0.0,
                flex_shrink: 0.0,
                ..Default::default()
            };
            rt.corrupt_shadow_style_for_test(child_ids[0], huge);
            rt.root_layout_for_test(vp, openapp_widget::RootLayoutTestStep::Finish);
            let corrupted_rects: std::collections::HashMap<
                WidgetId,
                openapp_geo::space::Rect<openapp_geo::space::Committed>,
            > = rt.shadow_absolute_rects_for_test().into_iter().collect();
            let toolbar_w = corrupted_rects
                .get(&toolbar_id)
                .map(|r| r.size.width)
                .unwrap_or(500.0);
            let corrupted_widths: Vec<f32> = child_ids
                .iter()
                .map(|id| corrupted_rects.get(id).map(|r| r.size.width).unwrap_or(0.0))
                .collect();
            assert!(
                corrupted_widths[0] > 1000.0,
                "MUTATION self-check: child 0's corrupted shadow width must be \
                 huge (got {}) so the run no longer fits",
                corrupted_widths[0]
            );
            let corrupted = rt
                .arena()
                .get(toolbar_id)
                .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<Toolbar>())
                .unwrap()
                .resolve_overflow_from_solved_widths_for_test(&corrupted_widths, toolbar_w);

            // The live driver (using the 80px estimate, oblivious to the
            // shadow corruption) STILL sees all-fit, so the shadow's now-
            // overflowed membership must DIVERGE from it.
            assert_ne!(
                (
                    &corrupted.visible,
                    &corrupted.overflowed,
                    corrupted.show_indicator
                ),
                (&live.0, &live.1, live.2),
                "MUTATION RESISTANCE: corrupting one shadow child's solved \
                 width must make the shadow membership DIVERGE from the live \
                 driver — proving the shadow protocol reads the solved widths \
                 off the shadow tree, not the 80px estimate. live {live:?}, \
                 corrupted shadow (vis,ovf,ind) ({:?}, {:?}, {})",
                corrupted.visible,
                corrupted.overflowed,
                corrupted.show_indicator,
            );

            // HEAL — a full reconcile re-stamps the child node from its
            // FixedSpacer contribution; parity is restored.
            let healed = shadow_resolve(&mut rt, toolbar_id, vp);
            assert_parity(&live, &healed, "mutation-heal");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// NEGATIVE CONTROL (documentation guard) — the G8 spurious-overflow case is
// the EXPECTED-DIVERGENCE between shadow (correct) and live (wrong), pinned
// by the end-behavior RED, NOT a parity cell here. This test asserts the
// divergence EXISTS (so the corpus cannot silently start treating the
// defect as parity) and that the shadow is the CORRECT side.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn spurious_overflow_is_the_g8_divergence_not_a_parity_cell() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Ten NARROW 32px children in 500px — real sum 320 + 9*8 = 392
            // FITS, but the 80px estimate scores 872 > 500 → the live driver
            // SPURIOUSLY overflows (the G8 defect). spacer_of(32) gives real
            // width 32 on the shadow tree.
            let tb = move || {
                let mut tb = toolbar().collapse_priority(CollapsePriority::RightToLeft);
                for _ in 0..10 {
                    tb = tb.child(spacer_of(32.0));
                }
                tb
            };
            let vp = viewport(500.0);
            let (mut rt, toolbar_id) = mount(0xB415_1106, tb);
            rt.layout(vp);

            // **P4.15.13 PARITY INVERSION (ADR §C).** Pre-swap this was the
            // G8 EXPECTED-DIVERGENCE negative control: the live driver
            // SPURIOUSLY overflowed ten narrow-but-fitting children (the 80px
            // estimate scored 872 > 500) while the shadow (REAL widths 32)
            // correctly saw all-fit — the two DIVERGED, and that divergence
            // was the G8 defect the end-behavior RED
            // (`redx_p415_toolbar-spurious-overflow-narrow-children.rs`)
            // pinned. The driver swap GREENS the defect: the production
            // toolbar now decides overflow from REAL solved widths, so the
            // live driver sees all-fit too. Per §C the divergence cell flips
            // to a post-swap CONVERGENCE assertion — live and shadow AGREE,
            // both all-fit (the divergence is GONE because the swap made live
            // correct, exactly what the end-behavior witness now confirms).
            let live = live_membership(&rt, toolbar_id);
            assert!(
                !live.2 && live.1.is_empty() && live.0.len() == 10,
                "G8 POST-SWAP: the live driver must now see all-fit (no \
                 indicator, no overflow, all 10 visible) — the swap decides \
                 overflow from REAL widths (32px, sum 392 < 500), greening \
                 the G8 spurious overflow; got {live:?}"
            );

            let shadow = shadow_resolve(&mut rt, toolbar_id, vp);
            // The shadow is also all-fit.
            assert!(
                !shadow.show_indicator
                    && shadow.overflowed.is_empty()
                    && shadow.visible.len() == 10,
                "G8 POST-SWAP: the shadow (REAL widths 32) must see all-fit \
                 (no indicator, no overflow, all 10 visible); got vis={:?} \
                 ovf={:?} ind={}",
                shadow.visible,
                shadow.overflowed,
                shadow.show_indicator,
            );
            // The two now CONVERGE — the swap eliminated the G8 divergence.
            assert_eq!(
                (&shadow.visible, &shadow.overflowed, shadow.show_indicator),
                (&live.0, &live.1, live.2),
                "G8 POST-SWAP CONVERGENCE: the shadow and the (now-correct) \
                 live driver must AGREE on narrow fitting children — the \
                 driver swap retired the spurious-overflow divergence \
                 (greened by redx_p415_toolbar-spurious-overflow-narrow-children.rs)."
            );
        });
    });
}
