//! **P4.13 probe L3 — Container child padding-inset placement
//! (intended GREEN, regression guard).**
//!
//! **Re-gated at sizing-ssot-21 (S2):** a BARE `container()` (no
//! `.align()`) now FILLS its sole hug-natural child by design (the
//! `align: None` regime — pinned by
//! `behav_s2_container_child_fills_both_axes`), so this probe's fixture
//! opts into the ANCHORED regime via `.align(Alignment::TopLeft)` — the
//! byte-identical successor of the pre-21 default — keeping every
//! assertion below verbatim (padding-inset origin + intrinsic size
//! through the `Some(anchor)` path).
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/container.rs`
//! (`Container::__lay_out_children`, ~:529-626, post-`0a55eda`), driven
//! through `Runtime::layout(viewport)`. The single-child placement rect
//! the runtime consumes is built at ~:620 as
//! `Rect::new(self.padding.left, self.padding.top, child_size.width,
//! child_size.height)` — origin offset by the configured padding, sized
//! to the child's OWN measured intrinsic (the deflated-`max` pre-measure
//! at ~:595-612), NOT the padded-but-still-large parent extent. The
//! resolved per-child bounds are read via the CORRECT accessor
//! `Runtime::bounds_for_test_support()` (runtime.rs ~:6350 — NOT the
//! corrupted `bounds_snapshot_for_test`, DEFECT E).
//!
//! # The shaping oracle (no defect)
//!
//! `openapp_text::TextLayoutEngine::layout(s, &style, INFINITY)
//! .intrinsic_size()` yields the TRUE shaped size of a single-line Text
//! leaf. Production `Text::layout` shapes the same `(text, font_size,
//! color)` triple, so the Container's intrinsic-sized child must resolve
//! to exactly that size — the oracle gives the expected child extent
//! without hard-coding a host-specific number.
//!
//! # What this probe asserts (band-aid-immune downstream observable)
//!
//! A `Container` with UNIFORM padding `P` and ONE intrinsic-sized child
//! (a single-line `Text` leaf), laid out under a GENEROUS viewport (so no
//! flex-shrink crush — DEFECT A cannot fire here). After
//! `Runtime::layout`, read the child's bounds rect from
//! `bounds_for_test_support` and assert BOTH:
//!
//!   1. `child.origin == parent.origin + (P, P)` — the child is offset
//!      inward by the configured padding (placement origin == padding),
//!      AND
//!   2. `child.size == measured intrinsic` (the shaped Text size), and in
//!      particular it does NOT equal the padded parent extent
//!      `viewport - 2P` (the pre-`0a55eda` bug stretched any padded child
//!      to fill the parent, overpainting the Container's own background).
//!
//! Both observables are measured `Rect` geometry pulled from the
//! runtime's real `WidgetBounds` sidecar — NOT a return value, trace, or
//! source grep.
//!
//! # CURRENT (broken) vs CORRECT
//!
//! - CURRENT: GREEN — child is inset by padding AND sized to its intrinsic
//!   (the `0a55eda` AP#15 fix landed). This probe RUNS and PASSES.
//! - CORRECT: stays inset + intrinsic-sized. This is a REGRESSION GUARD:
//!   if a future change reverts to stretching the child to the padded
//!   parent extent (or drops the padding offset), the size / origin
//!   assertion flips RED at the real bounds entry.
//!
//! # P4.15.18-a class-(iii) re-anchor (whole-pixel ceil)
//!
//! The P4.15.13 driver swap made the connected `ShadowTree` solve
//! authoritative. That solve runs with `disable_rounding()` and a
//! whole-pixel "fits" reconciliation in its measure closure
//! (`crates/openapp-widget/src/shadow.rs:1983-1992`): a single-line leaf
//! that fits the proposed width without using the full budget is reported
//! at `size.width.ceil()` (a WHOLE-PIXEL width) so a box of that width
//! holds exactly the reported height (this cures the round-boundary
//! +1-line family + L-INV2 containment). So the Container's
//! intrinsic-sized `Text` child now resolves to `ceil(intrinsic.width)`
//! rather than the RAW fractional shaped width the pre-swap bridge
//! committed. OBSERVABLE 2's width assertion is re-derived against the
//! production whole-pixel value (`intrinsic.width.ceil()`) — VERIFIED on
//! the post-swap tree: the child id resolves to
//! `Rect { origin: (16, 16), size: 120 × 14 }` via the production
//! `WidgetBounds` sidecar, while the raw oracle intrinsic is `119.07 × 14`
//! (`119.07.ceil() == 120`). This is a LEGITIMATE geometry shift (text
//! shaped at its resolved width, then whole-pixel reconciled), NOT a
//! nudge: the literal is recomputed from the cited production mechanism,
//! and the "NOT padded parent extent" leg (120 ≪ 768) stays load-bearing.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=L3; kind=regression-guard; mechanism=Container-with-uniform-
//! padding-and-one-intrinsic-sized-child-must-place-the-child-at-the-
//! padding-inset-origin-sized-to-its-measured-intrinsic-not-the-padded-
//! parent-extent (post-0a55eda AP#15 fix); P4.13 GREEN-on-landing
//! regression guard, read via bounds_for_test_support (DEFECT-E-correct)`

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::Runtime;
use openapp_widgets::{container, text};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Font size shared by the ground-truth engine layout and the Text child
/// under test, so the two shaping paths share an identical `(text,
/// font_size, color)` triple. (Mirrors
/// `probe_p413_text_flex_rect_heights.rs::FONT_SIZE`.)
const FONT_SIZE: f32 = 14.0;

/// Opaque black — pinned explicitly so both shaping paths agree on the
/// color channel.
const BLACK: Color = Color::rgb(0, 0, 0);

/// A short single-line body string. At natural width it fits on ONE line,
/// so the intrinsic size is a single line-height tall and well under the
/// padded parent extent (making the "NOT the padded parent extent"
/// distinction in OBSERVABLE 2 load-bearing).
const CHILD_TEXT: &str = "Inset child — alpha";

/// Uniform padding applied to all four edges (logical px). Non-trivial so
/// the inset origin `(P, P)` is unambiguously distinct from `(0, 0)`.
const PAD: f32 = 16.0;

/// Tolerance for floating-point Rect comparisons (logical px). Sub-pixel
/// rounding from the layout chain + Skia shaping is not user-observable;
/// far smaller than the defect signal (a stretched child would be
/// hundreds of px wider/taller than its intrinsic).
const EPS: f32 = 0.5;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope).
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Read a widget's bounds rect from the CORRECT accessor
/// (`bounds_for_test_support`, runtime.rs ~:6350 — NOT the corrupted
/// `bounds_snapshot_for_test` which enumerates synthetic ids, DEFECT E).
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "P4.13 L3 — Container child `{label}` (id {id_raw}) has NO entry \
                 in the WidgetBounds sidecar after Runtime::layout({viewport:?}). \
                 The Container single-child placement path did not reach this \
                 widget — see container.rs::Container::__lay_out_children.",
                id_raw = id.raw().get(),
            )
        })
}

// SEAM-TEST-TAXONOMY: cell=L3; kind=regression-guard; mechanism=Container-with-uniform-padding-and-one-intrinsic-sized-child-must-place-the-child-at-the-padding-inset-origin-sized-to-its-measured-intrinsic-not-the-padded-parent-extent (post-0a55eda AP#15 fix)
#[test]
fn container_padded_child_is_inset_and_intrinsic_sized() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Shaping oracle: the child's TRUE single-line intrinsic
            //    size. Production `Text::layout` shapes the same triple,
            //    so absent any stretch the runtime-resolved child rect
            //    size MUST equal this.
            let engine = TextLayoutEngine::new();
            let style = TextStyle::plain(FONT_SIZE, BLACK);
            let intrinsic = engine
                .layout(
                    CHILD_TEXT,
                    &style,
                    f32::INFINITY,
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();

            // Font-availability guard: if the host font collection yields
            // zero-size glyphs there is no intrinsic extent to preserve
            // and the seam cannot be witnessed. HOST-CAPABILITY skip, NOT
            // a success-faking weakening — on a normal host (system fonts
            // present) the intrinsic is ~one-line tall and the canonical
            // assertions below run.
            if intrinsic.height <= 1.0 || intrinsic.width <= 1.0 {
                eprintln!(
                    "P4.13 L3 INCONCLUSIVE on this host: Text intrinsic size ≈ 0 \
                     ({intrinsic:?}). Host font collection likely yields zero-size \
                     glyph metrics; the padding-inset placement seam cannot be \
                     witnessed here. Re-run on a host with system fonts."
                );
                return;
            }

            // ── GENEROUS viewport — both axes are far larger than the
            //    intrinsic child + 2*PAD, so (a) no flex-shrink crush
            //    (DEFECT A cannot fire) and (b) the padded parent extent
            //    `viewport - 2*PAD` is unambiguously LARGER than the
            //    intrinsic, making the "NOT padded parent extent"
            //    distinction in OBSERVABLE 2 load-bearing.
            let viewport = Size {
                width: 800.0,
                height: 600.0,
            };
            let padded_parent_extent = Size {
                width: viewport.width - 2.0 * PAD,
                height: viewport.height - 2.0 * PAD,
            };
            // Setup invariant: the padded parent extent must clearly
            // exceed the intrinsic on BOTH axes, else OBSERVABLE 2 could
            // not distinguish intrinsic-sized from stretched.
            assert!(
                padded_parent_extent.width > intrinsic.width + 50.0
                    && padded_parent_extent.height > intrinsic.height + 50.0,
                "P4.13 L3 setup invariant — padded parent extent \
                 ({padded_parent_extent:?}) must clearly exceed the child intrinsic \
                 ({intrinsic:?}) on both axes so the stretch/intrinsic distinction \
                 is observable. Enlarge the viewport or shorten the child text."
            );

            let pad = Insets {
                top: PAD,
                right: PAD,
                bottom: PAD,
                left: PAD,
            };
            let mut runtime = make_runtime(0x0413_0003);
            let root = runtime.scope_run(|| {
                // sizing-ssot-21: explicit TopLeft anchor = the pre-21 default
                // (a BARE container now fills its sole hug-natural child; this
                // probe pins the padding-inset origin + intrinsic size of the
                // ANCHORED regime, so it opts in — assertions verbatim).
                container()
                    .align(openapp_geo::Alignment::TopLeft)
                    .padding(pad)
                    .body(text(CHILD_TEXT).font_size(FONT_SIZE).color(BLACK))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // ── Locate the single child id via the canonical children
            //    walk (the Container exposes its registered child id).
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root Container must be in the arena after layout")
                .children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                1,
                "P4.13 L3 — Container must enumerate exactly ONE registered child \
                 after Runtime::layout; found {found}.",
                found = child_ids.len(),
            );
            let child_id = child_ids[0];

            let child_rect = bounds_of(&runtime, child_id, CHILD_TEXT, viewport);

            // ── OBSERVABLE 1 — the child is offset inward by the
            //    configured padding: origin == parent.origin + (P, P).
            //    The root Container's own origin is (0, 0) under the
            //    runtime layout walk, so the child's absolute origin is
            //    exactly (PAD, PAD).
            assert!(
                (child_rect.origin.x - PAD).abs() <= EPS
                    && (child_rect.origin.y - PAD).abs() <= EPS,
                "P4.13 L3 — padding-inset origin GREEN guard FAILED.\n\
                 \n\
                 Container child {label:?} resolved to an origin that is NOT inset \
                 by the configured uniform padding:\n\
                 \n\
                   resolved child origin : ({gx}, {gy})\n\
                   expected (PAD, PAD)   : ({PAD}, {PAD})\n\
                   resolved child rect   : {child_rect:?}\n\
                   padding               : {pad:?}\n\
                   viewport              : {viewport:?}\n\
                 \n\
                 Container::__lay_out_children (container.rs ~:620) must place the \
                 single child at `Rect::new(self.padding.left, self.padding.top, ..)`. \
                 A regression here means the padding offset was dropped.",
                label = CHILD_TEXT,
                gx = child_rect.origin.x,
                gy = child_rect.origin.y,
            );

            // ── OBSERVABLE 2 — the child is sized to its MEASURED
            //    intrinsic (whole-pixel reconciled), NOT the padded parent
            //    extent. The pre-0a55eda bug stretched the child to fill
            //    `viewport - 2*PAD`, overpainting the Container background;
            //    the fix threads the measured `child_size` into the
            //    placement rect.
            //
            // **P4.15.18-a class-(iii) re-derivation (whole-pixel ceil).**
            // The pre-Taffy bridge committed the leaf at its RAW fractional
            // shaped width (`intrinsic.width`, e.g. 119.07). Post the
            // P4.15.13 driver swap, the connected `ShadowTree` solve runs
            // with `disable_rounding()` and a "whole-pixel fits"
            // reconciliation in the measure closure
            // (`crates/openapp-widget/src/shadow.rs:1983-1992`): when a
            // single-line leaf FITS the proposed width without using the
            // full budget, the closure reports `size.width.ceil()` (a
            // WHOLE-PIXEL width) plus the height re-measured at that
            // whole-pixel width, so the (width, height) pair is
            // self-consistent and a box of the reported width holds exactly
            // the reported height (curing the round-boundary +1-line family,
            // `redx_p413_round-boundary-extra-line` / L-INV2). For this
            // single-line `Text` leaf the resolved width is therefore
            // `intrinsic.width.ceil()` — VERIFIED on the post-swap tree via
            // the production `WidgetBounds` sidecar: the child id resolves to
            // `Rect { origin: (16, 16), size: 120 × 14 }` while the raw
            // oracle intrinsic is `119.07 × 14` (the 0.93 px gap IS the ceil:
            // `119.07.ceil() == 120`). The width is re-derived against the
            // production whole-pixel value (NOT nudged); the height is
            // unchanged (one line at the ceiled width is still one line). The
            // "NOT padded parent extent" distinction stays load-bearing: 120
            // ≪ 768 (`viewport - 2*PAD`), so a stretched child would still be
            // hundreds of px wider and fail this assertion.
            let expected_w = intrinsic.width.ceil();
            assert!(
                (child_rect.size.width - expected_w).abs() <= EPS
                    && (child_rect.size.height - intrinsic.height).abs() <= EPS,
                "P4.13 L3 — intrinsic-sized child GREEN guard FAILED.\n\
                 \n\
                 Container child {label:?} resolved to a size that does NOT equal its \
                 measured intrinsic, whole-pixel reconciled (oracle: \
                 TextLayoutEngine::layout(.., INFINITY).intrinsic_size(), width ceiled \
                 per the P4.15.13 shadow.rs:1983-1992 whole-pixel fits rule):\n\
                 \n\
                   resolved child size   : {gw} × {gh}\n\
                   expected (ceil(w)×h)  : {ew} × {ih}\n\
                   raw oracle intrinsic  : {iw} × {ih}\n\
                   padded parent extent  : {pw} × {ph}  (viewport - 2*PAD)\n\
                   resolved child rect   : {child_rect:?}\n\
                   viewport              : {viewport:?}\n\
                 \n\
                 Container::__lay_out_children (container.rs ~:620) must thread the \
                 MEASURED child_size into the placement rect, NOT the padded parent \
                 extent. The pre-0a55eda bug (AP#15) stretched any padded child to \
                 fill the parent, overpainting the Container's own background at \
                 every pixel. If the resolved size matches the padded parent extent \
                 above, that regression has returned. (P4.15.18-a: width is the \
                 post-swap whole-pixel ceil of the raw intrinsic, read from the \
                 production WidgetBounds sidecar.)",
                label = CHILD_TEXT,
                gw = child_rect.size.width,
                gh = child_rect.size.height,
                ew = expected_w,
                iw = intrinsic.width,
                ih = intrinsic.height,
                pw = padded_parent_extent.width,
                ph = padded_parent_extent.height,
            );
        });
    });
}
