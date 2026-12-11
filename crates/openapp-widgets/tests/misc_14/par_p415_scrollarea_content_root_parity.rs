//! GREEN MUTATION-RESISTANT SEAM — Phase 4.15 card P4.15.10 (ScrollArea:
//! viewport node + separate-root `MaxContent` content subtree +
//! `content_size` re-home). The per-card SCROLL corpus extension of the
//! P4.15.5 shadow-parity harness (`seam_p415_shadow_parity_harness.rs`),
//! added as its OWN file per the binding INDEX §Wave-3 overlap rule
//! (per-card corpus file, NO harness-core edits, NO edits to another
//! card's corpus).
//!
//! **is_red = false BY DESIGN** (Phase-4.8 greenability ruling, SAYING
//! SO — the INDEX P4.15.10 row + the card `## AP#15 gate` #1). P4.15.10 is
//! a wave-3 SHADOW card: the old per-container driver stays AUTHORITATIVE;
//! the END-behavior RED
//! (`redx_p415_scrollarea-content-size-write-during-layout.rs`, the G5
//! side-effect family) greens at the **P4.15.13 driver swap**, NOT here.
//! This card's own acceptance gates on these mutation-resistant GREEN
//! seams (the parity corpus + the content_size-once/equality seam).
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken the tolerance, the
//! fixture matrix, or the mutation controls.
//! Registry: docs/build/phase4.15/INDEX.md.
//!
//! ## The two producers (the P4.15.5 harness pattern, scroll corpus)
//!
//! Producer A (authoritative) is `Runtime::layout(viewport)` — the live
//! per-container ScrollArea driver: `ScrollArea::__lay_out_children`
//! (`scroll.rs:937`) measures the inner child with a BOUNDED cross axis +
//! UNBOUNDED main axis (`max = { width: parent_size.width, height:
//! INFINITY }`, `:965-971`) and writes the finite extent to
//! `controller.content_size` at `scroll.rs:987`. The content extent is
//! read off the EXTERNAL `ScrollController` clone (`ScrollController` is
//! `Clone`; `content_size: Signal<Size>` is a shared handle —
//! `scroll.rs:100`).
//!
//! Producer B (the shadow) is the per-window CONNECTED `taffy::TaffyTree`,
//! reconciled by `crate::shadow::ShadowTree`: a `ScrollArea`'s
//! `Widget::taffy_style_contribution` `ScrollViewport` contribution makes its inner
//! content (`child_id`) a SEPARATE root, solved with its OWN
//! `compute_layout_with_measure` under a `MaxContent` MAIN-axis constraint
//! (cross axis = the staged viewport width, v0.1 vertical-only) so its
//! `Text` leaves report natural stacked height. The content root's solved
//! SIZE is the scrollable content extent — read via
//! `Runtime::shadow_scroll_content_extents_for_test`.
//!
//! ## What this pins
//!
//! **Parity corpus** (`is_red = false`): shadow content-root extent ==
//! authoritative-driver `content_size` within tolerance, for
//!   - CONTENT TALLER THAN VIEWPORT (a Column of N single-line Texts in a
//!     tight viewport — the genuinely-scrollable vertical case);
//!   - CONTENT WIDER THAN VIEWPORT (the content's natural width exceeds a
//!     narrow viewport width — the v0.1 vertical-only contract still
//!     reports a finite content WIDTH, matching the live driver);
//!   - NESTED SCROLL (a ScrollArea whose content Column holds an inner
//!     ScrollArea — BOTH areas register a separate content root; each
//!     area's extent matches its own live `content_size`).
//!
//! **content_size-once + equality-guard seam**: with the in-layout shadow
//! path enabled (`set_shadow_in_layout_for_test(true)`), the re-homed
//! change-guarded `commit_scroll_content_size` method fires EXACTLY ONCE
//! per pass (commit-hook counter) AND honors the equality guard: a
//! changed-extent pass calls `content_size.set` (notify), a second
//! identical-extent pass does NOT (no-notify) — the shadow-side proof of
//! the G5 witness's central band-aid-immune clause (the P4.15.13 swap
//! greens the witness's ASSERT A1 without regressing premise P2b).
//!
//! ## Mutation resistance (negative controls)
//!
//! 1. **Bound the content-root main axis** (corrupt the content node's
//!    style to a DEFINITE small height, defeating `MaxContent`) → the
//!    shadow extent collapses to the small height and parity FAILS (the
//!    `MaxContent`-vs-bounded discriminator — the ADR §(b) ruling).
//! 2. **Drop the once-guard** (call the hook twice per pass) → the
//!    once-per-pass assertion FAILS.
//! 3. **Drop the equality guard** (a second identical commit must NOT
//!    notify) → the no-notify leg FAILS.
//! 4. **Drop the set entirely** (a changed extent must notify) → the
//!    notify-on-change leg FAILS.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_scrollarea_content_root_parity/)'
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::Styled;
use openapp_widgets::{column, scroll_area, text, ScrollArea, ScrollController}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Sub-pixel whole-px slack: the shadow content-root solve and the live
/// per-container measure both shape the SAME `Text` strings at the SAME
/// resolved width, so the extents agree to fractional rounding only. A
/// genuine divergence (a bounded-vs-MaxContent main axis, a dropped
/// content root) is ≥ one text line (≫ 0.5px). Mirrors the G5 witness's
/// `EXTENT_EPS = 0.5` + the kept p4.13 scroll probes' determinism slack.
const TOLERANCE_PX: f32 = 0.5;

/// Pinned font size so the shaped intrinsic height is deterministic per
/// host (same convention as the kept p4.13 scroll probes + the G5
/// witness).
const FONT_SIZE: f32 = 14.0;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Max per-axis drift between two extents.
fn drift(a: Size, b: Size) -> f32 {
    (a.width - b.width).abs().max((a.height - b.height).abs())
}

/// The shadow content-root extent for `scroll_id` (reconcile + solve, then
/// read the per-scroll content-root size).
fn shadow_extent(runtime: &mut Runtime, viewport: Size, scroll_id: WidgetId) -> Size {
    // `shadow_parity_report_for_test` runs reconcile + solve (the
    // scroll-content roots are solved inside `solve`).
    let _ = runtime.shadow_parity_report_for_test(viewport);
    runtime
        .shadow_scroll_content_extents_for_test()
        .into_iter()
        .find(|(id, _)| *id == scroll_id)
        .map(|(_, s)| s)
        .unwrap_or_else(|| {
            panic!(
                "P4.15.10 corpus: NO scroll-content root recorded for \
                 ScrollArea {scroll_id:?} — the reconciler must register \
                 the inner content (child_id) as a separate MaxContent \
                 root from the ScrollViewport contribution. A reconciler \
                 that drops the content root cannot pass by omission."
            )
        })
}

// ════════════════════════════════════════════════════════════════════════
// 1. CONTENT TALLER THAN VIEWPORT — the genuinely-scrollable vertical case.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn content_taller_than_viewport_shadow_extent_matches_live_content_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const N: usize = 8;
            // Tight viewport: width generous (each line single-line), height
            // far below the N-item content height → genuinely scrollable.
            let viewport = Size {
                width: 600.0,
                height: 80.0,
            };

            let controller = ScrollController::new();
            let observer = controller.clone();
            let mut runtime = make_runtime(0xA415_1001);
            let mut inner = column().gap(4.0);
            for i in 0..N {
                inner = runtime.scope_run(|| {
                    inner.child(
                        text(format!("Scroll body line {i:02} — lorem ipsum")).font_size(FONT_SIZE),
                    )
                });
            }
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area));
            runtime.set_root(scroll_id);

            runtime.layout(viewport);

            // Producer A — authoritative content extent.
            let live = observer.content_size_signal().get();
            assert!(
                live.height.is_finite() && live.height > viewport.height && live.width > 0.0,
                "vacuity guard (owned GREEN by \
                 probe_p413_layout_scrollarea_register): the live driver must \
                 report a finite content extent exceeding the tight viewport \
                 so the area is genuinely scrollable; got {live:?}"
            );

            // Producer B — shadow content-root MaxContent solve.
            let shadow = shadow_extent(&mut runtime, viewport, scroll_id);
            let d = drift(live, shadow);
            assert!(
                d <= TOLERANCE_PX,
                "CONTENT-TALLER parity: the connected shadow content-root \
                 (MaxContent main axis, cross axis = viewport width) must \
                 match the live driver's content_size within {TOLERANCE_PX}px.\n\
                   live (scroll.rs:987 / __lay_out_children) : {live:?}\n\
                   shadow (separate MaxContent root)          : {shadow:?}\n\
                   max drift                                  : {d}px"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 2. CONTENT WIDER THAN VIEWPORT — the content's natural width exceeds a
//    narrow viewport; v0.1 vertical-only still reports a finite content
//    WIDTH matching the live driver.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn content_wider_than_viewport_shadow_extent_matches_live_content_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Narrow viewport width; a few long single-line strings whose
            // natural shaped width exceeds the viewport width. The live
            // driver measures the child with `max.width = parent_size.width`
            // (the viewport width), so both producers resolve at the SAME
            // narrow cross axis — the parity is that the two AGREE, not that
            // either exceeds the viewport (D1 horizontal clip is deferred).
            let viewport = Size {
                width: 120.0,
                height: 400.0,
            };

            let controller = ScrollController::new();
            let observer = controller.clone();
            let mut runtime = make_runtime(0xA415_1002);
            let mut inner = column().gap(4.0);
            for i in 0..4 {
                inner = runtime.scope_run(|| {
                    inner.child(
                        text(format!(
                            "Wide content line {i:02} with several words to wrap"
                        ))
                        .font_size(FONT_SIZE),
                    )
                });
            }
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area));
            runtime.set_root(scroll_id);

            runtime.layout(viewport);

            let live = observer.content_size_signal().get();
            assert!(
                live.width.is_finite() && live.height.is_finite() && live.height > 0.0,
                "vacuity guard: the live driver must report a finite content \
                 extent; got {live:?}"
            );

            let shadow = shadow_extent(&mut runtime, viewport, scroll_id);
            let d = drift(live, shadow);
            assert!(
                d <= TOLERANCE_PX,
                "CONTENT-WIDER parity: shadow content-root extent must match \
                 the live driver's content_size within {TOLERANCE_PX}px (both \
                 resolve at the viewport-width cross axis — under the scroll \
                 opt-in flip, §3.9, a DEFAULT ScrollArea's content-root cross \
                 axis is Definite(viewport.width), matching the live driver's \
                 `max.width = viewport.width` measure).\n\
                   live   : {live:?}\n\
                   shadow : {shadow:?}\n\
                   drift  : {d}px"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 3. NESTED SCROLL — a ScrollArea whose content holds an inner ScrollArea.
//    BOTH areas register a separate content root; each extent matches its
//    own live content_size.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn nested_scroll_each_area_shadow_extent_matches_its_live_content_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let outer_viewport = Size {
                width: 600.0,
                height: 120.0,
            };

            let outer_ctrl = ScrollController::new();
            let inner_ctrl = ScrollController::new();
            let outer_obs = outer_ctrl.clone();
            let inner_obs = inner_ctrl.clone();

            let mut runtime = make_runtime(0xA415_1003);
            let outer_area = runtime.scope_run(|| {
                // Inner scroll: its own Column of texts.
                let mut inner_col = column().gap(4.0);
                for i in 0..6 {
                    inner_col = inner_col.child(
                        text(format!("Inner line {i:02} — nested scroll body"))
                            .font_size(FONT_SIZE),
                    );
                }
                let inner_area = scroll_area(inner_col).with_controller(inner_ctrl);

                // Outer scroll: a Column holding some texts + the inner area.
                let mut outer_col = column().gap(4.0);
                for i in 0..3 {
                    outer_col = outer_col.child(
                        text(format!("Outer line {i:02} — before nested")).font_size(FONT_SIZE),
                    );
                }
                outer_col = outer_col.child(inner_area);
                scroll_area(outer_col).with_controller(outer_ctrl)
            });
            let (outer_id, _h) = runtime.insert_dyn_scoped(Box::new(outer_area));
            runtime.set_root(outer_id);

            runtime.layout(outer_viewport);

            // Discover the inner ScrollArea's real id via the arena walk.
            let inner_id = {
                let mut found = None;
                let mut stack = vec![outer_id];
                while let Some(id) = stack.pop() {
                    if let Some(w) = runtime.arena().get(id) {
                        if id != outer_id && w.type_name() == "ScrollArea" {
                            found = Some(id);
                        }
                        let mut kids = Vec::new();
                        w.children(&mut kids);
                        stack.extend(kids);
                    }
                }
                found.expect("nested fixture must contain an inner ScrollArea")
            };

            let outer_live = outer_obs.content_size_signal().get();
            let inner_live = inner_obs.content_size_signal().get();
            // The INNER area is genuinely scrollable + finite (its content is
            // a plain Column of Texts). The OUTER area's live content height
            // is DEGENERATE on the current authoritative driver: the outer
            // measures its Column child with `height: INFINITY`, and the
            // nested inner ScrollArea returns `c.constrain(c.max)` =
            // INFINITY for its own height, so the outer content height comes
            // back `inf`. Proper finite nested-outer sizing is NOT this
            // card's job (it rides the same frozen-pre-measure family the
            // swap retires); this card's nested contract is "BOTH areas
            // register a SEPARATE content root, and the shadow REPRODUCES the
            // live driver's behavior for each" — including faithfully
            // reproducing the live driver's degenerate outer extent (so the
            // swap is behavior-preserving), while the inner area's finite
            // extent matches exactly.
            assert!(
                inner_live.height.is_finite() && inner_live.height > 0.0,
                "vacuity guard: the inner nested area must report a finite \
                 content extent; inner {inner_live:?}"
            );

            // One reconcile+solve, then read BOTH content-root extents.
            let _ = runtime.shadow_parity_report_for_test(outer_viewport);
            let extents = runtime.shadow_scroll_content_extents_for_test();
            assert_eq!(
                extents.len(),
                2,
                "NESTED structural contract: the reconciler must register \
                 BOTH scroll content roots (outer + inner) as separate \
                 MaxContent roots — the 'per root' in one-solve-per-root \
                 generalizes to nested scroll. Got {extents:?}"
            );
            let outer_shadow = extents
                .iter()
                .find(|(id, _)| *id == outer_id)
                .map(|(_, s)| *s)
                .expect("outer content root recorded");
            let inner_shadow = extents
                .iter()
                .find(|(id, _)| *id == inner_id)
                .map(|(_, s)| *s)
                .expect("inner content root recorded");

            // INNER — finite parity within tolerance.
            let d_inner = drift(inner_live, inner_shadow);
            assert!(
                d_inner <= TOLERANCE_PX,
                "NESTED parity (INNER): the inner content root's shadow extent \
                 must match the inner area's live content_size within \
                 {TOLERANCE_PX}px. shadow {inner_shadow:?} vs live \
                 {inner_live:?}, drift {d_inner}px"
            );

            // OUTER — the shadow must REPRODUCE the live driver's behavior
            // per axis (finite axes within tolerance; an infinite live axis
            // must be infinite in the shadow too — the shadow faithfully
            // carries the live driver's degenerate nested-outer height
            // through the viewport node it captured, so the swap preserves
            // behavior rather than silently "fixing" it here, D1).
            assert!(
                axis_parity(outer_live.width, outer_shadow.width),
                "NESTED parity (OUTER width): shadow {ow} must reproduce live \
                 {lw}",
                ow = outer_shadow.width,
                lw = outer_live.width,
            );
            assert!(
                axis_parity(outer_live.height, outer_shadow.height),
                "NESTED parity (OUTER height): shadow {oh} must reproduce live \
                 {lh} (the current authoritative driver yields a degenerate \
                 infinite nested-outer height; the shadow must carry the SAME \
                 value — finite nested-outer sizing is out of this card's \
                 scope, not silently changed here)",
                oh = outer_shadow.height,
                lh = outer_live.height,
            );
        });
    });
}

/// Per-axis parity that respects an infinite live value: both infinite
/// (the live driver's degenerate nested-outer extent, reproduced), or both
/// finite within tolerance.
fn axis_parity(live: f32, shadow: f32) -> bool {
    if live.is_infinite() {
        shadow.is_infinite()
    } else {
        shadow.is_finite() && (live - shadow).abs() <= TOLERANCE_PX
    }
}

// ════════════════════════════════════════════════════════════════════════
// 4. NEGATIVE CONTROL — bounding the content-root main axis (defeating
//    MaxContent) MUST break parity.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn mutation_bounding_content_root_main_axis_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const N: usize = 8;
            let viewport = Size {
                width: 600.0,
                height: 80.0,
            };
            let controller = ScrollController::new();
            let observer = controller.clone();
            let mut runtime = make_runtime(0xA415_1004);
            let mut inner = column().gap(4.0);
            for i in 0..N {
                inner = runtime.scope_run(|| {
                    inner.child(
                        text(format!("Scroll body line {i:02} — lorem ipsum")).font_size(FONT_SIZE),
                    )
                });
            }
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area));
            runtime.set_root(scroll_id);
            runtime.layout(viewport);
            let live = observer.content_size_signal().get();

            // Find the inner content (Column) id.
            let content_id = {
                let mut found = None;
                let mut stack = vec![scroll_id];
                while let Some(id) = stack.pop() {
                    if let Some(w) = runtime.arena().get(id) {
                        if w.type_name() == "Column" {
                            found = Some(id);
                        }
                        let mut kids = Vec::new();
                        w.children(&mut kids);
                        stack.extend(kids);
                    }
                }
                found.expect("content Column present")
            };

            // Healthy reconcile+solve first (recordss the content root).
            let healthy = shadow_extent(&mut runtime, viewport, scroll_id);
            assert!(
                drift(live, healthy) <= TOLERANCE_PX,
                "precondition: the healthy shadow extent must match live \
                 ({live:?} vs {healthy:?}) before the mutation"
            );

            // MUTATION — bound the content node's main axis to a small
            // DEFINITE height (defeat MaxContent). After corrupting we
            // re-SOLVE only (no reconcile, which would heal the style).
            let bounded = taffy::Style {
                size: taffy::Size {
                    width: taffy::Dimension::length(viewport.width),
                    height: taffy::Dimension::length(10.0),
                },
                ..Default::default()
            };
            runtime.corrupt_shadow_style_for_test(content_id, bounded);
            runtime.root_layout_for_test(viewport, openapp_widget::RootLayoutTestStep::Finish);
            let corrupted = runtime
                .shadow_scroll_content_extents_for_test()
                .into_iter()
                .find(|(id, _)| *id == scroll_id)
                .map(|(_, s)| s)
                .expect("content root still recorded after corruption");
            assert!(
                drift(live, corrupted) > TOLERANCE_PX,
                "MUTATION RESISTANCE: bounding the content-root main axis \
                 (defeating MaxContent) must collapse the shadow extent and \
                 BREAK parity. live {live:?}, corrupted {corrupted:?}. A \
                 comparator that ignores the main-axis constraint (or a solve \
                 that does not honor MaxContent) would let this pass."
            );

            // HEAL — a full reconcile re-stamps the content node from the
            // ScrollViewport contribution; parity is restored.
            let healed = shadow_extent(&mut runtime, viewport, scroll_id);
            assert!(
                drift(live, healed) <= TOLERANCE_PX,
                "HEAL: a full reconcile must restore parity ({live:?} vs \
                 {healed:?})"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 5a. content_size-ONCE seam — the solved content-root extent reaches the
//     ScrollArea's scroll-viewport DECLARATION after each solve, and the
//     declaration's commit writes `content_size` ONCE for a new extent and
//     never again while it holds (w5-14b: the runtime's commit; the retired
//     `commit_scroll_content_size` hook counted per pass). Driven through the
//     in-layout shadow path: each `Runtime::layout` reconciles + solves the
//     connected tree (incl. the scroll-content root) and prepares geometry.
// ════════════════════════════════════════════════════════════════════════

/// Build a `Runtime` rooted at a ScrollArea(column-of-N-texts) with the
/// in-layout shadow path ENABLED.
fn build_scroll_runtime_with_shadow_in_layout(seed: u64, n: usize) -> (Runtime, WidgetId, Size) {
    let viewport = Size {
        width: 600.0,
        height: 80.0,
    };
    let mut runtime = make_runtime(seed);
    let area = runtime.scope_run(|| {
        let mut inner = column().gap(4.0);
        for i in 0..n {
            inner = inner
                .child(text(format!("Scroll body line {i:02} — lorem ipsum")).font_size(FONT_SIZE));
        }
        scroll_area(inner)
    });
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area));
    runtime.set_root(scroll_id);
    runtime.set_shadow_in_layout_for_test(true);
    (runtime, scroll_id, viewport)
}

/// `(commits, content_size writes)` the ScrollArea's declared viewport has
/// made — the runtime's counter (w5-14b).
fn commit_counts(runtime: &Runtime, scroll_id: WidgetId) -> (u32, u32) {
    runtime
        .scroll_viewport_commit_counts_for_test(scroll_id)
        .expect("the ScrollArea declared its scroll viewport")
}

/// The ScrollArea root's controller.
fn controller(runtime: &Runtime, scroll_id: WidgetId) -> ScrollController {
    (runtime.arena().get(scroll_id).expect("scroll root present") as &dyn ::std::any::Any)
        .downcast_ref::<ScrollArea<openapp_widgets::Column>>()
        .expect("root is the ScrollArea under test")
        .controller()
        .clone()
}

#[test]
fn commit_hook_fires_exactly_once_per_pass() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const N: usize = 8;
            let (mut runtime, scroll_id, viewport) =
                build_scroll_runtime_with_shadow_in_layout(0xA415_1005, N);

            // The fixture's content root must actually be solved (vacuity
            // guard) — a pass that records no content root commits no extent,
            // so the write count would be a vacuous 0.
            runtime.layout(viewport);
            assert!(
                !runtime.shadow_scroll_content_extents_for_test().is_empty(),
                "vacuity guard: the in-layout shadow pass must record the \
                 scroll-content root (else the write count is vacuous)"
            );
            let (commits, writes) = commit_counts(&runtime, scroll_id);
            assert!(
                commits >= 1 && writes == 1,
                "pass 1: the declaration must commit the solved extent and \
                 write content_size EXACTLY ONCE (commits {commits}, writes {writes})"
            );

            runtime.layout(viewport);
            let (_, clean_writes) = commit_counts(&runtime, scroll_id);
            assert_eq!(
                clean_writes, 1,
                "a clean persistent content owner publishes no extra extent write"
            );
            let content_id = match runtime
                .arena()
                .get(scroll_id)
                .unwrap()
                .taffy_style_contribution()
            {
                Some(openapp_widget::TaffyStyleContribution::ScrollViewport {
                    content_id: Some(id),
                    ..
                }) => id,
                _ => panic!("fixture must declare its actual content owner"),
            };
            assert!(runtime.arena().mark_layout_dirty_for_test(content_id));
            runtime.layout(viewport);
            let (_, writes) = commit_counts(&runtime, scroll_id);
            assert_eq!(
                writes, 1,
                "passes 2 and 3 solve the SAME extent: the declaration writes \
                 nothing more (a commit per pass that re-wrote would churn every \
                 subscriber — `Signal::set` never equate-skips)"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 5b. EQUALITY-GUARD seam — BOTH legs of the declaration's change guard,
//     through the real runtime (the sub-epsilon leg is the declaration's unit
//     test, `scroll_viewport::tests`).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn equality_guard_suppresses_no_change_write() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, scroll_id, viewport) =
                build_scroll_runtime_with_shadow_in_layout(0xA415_1006, 8);
            runtime.layout(viewport);
            let stored = controller(&runtime, scroll_id).content_size_signal().get();
            let (_, before) = commit_counts(&runtime, scroll_id);
            // Two more identical-extent passes must NOT call content_size.set
            // (the no-notify leg): the declaration commits (compares) but the
            // guard suppresses the write.
            runtime.layout(viewport);
            runtime.layout(viewport);
            let (_, after) = commit_counts(&runtime, scroll_id);
            assert_eq!(
                after,
                before,
                "EQUALITY-GUARD no-notify leg: a pass whose solved extent EQUALS \
                 the stored content_size ({stored:?}) must NOT write it; got {} \
                 extra write(s). An UNGUARDED commit makes this grow every pass.",
                after - before
            );
            assert_eq!(
                controller(&runtime, scroll_id).content_size_signal().get(),
                stored,
                "no-change passes must leave content_size untouched"
            );
        });
    });
}

#[test]
fn equality_guard_notifies_on_genuine_extent_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, scroll_id, viewport) =
                build_scroll_runtime_with_shadow_in_layout(0xA415_1007, 8);
            runtime.layout(viewport);
            let stored = controller(&runtime, scroll_id).content_size_signal().get();
            let (_, before) = commit_counts(&runtime, scroll_id);
            // A narrower viewport wraps the lines: a GENUINELY changed (taller)
            // extent must be written exactly once (the scrollbar-reactivity
            // KEEP — witness premise P2b).
            let narrow = Size {
                width: 150.0,
                height: viewport.height,
            };
            runtime.layout(narrow);
            let grown = controller(&runtime, scroll_id).content_size_signal().get();
            let (_, after) = commit_counts(&runtime, scroll_id);
            assert!(
                grown.height > stored.height + TOLERANCE_PX && after == before + 1,
                "NOTIFY-ON-CHANGE leg: a changed extent ({stored:?} -> {grown:?}) \
                 must be written exactly once; got {} write(s). Dropping the \
                 write freezes the scrollbar on genuine content changes.",
                after - before
            );
            // A SECOND pass at the now-current extent is again no-change.
            runtime.layout(narrow);
            assert_eq!(
                commit_counts(&runtime, scroll_id).1,
                after,
                "after the change, an identical pass must not write again"
            );
        });
    });
}
