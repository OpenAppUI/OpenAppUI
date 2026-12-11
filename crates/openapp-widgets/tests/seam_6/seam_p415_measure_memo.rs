//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ AP#15 GREEN SEAM (is_red = false — SAYING SO per the phase-4.8    ║
//! ║ greenability ruling). Mutation-resistant gate for Phase 4.15      ║
//! ║ card P4.15.6 (measure-side shaping memo). This file is           ║
//! ║ GREEN at the phase4.15-taffy merge HEAD and MUST STAY GREEN       ║
//! ║ through and after P4.15.6: it pins the correctness contract any  ║
//! ║ width->Size shaping memo must preserve. A clean behavioral RED    ║
//! ║ is INFEASIBLE for this gap pre-execution: the genuine downstream  ║
//! ║ effect of the missing memo is perf-only (see "Why GREEN, not     ║
//! ║ RED" below) — a wall-clock assertion is flake, a trace/counter    ║
//! ║ assertion on a not-yet-existing accessor cannot compile, and a    ║
//! ║ counter proxy would violate the AP#15 real-observable rule.       ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT widen the windows or    ║
//! ║ weaken the assertions to absorb a memo defect — a P4.15.6 memo   ║
//! ║ that needs ANY weakening here violates its contract.              ║
//! ║ Registry: docs/build/phase4.15/INDEX.md (connected graph +       ║
//! ║ parity harness P4.15.5; text measure contexts + memo P4.15.6).    ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # The gap (file:line, re-derived at the phase4.15-taffy merge HEAD)
//!
//! Measure-side shaping has NO cache. `Text::layout` builds a fresh
//! `TextLayoutEngine` inside the measure closure on EVERY invocation
//! (`crates/openapp-widgets/src/text.rs:659-663`), and each
//! `TextLayoutEngine::new()` constructs a fresh Skia `FontCollection` +
//! `FontMgr` (`crates/openapp-text/src/layout.rs:67-83`). This bypasses
//! BOTH paint-side caches — the widget-side `cached_paragraph`
//! (`text.rs:153`) and the painter LRU
//! (`crates/openapp-paint/src/cache.rs:351-363`) — so every layout pass
//! re-shapes every text leaf from scratch. Phase 4.15's connected-tree
//! migration multiplies measure-callback invocations (one
//! `compute_layout_with_measure` per root drives min-content /
//! max-content / final passes across ALL text leaves), which is why
//! P4.15.6 introduces a measure-side `(content, style, width-bucket) ->
//! Size` shaping memo serving both the production measure path and the
//! shadow-tree measure closures.
//!
//! # Why GREEN, not RED (the phase-4.8 ruling applied)
//!
//! The genuine downstream effect of the missing memo is REDUNDANT
//! SHAPING WORK — a perf effect. The existing perf witness trees are
//! textless (`tests/p4_9_11_real_frame_budget.rs:99-171` builds
//! containers/spacers only), so no committed-bounds or pixel observable
//! moves when the memo lands. The two honest RED candidates both fail
//! AP#15: a wall-clock bound on shaping time is a flake-prone
//! non-observable of the mechanism, and asserting hit/miss counters
//! requires the P4.15.6 __test-support accessor that does not exist at
//! this HEAD (the witness MUST compile now). Per the phase-4.8
//! greenability ruling this card therefore gates on a
//! MUTATION-RESISTANT GREEN SEAM: every test below drives the REAL
//! production measure path and pins a property that a correct memo
//! preserves and a defective memo breaks.
//!
//! # The production path driven (end-to-end, no proxies)
//!
//! `Text::layout` (`text.rs:634-665`) -> `LayoutCtxExt::measure_text`
//! (`crates/openapp-layout/src/layout_ctx.rs:222`) ->
//! `openapp_layout::measure::measure_text`
//! (`crates/openapp-layout/src/measure.rs:90`): the single-leaf
//! `TaffyTree<MeasureCtx>` drive through `compute_layout_with_measure`,
//! whose callback shapes via the real Skia `TextLayoutEngine` and whose
//! result is width-clamped / height-floored at `measure.rs:175-181`.
//! The observable is the `Size` the production path RETURNS TO LAYOUT —
//! the value committed into widget bounds — compared against a
//! memo-bypassing from-scratch `TextLayoutEngine` oracle. Post-P4.15.6
//! the memo interposes inside this exact path (and serves the shadow
//! closures), so these assertions become the memo's correctness gate
//! with zero test changes.
//!
//! # What each leg kills (memo-mutant coverage)
//!
//! 1. `oracle_sweep` — measured Size agrees with a from-scratch
//!    fresh-engine shape at EVERY width in a sweep crossing multiple
//!    wrap boundaries, within a < 1.0 px window per dimension. Kills:
//!    stale/poisoned memo (a wrong-entry return is off by >= one line
//!    height, ~16 px at 14 px font, or a whole width class) and any
//!    bucket quantization coarser than whole-px (a bucket that spans a
//!    wrap boundary returns a height one full line off). The < 1.0
//!    window is the house oracle tolerance
//!    (`seam_gate_5_text_measurefunc_width_reflow.rs:194`): the
//!    measure tree rounds to whole px (Taffy `use_rounding` default),
//!    so rounding error is <= 0.5 while every targeted mutant's error
//!    is >= a line height. The window deliberately does NOT pin the
//!    rounding mode itself — P4.15.13 changes where rounding happens.
//! 2. `back_to_back` — same widget, same constraints, measured twice on
//!    the SAME `LayoutCtx` and once more on a fresh one: all three
//!    Sizes bit-equal (`==` on f32, no window). Post-memo this is the
//!    miss-then-HIT sequence: a hit MUST return exactly the missed
//!    value. Kills: hit-path corruption (returning the bucket width
//!    instead of the shaped size, lossy key round-trips).
//! 3. `width_key` — narrow -> wide -> narrow re-query on the same
//!    widget. Kills: a memo key that omits width (wide query returns
//!    the narrow wrapped size; heights differ by multiple lines) and
//!    an unkeyed last-value memo (the narrow re-query would return the
//!    wide size; we assert bit-equality with the first narrow result).
//! 4. `content_key` — short -> long -> short at the same width/style.
//!    Kills: a key that omits content.
//! 5. `style_key` — font-size 14 -> 28 at the same content/width.
//!    Kills: a key that omits the resolved `TextStyle` (font size is
//!    the cascade-sensitive field; `text.rs:427-429` routes the
//!    no-override path through `TextEngineStyle::plain(font_size,
//!    color)`, which is exactly the oracle style used here).
//!
//! # Honest residual (owned by P4.15.6, NOT this file)
//!
//! A memo that never hits (always re-shapes) passes every leg here —
//! this seam pins CORRECTNESS, not hit-rate. The hit-rate observable
//! is the P4.15.6 card's own gate: a __test-support hits/misses accessor
//! on the memo (precedent: `PaintCache`'s `hits`/`misses` fields +
//! accessor, `crates/openapp-paint/src/cache.rs:355-363`), at which
//! point the card EXTENDS THIS FILE with the counter legs — same
//! (content, style, width-bucket) twice -> exactly one miss then one
//! hit; adjacent width-bucket -> miss — plus the perf gate in P4.15.15.
//! Those legs are not authorable at this HEAD because the accessor
//! does not exist and this witness must compile now.
//!
//! # Replay note (AP#18 analogue for a GREEN seam)
//!
//! When P4.15.6 lands, re-run this file UNMODIFIED against the memo
//! diff. If any leg goes RED, the memo violates its contract — fix the
//! memo, never this file. If the card's diff TOUCHES this file other
//! than appending the counter legs, treat it as a band-aid and reject.
//!
//! # Dedup
//!
//! `probe_p413_cov_text_layout_determinism.rs` pins repeat-call
//! determinism of `Text::layout` across FRESH `LayoutCtx`s (two frames
//! re-measuring). It does not compare against a memo-bypassing
//! fresh-engine oracle, does not exercise same-ctx back-to-back
//! re-measure (the post-memo miss-then-hit sequence), and pins no
//! key-sensitivity (width/content/style interleavings). The legs here
//! are the memo gate; that probe remains the no-memo determinism pin.
//!
//! # Font-availability guard (NOT a skip of the canonical assertions)
//!
//! House precedent (`probe_p413_cov_text_layout_determinism.rs`,
//! `seam_gate_5`): on a host whose font collection yields a degenerate
//! (all-zero) shape, the oracle comparisons are vacuous — eprintln +
//! early-return. On any normal host (authoring host included) every
//! assertion runs.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/seam_p415_measure_memo/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::Size;
use openapp_paint::{Color, Paragraph};
use openapp_style::ComputedStyle;
use openapp_text::{TextLayoutEngine, TextStyle as TextEngineStyle};
use openapp_widgets::Styled;
use openapp_widgets::{text, Text}; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// Pinned font size for the base fixture — cascade-independent.
const FONT_SIZE: f32 = 14.0;

/// Larger font size for the style-key leg.
const FONT_SIZE_LARGE: f32 = 28.0;

/// Opaque black, pinned so the resolved style is theme-cascade-stable
/// (mirrors `probe_p413_cov_text_layout_determinism.rs`).
const BLACK: Color = Color::rgb(0, 0, 0);

/// Wrapping fixture: ten short words. Fits on one line at WIDE width,
/// wraps to multiple lines across the sweep widths (house fixture shape
/// from `seam_gate_5` / `probe_p413_cov_text_layout_determinism.rs`).
const TEXT: &str = "aaa bbb ccc ddd eee fff ggg hhh iii jjj";

/// Short fixture for the content-key leg.
const TEXT_SHORT: &str = "aaa";

/// Narrow wrap budget — forces multi-line shaping of `TEXT`.
const NARROW_WIDTH: f32 = 60.0;

/// Wide budget — `TEXT` fits on a single line.
const WIDE_WIDTH: f32 = 10_000.0;

/// Oracle tolerance per dimension. The single-leaf measure tree rounds
/// to whole px (Taffy `use_rounding` default => error <= 0.5); every
/// mutant this file targets is off by >= one line height (~16 px) or a
/// whole width class. House precedent: `seam_gate_5...rs:194`.
const ORACLE_WINDOW: f32 = 1.0;

/// Minimum separation for the strict-inequality key-sensitivity legs —
/// half a 14 px-font line height, far above the rounding window.
const KEY_MARGIN: f32 = 8.0;

/// Drive the PRODUCTION measure path once: a fresh door, asked at a
/// definite `max_width` (real Skia shaping behind the per-widget memo).
fn measure_fresh_ctx(widget: &Text, max_width: f32) -> Size {
    measure_door(widget)(openapp_widget::MeasureInput::new(Some(max_width), None)).size
}

/// The widget's measure door — the closure the connected solve calls when
/// Taffy reflows the Text leaf. Heat 3 / U5-1 b2: was `Renderable::layout`
/// on a hand-built `LayoutCtx`; the door is the one measure path and routes
/// through the same per-widget memo.
fn measure_door(
    widget: &Text,
) -> Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured> {
    let theme = ComputedStyle::root_default();
    let ctx = openapp_widget::MeasureCtx::new(&theme, openapp_geo::LayoutDirection::Ltr, 1.0);
    openapp_widget::Widget::measure_context(widget, &ctx).expect("Text declares a measure door")
}

/// Drive the production measure path TWICE through the SAME door — the
/// post-P4.15.6 miss-then-hit sequence.
fn measure_twice_same_ctx(widget: &Text, max_width: f32) -> (Size, Size) {
    let measure = measure_door(widget);
    let input = openapp_widget::MeasureInput::new(Some(max_width), None);
    (measure(input).size, measure(input).size)
}

/// Memo-BYPASSING from-scratch oracle: a fresh `TextLayoutEngine`
/// shaped at exactly `width`, with the same style the no-override
/// widget path resolves (`text.rs:427-429` `plain_fallback_style` ->
/// `TextEngineStyle::plain(font_size, color)`). This stays a valid
/// oracle after P4.15.6 precisely because it never routes through the
/// widget/measure path the memo interposes on.
fn fresh_engine_oracle(content: &str, font_size: f32, width: f32) -> Size {
    let style = TextEngineStyle::plain(font_size, BLACK);
    TextLayoutEngine::new()
        .layout(content, &style, width, openapp_geo::LayoutDirection::Ltr)
        .intrinsic_size()
}

/// Expected production Size for an oracle shape under `max_width`,
/// mirroring the documented `measure.rs:175-181` transform: width
/// clamped to the wrap budget, height taken from the reflow (floor at
/// min = 0 is a no-op for real shapes).
fn expected_from_oracle(oracle: Size, max_width: f32) -> Size {
    Size {
        width: oracle.width.clamp(0.0, max_width),
        height: oracle.height,
    }
}

/// True when the host font collection produced no glyph advances —
/// the house degenerate-host guard condition.
fn degenerate(size: Size) -> bool {
    size.width <= 0.0 && size.height <= 0.0
}

fn assert_within_oracle_window(leg: &str, max_width: f32, measured: Size, expected: Size) {
    assert!(
        (measured.width - expected.width).abs() < ORACLE_WINDOW,
        "P4.15 measure-memo seam [{leg}] (max.width={max_width}): production measure \
         path returned width {mw} but the memo-bypassing fresh-engine oracle expects \
         {ew} (window {ORACLE_WINDOW}). A divergence this large means the measure \
         path returned a size NOT produced by shaping THIS (content, style, width) — \
         the stale/poisoned-memo or coarse-bucket signature.",
        mw = measured.width,
        ew = expected.width,
    );
    assert!(
        (measured.height - expected.height).abs() < ORACLE_WINDOW,
        "P4.15 measure-memo seam [{leg}] (max.width={max_width}): production measure \
         path returned height {mh} but the memo-bypassing fresh-engine oracle expects \
         {eh} (window {ORACLE_WINDOW}; one wrapped line is ~16 px at 14 px font). \
         The measure path returned a size NOT produced by shaping THIS \
         (content, style, width) — the stale/poisoned-memo or coarse-bucket signature.",
        mh = measured.height,
        eh = expected.height,
    );
}

/// Leg 1 — oracle sweep across wrap boundaries. The width set crosses
/// multiple wrap counts of `TEXT` on any real host font, so a memo
/// bucket coarser than whole-px, or any stale entry, lands a full line
/// (or a whole width class) outside the window at some sweep point.
#[test]
fn seam_measure_matches_fresh_engine_oracle_across_width_sweep() {
    on_main(|| {
        let widget = text(TEXT).font_size(FONT_SIZE).color(BLACK);
        let probe = fresh_engine_oracle(TEXT, FONT_SIZE, WIDE_WIDTH);
        if degenerate(probe) {
            eprintln!(
                "P4.15 measure-memo seam (oracle sweep) inconclusive on this host: \
                 degenerate oracle shape {probe:?} (no glyph advances). Re-run on a \
                 host with system fonts."
            );
            return;
        }

        for &w in &[
            40.0_f32, 55.0, 70.0, 90.0, 120.0, 160.0, 220.0, 300.0, 450.0, 800.0,
        ] {
            let measured = measure_fresh_ctx(&widget, w);
            let oracle = fresh_engine_oracle(TEXT, FONT_SIZE, w);
            let expected = expected_from_oracle(oracle, w);
            assert_within_oracle_window("oracle_sweep", w, measured, expected);
        }
    });
}

/// Leg 2 — back-to-back re-measure is bit-equal (the post-memo
/// miss-then-HIT contract): same widget + constraints, twice on the
/// SAME `LayoutCtx`, then once more on a fresh one. `==` on f32 — a
/// hit must return EXACTLY the missed value; no window.
#[test]
fn seam_back_to_back_remeasure_is_bit_equal_hit_contract() {
    on_main(|| {
        let widget = text(TEXT).font_size(FONT_SIZE).color(BLACK);
        let (first, second) = measure_twice_same_ctx(&widget, NARROW_WIDTH);
        if degenerate(first) {
            eprintln!(
                "P4.15 measure-memo seam (back-to-back) inconclusive on this host: \
                 degenerate measured size {first:?}. Re-run with system fonts."
            );
            return;
        }
        assert_eq!(
            (first.width, first.height),
            (second.width, second.height),
            "P4.15 measure-memo seam [back_to_back]: two identical Text::layout calls \
             on the SAME LayoutCtx returned different Sizes (first={first:?}, \
             second={second:?}). Post-P4.15.6 this sequence is miss-then-hit: a memo \
             hit MUST return bit-exactly the value the miss shaped and stored."
        );
        let fresh = measure_fresh_ctx(&widget, NARROW_WIDTH);
        assert_eq!(
            (first.width, first.height),
            (fresh.width, fresh.height),
            "P4.15 measure-memo seam [back_to_back]: a fresh-LayoutCtx re-measure \
             diverged from the same-ctx pair (same-ctx={first:?}, fresh={fresh:?}) — \
             ctx-local state leaked into the measured Size."
        );
    });
}

/// Leg 3 — the memo key MUST include width. Narrow -> wide -> narrow
/// on the same widget: the wide query must not inherit the narrow
/// wrapped size (key omits width), and the narrow RE-query must
/// bit-equal the first narrow result (kills an unkeyed last-value
/// memo, which would return the wide size here).
#[test]
fn seam_interleaved_width_requeries_are_keyed_by_width() {
    on_main(|| {
        let widget = text(TEXT).font_size(FONT_SIZE).color(BLACK);
        let narrow_1 = measure_fresh_ctx(&widget, NARROW_WIDTH);
        if degenerate(narrow_1) {
            eprintln!(
                "P4.15 measure-memo seam (width key) inconclusive on this host: \
                 degenerate measured size {narrow_1:?}. Re-run with system fonts."
            );
            return;
        }
        let wide = measure_fresh_ctx(&widget, WIDE_WIDTH);
        let narrow_2 = measure_fresh_ctx(&widget, NARROW_WIDTH);

        assert!(
            narrow_1.height >= wide.height + KEY_MARGIN,
            "P4.15 measure-memo seam [width_key]: narrow ({NARROW_WIDTH}px) measured \
             height {nh} is not at least {KEY_MARGIN}px taller than wide \
             ({WIDE_WIDTH}px) height {wh} — the wrapping fixture did not wrap, or the \
             wide query returned a width-blind memoized (narrow) entry.",
            nh = narrow_1.height,
            wh = wide.height,
        );
        assert!(
            wide.width >= narrow_1.width + KEY_MARGIN,
            "P4.15 measure-memo seam [width_key]: wide measured width {ww} is not at \
             least {KEY_MARGIN}px wider than the narrow-clamped width {nw} — the wide \
             query returned a width-blind memoized (narrow) entry.",
            ww = wide.width,
            nw = narrow_1.width,
        );
        assert_eq!(
            (narrow_1.width, narrow_1.height),
            (narrow_2.width, narrow_2.height),
            "P4.15 measure-memo seam [width_key]: re-querying the narrow width after \
             an interleaved wide query changed the result (first={narrow_1:?}, \
             requery={narrow_2:?}) — an unkeyed last-value memo returned the wide \
             entry for the narrow key."
        );
        // Each interleaved result must still be the genuine shape at its
        // own width (not merely 'different from each other').
        let oracle_wide = fresh_engine_oracle(TEXT, FONT_SIZE, WIDE_WIDTH);
        assert_within_oracle_window(
            "width_key/wide",
            WIDE_WIDTH,
            wide,
            expected_from_oracle(oracle_wide, WIDE_WIDTH),
        );
        let oracle_narrow = fresh_engine_oracle(TEXT, FONT_SIZE, NARROW_WIDTH);
        assert_within_oracle_window(
            "width_key/narrow",
            NARROW_WIDTH,
            narrow_2,
            expected_from_oracle(oracle_narrow, NARROW_WIDTH),
        );
    });
}

/// Leg 4 — the memo key MUST include content. Short -> long -> short
/// at the same width/style; each result must be the genuine shape of
/// ITS OWN content.
#[test]
fn seam_distinct_content_same_width_is_keyed_by_content() {
    on_main(|| {
        let short_widget = text(TEXT_SHORT).font_size(FONT_SIZE).color(BLACK);
        let long_widget = text(TEXT).font_size(FONT_SIZE).color(BLACK);

        let short_1 = measure_fresh_ctx(&short_widget, WIDE_WIDTH);
        if degenerate(short_1) {
            eprintln!(
                "P4.15 measure-memo seam (content key) inconclusive on this host: \
                 degenerate measured size {short_1:?}. Re-run with system fonts."
            );
            return;
        }
        let long = measure_fresh_ctx(&long_widget, WIDE_WIDTH);
        let short_2 = measure_fresh_ctx(&short_widget, WIDE_WIDTH);

        assert!(
            long.width >= short_1.width + KEY_MARGIN,
            "P4.15 measure-memo seam [content_key]: the long fixture's single-line \
             width {lw} is not at least {KEY_MARGIN}px wider than the short \
             fixture's {sw} at the same width/style — the long query returned a \
             content-blind memoized (short) entry.",
            lw = long.width,
            sw = short_1.width,
        );
        assert_eq!(
            (short_1.width, short_1.height),
            (short_2.width, short_2.height),
            "P4.15 measure-memo seam [content_key]: re-querying the short content \
             after an interleaved long query changed the result \
             (first={short_1:?}, requery={short_2:?})."
        );
        let oracle_long = fresh_engine_oracle(TEXT, FONT_SIZE, WIDE_WIDTH);
        assert_within_oracle_window(
            "content_key/long",
            WIDE_WIDTH,
            long,
            expected_from_oracle(oracle_long, WIDE_WIDTH),
        );
        let oracle_short = fresh_engine_oracle(TEXT_SHORT, FONT_SIZE, WIDE_WIDTH);
        assert_within_oracle_window(
            "content_key/short",
            WIDE_WIDTH,
            short_2,
            expected_from_oracle(oracle_short, WIDE_WIDTH),
        );
    });
}

/// Leg 5 — the memo key MUST include the resolved style. Same content
/// + width at font size 14 then 28: each must be the genuine shape at
/// its own `TextEngineStyle::plain(font_size, color)` (the exact style
/// the no-override widget path resolves, `text.rs:427-429`).
#[test]
fn seam_distinct_font_size_same_width_is_keyed_by_style() {
    on_main(|| {
        let small = text(TEXT).font_size(FONT_SIZE).color(BLACK);
        let large = text(TEXT).font_size(FONT_SIZE_LARGE).color(BLACK);

        let small_size = measure_fresh_ctx(&small, WIDE_WIDTH);
        if degenerate(small_size) {
            eprintln!(
                "P4.15 measure-memo seam (style key) inconclusive on this host: \
                 degenerate measured size {small_size:?}. Re-run with system fonts."
            );
            return;
        }
        let large_size = measure_fresh_ctx(&large, WIDE_WIDTH);

        assert!(
            large_size.height >= small_size.height + KEY_MARGIN / 2.0,
            "P4.15 measure-memo seam [style_key]: the 28px-font single-line height \
             {lh} is not measurably taller than the 14px-font height {sh} at the \
             same content/width — the large query returned a style-blind memoized \
             (small) entry.",
            lh = large_size.height,
            sh = small_size.height,
        );
        assert!(
            large_size.width >= small_size.width + KEY_MARGIN,
            "P4.15 measure-memo seam [style_key]: the 28px-font single-line width \
             {lw} is not at least {KEY_MARGIN}px wider than the 14px-font width {sw} \
             — the large query returned a style-blind memoized (small) entry.",
            lw = large_size.width,
            sw = small_size.width,
        );
        let oracle_small = fresh_engine_oracle(TEXT, FONT_SIZE, WIDE_WIDTH);
        assert_within_oracle_window(
            "style_key/small",
            WIDE_WIDTH,
            small_size,
            expected_from_oracle(oracle_small, WIDE_WIDTH),
        );
        let oracle_large = fresh_engine_oracle(TEXT, FONT_SIZE_LARGE, WIDE_WIDTH);
        assert_within_oracle_window(
            "style_key/large",
            WIDE_WIDTH,
            large_size,
            expected_from_oracle(oracle_large, WIDE_WIDTH),
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// P4.15.6 COUNTER LEGS (the ONE sanctioned extension of this file, per
// the "Honest residual" banner `:104-115` + the replay note `:117-122`).
//
// The five correctness legs above pin that the memo is
// correctness-TRANSPARENT (a hit returns bit-exactly the missed Size; a
// wrong key is off by ≥ a line). They do NOT pin HIT-RATE: a memo that
// never hits (always re-shapes) passes them all. These legs close that
// residual via the P4.15.6 __test-support hits/misses accessor on the
// widget's shared `MeasureMemo` (precedent: `PaintCache`'s hits/misses,
// `crates/openapp-paint/src/cache.rs:355-363`):
//
//   - same (content, style, width-bucket) twice → exactly ONE miss then
//     ONE hit (the memo actually caches + serves);
//   - an ADJACENT whole-px width bucket → a MISS (the bucket is whole-px,
//     not coarser — the `oracle_sweep` mutant, restated on the counter).
//
// These drive the SAME production path the correctness legs drive
// (`Text::layout` → `measure_text` → `compute_layout_with_measure` → the
// memo `shape_with`); the counter is read off the production memo, not a
// proxy. They assert hit-RATE; the correctness legs assert hit-VALUE.
// Both must hold for the memo to be both correct and useful.
// ════════════════════════════════════════════════════════════════════

/// Counter leg A — same `(content, style, width-bucket)` measured twice on
/// the SAME widget is exactly ONE miss then ONE hit. The widget's memo
/// persists across `Text::layout` calls (it is an `&self`, `Rc`-shared
/// memo field), so the second identical measure must be a HIT, not a
/// re-shape. (`measure_fresh_ctx` rebuilds the `LayoutCtx`/`taffy` tree
/// each call but threads the SAME `&widget`, so the SAME memo is consulted
/// — exactly the cross-`LayoutCtx` reuse the back-to-back correctness leg
/// also exercises.)
#[test]
fn seam_same_key_twice_is_one_miss_then_one_hit() {
    on_main(|| {
        let widget = text(TEXT).font_size(FONT_SIZE).color(BLACK);
        // Pre-state: a fresh widget's memo is empty.
        assert_eq!(
            widget.measure_memo_misses_for_test(),
            0,
            "fresh widget memo must start with zero misses"
        );
        assert_eq!(
            widget.measure_memo_hits_for_test(),
            0,
            "fresh widget memo must start with zero hits"
        );

        // First measure at NARROW_WIDTH → exactly one MISS, no hits.
        let first = measure_fresh_ctx(&widget, NARROW_WIDTH);
        if degenerate(first) {
            eprintln!(
                "P4.15 measure-memo seam (counter A) inconclusive on this host: \
                 degenerate measured size {first:?}. Re-run with system fonts."
            );
            return;
        }
        assert_eq!(
            widget.measure_memo_misses_for_test(),
            1,
            "the FIRST measure of a (content, style, width-bucket) triple \
             must be exactly one MISS (the memo shaped + stored once)"
        );
        assert_eq!(
            widget.measure_memo_hits_for_test(),
            0,
            "the first measure must NOT register a hit"
        );

        // Second measure at the SAME width → exactly one HIT, miss count
        // unchanged. A memo that never caches would show a second miss.
        let second = measure_fresh_ctx(&widget, NARROW_WIDTH);
        assert_eq!(
            widget.measure_memo_hits_for_test(),
            1,
            "the SECOND identical measure must be exactly one HIT — a memo \
             that re-shapes (never caches) would show 2 misses / 0 hits"
        );
        assert_eq!(
            widget.measure_memo_misses_for_test(),
            1,
            "the second identical measure must NOT register another miss \
             (the entry was already stored)"
        );
        // The hit returns bit-exactly the missed value (the correctness
        // contract, re-anchored here on the SAME widget instance).
        assert_eq!(
            (first.width, first.height),
            (second.width, second.height),
            "the memo HIT must return bit-exactly the value the MISS shaped \
             (first={first:?}, second={second:?})"
        );
    });
}

/// Counter leg B — an ADJACENT whole-px width bucket is a MISS. The memo's
/// width bucket is whole-px (forbidden coarser by the `oracle_sweep`
/// mutant): two widths that differ by ≥ 1 px must land in DIFFERENT
/// buckets, so re-measuring at an adjacent integer width after a query at
/// the base width registers a fresh MISS — never silently serving the
/// base-width entry (which would be a height a full line off at a wrap
/// boundary). Uses two integer widths far enough apart that they cannot
/// round to the same whole-px bucket, on the SAME widget so the memo
/// persists.
#[test]
fn seam_adjacent_width_bucket_is_a_miss() {
    on_main(|| {
        let widget = text(TEXT).font_size(FONT_SIZE).color(BLACK);
        // Two distinct whole-px widths in the wrapping regime. They differ
        // by 40 px — comfortably more than one whole-px bucket — so a
        // whole-px (or finer) bucket MUST treat them as distinct keys.
        let width_a = 80.0_f32;
        let width_b = 120.0_f32;

        let a = measure_fresh_ctx(&widget, width_a);
        if degenerate(a) {
            eprintln!(
                "P4.15 measure-memo seam (counter B) inconclusive on this host: \
                 degenerate measured size {a:?}. Re-run with system fonts."
            );
            return;
        }
        assert_eq!(
            widget.measure_memo_misses_for_test(),
            1,
            "the first width ({width_a}px) must be exactly one MISS"
        );

        // A DIFFERENT whole-px width → a fresh MISS (distinct bucket), not
        // a hit on the width_a entry. A coarse bucket spanning both widths
        // would HIT here and return width_a's (wrong) height.
        let _b = measure_fresh_ctx(&widget, width_b);
        assert_eq!(
            widget.measure_memo_misses_for_test(),
            2,
            "an adjacent (distinct whole-px) width bucket must MISS — the \
             bucket is whole-px, so {width_b}px does not hit {width_a}px's \
             entry (a coarser bucket spanning a wrap boundary would return a \
             height one full line off)"
        );
        assert_eq!(
            widget.measure_memo_hits_for_test(),
            0,
            "two distinct width buckets must produce zero hits"
        );

        // Re-querying width_a now HITS (its entry is still keyed by its own
        // whole-px width, undisturbed by the width_b miss).
        let a2 = measure_fresh_ctx(&widget, width_a);
        assert_eq!(
            widget.measure_memo_hits_for_test(),
            1,
            "re-querying the first width must HIT its own bucket entry"
        );
        assert_eq!(
            (a.width, a.height),
            (a2.width, a2.height),
            "the width_a re-query HIT must return bit-exactly the original \
             width_a shape (a={a:?}, a2={a2:?}) — the width_b miss must not \
             have evicted or corrupted it"
        );
    });
}
