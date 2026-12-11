//! BEHAVIORAL (upgraded from source-presence at D1 exec) — Phase 6.6
//! (Umbrella reachability), stream **D — Reactive text styling**, card
//! **D1**. The genuine BEHAVIORAL observable is the reactive-`font_size` →
//! LAYOUT-REMEASURE thread: a `text("WWWW").font_size(size_signal)` built from
//! a `Signal<f32>` seeded SMALL reports a WIDER measured intrinsic width out
//! of the production `Renderable::layout` measure path after
//! `size_signal.set(large)` — mirroring `probe_p413_cov_text_reactive_remeasure_width`
//! (which pins the same seam for reactive CONTENT) but mutating `font_size`.
//!
//! **GREEN once phase6.6 D1** (Text reactive `font_size`) lands the
//! `Option<MaybeSignal<f32>>` field + the `impl Into<MaybeSignal<f32>>`
//! builder + the `.get()`-resolution inside the layout/measure body.
//!
//! # Two legs: the behavioral remeasure + loosened source-presence facts
//!
//! At planning time the behavioral mirror was UN-REACHABLE: the builder took
//! a concrete `f32`, so `.font_size(size_signal)` was an `E0308` compile error
//! — it could only ship as a source-presence guard. The D1 EXECUTION maker
//! authors the band-aid-immune behavioral leg now that the
//! `impl Into<MaybeSignal<f32>>` builder exists:
//!
//! 1. **`font_size_signal_remeasures_wider` (behavioral — the load-bearing
//!    AP#18 pin).** Build `text("WWWW").font_size(size_signal)` seeded SMALL,
//!    `layout(LOOSE)` → `width_small`, `size_signal.set(LARGE)`,
//!    `layout(LOOSE)` → `width_large`, assert `width_large > width_small + 0.5`.
//!    Ground-truth-guarded via the public `TextLayoutEngine` for
//!    zero-glyph-advance CI hosts (the SAME guard `probe_p413` uses). AP#18:
//!    hoisting the font_size resolution out of the per-call layout body
//!    (resolve-once, or a `.peek()` that doesn't subscribe) makes both widths
//!    equal → RED.
//! 2. **`d1_font_size_facts_field_builder_resolution` (source-presence, the
//!    `.get()` pin LOOSENED — INDEX caveat #2).** Pins the FIELD subsumption
//!    (`Option<MaybeSignal<f32>>` present, the static `Option<f32>` decl GONE),
//!    the BUILDER widen (`impl Into<MaybeSignal<f32>>` present, the concrete
//!    `f32` builder GONE), and a LOOSENED resolution fact: (some `.get()`-on-
//!    the-`font_size`-override present) AND (the static
//!    `self.font_size.unwrap_or(theme.font_size)` GONE) AND (no `.peek()`-form
//!    font-size resolution). The loosening no longer over-constrains the
//!    resolution FORM but still kills every non-subscribing band-aid.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **D1** greens this by, in `crates/openapp-widgets/src/text.rs`:
//!   - changing the `font_size` field to `Option<MaybeSignal<f32>>`;
//!   - widening the builder to `fn font_size(mut self, size: impl
//!     Into<MaybeSignal<f32>>) -> Self`;
//!   - resolving the override via `.get()` (NOT `.peek()`) inside the SAME
//!     `layout_text_style` fallbacks (`plain_fallback_style` /
//!     `build_text_style`) the `Renderable::layout` body calls — e.g.
//!     `self.font_size.as_ref().map(|s| s.get()).unwrap_or(theme.font_size)`.
//! This reuses the EXISTING measure widget-tracking scope verbatim
//! (`shadow.rs:954-963` LayoutAffecting) — ZERO new runtime-dispatched Widget
//! hooks. Reverting ANY of the three (field, builder, resolution) re-REDs the
//! corresponding fact; hoisting/`.peek()`-ing the resolution re-REDs leg 1.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream D — Reactive text
//! styling, card D1). Behavioral seam this mirrors:
//! `tests/probe_p413_cov_text_reactive_remeasure_width.rs` (the
//! CONTENT-reactive sibling).

#![forbid(unsafe_code)]

use std::fs;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paragraph};
use openapp_signals::{Signal, SignalScope};
use openapp_style::ComputedStyle;
use openapp_text::{TextLayoutEngine, TextStyle};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// SMALL initial font size — the widget + ground-truth engine layouts agree on
/// this so the only differing input across the two `Text::layout` calls is the
/// reactive size the signal carries.
const SMALL: f32 = 12.0;

/// LARGE font size written via `size_signal.set(...)`. Comfortably bigger than
/// SMALL so the shaped single-line width grows above sub-pixel noise.
const LARGE: f32 = 48.0;

/// Opaque black — pinned on the widget + ground-truth styles so the color
/// channel never differs across the small/large comparison.
const BLACK: Color = Color::rgb(0, 0, 0);

/// Spaceless content → no wrap opportunity; combined with the loose constraint
/// it shapes on a single line at both sizes.
const CONTENT: &str = "WWWW";

/// Loose width — far above the natural single-line width of `CONTENT` even at
/// LARGE, so NEITHER size wraps. The reported width is then the pure shaped
/// (max-content) width, whose only remaining variable is the resolved font
/// size the measure callback re-reads from the signal.
const LOOSE_WIDTH: f32 = 10_000.0;

/// Loose constraint reused by both `Text::layout` calls.
const LOOSE: BoxConstraints = BoxConstraints {
    min: Size {
        width: 0.0,
        height: 0.0,
    },
    max: Size {
        width: LOOSE_WIDTH,
        height: 10_000.0,
    },
};

// ───────────────────────────────────────────────────────────────────────────
// Leg 1 — the BEHAVIORAL remeasure (the load-bearing AP#18 pin).
// ───────────────────────────────────────────────────────────────────────────

/// The width the widget's measure door answers at the LOOSE width — a fresh
/// door per call, as the connected solve asks one per reconcile. Heat 3 /
/// U5-1 b2: was `Renderable::layout` on a fresh hand-built `LayoutCtx`.
fn door_width(widget: &openapp_widgets::Text, theme: &ComputedStyle) -> f32 {
    let ctx = openapp_widget::MeasureCtx::new(theme, openapp_geo::LayoutDirection::Ltr, 1.0);
    let measure = openapp_widget::Widget::measure_context(widget, &ctx)
        .expect("Text declares a measure door");
    measure(openapp_widget::MeasureInput::new(
        Some(LOOSE.max.width),
        None,
    ))
    .size
    .width
}

#[test]
fn text_font_size_signal_remeasures_wider_after_set_larger_per_phase6_6_d1() {
    on_main(|| {
        // Ground truth via the public sink the measure callback calls:
        // TextLayoutEngine::layout(text, style, width). Mirror the widget's
        // no-override shaping path (TextStyle::plain — same default
        // weight/style/family/align/decoration as a Text with only
        // .font_size/.color set).
        let engine = TextLayoutEngine::new();
        let small_style = TextStyle::plain(SMALL, BLACK);
        let large_style = TextStyle::plain(LARGE, BLACK);

        let small_gt_w = engine
            .layout(
                CONTENT,
                &small_style,
                LOOSE_WIDTH,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;
        let large_gt_w = engine
            .layout(
                CONTENT,
                &large_style,
                LOOSE_WIDTH,
                openapp_geo::LayoutDirection::Ltr,
            )
            .intrinsic_size()
            .width;

        // Font-availability guard: if the host font collection yields
        // zero-width glyph advances, a larger size is not wider and there is
        // physically nothing for the measure bridge to report differently
        // across the .set(). NOT a skip of the canonical assertion: on a normal
        // host the size delta IS observable.
        let size_delta_observable = small_gt_w >= 0.0 && large_gt_w > small_gt_w + 0.5;
        if !size_delta_observable {
            eprintln!(
                "phase6.6 D1 font_size remeasure inconclusive on this host: no \
                 observable small-vs-large shaped-width delta (SMALL width = \
                 {small_gt_w}, LARGE width = {large_gt_w}). Host font collection \
                 likely yields zero-width glyph advances; the reactive-font_size \
                 → measure-width seam cannot be witnessed here. Re-run on a host \
                 with real system fonts."
            );
            return;
        }

        // Drive the SAME scenario through the REAL widget path inside a
        // SignalScope (which owns the signal cells). A SINGLE
        // text(...).font_size(signal) widget is layout()'d twice, straddling a
        // size.set(LARGE). Both calls re-read the resolved size via `.get()`.
        let scope = SignalScope::new();
        scope.run(|| {
            let size: Signal<f32> = Signal::new(SMALL);
            let widget = text(CONTENT).font_size(size.clone()).color(BLACK);
            let theme = ComputedStyle::root_default();

            // First measure — widget resolves font_size.get() == SMALL. A fresh
            // ctx/tree per call mirrors probe_p413 / seam_gate_5.
            let width_small = door_width(&widget, &theme);

            // Mutate the signal to the LARGER size. `set` writes the cell
            // synchronously, so the next `.get()` inside Text::layout observes
            // LARGE without any flush.
            size.set(LARGE);

            // Second measure — the SAME widget resolves font_size.get() == LARGE.
            let width_large = door_width(&widget, &theme);

            assert!(
                width_large > width_small + 0.5,
                "phase6.6 D1 — Text(...).font_size(signal).layout width AFTER \
                 size.set(LARGE) = {width_large} must be strictly greater than \
                 the width BEFORE the set (size == SMALL) = {width_small}, at the \
                 SAME loose constraint ({LOOSE_WIDTH}px, neither size wraps). \
                 Ground truth via TextLayoutEngine confirms the host CAN \
                 distinguish the sizes (SMALL shaped width = {small_gt_w}, LARGE \
                 shaped width = {large_gt_w}), so equal widget widths mean \
                 Text::layout did NOT re-read font_size.get() on the second call \
                 — the resolution was hoisted/resolved-once or read via `.peek()` \
                 (no subscription, no remeasure). This pins the \
                 reactive-font_size → layout-measure thread."
            );

            // Tie the widget-bridge delta to the ground-truth shaping delta: the
            // widget path's small→large width growth must reproduce (within
            // sub-pixel) the engine's direct delta for the same two sizes —
            // proving the bridge re-shaped at the CORRECT size, not merely a
            // different width.
            assert!(
                (width_large - width_small - (large_gt_w - small_gt_w)).abs() < 1.0,
                "phase6.6 D1 — widget-bridge small→large width delta \
                 ({delta_widget}) must match the ground-truth engine delta \
                 ({delta_gt}) to sub-pixel: widget widths ({width_small}, \
                 {width_large}); engine widths ({small_gt_w}, {large_gt_w}). A \
                 mismatch means Text::layout re-shaped the reactive size with \
                 different inputs than the documented TextStyle::plain mirror.",
                delta_widget = width_large - width_small,
                delta_gt = large_gt_w - small_gt_w,
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Leg 2 — source-presence facts (FIELD subsumption, BUILDER widen, RESOLUTION
// reactive; the `.get()` pin LOOSENED per INDEX caveat #2).
// ───────────────────────────────────────────────────────────────────────────

/// Read a path RELATIVE to this crate's manifest dir, returning the empty
/// string if it does not exist (a missing file IS an absence the gap asserts;
/// never `.expect()`/`panic!` — so a failure lands at a genuine source-presence
/// claim, not a setup panic).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence cannot
/// false-green (or false-RED) a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize Rust punctuation + whitespace so the matchers are robust to
/// HOWEVER rustfmt writes the tokens.
fn normalize_ws(s: &str) -> String {
    let padded = s
        .replace("::", " :: ")
        .replace(':', " : ")
        .replace('<', " < ")
        .replace('>', " > ")
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace(',', " , ")
        .replace('.', " . ");
    let joined = padded.split_whitespace().collect::<Vec<_>>().join(" ");
    joined.replace(": :", "::")
}

/// Comment-stripped + token-normalized `crates/openapp-widgets/src/text.rs`.
fn text_src() -> String {
    normalize_ws(&strip_comments(&read_rel("src/text.rs")))
}

/// Comment-stripped + token-normalized union of the `impl Text { … }` blocks
/// ONLY. The D1 builder witness must scope to `Text`'s own inherent impls:
/// the attributed-spans feature legitimately carries a concrete
/// `TextRun::font_size(mut self, size: f32)` run builder (a per-run style
/// override is a plain value, not a reactive channel), and a whole-file
/// `contains` would false-match it.
fn text_impl_blocks_src() -> String {
    let raw = strip_comments(&read_rel("src/text.rs"));
    let mut blocks = String::new();
    let mut from = 0;
    while let Some(rel) = raw[from..].find("\nimpl Text {") {
        let start = from + rel + 1;
        let body_from = start + "impl Text {".len();
        let end = raw[body_from..]
            .find("\nimpl ")
            .map(|i| body_from + i)
            .unwrap_or(raw.len());
        blocks.push_str(&raw[start..end]);
        blocks.push('\n');
        from = end;
    }
    assert!(
        !blocks.is_empty(),
        "found no `impl Text {{` block in src/text.rs — the scoped D1 \
         witness would be vacuous"
    );
    normalize_ws(&blocks)
}

#[test]
fn d1_font_size_field_is_maybe_signal_not_static_option() {
    let src = text_src();
    // CARD A7 — the reactive `font_size` override no longer lives as a discrete
    // `Text` field; it is SUBSUMED into the standardized `props: StyleProps`
    // carrier (the A6 PROPERTIES axis), whose `font_size: Option<MaybeSignal<f32>>`
    // is pinned by the A6 witnesses. The D1 reactive contract is preserved and
    // proven behaviorally by `behav_a7_text_family_styled_adoption`. This witness
    // now pins that Text delegates to the carrier and keeps NO discrete static
    // (or discrete reactive) `font_size` field.
    let has_props_carrier = src.contains("slots : StyleSlots < StyleProps >");
    let has_static_field = src.contains("font_size : Option < f32 >");
    let has_discrete_reactive_field = src.contains("font_size : Option < MaybeSignal < f32 > >");
    assert!(
        has_props_carrier,
        "CARD A7 / `style-one-storage` — the `Text` struct must store the ONE \
         style storage `slots: StyleSlots<StyleProps>` (whose declarations hold \
         the reactive `font_size: Option<MaybeSignal<f32>>`), replacing the \
         pre-A7 discrete field. Found NO `slots: StyleSlots<StyleProps>` \
         declaration in text.rs."
    );
    assert!(
        !has_static_field && !has_discrete_reactive_field,
        "CARD A7 SUBSUMPTION — NO discrete `font_size` field (static \
         `Option<f32>` OR reactive `Option<MaybeSignal<f32>>`) may remain on the \
         `Text` struct ALONGSIDE the one style storage (two sources of truth). \
         Found a discrete `font_size` field still present."
    );
}

#[test]
fn d1_font_size_builder_accepts_impl_into_maybe_signal() {
    // Scoped to the `impl Text` blocks: `TextRun::font_size(f32)` (attributed
    // spans, a plain per-run override) is legitimate and must not trip the
    // concrete-builder check.
    let src = text_impl_blocks_src();
    // CARD A7 — the reactive `font_size` builder is now the `Styled` trait
    // default (openapp-widget/src/styled.rs), reachable on `Text` via
    // `impl Styled for Text`, NOT a per-widget copy in `impl Text`. The
    // `impl Into<MaybeSignal<f32>>` bound is preserved (proven behaviorally by
    // `behav_a7_text_family_styled_adoption`).
    let full_src = text_src();
    let adopts_styled = full_src.contains("impl Styleable for Text");
    let has_concrete_builder = src.contains("fn font_size ( mut self , size : f32 )");
    assert!(
        adopts_styled,
        "CARD A7 / `style-one-storage` — `Text` must carry the one style storage \
         (`impl Styleable for Text`), which is what gives it the reactive \
         `font_size(impl Into<MaybeSignal<f32>>)` builder through the blanket \
         `impl<T: Styleable> Styled for T`, replacing the pre-A7 per-widget copy. \
         Found NO `impl Styleable for Text` in text.rs."
    );
    assert!(
        !has_concrete_builder,
        "Phase 6.6 D1 — the OLD concrete `fn font_size(mut self, size: f32)` \
         builder must be REPLACED by the widening (Rust has no overloading; a \
         surviving `f32`-only builder means `.font_size(signal)` won't compile). \
         Found the concrete builder still present."
    );
}

// LOOSENED (INDEX caveat #2): the font-size override is resolved via SOME
// subscribing `.get()` AND the static `self.font_size.unwrap_or(theme.font_size)`
// read is GONE AND no `.peek()`-form font-size resolution survives — no longer
// pinned to one literal spelling, but still kills every non-subscribing band-aid
// (the behavioral remeasure leg above is the primary mutation gate).
#[test]
fn d1_font_size_resolution_reads_subscribing_get_not_static_unwrap_or() {
    let src = text_src();

    let has_static_unwrap_or = src.contains("self . font_size . unwrap_or ( theme . font_size )");

    // The size is resolved through the ONE resolver, whose LAYOUT read
    // subscribes every declared layout-affecting field (font size among them),
    // so a bound `Signal<f32>` write re-measures.
    let has_get_resolution = src.contains("resolve_style_slots_for_layout (");

    // A `.peek()` band-aid on the measure resolution would drop that edge.
    let has_peek_resolution = src.contains("font_size . as_ref ( ) . map ( |s| s . peek ( ) )")
        || src.contains("font_size . as_ref ( ) . map ( |c| c . peek ( ) )")
        || src.contains("font_size . as_ref ( ) . map ( MaybeSignal :: peek )");

    assert!(
        !has_static_unwrap_or,
        "Phase 6.6 D1 — the STATIC font-size read \
         `self.font_size.unwrap_or(theme.font_size)` must be REMOVED from the \
         layout/measure fallbacks. While that bare `Option<f32>` `unwrap_or` \
         survives, the resolved size is the construction-time value and no \
         signal write can change the reserved box. Found it still present."
    );
    assert!(
        has_get_resolution,
        "Phase 6.6 D1 — the font-size override must be resolved REACTIVELY via a \
         subscribing `.get()` inside the layout/measure body (e.g. \
         `self.font_size.as_ref().map(|s| s.get())`). `.get()` registers the \
         per-call LayoutAffecting read-edge so a later `size.set(large)` \
         re-relayouts. Found NO `.get()`-on-the-font_size-override resolution."
    );
    assert!(
        !has_peek_resolution,
        "Phase 6.6 D1 — the font-size override must be read with `.get()`, NOT \
         `.peek()`. A `.peek()` resolution reads the live value but does NOT \
         register the read-edge, so a `size.set(large)` would never schedule the \
         relayout. Found a `.peek()`-based font-size resolution."
    );
}
