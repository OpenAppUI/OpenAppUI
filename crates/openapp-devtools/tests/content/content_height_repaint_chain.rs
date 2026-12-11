//! **Per-pane vertical-scroll prerequisite (AP#15 RED→GREEN)** — the
//! `RepaintChainPaneWidget`'s `Renderable::layout()` must report its TRUE
//! natural CONTENT height, NOT `constraints.max.height` (fill-the-viewport).
//!
//! # Why this matters
//!
//! A future per-pane `scroll_area` only scrolls when the laid-out content is
//! TALLER than the viewport. Before this change every DevTools pane returned
//! `Size { width: max.width, height: max.height }` — so content == viewport
//! and the scroll_area would NEVER scroll. After the change, `layout()`
//! returns the pane's natural content height (header strips + capped chain
//! rows × `ROW_HEIGHT` + top/bottom padding), so an enclosing scroll_area can
//! detect overflow.
//!
//! # The content-height formula (mirrors `paint()` / `render_chain_rows`)
//!
//! ```text
//! height = PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT
//!        + row_lines * ROW_HEIGHT
//!        + PADDING
//! ```
//!
//! where `row_lines` is exactly the line count `render_chain_rows` draws,
//! capped at `MAX_VISIBLE_ROWS`:
//! - chain rows:        `min(chain.len(), MAX_VISIBLE_ROWS)`
//! - overflow footer:   `+1` when `chain.len() > MAX_VISIBLE_ROWS`
//! - preceding-writes:  when non-empty, `+1` (header) `+
//!   min(preceding_writes.len(), MAX_VISIBLE_ROWS)`
//! - empty pane:        a single hint line ⇒ `row_lines == 1`.
//!
//! # Why RED before the fix / GREEN after
//!
//! Both arms call `layout()` with a SMALL viewport (height 40). At HEAD
//! `layout()` returns `constraints.max.height == 40` (fill-the-viewport), so
//! the populated arm's assertion (height == content formula AND height > 40)
//! FAILS. After the fix `layout()` returns the unclamped content height
//! (well over 40 for a multi-row chain) → GREEN. The width MUST stay
//! `constraints.max.width` (vertical-only scroll: content width == viewport
//! width) in both states.
//!
//! # Seeding shape (shared-ring idiom)
//!
//! Both arms read the SAME process-global ring the pane's `layout()`/`paint()`
//! consult via `with_current_subscriber`. That ring is wired by
//! `install_devtools_with` (→ `install_shared_subscriber`, routing the shim
//! into the trace slot); the multi-row chain is seeded by emitting every
//! record through the PRODUCTION dispatch path `openapp_trace::__dispatch(..)`,
//! exactly how `paint()` reconstructs its chain (the same idiom the green
//! `content_height_dirty_diff.rs` / `content_height_event_log.rs` witnesses
//! use). A LOCAL `DevToolsSubscriber` + `install_subscriber` would set a
//! DIFFERENT slot than `with_current_subscriber` reads — the seeded rows would
//! never reach the pane. The pane has no `history_len == 0` deterministic-empty
//! knob, so the empty arm is asserted FIRST (over the freshly-installed empty
//! ring), then the chain is dispatched and the overflow arm runs — folded into
//! ONE `#[test]` because the shared ring is append-only across `#[test]` fns.
//!
//! Gated `--features devtools,widget-body` like the other RepaintChain
//! pane-driving witnesses (`p4_7_4_*`): the pane WIDGET body (the
//! `RepaintChainPaneWidget` type + `openapp_geo` constraint types) compiles
//! only under `widget-body`.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::DirtyDiff;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, RepaintChainPaneWidget,
};
use openapp_geo::{BoxConstraints, Size};
use openapp_trace::{Field, FieldValue, SpanId, Trace};

fn alloc_id() -> SpanId {
    openapp_trace::__alloc_span_id()
}

// ── The pane's layout constants (re-declared here; they are `pub(super)` in
//    the crate so a witness cannot import them — mirroring how the production
//    constants are pinned by the v23/p4_9_1 RepaintChain goldens). If the
//    pane changes a constant, these literals + the formula must be updated in
//    lockstep, which is the point of an explicit content-height pin. ──
const HEADER_HEIGHT: f32 = 22.0;
const SUBHEADER_HEIGHT: f32 = 20.0;
const ROW_HEIGHT: f32 = 20.0;
const PADDING: f32 = 8.0;
const MAX_VISIBLE_ROWS: usize = 20;

/// The expected natural content height for a chain of `chain_len` rows with
/// `writes_len` preceding-writes rows — the SAME formula `layout()` must use,
/// re-derived independently in the test so a wrong `layout()` cannot pass by
/// reading the same buggy value (it asserts an explicit numeric expectation).
fn expected_content_height(chain_len: usize, writes_len: usize) -> f32 {
    let row_lines = if chain_len == 0 {
        1
    } else {
        let visible = chain_len.min(MAX_VISIBLE_ROWS);
        let footer = usize::from(chain_len > MAX_VISIBLE_ROWS);
        let writes = if writes_len == 0 {
            0
        } else {
            1 + writes_len.min(MAX_VISIBLE_ROWS)
        };
        visible + footer + writes
    };
    PADDING + HEADER_HEIGHT + SUBHEADER_HEIGHT + (row_lines as f32) * ROW_HEIGHT + PADDING
}

/// Drive the pane's `layout()` directly with the given constraints. Builds a
/// throwaway __test-support `LayoutCtx` (the same incantation widget-crate conf
/// tests use: a root-default style + an empty Taffy tree + scale 1.0); the
/// RepaintChain `layout()` reads only `constraints` + the global subscriber,
/// not the ctx, so an empty ctx is sufficient.
fn drive_layout(
    pane: impl FnOnce() -> RepaintChainPaneWidget,
    constraints: BoxConstraints,
) -> Size {
    openapp_widgets_testkit::Solve::new(constraints)
        .in_column()
        .size(pane)
}

/// A SMALL viewport — deliberately shorter than any non-empty content height
/// so a correct `layout()` MUST overflow it (proving scrollability).
const SMALL_VIEWPORT: Size = Size {
    width: 320.0,
    height: 40.0,
};

fn small_constraints() -> BoxConstraints {
    BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: SMALL_VIEWPORT,
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Dispatch a production-shape sibling frame whose dispatch handler writes
//  TWO dirty signals, so the reconstructed Repaint Chain is MULTI-row
//  (paint → 2 × signal::set → cascade root, + a preceding-writes band) —
//  a chain comfortably taller than the 40px viewport.
//
//  CRUX (shared-ring seeding idiom): the records MUST reach the SAME process-
//  global ring the pane's `layout()`/`paint()` consult via
//  `with_current_subscriber`. That ring is installed by
//  `install_devtools_with` (→ `install_shared_subscriber`, which routes the
//  shim into the trace slot); the CALLER installs it (so the empty-minimum
//  assertion can run over the still-empty ring FIRST). We then emit every
//  record through the PRODUCTION dispatch path `openapp_trace::__dispatch(..)`
//  — exactly how `paint()` reconstructs its chain. (A LOCAL
//  `DevToolsSubscriber` + `install_subscriber` sets a DIFFERENT slot than
//  `with_current_subscriber` reads, so the seeded rows would never reach the
//  pane — the root cause this fix removes.)
// ════════════════════════════════════════════════════════════════════════
fn dispatch_multi_row_chain() -> SpanId {
    let frame = alloc_id();
    openapp_trace::__dispatch(Trace::SpanEnter {
        id: frame,
        parent: None,
        name: "frame",
        fields: &[],
        wall_time_ns: 1_000,
    });
    // STEP 1 — event::dispatch (the cross-step cascade root). The handler
    // writes signal=7, then a nested effect::run writes signal=11. Both
    // `signal::set` events parent into the dispatch sub-tree (siblings of the
    // paint), so the cascade is reconstructed by correlation.
    let dispatch = alloc_id();
    openapp_trace::__dispatch(Trace::SpanEnter {
        id: dispatch,
        parent: Some(frame),
        name: "event::dispatch",
        fields: &[],
        wall_time_ns: 1_010,
    });
    let sf7: [Field<'_>; 1] = [("signal", FieldValue::U64(7))];
    openapp_trace::__dispatch(Trace::Event {
        name: "signal::set",
        parent: Some(dispatch),
        fields: &sf7,
        wall_time_ns: 1_012,
    });
    let effect = alloc_id();
    openapp_trace::__dispatch(Trace::SpanEnter {
        id: effect,
        parent: Some(dispatch),
        name: "effect::run",
        fields: &[],
        wall_time_ns: 1_014,
    });
    let sf11: [Field<'_>; 1] = [("signal", FieldValue::U64(11))];
    openapp_trace::__dispatch(Trace::Event {
        name: "signal::set",
        parent: Some(effect),
        fields: &sf11,
        wall_time_ns: 1_016,
    });
    openapp_trace::__dispatch(Trace::SpanExit {
        id: effect,
        duration_ns: 20,
    });
    openapp_trace::__dispatch(Trace::SpanExit {
        id: dispatch,
        duration_ns: 8_000,
    });
    // STEP 8 — the repainted widget, a sibling sub-tree under `frame`.
    let paint_pass = alloc_id();
    openapp_trace::__dispatch(Trace::SpanEnter {
        id: paint_pass,
        parent: Some(frame),
        name: "paint::pass",
        fields: &[],
        wall_time_ns: 1_100,
    });
    let paint = alloc_id();
    openapp_trace::__dispatch(Trace::SpanEnter {
        id: paint,
        parent: Some(paint_pass),
        name: "widget::paint",
        fields: &[],
        wall_time_ns: 1_110,
    });
    openapp_trace::__dispatch(Trace::SpanExit {
        id: paint,
        duration_ns: 5_000,
    });
    openapp_trace::__dispatch(Trace::SpanExit {
        id: paint_pass,
        duration_ns: 6_000,
    });
    openapp_trace::__dispatch(Trace::SpanExit {
        id: frame,
        duration_ns: 16_000_000,
    });

    paint
}

// ════════════════════════════════════════════════════════════════════════
//  ONE #[test] — EMPTY minimum (arm 1) FIRST, then the SEEDED overflow chain
//  (arm 2).
//
//  Both arms read the SAME process-global shared ring (installed once by
//  `install_devtools_with`, an append-only `OnceLock`-backed FIFO that cannot
//  be cheaply reset between `#[test]` fns). The repaint-chain pane has NO
//  `history_len == 0` deterministic-empty knob (unlike HitTestReplay), so the
//  ONLY way to exercise the empty-pane branch deterministically is to assert
//  it BEFORE seeding — while the freshly-installed ring still holds no
//  `widget::paint` span. We therefore fold both arms into one `#[test]` and
//  drive empty→seeded, the same single-`#[test]` idiom the green
//  `content_height_event_log.rs` / `content_height_dirty_diff.rs` witnesses
//  use. (Two separate `#[test]` fns would race on ring contents: if the
//  populated test ran first, the empty test would see its `widget::paint`
//  span and never reach the empty-pane branch.)
//
//  RED at HEAD (both arms): `layout()` returns `constraints.max.height == 40`
//  → the empty-minimum equality FAILS (40 ≠ 78) and the populated
//  formula-equality + `> viewport` both FAIL. GREEN after the fix: `layout()`
//  returns the unclamped natural content height.
// ════════════════════════════════════════════════════════════════════════
// SEAM-WITNESS-REVERT-ARM: revert `RepaintChainPaneWidget::layout` to
// `constraints.constrain(Size { width: max.width, height: max.height })`
// (fill-the-viewport) → the empty arm reports height == 40 (≠ the 78px
// one-row minimum) and the seeded arm reports height == 40 (NOT the multi-row
// content height, NOT > the 40px viewport) → every height assertion goes RED.
// Reporting the true content height re-GREENs both arms.
#[test]
fn layout_reports_content_height_empty_minimum_then_seeded_overflow() {
    on_main(|| {
        // Install the canonical SHARED subscriber via the production path so
        // the pane's `with_current_subscriber` read path and our seeding
        // `__dispatch` below target the SAME ring. Freshly installed → empty.
        let _ = install_devtools_with(DevToolsConfig::default());

        // ── ARM 1 — EMPTY pane reports a sensible NON-ZERO minimum (header
        //    strips + a single hint line + padding), never 0 / NaN. Asserted
        //    FIRST, over the freshly-installed empty shared ring (no
        //    `widget::paint` span ⇒ no resolvable target ⇒ the empty-pane
        //    hint branch).

        // PRECONDITION: the SHARED ring (the slot the pane reads) is empty —
        // no `widget::paint` span. `with_current_subscriber` returning `Some`
        // also proves `install_devtools_with` wired the shared subscriber.
        let empty = with_current_subscriber(|sub| DirtyDiff.most_recent_paint_span(sub).is_none())
            .expect(
                "the shared subscriber must be installed (install_devtools_with) so the empty \
                 precondition reads the SAME slot the pane's layout() consults",
            );
        assert!(
            empty,
            "[empty precondition] the freshly-installed SHARED ring must hold no widget::paint \
             span so the empty-pane branch is exercised (a wrong-slot install would make this \
             read the wrong ring)"
        );

        let empty_size = drive_layout(RepaintChainPaneWidget::new, small_constraints());

        // The empty minimum = header strips + one hint line + top/bottom
        // padding (chain_len == 0 ⇒ row_lines == 1).
        let expected_min = expected_content_height(0, 0);
        assert!(
            empty_size.height.is_finite() && empty_size.height > 0.0,
            "[empty pane] layout() height must be a finite, NON-zero minimum (never 0, never \
             NaN); got {}",
            empty_size.height
        );
        assert!(
            (empty_size.height - expected_min).abs() < 0.001,
            "[empty pane] the empty-pane minimum height must be PADDING + HEADER + SUBHEADER + \
             1*ROW_HEIGHT + PADDING = {expected_min} (the single hint line `paint()` draws), NOT \
             constraints.max.height ({}); got {}.",
            SMALL_VIEWPORT.height,
            empty_size.height
        );
        assert!(
            (empty_size.width - SMALL_VIEWPORT.width).abs() < 0.001,
            "[vertical-only scroll] empty-pane layout() width must equal the viewport width ({}); \
             got {}",
            SMALL_VIEWPORT.width,
            empty_size.width
        );

        // ── ARM 2 — a populated pane reports its TRUE content height, which
        //    OVERFLOWS the 40px viewport (proving the content is scrollable).
        let target = dispatch_multi_row_chain();

        // Construct the pane and PIN it to the seeded paint span so the chain
        // resolution is deterministic (matches `paint()`'s pin-first
        // resolution — no dependence on auto-show attribution ordering).
        let pane = RepaintChainPaneWidget::new();
        pane.pin(target);

        // PRECONDITION (proves the seed reached the SHARED ring the pane
        // reads): read the chain the SAME way the pane's `paint()`/`layout()`
        // do — through `with_current_subscriber` (the shared-slot read path),
        // reconstructing from the pinned paint span. A non-empty chain from
        // the pinned target is the proof that the `__dispatch`-seeded records
        // landed in THAT ring. (The OLD fixture seeded a LOCAL
        // DevToolsSubscriber via `install_subscriber` — a DIFFERENT slot — so
        // this read returned `None` / an empty chain and the arm panicked on
        // `.expect(..)`: the root-cause bug this fix removes.)
        let (chain_len, writes_len) = with_current_subscriber(|sub| {
            let (chain, writes) = DirtyDiff.reconstruct_repaint_chain(sub, target);
            (chain.len(), writes.len())
        })
        .expect(
            "the shared subscriber must be installed (install_devtools_with) so the pane's \
             with_current_subscriber read path sees the __dispatch-seeded chain",
        );

        // Non-vacuity floor: the seed must produce a genuinely MULTI-row
        // chain (paint + ≥1 attributed signal::set), so "more rows than fit"
        // is real, not a 1-row degenerate that would pass trivially. This also
        // confirms the seeded records reached the SHARED ring (a wrong-slot
        // seed reconstructs an EMPTY chain here).
        assert!(
            chain_len >= 2,
            "[precondition / non-vacuity] the multi-signal sibling seed must reconstruct a \
             MULTI-row chain (paint + attributed signal::set rows) FROM THE SHARED RING; got \
             chain_len={chain_len}. If 0/1 the __dispatch records did not reach the shared \
             subscriber the pane reads — the seed/data path is broken, not the pane; fix the \
             fixture before trusting the height assertion."
        );

        let expected = expected_content_height(chain_len, writes_len);

        // Sanity: the expected content height genuinely EXCEEDS the 40px
        // viewport (otherwise the overflow assertion below would be vacuous).
        assert!(
            expected > SMALL_VIEWPORT.height,
            "[fixture] expected content height {expected} must exceed the {}px viewport for the \
             overflow assertion to mean anything",
            SMALL_VIEWPORT.height
        );

        let size = drive_layout(
            || {
                let pane = RepaintChainPaneWidget::new();
                pane.pin(target);
                pane
            },
            small_constraints(),
        );

        // (1) HEIGHT == the exact content-height formula (the core pin).
        assert!(
            (size.height - expected).abs() < 0.001,
            "[per-pane scroll prerequisite] RepaintChainPaneWidget::layout() must return its \
             TRUE content height = PADDING + HEADER + SUBHEADER + row_lines*ROW_HEIGHT + PADDING \
             (= {expected} for chain_len={chain_len}, writes_len={writes_len}), NOT \
             constraints.max.height. Got height={}. At HEAD layout() fills the viewport \
             (returns max.height={}), so a scroll_area sees content == viewport and never \
             scrolls — this is the bug the change fixes.",
            size.height,
            SMALL_VIEWPORT.height
        );

        // (2) HEIGHT strictly GREATER than the viewport ⇒ overflow ⇒ scrollable.
        assert!(
            size.height > SMALL_VIEWPORT.height,
            "[per-pane scroll prerequisite] the reported content height ({}) must be STRICTLY \
             GREATER than the {}px viewport so an enclosing scroll_area detects overflow and \
             scrolls. At HEAD layout() returns the viewport height ({}) → no overflow → no \
             scroll.",
            size.height,
            SMALL_VIEWPORT.height,
            SMALL_VIEWPORT.height
        );

        // (3) WIDTH stays the viewport width (vertical-only scroll: content
        //     width == viewport width). This must hold in BOTH the old and
        //     new behavior — the change touches only HEIGHT.
        assert!(
            (size.width - SMALL_VIEWPORT.width).abs() < 0.001,
            "[vertical-only scroll] layout() width must equal the viewport width ({}); got {}. \
             Only the HEIGHT changes — width stays constraints.max.width.",
            SMALL_VIEWPORT.width,
            size.width
        );
    });
}
