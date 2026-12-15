//! **P4.15 perf-text-1: a text-heavy layout shapes each paragraph once per
//! width bucket** (card `w5-64`).
//!
//! # What this pins
//!
//! The P4.15.6 shaping memo (`MeasureMemo`, keyed by content, resolved style,
//! whole-px width bucket and paragraph options). Before it, the bridge
//! star-solve re-shaped each paragraph ~8× per pass (6–16 s over this tree),
//! and every other perf tree is textless, so a dead or mis-keyed memo was
//! invisible. This file pins the memo's WORK directly, with the bound derived
//! from the flex protocol: in one solve a leaf is measured at the column's
//! available width and at its own resolved width, so it is shaped at most at
//! TWO distinct width buckets (one when its text wraps to fill the available
//! width, two when its content is narrower).
//!
//! Over ~850 real `Text` leaves (unique content, soft-wrap and hard-newline
//! mix, interleaved fixed boxes), counted by each leaf's memo misses (a miss
//! is a real shape):
//!
//! - the cold solve shapes N ≤ misses ≤ 2N;
//! - a re-solve at the same width (the viewport's height changed) shapes
//!   NOTHING, while the memo answers every query (hits ≥ N);
//! - a width change shapes again, at most 2N.
//!
//! It replaced a wall-clock p99 band (dev profile, layout-only clock) that
//! pinned the machine: the milliseconds moved with load and profile, the
//! shape count does not.
//!
//! # Non-vacuity
//!
//! The same solve must lay out ≥ 800 Text leaves with present finite bounds,
//! ≥ 100 of them demonstrably multi-line (height ≥ 1.8× the engine's
//! single-line height at the largest font in the band): a font-less host or a
//! pass that skips the text fails loudly instead of counting nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use openapp_geo::{Insets, Size, WidgetId};
use openapp_layout::{AlignItems, JustifyContent};
use openapp_paint::{Color, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widget::Styled;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, text, Column, Text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

// ── Singleton main-thread worker (Runtime is !Send, thread-affine) ───────
use openapp_widgets_testkit::on_main;

// ── The mixed workspace shape ────────────────────────────────────────────

/// A fixed-size leaf interleaved with the text: the mixed shape of a real
/// workspace tree (the connected solve measures it through
/// `measure_context`).
struct FixedBox;

impl Renderable for FixedBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedBox"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    Size {
                        width: 24.0,
                        height: 6.0,
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ── The representative text-heavy tree ───────────────────────────────────

/// Inner containers × leaves-per-container: 50 Columns × 19 leaves
/// (17 Text + 2 FixedBox) + 50 containers + 1 root = 1,001 widgets,
/// 850 Text / 100 FixedBox leaves. Nested (not flat) so the pass exercises
/// per-container solves today and the connected one-tree solve post-swap.
const INNER_COLS: usize = 50;
const LEAVES_PER_COL: usize = 19;
/// Non-vacuity floors derived from the construction above.
const MIN_TEXT_LEAVES: usize = 800; // construction yields exactly 850
const MIN_MULTILINE_LEAVES: usize = 100; // ~212 hard-newline paragraphs

/// Soft-wrap sentences (wrap at the narrow viewport) and hard-newline
/// paragraphs (>= 5 lines at ANY font in the band) — same coverage shape as
/// the `inv_p413_common` generator, deterministic here.
const SENTENCES: &[&str] = &[
    "the quick brown fox jumps over the lazy sleeping dog again and again today",
    "alpha bravo charlie delta echo foxtrot golf hotel india juliet kilo lima mike",
    "wrapping multi word body content that should reflow across several distinct lines",
];
const MULTILINE_PARAGRAPHS: &[&str] = &[
    "first body line\nsecond body line\nthird body line\nfourth body line\nfifth body line",
    "header text\nsub header text\nbody copy line\nfooter line\nextra line\nlast line",
];
const FONT_SIZE_MAX: f32 = 22.0;

/// Narrow viewport: long sentences soft-wrap (real multi-line shaping is
/// inside every solve).
const VIEWPORT: Size = Size {
    width: 420.0,
    height: 4000.0,
};

/// Monotonic tree counter — every built tree gets globally-unique leaf
/// strings (`… #<sample>-<i>`), so no content-keyed cache outside the leaf's
/// own memo can answer for it: the cold solve's shapes are real.
static SAMPLE: AtomicU64 = AtomicU64::new(0);

fn build_tree() -> Box<dyn Widget> {
    let sample = SAMPLE.fetch_add(1, Ordering::Relaxed);
    let mut root: Column = column()
        .align(AlignItems::Start)
        .justify(JustifyContent::Start)
        .gap(2.0)
        .padding(Insets {
            top: 4.0,
            right: 4.0,
            bottom: 4.0,
            left: 4.0,
        });
    for c in 0..INNER_COLS {
        let mut inner: Column = column()
            .align(AlignItems::Start)
            .justify(JustifyContent::Start)
            .gap(1.0)
            .padding(Insets {
                top: 2.0,
                right: 2.0,
                bottom: 2.0,
                left: 2.0,
            });
        for l in 0..LEAVES_PER_COL {
            let i = c * LEAVES_PER_COL + l;
            if l % 9 == 8 {
                // l = 8 and 17 → 2 of 19 per container → 100 fixed leaves.
                inner = inner.child(FixedBox);
            } else {
                // 1-in-4 hard-newline paragraph, else soft-wrap sentence;
                // unique suffix per (sample, leaf).
                let body = if i % 4 == 0 {
                    MULTILINE_PARAGRAPHS[i % MULTILINE_PARAGRAPHS.len()]
                } else {
                    SENTENCES[i % SENTENCES.len()]
                };
                let content = format!("{body} #{sample}-{i:04}");
                let font_size = 12.0 + (i % 11) as f32 * 0.9; // 12.0..=21.0
                inner = inner.child(text(content).font_size(font_size));
            }
        }
        root = root.child_boxed(Box::new(inner));
    }
    Box::new(root)
}

// ── Per-sample drive: time ONLY the production Runtime::layout ───────────

/// One cache-cold sample's outputs (all gathered OUTSIDE the clock except
/// the `layout_ns` region itself).
/// Single-line shaped height at `font_size` (font-metric-driven, content
/// independent) — the L-INV10-family multi-line detector input.
fn single_line_height(font_size: f32) -> f32 {
    let engine = TextLayoutEngine::new();
    let style = TextStyle::plain(font_size, Color::rgb(0, 0, 0));
    engine
        .layout(
            "Mg",
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .height
}

/// Conservative association-free multi-line detector: taller than 1.8× the
/// single-line height of the LARGEST font in the band cannot be one line at
/// ANY font in the band (single-line height is monotonic in font size).
const WRAP_FACTOR: f32 = 1.8;

/// Distinct width buckets a leaf is shaped at in ONE solve: the column's
/// available width and the leaf's own resolved width (see the module docs).
const WIDTH_BUCKETS_PER_SOLVE: u64 = 2;

/// Summed over every `Text` leaf: `(leaves, memo hits, memo misses)` so far,
/// plus how many leaves carry finite bounds and how many are multi-line.
struct Tally {
    leaves: u64,
    hits: u64,
    misses: u64,
    finite: usize,
    multiline: usize,
}

fn tally(runtime: &Runtime, root: WidgetId, multiline_threshold: f32) -> Tally {
    let bounds = runtime.bounds_for_test_support();
    let arena = runtime.arena();
    let mut t = Tally {
        leaves: 0,
        hits: 0,
        misses: 0,
        finite: 0,
        multiline: 0,
    };
    let mut stack: Vec<WidgetId> = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        if let Some(text) = (w as &dyn std::any::Any).downcast_ref::<Text>() {
            t.leaves += 1;
            t.hits += text.measure_memo_hits_for_test();
            t.misses += text.measure_memo_misses_for_test();
            if let Some(r) = bounds.get(id) {
                if [r.origin.x, r.origin.y, r.size.width, r.size.height]
                    .iter()
                    .all(|v| v.is_finite())
                {
                    t.finite += 1;
                    if r.size.height >= multiline_threshold {
                        t.multiline += 1;
                    }
                }
            }
        }
        let mut kids: Vec<WidgetId> = Vec::new();
        w.children(&mut kids);
        stack.extend(kids);
    }
    t
}

// SEAM-WITNESS-REVERT-ARM: key the P4.15.6 memo without the width bucket (or bypass it) → the same-width re-solve shapes again / the cold count breaks → RED, while the text-layout correctness laws (inv_p413_*) stay GREEN.
// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=work-count; mechanism=~850 real Text leaves (unique content, soft-wrap + hard-newline mix) + fixed boxes through the production Runtime::layout: summed MeasureMemo misses (real shapes) — cold N ≤ misses ≤ 2N (the flex protocol measures a leaf at the available width and at its resolved width), a same-width re-solve adds 0 misses and ≥ N hits, a width change adds ≤ 2N; non-vacuity ≥ 800 finite Text bounds, ≥ 100 multi-line (perf-text-1, w5-64)
#[test]
fn a_text_heavy_layout_shapes_each_paragraph_once_per_width_bucket() {
    on_main(|| {
        let threshold = WRAP_FACTOR * single_line_height(FONT_SIZE_MAX);
        assert!(
            threshold.is_finite() && threshold > 0.0,
            "[perf-text-1] single-line height oracle must be positive/finite (font-less host?) \
             — got threshold {threshold}"
        );
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4514_00E6).unwrap()));
            let root_widget = runtime.scope_run(build_tree);
            let (root, _h) = runtime.insert_dyn_scoped(root_widget);
            runtime.set_root(root);

            // Cold solve.
            runtime.layout(VIEWPORT);
            let cold = tally(&runtime, root, threshold);
            let n = cold.leaves;
            assert!(
                cold.finite >= MIN_TEXT_LEAVES && cold.multiline >= MIN_MULTILINE_LEAVES,
                "[perf-text-1] non-vacuity: {} Text leaves with finite bounds (need >= \
                 {MIN_TEXT_LEAVES}), {} multi-line (need >= {MIN_MULTILINE_LEAVES}) — the solve \
                 did not lay out real shaped text",
                cold.finite,
                cold.multiline
            );
            assert!(
                (n..=WIDTH_BUCKETS_PER_SOLVE * n).contains(&cold.misses),
                "[perf-text-1] the cold solve shaped {} times over {n} Text leaves; each leaf is \
                 shaped at most at {WIDTH_BUCKETS_PER_SOLVE} width buckets (the available width \
                 and its own resolved width), and at least once",
                cold.misses
            );

            // Same width, different height: every query is a memo answer.
            runtime.layout(Size {
                width: VIEWPORT.width,
                height: VIEWPORT.height + 100.0,
            });
            let same = tally(&runtime, root, threshold);
            assert_eq!(
                same.misses - cold.misses,
                0,
                "[perf-text-1] a re-solve at the SAME width re-shaped {} paragraphs: the P4.15.6 \
                 memo is dead or mis-keyed",
                same.misses - cold.misses
            );
            assert!(
                same.hits - cold.hits >= n,
                "[perf-text-1] control: the same-width re-solve must query every leaf's memo \
                 (hits +{}, need >= {n}) — otherwise the zero above is vacuous",
                same.hits - cold.hits
            );

            // A width change shapes again, bounded the same way.
            runtime.layout(Size {
                width: VIEWPORT.width - 40.0,
                height: VIEWPORT.height + 100.0,
            });
            let narrower = tally(&runtime, root, threshold);
            let reshapes = narrower.misses - same.misses;
            assert!(
                (1..=WIDTH_BUCKETS_PER_SOLVE * n).contains(&reshapes),
                "[perf-text-1] a width change shaped {reshapes} times over {n} leaves (need 1..= \
                 {})",
                WIDTH_BUCKETS_PER_SOLVE * n
            );
        });
    });
}
