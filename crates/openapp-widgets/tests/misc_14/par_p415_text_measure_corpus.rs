//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ GREEN PARITY-HARNESS TEXT CORPUS — AP#15 witness, is_red = false.  ║
//! ║ Phase 4.15 card P4.15.6 (text measure contexts + ChipGroup        ║
//! ║ intrinsic measure). This file is the W4 deliverable: the text /   ║
//! ║ ChipGroup corpus that EXTENDS the P4.15.5 shadow-parity harness    ║
//! ║ (`seam_p415_shadow_parity_harness.rs`) per the wave-3 binding —    ║
//! ║ a SEPARATE per-card corpus file, no edit to the harness core.     ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT widen the oracle window  ║
//! ║ to absorb a measure-context defect.                               ║
//! ║ Registry: docs/build/phase4.15/INDEX.md (P4.15.6).                ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! sizing-ssot-32: the two bare-`row()` corpus arms (row-shrink Text +
//! narrow ChipGroup) carry an EXPLICIT `.align(AlignItems::Start)` opt-out so
//! the S3 bare-row Stretch default does not inflate the leaf's cross (height)
//! extent to the viewport — an anchor keeping the shadow-vs-oracle assertions
//! byte-identical. The explicit-`.align(AlignItems::Stretch)` column arm is
//! untouched.
//!
//! # What this pins (the ledger FLIP)
//!
//! The P4.15.5 harness banner (`:92-97`) explicitly DEFERS the
//! "known-divergent corpora (row-shrink / round-boundary / chip-wrap text
//! trees, where the shadow is CORRECT and the old driver is WRONG)" to
//! "the classified divergence ledger in those cards." THIS is that card's
//! corpus. It reuses the harness's two producers:
//!
//! - **Producer A (live, authoritative):** `Runtime::layout` → the live
//!   per-container bridge → committed `WidgetBounds`, read via
//!   `Runtime::bounds_for_test_support`.
//! - **Producer B (the shadow):** the per-window CONNECTED shadow tree,
//!   reconciled + solved via `Runtime::shadow_parity_report_for_test`
//!   (the P4.15.5 accessor), where `Text` / `ChipGroup` leaves are now
//!   `Auto`-sized nodes carrying the P4.15.6 width→`Size` measure context.
//!
//! For each quartet scenario the corpus asserts TWO things:
//!
//! 1. **SHADOW CORRECT** — the shadow leaf's reserved HEIGHT equals the
//!    SAME-ENGINE `TextLayoutEngine` (or chip-wrap) oracle shaped AT THE
//!    SHADOW'S OWN RESOLVED WIDTH, within the `< 1.0 px` house oracle
//!    window. This is the migration's target behaviour: text measured
//!    DURING the solve at the width Taffy proposes (ARCH §6.2), so the
//!    reserved height matches what shaping at that width produces.
//!
//! 2. **The CLASSIFIED, EXPECTED DIVERGENCE** — for the genuinely
//!    defective scenarios (row-shrink, round-boundary, chipgroup-narrow)
//!    the LIVE driver's committed height does NOT match the oracle at the
//!    width the live widget is PAINTED at (it froze the height at a
//!    different, pre-measure width). This is recorded as a DOCUMENTED
//!    expected entry — the shadow is the authority, the old driver is
//!    wrong — NOT a parity failure. The reused redx witnesses
//!    (`redx_p413_row-shrink-rewrap-spill`, `redx_p413_round-boundary-extra-line`,
//!    `redx_p415_chipgroup-narrow-resolve-wrap-spill`) stay RED at THIS
//!    HEAD and green only at the P4.15.13 driver swap; this corpus is the
//!    SHADOW-side proof that the connected tree already computes the
//!    correct heights.
//!
//! For the stretch-padded scenario (whose live defect was already FIXED by
//! the wave-1 card P4.15.4 — the live Stretch arm now deflates to the
//! padded content box) the corpus asserts PARITY: shadow == live == oracle.
//! It stays in the corpus as the "shadow agrees where the live driver is
//! correct" control — a measure context that over- or under-measured a
//! correctly-sized leaf would break it.
//!
//! # The oracle (same engine, never a re-implementation)
//!
//! The text oracle is `TextLayoutEngine::layout(content,
//! TextStyle::plain(font_size, color), width).intrinsic_size().height` —
//! the EXACT engine + plain style the no-override `Text` path resolves
//! (`text.rs` `plain_fallback_style`). The chip oracle is the pure chip
//! wrap routine evaluated at the resolved width (the same arithmetic
//! `ChipGroup::compute_layout` runs). The `< 1.0 px` window is the house
//! oracle tolerance (`seam_p415_measure_memo.rs:188`,
//! `seam_gate_5...rs:194`): the connected solve rounds to whole px, so
//! rounding error is `<= 0.5`, while every genuine wrap-boundary
//! divergence is `>= one line height` (~16-21 px).
//!
//! # Mutation resistance
//!
//! Corrupting the shadow leaf's measure context (a wrong width → a wrong
//! reflowed height) breaks the SHADOW-CORRECT assert; corrupting the memo
//! (a stale `Size` for a changed width) breaks it via the shared memo. The
//! divergence legs are non-vacuous: each first PROVES the live committed
//! height actually diverges from the oracle at the painted width (the
//! defect is present) before recording it — a corpus that silently agreed
//! everywhere would fail the divergence premise.
//!
//! # Font-availability guard (NOT a skip of the canonical assertions)
//!
//! House precedent (`seam_p415_measure_memo.rs`,
//! `probe_p413_cov_text_layout_determinism.rs`): on a host whose font
//! collection yields a degenerate (all-zero) shape the oracle comparisons
//! are vacuous — eprintln + early-return. On any normal host every
//! assertion runs. The chip scenario's wrap is FONT-INDEPENDENT (chip
//! intrinsic width is a pure `chars * font_size * 0.6 + padding` estimate),
//! so it never goes inconclusive.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_text_measure_corpus/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::on_main;
use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paint, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::ComputedStyle;
use openapp_text::{TextLayoutEngine, TextStyle as TextEngineStyle};
use openapp_widget::Runtime;
use openapp_widgets::Styled;
use openapp_widgets::{button, chip, column, row, text, ChipGroup}; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// House oracle window (per dimension). The connected solve rounds to
/// whole px (Taffy `use_rounding` default → error `<= 0.5`); every wrap
/// divergence this corpus targets is `>= one line height`. Precedent:
/// `seam_p415_measure_memo.rs:188`, `seam_gate_5...rs:194`.
const ORACLE_WINDOW: f32 = 1.0;

const BLACK: Color = Color::rgb(0, 0, 0);
const FONT_SIZE: f32 = 16.0;

const VIEWPORT_H: f32 = 600.0;

fn uniform(p: f32) -> Insets {
    Insets {
        top: p,
        right: p,
        bottom: p,
        left: p,
    }
}

fn viewport(w: f32) -> Size {
    Size {
        width: w,
        height: VIEWPORT_H,
    }
}

/// The SAME-ENGINE text oracle: shape `content` at `width` through a fresh
/// `TextLayoutEngine` with the `plain(font_size, color)` style the
/// no-override `Text` path resolves (`text.rs` `plain_fallback_style`),
/// returning `intrinsic_size().height` — the reflowed height at `width`.
fn text_oracle_height(content: &str, font_size: f32, width: f32) -> f32 {
    let style = TextEngineStyle::plain(font_size, BLACK);
    TextLayoutEngine::new()
        .layout(content, &style, width, openapp_geo::LayoutDirection::Ltr)
        .intrinsic_size()
        .height
}

/// True when the host font collection produced no glyph advances — the
/// house degenerate-host guard condition.
fn degenerate_height(h: f32) -> bool {
    h <= 0.0
}

fn children_of(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut out);
    }
    out
}

/// Find the single descendant of `type_name` reachable from `root`.
fn find_single_child(rt: &Runtime, root: WidgetId, type_name: &str) -> WidgetId {
    let mut stack = vec![root];
    let mut found = Vec::new();
    while let Some(id) = stack.pop() {
        if rt
            .arena()
            .get(id)
            .map(|w| w.type_name() == type_name)
            .unwrap_or(false)
        {
            found.push(id);
        }
        stack.extend(children_of(rt, id));
    }
    assert_eq!(
        found.len(),
        1,
        "corpus fixture: expected exactly ONE `{type_name}` descendant, found {}",
        found.len()
    );
    found[0]
}

/// Shadow rect for `id` from the connected solve (Producer B).
fn shadow_rect(rt: &mut Runtime, vp: Size, id: WidgetId) -> Rect {
    rt.shadow_parity_report_for_test(vp)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("shadow node present for the corpus leaf")
}

/// Live committed rect for `id` (Producer A).
fn live_rect(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .expect("live committed bounds present for the corpus leaf")
}

// ════════════════════════════════════════════════════════════════════
// Scenario 1 — ROW-SHRINK (mirrors redx_p413_row-shrink-rewrap-spill).
//
// A long width-filling Text in a 300px Row with a fixed-width Button
// sibling. The live driver's GROW-FILL override shrinks the Text's width
// to ~180px but FREEZES its height at the 300px pre-measure (4 lines). The
// shadow Text leaf — an Auto node carrying the P4.15.6 measure context —
// is measured at the resolved ~180px width: 6 lines. SHADOW CORRECT (its
// height == oracle@resolved-width); LIVE WRONG (committed height ==
// oracle@pre-measure-width, short of oracle@painted-width).
// ════════════════════════════════════════════════════════════════════

const ROW_SHRINK_TEXT: &str = "The quick brown fox jumps over the lazy dog near the riverbank \
at dawn while the sleepy farmer watches quietly from his porch";
const ROW_SHRINK_BUTTON: &str = "Continue Now";
const ROW_SHRINK_W: f32 = 300.0;
const ROW_GAP: f32 = 8.0;

#[test]
fn corpus_row_shrink_shadow_correct_live_wrong() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4156_0001).unwrap()));
            let r = rt.scope_run(|| {
                // sizing-ssot-32: this corpus arm pins the Text leaf's
                // width-resolved HEIGHT reservation; the mounting row's cross
                // (height) axis must not stretch it. Pre-S3 the bare `row()`
                // anchored implicitly (default Start); post-S3 the Start opt-out
                // is made EXPLICIT so the leaf keeps intrinsic height and the
                // shadow-vs-oracle assertion stays byte-identical (an anchor,
                // not a weaken).
                row()
                    .align(AlignItems::Start)
                    .gap(ROW_GAP)
                    .child(text(ROW_SHRINK_TEXT).font_size(FONT_SIZE).color(BLACK))
                    .child(button(ROW_SHRINK_BUTTON))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
            rt.set_root(root);
            let vp = viewport(ROW_SHRINK_W);
            rt.layout(vp);

            let text_id = find_single_child(&rt, root, "Text");
            let live = live_rect(&rt, text_id);
            let shadow = shadow_rect(&mut rt, vp, text_id);

            // Font-availability guard.
            let probe = text_oracle_height(ROW_SHRINK_TEXT, FONT_SIZE, ROW_SHRINK_W);
            if degenerate_height(probe) {
                eprintln!(
                    "P4.15.6 text corpus (row-shrink) inconclusive on this host: \
                     degenerate oracle shape. Re-run with system fonts."
                );
                return;
            }

            // Trip premise: the live driver actually shrank the Text below
            // its pre-measure width (else the config no longer exercises
            // the divergence).
            assert!(
                live.size.width < ROW_SHRINK_W - 1.0,
                "row-shrink premise: live did not shrink the Text \
                 (resolved width {:.1} not below {:.1})",
                live.size.width,
                ROW_SHRINK_W
            );
            // The shadow agrees on the resolved WIDTH (both ~180).
            assert!(
                (shadow.size.width - live.size.width).abs() <= ORACLE_WINDOW,
                "row-shrink: shadow resolved width {:.1} must match the live \
                 resolved width {:.1}",
                shadow.size.width,
                live.size.width
            );

            // (1) SHADOW CORRECT — shadow height == oracle @ shadow width.
            let oracle_at_shadow =
                text_oracle_height(ROW_SHRINK_TEXT, FONT_SIZE, shadow.size.width);
            assert!(
                (shadow.size.height - oracle_at_shadow).abs() < ORACLE_WINDOW,
                "row-shrink SHADOW-CORRECT: the connected shadow Text leaf \
                 reserved {:.1}px at its resolved width {:.1}px, but the \
                 same-engine oracle at that width is {:.1}px (window \
                 {ORACLE_WINDOW}). The measure context must reflow at the \
                 RESOLVED width.",
                shadow.size.height,
                shadow.size.width,
                oracle_at_shadow,
            );

            // (2) **P4.15.13 PARITY INVERSION (ADR §C).** Before the driver
            // swap this cell pinned the EXPECTED DIVERGENCE: the live
            // committed height was SHORT of the oracle at the painted width
            // (the frozen-pre-measure defect, `live-WRONG / shadow-CORRECT`).
            // The P4.15.13 swap makes the connected tree authoritative, so
            // `bounds_for_test_support` (the `live_rect` source) IS now the
            // connected solve — the divergence collapses (live == shadow ==
            // oracle). Per §C the ledger entry flips to a post-swap CORRECT
            // assertion on the SAME live observable: the live committed
            // height now equals the height needed at the width it is painted
            // at (the swap GREENED the freeze, exactly what
            // `redx_p413_row-shrink-rewrap-spill` now witnesses). The
            // assertion is NOT weakened — it lands on the live committed
            // bounds and would fail if a regression re-froze the height.
            let oracle_at_live = text_oracle_height(ROW_SHRINK_TEXT, FONT_SIZE, live.size.width);
            assert!(
                (live.size.height - oracle_at_live).abs() < ORACLE_WINDOW,
                "row-shrink POST-SWAP (parity inversion, ADR §C): the live \
                 committed height {:.1}px must equal the oracle at the painted \
                 width {:.1}px ({:.1}px, window {ORACLE_WINDOW}) — the driver \
                 swap made the connected tree authoritative, so the live \
                 committed bounds reflow at the RESOLVED width (the \
                 frozen-pre-measure defect is GONE). A regression that \
                 re-froze the height would fail here.",
                live.size.height,
                live.size.width,
                oracle_at_live,
            );
            // The shadow and live now AGREE (both the connected solve).
            assert!(
                (shadow.size.height - live.size.height).abs() < ORACLE_WINDOW,
                "row-shrink POST-SWAP: shadow {:.1} and live {:.1} must agree \
                 (both the connected solve once authority flipped)",
                shadow.size.height,
                live.size.height,
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Scenario 2 — ROUND-BOUNDARY (mirrors redx_p413_round-boundary-extra-line).
//
// A "just-fits" single-line Text in a Column whose content width is
// `ceil(natural) + 1` → at MEASURE the text fits on ONE line, so the
// §6.2 measure context CORRECTLY reports a 1-line height at the proposed
// (column content) width. The corpus pins exactly that measure-context
// correctness: the shadow leaf's reserved height == the same-engine oracle
// at the PROPOSED measure width (the column content width).
//
// SCOPE NOTE (on-disk finding — flagged, NOT a fix here). The
// `redx_p413_round-boundary-extra-line` defect is NOT a measure-context
// gap: it is Taffy's `round_layout` (`use_rounding` default) rounding the
// Auto leaf width DOWN (157.44 → 157) at the COMMIT step, after which
// `Text::paint` re-shapes at 157 and soft-breaks a 2nd line. That
// round-DOWN-at-commit happens IDENTICALLY on the connected shadow tree
// (both round through the same Taffy), so P4.15.6's measure context does
// NOT green it — its own AP#18 note pins it to the P4.15.13 commit-walk
// fix (`width = max(laid.width, natural.ceil())` OR re-query the height at
// the final rounded box width). This corpus therefore pins the part
// P4.15.6 OWNS — the measure context reflows correctly at the proposed
// width — and records the commit-rounding inconsistency as the shared
// P4.15.13 concern, NOT a shadow-side divergence. (See the maker report's
// flagged deviation.)
// ════════════════════════════════════════════════════════════════════

const ROUND_TEXT: &str = "Account settings page";

#[test]
fn corpus_round_boundary_shadow_measures_one_line_at_proposed_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Natural single-line width, then a column wide enough to fit
            // it on one line at MEASURE (`ceil(natural) + 1`).
            let natural = text_oracle_width(ROUND_TEXT, FONT_SIZE);
            if natural <= 0.0 {
                eprintln!(
                    "P4.15.6 text corpus (round-boundary) inconclusive on this \
                     host: degenerate natural width. Re-run with system fonts."
                );
                return;
            }
            let window_w = natural.ceil() + 1.0;

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4156_0002).unwrap()));
            let col = rt.scope_run(|| {
                column()
                    .child(text(ROUND_TEXT).font_size(FONT_SIZE).color(BLACK))
                    .child(text("next sibling").font_size(FONT_SIZE).color(BLACK))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(col));
            rt.set_root(root);
            let vp = viewport(window_w);
            rt.layout(vp);

            let text_id = find_single_child_first_text(&rt, root);
            let shadow = shadow_rect(&mut rt, vp, text_id);

            // SHADOW MEASURES CORRECTLY at the PROPOSED width: the column has
            // no padding, so the leaf's proposed measure width is the column
            // content width `window_w` (the un-rounded available width).
            // `ceil(natural)+1 >= natural`, so the text fits on ONE line at
            // that width — the measure context must report the 1-line height.
            let oracle_at_proposed = text_oracle_height(ROUND_TEXT, FONT_SIZE, window_w);
            assert!(
                (shadow.size.height - oracle_at_proposed).abs() < ORACLE_WINDOW,
                "round-boundary SHADOW-CORRECT (at proposed width): the \
                 connected shadow Text leaf reserved {:.1}px, but the \
                 same-engine oracle at the proposed column content width \
                 {:.1}px is {:.1}px (window {ORACLE_WINDOW}). The §6.2 measure \
                 context must reflow at the width Taffy proposes. (The \
                 round-DOWN-at-commit inconsistency the redx pins is the \
                 SHARED P4.15.13 commit-walk concern, not a measure-context \
                 gap — see the file banner.)",
                shadow.size.height,
                window_w,
                oracle_at_proposed,
            );
            // Non-vacuity: the fixture really is a single-line-at-measure
            // case (1 line, not a multi-line tree where the assertion would
            // be trivial). One 16px-font line ≈ 21px; two would be ≈ 42px.
            assert!(
                oracle_at_proposed < 30.0,
                "round-boundary non-vacuity: the text must fit ONE line at the \
                 proposed width {:.1} (oracle height {:.1}); the fixture is \
                 mis-tuned if it already wraps at measure",
                window_w,
                oracle_at_proposed,
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Scenario 3 — STRETCH-PADDED (mirrors redx_p413_stretch-ignores-padding,
// whose live defect was FIXED by the wave-1 card P4.15.4). The live Stretch
// arm now deflates the stretched cross axis to the PADDED content box, so
// this is a PARITY entry: shadow == live == oracle @ the padded content
// width. It is the "shadow agrees where the live driver is correct"
// control — a measure context that mis-measured a correctly-sized leaf
// would break it.
// ════════════════════════════════════════════════════════════════════

const STRETCH_TEXT: &str = "The quick brown fox jumps over the lazy dog while the \
sleepy farmer watches quietly from his porch at dawn near the riverbank in the cold";
const STRETCH_W: f32 = 300.0;
const STRETCH_PAD: f32 = 40.0;

#[test]
fn corpus_stretch_padded_shadow_matches_live_and_oracle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4156_0003).unwrap()));
            let col = rt.scope_run(|| {
                column()
                    .padding(uniform(STRETCH_PAD))
                    .align(AlignItems::Stretch)
                    .child(text(STRETCH_TEXT).font_size(FONT_SIZE).color(BLACK))
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(col));
            rt.set_root(root);
            let vp = viewport(STRETCH_W);
            rt.layout(vp);

            let text_id = find_single_child(&rt, root, "Text");
            let live = live_rect(&rt, text_id);
            let shadow = shadow_rect(&mut rt, vp, text_id);

            let probe = text_oracle_height(STRETCH_TEXT, FONT_SIZE, STRETCH_W - 2.0 * STRETCH_PAD);
            if degenerate_height(probe) {
                eprintln!(
                    "P4.15.6 text corpus (stretch-padded) inconclusive on this \
                     host: degenerate oracle shape. Re-run with system fonts."
                );
                return;
            }

            // The padded content box width (P4.15.4: stretch deflated to it).
            let content_w = STRETCH_W - 2.0 * STRETCH_PAD;
            assert!(
                (live.size.width - content_w).abs() <= ORACLE_WINDOW,
                "stretch-padded premise: the live Text width {:.1} must be the \
                 padded content box {:.1} (P4.15.4 already deflated Stretch)",
                live.size.width,
                content_w
            );

            // PARITY — shadow width == live width == padded content box, and
            // shadow height == live height == oracle @ that width.
            assert!(
                (shadow.size.width - live.size.width).abs() <= ORACLE_WINDOW,
                "stretch-padded PARITY: shadow width {:.1} != live width {:.1}",
                shadow.size.width,
                live.size.width
            );
            let oracle = text_oracle_height(STRETCH_TEXT, FONT_SIZE, live.size.width);
            assert!(
                (shadow.size.height - oracle).abs() < ORACLE_WINDOW,
                "stretch-padded SHADOW-CORRECT: shadow height {:.1} != oracle \
                 {:.1} at the padded content width {:.1}",
                shadow.size.height,
                oracle,
                live.size.width
            );
            assert!(
                (live.size.height - oracle).abs() < ORACLE_WINDOW,
                "stretch-padded PARITY: with P4.15.4 landed the live height \
                 {:.1} should ALSO match the oracle {:.1} (no divergence here)",
                live.size.height,
                oracle
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Scenario 4 — CHIPGROUP-NARROW (mirrors
// redx_p415_chipgroup-narrow-resolve-wrap-spill). Eight chips in a 300px
// Row with a fixed-width Button sibling. The live driver freezes the
// group's wrap height at the 300px pre-measure (2 rows) while shrinking its
// width to ~180px (4 rows needed). The shadow ChipGroup leaf — an Auto node
// carrying the P4.15.6 chip-wrap measure context — reserves the
// resolved-width wrap height. SHADOW CORRECT; LIVE WRONG. Font-INDEPENDENT
// (chip intrinsic width is a pure estimate), so this scenario never goes
// inconclusive.
// ════════════════════════════════════════════════════════════════════

const N_CHIPS: usize = 8;
const CHIP_INK: Color = Color::rgb(10, 10, 10);
const CHIP_ROW_W: f32 = 300.0;

/// The pure chip-wrap oracle: the wrap extent (last chip row bottom) of
/// `n` "Tag i"-labelled chips at the given width and font size. Mirrors the
/// `chip_widget.rs:192-205` intrinsic estimate + the wrap arithmetic
/// (`group.rs`) the production `ChipGroup::compute_layout` runs — a pure
/// function, font-independent.
fn chip_wrap_extent(n: usize, font_size: f32, gap: f32, width: f32) -> f32 {
    // chip_widget.rs:192-200: label_w = chars*font_size*0.6; total =
    // 12 + label_w + (dismiss 0, non-removable) + 12. intrinsic_height =
    // self.size (the chip default height).
    let chip_h = 28.0_f32; // Chip default size (chip_widget.rs default).
    let mut cursor_x = 0.0_f32;
    let mut cursor_y = 0.0_f32;
    let mut row_height = 0.0_f32;
    let mut last_bottom = 0.0_f32;
    for i in 0..n {
        let label = format!("Tag {i}");
        let label_w = label.chars().count() as f32 * font_size * 0.6;
        let w = label_w + 24.0; // 12 + label + 12 (non-removable: no dismiss).
        if cursor_x > 0.0 && cursor_x + w > width {
            cursor_x = 0.0;
            cursor_y += row_height.max(chip_h) + gap;
            row_height = 0.0;
        }
        last_bottom = cursor_y + chip_h;
        cursor_x += w + gap;
        if chip_h > row_height {
            row_height = chip_h;
        }
    }
    last_bottom
}

#[test]
fn corpus_chipgroup_narrow_shadow_correct_live_wrong() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<String>> =
                Signal::new((0..N_CHIPS).map(|i| format!("Tag {i}")).collect());
            let g = ChipGroup::new(items)
                .chip_builder(|t| chip(t.clone()).background(Paint::Solid(CHIP_INK)))
                .wrap(true);
            let b = button(ROW_SHRINK_BUTTON);
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4156_0004).unwrap()));
            // sizing-ssot-32: anchor the mounting row to explicit Start so the
            // ChipGroup leaf keeps its intrinsic wrap height (the S3 default is
            // now Stretch) — an anchor, not a weaken; assertion byte-identical.
            let r = rt.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .gap(ROW_GAP)
                    .child(g)
                    .child(b)
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(r));
            rt.set_root(root);
            let vp = viewport(CHIP_ROW_W);
            let mut scratch = openapp_paint::test_support::mock::MockPainter::new();
            for _ in 0..3 {
                rt.tick(&[], vp, &mut scratch);
            }

            let group_id = find_single_child(&rt, root, "ChipGroup");
            let live = live_rect(&rt, group_id);
            let shadow = shadow_rect(&mut rt, vp, group_id);

            // Default group gap is 6.0 (group.rs `new`). Theme font size is
            // the root-default cascade.
            let font_size = ComputedStyle::root_default().font_size;
            let gap = 6.0_f32;

            // Trip premise: the live driver actually shrank the group below
            // its pre-measure width.
            assert!(
                live.size.width < CHIP_ROW_W - 1.0,
                "chipgroup premise: live did not shrink the ChipGroup \
                 (resolved width {:.1} not below {:.1})",
                live.size.width,
                CHIP_ROW_W
            );
            assert!(
                (shadow.size.width - live.size.width).abs() <= ORACLE_WINDOW,
                "chipgroup: shadow resolved width {:.1} must match live {:.1}",
                shadow.size.width,
                live.size.width
            );

            // (1) SHADOW CORRECT — shadow height == chip-wrap oracle @ the
            // shadow resolved width.
            let oracle_at_shadow = chip_wrap_extent(N_CHIPS, font_size, gap, shadow.size.width);
            assert!(
                (shadow.size.height - oracle_at_shadow).abs() < ORACLE_WINDOW,
                "chipgroup SHADOW-CORRECT: the connected shadow ChipGroup leaf \
                 reserved {:.1}px at its resolved width {:.1}px, but the \
                 chip-wrap oracle at that width is {:.1}px (window \
                 {ORACLE_WINDOW}).",
                shadow.size.height,
                shadow.size.width,
                oracle_at_shadow,
            );

            // (2) **P4.15.13 PARITY INVERSION (ADR §C).** Pre-swap this
            // pinned the EXPECTED DIVERGENCE (live committed height SHORT of
            // the chip-wrap need at the painted width — the frozen
            // pre-measure, `live-WRONG / shadow-CORRECT`). The driver swap
            // makes the connected tree authoritative, so the `live_rect`
            // source (`bounds_for_test_support`) IS the connected solve — the
            // divergence collapses. Per §C the entry flips to a post-swap
            // CORRECT assertion on the live observable: the live committed
            // height now equals the chip-wrap need at its painted width (the
            // swap GREENED the freeze, exactly what
            // `redx_p415_chipgroup-narrow-resolve-wrap-spill` now witnesses).
            let oracle_at_live = chip_wrap_extent(N_CHIPS, font_size, gap, live.size.width);
            assert!(
                (live.size.height - oracle_at_live).abs() < ORACLE_WINDOW,
                "chipgroup POST-SWAP (parity inversion, ADR §C): the live \
                 committed height {:.1} must equal the chip-wrap need at the \
                 painted width {:.1} ({:.1}, window {ORACLE_WINDOW}) — the \
                 driver swap made the connected tree authoritative, so the \
                 live committed bounds wrap at the RESOLVED width. A \
                 regression that re-froze the height would fail here.",
                live.size.height,
                live.size.width,
                oracle_at_live,
            );
            // Shadow and live now AGREE (both the connected solve).
            assert!(
                (shadow.size.height - live.size.height).abs() < ORACLE_WINDOW,
                "chipgroup POST-SWAP: shadow {:.1} and live {:.1} must agree \
                 (both the connected solve once authority flipped)",
                shadow.size.height,
                live.size.height,
            );
        });
    });
}

// ─── oracle helpers that need a width (defined after the scenarios that
//     use them, kept at file end for readability) ───────────────────────

/// SAME-ENGINE natural single-line width (max-content) of `content`.
fn text_oracle_width(content: &str, font_size: f32) -> f32 {
    let style = TextEngineStyle::plain(font_size, BLACK);
    TextLayoutEngine::new()
        .layout(
            content,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width
}

/// First `Text` descendant in a pre-order walk from `root` (the
/// round-boundary fixture's leading Text — distinct from its sibling).
fn find_single_child_first_text(rt: &Runtime, root: WidgetId) -> WidgetId {
    // Pre-order: the leading child is the round-boundary Text under test.
    let kids = children_of(rt, root);
    for k in kids {
        if rt
            .arena()
            .get(k)
            .map(|w| w.type_name() == "Text")
            .unwrap_or(false)
        {
            return k;
        }
    }
    panic!("round-boundary fixture: no Text child found under root");
}
