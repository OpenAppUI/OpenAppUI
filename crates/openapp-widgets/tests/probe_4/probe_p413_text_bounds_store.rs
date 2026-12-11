//! Phase 4.13 probe **T5** — intended **RED**.
//!
//! # Seam
//!
//! `self.bounds` (the per-window `WidgetBounds` sidecar) AFTER
//! [`Runtime::layout`] (`crates/openapp-widget/src/runtime.rs` —
//! `pub fn layout(&mut self, viewport: Size)`), read back via the
//! CANONICAL test accessor [`Runtime::bounds_for_test_support`]
//! (`crates/openapp-widget/src/runtime.rs::bounds_for_test_support`).
//!
//! Per Phase-4.13 ground-truth Defect E, the OTHER accessor
//! (`bounds_snapshot_for_test`) enumerates `widget_to_node.keys()`
//! (synthetic ids) and MISSES real flex-child bounds — so this probe
//! reads ONLY through `bounds_for_test_support().get(id)`, the accessor
//! that returns `&self.bounds` keyed by the REAL widget ids the arena
//! walk recorded.
//!
//! # The shaping oracle (NO defect — the source of truth)
//!
//! `openapp_text::TextLayoutEngine::layout(content, &style, INFINITY)
//! .intrinsic_size().height` yields the TRUE single-line height for a
//! Text leaf. The Text widget's layout path (`Text::layout` →
//! `layout_text_style` → `TextLayoutEngine::layout`) shapes with the
//! SAME `TextStyle::plain(font_size, color)` when no typography override
//! is set, so an oracle built here with `TextStyle::plain` matches the
//! widget's own measure to sub-pixel. Height is driven by font_size +
//! font metrics, NOT color, so the oracle's color is irrelevant.
//!
//! # What this probe pins (the band-aid-immune downstream observable)
//!
//! After `Runtime::layout` on a tight ~800px-wide viewport whose height
//! is SHORTER than the multi-`Text` Column's intrinsic stack (forcing
//! the over-tall-Column condition), each Text leaf's STORED bounds
//! height must stay `~= intrinsic` and the sibling Text bounds must NOT
//! vertically overlap.
//!
//! ## Why this is RED on current main (Defect A — flex_shrink crush)
//!
//! `leaf_style_from_constraints` (`openapp-layout/src/layout_ctx.rs`)
//! sets `flex_grow` but leaves Taffy's DEFAULT `flex_shrink = 1.0` on
//! intrinsic leaves. Under the TIGHT root viewport
//! (`BoxConstraints::tight(viewport)`) an over-tall Column makes Taffy
//! proportionally shrink the leaves toward 0; the shrunk height
//! re-feeds and `measure_text`'s `constraints.constrain`
//! (`openapp-layout/src/measure.rs`) LOSSILY clamps the true height DOWN
//! — the leaf's STORED `WidgetBounds` height collapses to 0/1/4px. The
//! assertion below (`bounds.height >= oracle * 0.9`) therefore FAILS at
//! a genuine, measured, downstream observable (a stored `Rect` height),
//! NOT at a compile/setup/precondition error. That RED is the
//! point: the probe witnesses the real defect.
//!
//! A correct fix (intrinsic leaves carry `flex_shrink: 0.0`, and/or the
//! measure stops clamping the true height down) restores
//! `bounds.height ~= intrinsic` per leaf and non-overlapping stacked
//! bounds → the probe goes GREEN. (The fix is a SEPARATE later
//! workflow; this is a TEST-PASS witness only.)
//!
//! Pairing note (suite-level): the flex_shrink RED witness is paired
//! with the history GREEN guard
//! `crates/openapp-widgets/tests/seam_10/seam_row_with_spacer_stays_within_parent_bounds.rs`
//! so a future fix must distinguish intrinsic-leaf-shrink (bad) from
//! Spacer-slack-absorption (good).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::Styled;
use openapp_widget::{test_support::WidgetBounds, Runtime};
use openapp_widgets::{column, text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Same shape as `tests/seam_layout_to_bounds.rs`: the Runtime + arena
// machinery is `!Send`/thread-affine, so every body runs on ONE
// dedicated worker thread.

use openapp_widgets_testkit::on_main;

/// The Text leaves all use this explicit font size so the shaping
/// oracle is deterministic regardless of the runtime's default theme
/// `font_size` (which happens to be 14.0). An explicit size also makes
/// the per-leaf intrinsic comfortably taller than 1px, so a crush to
/// 0/1/4px is unambiguously below `oracle * 0.9`.
const PROBE_FONT_SIZE: f32 = 20.0;

/// The strings painted into the Column's Text leaves. Five non-empty
/// single-line rows; their intrinsic stack (≈ 5 × line-height) is
/// deliberately TALLER than the viewport height below, so Taffy's
/// default `flex_shrink: 1.0` on the intrinsic leaves engages.
const PROBE_LINES: &[&str] = &[
    "alpha body line one",
    "bravo body line two",
    "charlie body line three",
    "delta body line four",
    "echo body line five",
];

/// Build the shaping oracle for a single Text leaf: the TRUE single-
/// line height the Text widget itself would measure. Mirrors
/// `Text::layout_text_style`'s no-typography-override branch
/// (`TextStyle::plain(font_size, color)`) shaped at `INFINITY`.
fn oracle_height(content: &str) -> f32 {
    let engine = TextLayoutEngine::new();
    // Color is irrelevant to height; use opaque black for clarity.
    let style = TextStyle::plain(PROBE_FONT_SIZE, Color::rgb(0, 0, 0));
    let paragraph = engine.layout(
        content,
        &style,
        f32::INFINITY,
        openapp_geo::LayoutDirection::Ltr,
    );
    paragraph.intrinsic_size().height
}

/// PROBE T5 — Text bounds store (intended RED).
///
/// Build a vertical Column of five `text(...).font_size(20.0)` leaves
/// via the public widget API, route it through `Runtime::layout` with a
/// TIGHT 800×60 viewport (width is the spec's ~800px desktop width; the
/// SHORT 60px height forces the over-tall-Column flex_shrink condition),
/// then read the STORED per-leaf bounds via the CANONICAL
/// `bounds_for_test_support().get(id)`.
///
/// Asserts, at the band-aid-immune downstream observable:
///   (1) each leaf's stored bounds height stays `~= intrinsic`
///       (>= oracle * 0.9), and
///   (2) consecutive sibling Text bounds do NOT vertically overlap.
///
/// CURRENT main (Defect A): leaves collapse to 0/1/4px → (1) FAILS.
/// CORRECT: `~= intrinsic` per leaf + non-overlapping stacked bounds.
#[test]
fn probe_p413_text_bounds_store_preserves_intrinsic_and_no_overlap() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer's public API: a Column of multi-Text body ──
            let mut body = column();
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            for line in PROBE_LINES {
                body = runtime.scope_run(|| body.child(text(*line).font_size(PROBE_FONT_SIZE)));
            }

            // ── Consumer's public API: Runtime::layout(tight viewport) ─
            //
            // `Runtime::layout(viewport)` lays the root out with
            // `BoxConstraints::tight(viewport)` (runtime.rs rustdoc on
            // `layout`). The 60px height is SHORTER than the five-leaf
            // intrinsic stack (≈ 5 × ~24px ≈ 120px+), so Taffy's default
            // `flex_shrink: 1.0` on the intrinsic leaves engages — the
            // exact Defect-A trigger.
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 800.0,
                height: 60.0,
            });

            // ── Resolve the child Text ids from the arena walk ─────
            let mut child_ids: Vec<WidgetId> = Vec::new();
            {
                let arena = runtime.arena();
                let root_widget = arena.get(root_id).expect("root Column exists in arena");
                root_widget.children(&mut child_ids);
            }
            assert_eq!(
                child_ids.len(),
                PROBE_LINES.len(),
                "precondition: the Column should register all {} Text children \
                 in the arena (post-SA32 register_children walk). If this trips \
                 the probe is mis-wired — fix the SETUP, not the assertion.",
                PROBE_LINES.len()
            );

            // ── Post-consumer observable: STORED bounds via the
            //    CANONICAL accessor (NOT bounds_snapshot_for_test) ──
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();

            // Collect (rect, oracle) per leaf. Every leaf MUST have a
            // stored bounds entry; a missing entry would be a setup/
            // Defect-E artefact, so we surface it as a precondition
            // failure (NOT a silent skip).
            let mut rects = Vec::with_capacity(child_ids.len());
            for (i, id) in child_ids.iter().enumerate() {
                let r = bounds.get(*id).unwrap_or_else(|| {
                    panic!(
                        "precondition: leaf {i} (Text {:?}, WidgetId={}) has NO \
                         stored bounds entry via bounds_for_test_support() after \
                         Runtime::layout. The leaf was registered in the arena but \
                         the layout walk never recorded its rect — this is a setup/ \
                         Defect-E condition, not the height observable this probe \
                         targets.",
                        PROBE_LINES[i],
                        id.raw().get()
                    )
                });
                let oracle = oracle_height(PROBE_LINES[i]);
                assert!(
                    oracle > 1.0,
                    "oracle sanity: single-line intrinsic height for {:?} at \
                     font_size {PROBE_FONT_SIZE} should be well above 1px; got \
                     {oracle}. (If the Skia shaper is unavailable the oracle would \
                     be 0 — that would be an environment problem, not the defect.)",
                    PROBE_LINES[i]
                );
                rects.push((r, oracle));
            }

            // ── (1) Band-aid-immune RED observable: per-leaf height ──
            //
            // Under Defect A the stored height collapses to 0/1/4px,
            // which is far below `oracle * 0.9`. This assertion FAILS at
            // a measured stored `Rect` height — the genuine downstream
            // observable, immune to return-value/trace/source-grep
            // proxies.
            for (i, (r, oracle)) in rects.iter().enumerate() {
                assert!(
                    r.size.height >= oracle * 0.9,
                    "[P4.13 T5] Text leaf {i} ({:?}) stored bounds height \
                     collapsed under the tight-viewport flex_shrink crush. \
                     Expected ~= intrinsic ({oracle:.3}px, allow >= {:.3}px); got \
                     stored height = {:.3}px. Defect A: intrinsic leaves keep \
                     Taffy's default flex_shrink=1.0 and the over-tall Column under \
                     BoxConstraints::tight makes Taffy shrink them toward 0, then \
                     measure_text's constrain LOSSILY clamps the true height down. \
                     A correct fix (flex_shrink:0.0 on intrinsic leaves / no lossy \
                     down-clamp) restores ~= intrinsic.",
                    PROBE_LINES[i],
                    oracle * 0.9,
                    r.size.height
                );
            }

            // ── (2) Sibling Text bounds must NOT vertically overlap ──
            //
            // In a vertical Column each leaf sits below the previous:
            // next.origin.y >= prev.origin.y + prev.height. Secondary
            // witness; also a genuine stored-bounds observable.
            for i in 1..rects.len() {
                let (prev, _) = rects[i - 1];
                let (curr, _) = rects[i];
                let prev_bottom = prev.origin.y + prev.size.height;
                assert!(
                    curr.origin.y + f32::EPSILON >= prev_bottom,
                    "[P4.13 T5] Text siblings {} and {i} overlap in the stored \
                     bounds: leaf {} bottom = {:.3}px (origin.y {:.3} + height {:.3}) \
                     but leaf {i} origin.y = {:.3}px. Vertical Column siblings must \
                     stack without overlap.",
                    i - 1,
                    i - 1,
                    prev_bottom,
                    prev.origin.y,
                    prev.size.height,
                    curr.origin.y
                );
            }
        });
    })
}
