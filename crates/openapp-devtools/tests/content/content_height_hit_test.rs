//! **AP#15 RED witness — `HitTestPaneWidget::layout()` reports TRUE
//! CONTENT HEIGHT (per-pane vertical-scroll prerequisite).**
//!
//! GOAL (this phase): every DevTools pane's `Renderable::layout()` must
//! return the pane's NATURAL content height instead of the
//! fill-the-viewport `constraints.max.height`. Today the pane returns
//! `Size { width: max.width, height: max.height }` — so a future
//! `scroll_area` wrapping the pane sees `content_height == viewport` and
//! NEVER scrolls. After the fix, `layout()` returns
//!
//!   height = PADDING (top)
//!          + HEADER_HEIGHT
//!          + row_count * ROW_HEIGHT
//!          + PADDING (bottom)
//!
//! mirroring EXACTLY how `HitTestPaneWidget::paint()` lays out the header
//! strip + one `ROW_HEIGHT` row per `propagation_path` span of the
//! most-recent pointer dispatch (`hit_test.rs`: `rows_origin_y =
//! origin.y + PADDING + HEADER_HEIGHT`, then `y += ROW_HEIGHT` per span).
//!
//! `row_count` is read the SAME way `paint()` reads it — the
//! most-recent dispatch (`HitTestPane { history_len: 1 }`) over the live
//! ring via `with_current_subscriber`, then `propagation_path.len()`. The
//! empty-but-present path paints a single hint row (`row_count = 1`); no
//! dispatch at all paints only the header (`row_count = 0`). `row_count`
//! is capped at `MAX_PATH_ROWS` so the height can never grow unbounded.
//!
//! # Why this is RED today / GREEN after the fix
//!
//! W1 seeds the ring with ONE dispatch whose propagation path is
//! DEEP (more hops than fit a 40px viewport), drives a SMALL viewport
//! (height 40), then asserts the returned height equals the
//! content-height formula AND is strictly GREATER than the 40px viewport
//! (proving overflow → the enclosing scroll_area will scroll). At HEAD
//! `layout()` returns `constraints.max.height == 40`, so the assertion
//! fails RED; after the edit it returns the (larger) content height →
//! GREEN.
//!
//! W2 pins the EMPTY-pane minimum: with NO dispatch in the ring the pane
//! paints only the header, so `layout()` must return the header-only
//! minimum (`PADDING + HEADER_HEIGHT + PADDING`), never 0 and never NaN.
//! At HEAD this also returns `max.height` (here 40), so it fails RED too.
//!
//! # Synthesized-record seeding (the data source `paint()` reads)
//!
//! The HitTest pane resolves rows from `HitTestPane { history_len: 1
//! }.dispatches(sub)` over the live `DevToolsSubscriber` ring. The
//! `propagation_path` for a synthesized `event::dispatch` Event is built
//! by walking UP the Event's `parent` chain collecting `widget::handle`
//! ancestors (`panes.rs` synthesized-Event branch) — the SAME topology
//! `p4_26d_hit_test_cross_query_consistency.rs` and
//! `p4_16_no_feedback_loop.rs` use. So a chain of N nested
//! `widget::handle` SpanEnters parented under each other, with a final
//! `event::dispatch` Event parented at the innermost handle, yields a
//! dispatch with a length-N propagation path — a controllable row count
//! that overflows a small viewport.
//!
//! **Seeding reaches the SHARED ring (the slot `layout()` reads).** The
//! pane's `layout()` reads the row count via `with_current_subscriber`,
//! which consults the process-global `SHARED_SUBSCRIBER` installed by
//! `install_devtools_with`. We therefore install that shared subscriber
//! FIRST, then push the synthesized SpanEnter/Event/SpanExit records
//! through the PRODUCTION trace path `openapp_trace::__dispatch(..)` — the
//! `install_devtools_with` forwarding shim relays them into the SAME ring
//! the pane reads. (An earlier draft seeded a LOCAL `DevToolsSubscriber`
//! via `sub.on_trace(..)` + `install_subscriber(sub)`, but
//! `install_subscriber` sets a DIFFERENT slot than `with_current_subscriber`
//! consults, so the seeded rows never reached the pane → `row_count == 0`.)
//!
//! # One `#[test]`, empty-FIRST then seeded
//!
//! `with_current_subscriber` reads the **process-global** shared ring; it is
//! append-only FIFO and cannot be cheaply reset between `#[test]` fns. The
//! pane's `layout()` hard-codes `HitTestPane { history_len: 1 }` (the
//! trailing-1 dispatch), so once ANY dispatch is seeded the "no dispatch"
//! arm can no longer be isolated in a separate `#[test]`. We therefore fold
//! both arms into ONE `#[test]` and assert the EMPTY header-only minimum
//! BEFORE seeding (the freshly-installed ring holds no dispatch), then seed
//! the deep path and assert overflow. This is the standard global-trace-slot
//! idiom (see the green `content_height_event_log.rs` /
//! `content_height_dirty_diff.rs` witnesses).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::HitTestPane;
use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, HitTestPaneWidget,
};
use openapp_geo::{BoxConstraints, Size};
use openapp_trace::{Field, FieldValue, SpanId, Trace};

// ── Layout constants mirrored from hit_test.rs ──────────────────────────
//
// The witness recomputes the content-height formula independently from the
// pane's private constants, so it pins the EXACT arithmetic the pane must
// produce (a structural duplicate is the AP#15 contract: change one without
// the other and the witness fails).
const ROW_HEIGHT: f32 = 18.0;
const HEADER_HEIGHT: f32 = 22.0;
const PADDING: f32 = 8.0;
/// Mirrors `hit_test.rs`'s `MAX_PATH_ROWS` (the `depth_to_dispatch` 256-hop
/// ceiling). Never reached by a real dispatch — present so the height stays
/// bounded.
const MAX_PATH_ROWS: usize = 256;

/// The content-height formula the pane's `layout()` must reproduce, given
/// the number of propagation-path rows the most-recent dispatch yields.
///
/// - A dispatch with N path spans → N rows.
/// - A dispatch with an empty-but-present path → 1 (hint) row.
/// - No dispatch at all → 0 rows (header-only minimum).
///
/// `row_count` is capped at `MAX_PATH_ROWS` so the height stays bounded.
fn expected_content_height(row_count: usize) -> f32 {
    let rows = row_count.min(MAX_PATH_ROWS);
    PADDING + HEADER_HEIGHT + (rows as f32) * ROW_HEIGHT + PADDING
}

/// Seed ONE synthesized pointer dispatch whose propagation path has exactly
/// `hops` spans into the SHARED ring, using the synthesized-Event topology
/// (`panes.rs` synthesized branch): `hops` nested `widget::handle`
/// SpanEnters parented under each other, then an `event::dispatch` Event
/// parented at the innermost handle, carrying `kind = "mouse_down"` so the
/// `HitTestPane` pointer-kind filter accepts it. Returns the handle span
/// ids (outer→inner).
///
/// Records are pushed through the PRODUCTION trace path
/// `openapp_trace::__dispatch(..)`, which the `install_devtools_with`
/// forwarding shim relays into the process-global `SHARED_SUBSCRIBER` — the
/// SAME ring the pane's `layout()` reads via `with_current_subscriber`. (The
/// caller must have installed the shared subscriber first.)
fn seed_dispatch_with_path(hops: usize) -> Vec<SpanId> {
    assert!(hops >= 1, "seed at least one widget::handle hop");
    let mut handle_ids: Vec<SpanId> = Vec::with_capacity(hops);
    let mut parent: Option<SpanId> = None;
    // Open `hops` nested widget::handle spans: each parented under the prior.
    for i in 0..hops {
        let id = openapp_trace::__alloc_span_id();
        openapp_trace::__dispatch(Trace::SpanEnter {
            id,
            parent,
            name: "widget::handle",
            fields: &[],
            wall_time_ns: 1_000 + i as u64,
        });
        handle_ids.push(id);
        parent = Some(id);
    }
    // The dispatch Event is parented at the INNERMOST handle, so the
    // parent-chain walk collects ALL `hops` handles (reversed → outer→inner).
    let innermost = *handle_ids.last().expect("≥1 hop");
    let fields: [Field<'_>; 1] = [("kind", FieldValue::Str("mouse_down"))];
    openapp_trace::__dispatch(Trace::Event {
        name: "event::dispatch",
        parent: Some(innermost),
        fields: &fields,
        wall_time_ns: 2_000,
    });
    // Close the spans (innermost → outermost). Not strictly required for the
    // query, but keeps the ring well-formed (mirrors p4_26d's emit shape).
    for id in handle_ids.iter().rev() {
        openapp_trace::__dispatch(Trace::SpanExit {
            id: *id,
            duration_ns: 100,
        });
    }
    handle_ids
}

/// Count the propagation-path rows the pane will render for the most-recent
/// dispatch — the EXACT data source `paint()`/`layout()` read
/// (`HitTestPane { history_len: 1 }.dispatches` over the installed ring).
/// Returns 0 when no dispatch is present.
fn ring_row_count() -> usize {
    with_current_subscriber(|sub| {
        HitTestPane { history_len: 1 }
            .dispatches(sub)
            .last()
            .map(|d| d.propagation_path.len())
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// Drive `HitTestPaneWidget::new().layout(...)` through the SAME
/// `Renderable::layout` entry the runtime calls, with the given viewport
/// constraints, and return the laid-out `Size`.
///
/// `LayoutCtx::new(&theme, scale_factor, &mut taffy)` is the __test-support
/// constructor (gated under `openapp-widget/__test-support`, enabled by the
/// devtools dev-dep); the pane's `layout()` ignores the ctx entirely and
/// reads the installed ring via `with_current_subscriber`.
fn layout_pane(viewport: Size) -> Size {
    let constraints = BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: viewport,
    };
    openapp_widgets_testkit::Solve::new(constraints)
        .in_column()
        .size(HitTestPaneWidget::new)
}

// ════════════════════════════════════════════════════════════════════════
//  Single #[test] — EMPTY header-only minimum (W2) FIRST, then SEEDED
//  overflow (W1). Both arms exercise the SAME process-global SHARED ring
//  (installed once via `install_devtools_with`); the pane's `layout()`
//  hard-codes `history_len: 1`, so the empty arm can only be isolated BEFORE
//  any dispatch is seeded — hence both arms live in one `#[test]`, empty
//  first (mirrors the green `content_height_event_log.rs` idiom).
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: revert `HitTestPaneWidget::layout` to
// `constraints.constrain(Size { width: max.width, height: max.height })`
// (fill-the-viewport) → the SEEDED pane reports height == 40 (the viewport),
// NOT the content height → both the `== content_height` and `> viewport`
// arms go RED; the EMPTY arm also goes RED (returns 40, not the 38px
// header-only minimum). Reporting the true content height re-GREENs.
// SEAM-TEST-TAXONOMY: cell=C16/L5; kind=ap15-red-witness; mechanism=hit_test_layout_reports_content_height_not_viewport drives HitTestPaneWidget::new().layout() with a SMALL (height 40) viewport over the SHARED DevTools ring: the EMPTY arm (no event::dispatch seeded) asserts the header-only minimum (PADDING+HEADER_HEIGHT+PADDING — zero body rows, matching paint() which draws only the header), never 0/NaN; the SEEDED arm pushes ONE synthesized pointer dispatch with a DEEP (5-hop) widget::handle propagation path through openapp_trace::__dispatch into the shared ring and asserts the returned height EQUALS the PADDING+HEADER+row_count*ROW_HEIGHT+PADDING content formula (row_count = propagation_path.len() of the most-recent dispatch, capped at MAX_PATH_ROWS) AND is strictly GREATER than the viewport (overflow → scrollable), while width stays viewport width; RED at HEAD because layout() returns constraints.max.height==40
#[test]
fn hit_test_layout_reports_content_height_not_viewport() {
    on_main(|| {
        // Install the SHARED subscriber via the PRODUCTION path. This sets
        // the process-global SHARED_SUBSCRIBER + the trace slot that the
        // pane's `layout()` reads through `with_current_subscriber`, and wires
        // the `openapp_trace::__dispatch` forwarding shim into that same ring.
        // Idempotent (OnceLock) — first install in this process wins; the ring
        // holds no `event::dispatch` records until we seed below.
        let _ = install_devtools_with(DevToolsConfig::default());

        // Small viewport: width 580, height 40 (smaller than even a
        // single-row content height of {PADDING+HEADER+ROW+PADDING}=56).
        let viewport = Size {
            width: 580.0,
            height: 40.0,
        };

        // ─── EMPTY arm: header-only minimum (assert BEFORE seeding) ──────────
        //
        // PRECONDITION: the freshly-installed shared ring holds NO dispatch, so
        // the row count read from the SAME slot `layout()` reads is 0 → the
        // pane reports the header-only minimum.
        let empty_row_count = ring_row_count();
        assert_eq!(
            empty_row_count, 0,
            "[content-height W2] precondition: the freshly-installed SHARED ring \
             must yield ZERO propagation-path rows (read via with_current_subscriber, \
             the SAME slot layout() reads) to exercise the header-only minimum; got \
             {empty_row_count}. If non-zero, a prior dispatch leaked into the \
             process-global ring before this arm."
        );

        let laid_empty = layout_pane(viewport);
        // Empty → header-only minimum: PADDING + HEADER + 0*ROW + PADDING.
        let expected_min = expected_content_height(0);

        assert_eq!(
            laid_empty.width, viewport.width,
            "[content-height W2] empty-pane layout() width must stay viewport \
             width {}; got {}",
            viewport.width, laid_empty.width
        );
        assert_eq!(
            laid_empty.height, expected_min,
            "[content-height W2] an EMPTY pane (no dispatch in the ring) must return \
             the sensible header-only minimum PADDING({PADDING}) + \
             HEADER_HEIGHT({HEADER_HEIGHT}) + PADDING({PADDING}) = {expected_min} \
             (matching paint(), which draws only the header when no dispatch is \
             captured), never 0 / NaN. RED at HEAD: layout() returns \
             constraints.max.height = {}. Got {}.",
            viewport.height, laid_empty.height
        );
        assert!(
            laid_empty.height > 0.0 && laid_empty.height.is_finite(),
            "[content-height W2] empty-pane height must be a finite positive value \
             (never 0 / NaN); got {}",
            laid_empty.height
        );

        // ─── SEEDED arm: content height = formula AND > the small viewport ───
        //
        // Seed ONE dispatch with a 5-hop path → 5 propagation-path rows, which
        // clearly overflows a 40px viewport (5*18 + 22 + 16 = 128px). The seed
        // emits its SpanEnter/Event/SpanExit records through the production
        // `openapp_trace::__dispatch` path so they land in the SHARED ring.
        const HOPS: usize = 5;
        let _handles = seed_dispatch_with_path(HOPS);

        // PRECONDITION: the seeded dispatch reached the SHARED ring — proven by
        // reading the row count back through `with_current_subscriber` (the
        // exact slot layout() reads), which must now equal HOPS.
        let row_count = ring_row_count();
        assert_eq!(
            row_count, HOPS,
            "[content-height W1] the seeded dispatch must yield exactly {HOPS} \
             propagation-path rows read back from the SHARED ring via \
             with_current_subscriber (the data source paint()/layout() read); got \
             {row_count}. If 0, the seed did not reach the shared slot; if some \
             other count, the seeding topology drifted from panes.rs's \
             synthesized-Event branch — not the layout() under test."
        );

        let laid = layout_pane(viewport);
        let expected = expected_content_height(row_count);

        // (a) WIDTH stays the viewport width (vertical-only scroll).
        assert_eq!(
            laid.width, viewport.width,
            "[content-height W1] layout() width must stay the viewport width \
             {} (vertical-only scroll: content width == viewport width); got {}",
            viewport.width, laid.width
        );

        // (b) HEIGHT equals the content-height formula derived from paint().
        assert_eq!(
            laid.height, expected,
            "[content-height W1] layout() height must be the TRUE content height \
             PADDING({PADDING}) + HEADER_HEIGHT({HEADER_HEIGHT}) + \
             row_count({row_count}) * ROW_HEIGHT({ROW_HEIGHT}) + PADDING({PADDING}) = \
             {expected}, matching how paint() stacks the header + one row per \
             propagation-path span of the most-recent dispatch (capped at \
             MAX_PATH_ROWS={MAX_PATH_ROWS}). RED at HEAD: layout() returns \
             constraints.max.height = {} (fill-the-viewport). Got {}.",
            viewport.height, laid.height
        );

        // (c) The whole point: content OVERFLOWS the small viewport, so an
        //     enclosing scroll_area sees content > viewport → it scrolls.
        assert!(
            laid.height > viewport.height,
            "[content-height W1] content height {} must be strictly GREATER than \
             the viewport height {} so a wrapping scroll_area detects overflow and \
             scrolls. RED at HEAD: layout() == viewport ({}), so content == viewport \
             and the pane never scrolls.",
            laid.height,
            viewport.height,
            viewport.height
        );
    });
}
