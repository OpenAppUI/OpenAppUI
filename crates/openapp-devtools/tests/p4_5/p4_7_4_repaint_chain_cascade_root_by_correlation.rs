// P4.7.4 (LANDED): un-quarantined by the P4.7.4 maker. The card §3 Step-4
// structural accessor `RepaintChainPaneWidget::reconstructed_chain_detailed()
// -> Vec<ReconstructedRow>` (the correlation-reconstructed chain the pane
// painted, mirroring `FrameFlameGraphPane::painted_bars_detailed`) + the
// `ReconstructedRow` type now exist, so this witness compiles + runs
// RED→GREEN against the real pane. The prior `#![cfg(any())]` quarantine
// (which compiled the file out while the accessor was absent) is removed.
//! P4.7.4 — AP#15 RED structure-witness (AC-1): the **Repaint Chain** pane
//! must reconstruct the `effect::run` / `event::dispatch` **cascade root**
//! for a clicked `widget::paint` BY CORRELATION — Edge A (dirty-attribution
//! `widget::paint` → `signal::set`) then Edge B (that `signal::set`'s REAL
//! within-step parent → the cascade root) — NOT by a literal parent walk
//! from `widget::paint` (which on a production frame reaches only
//! `paint::pass → frame` and can NEVER bridge cross-step).
//!
//! ARCH §15.5 (live L6081, as amended by P4.7.0 to the correlation model):
//! "For a clicked `widget::paint`, surface the `effect::run` or
//! `event::dispatch` cascade root that started this repaint …". PLAN §8.5
//! #40 (L1528): `widget::paint(text) ← derived::recompute ← signal::set ←
//! event::dispatch(button)`.
//!
//! # The card this proves (P4.7.4, AC-1 — the correlation arm)
//!
//! P4.7.4 replaces `DirtyDiff::walk_ancestors`' pure parent walk
//! (`panes.rs:692-761`) with a **correlation** reconstruction (or adds a
//! sibling `reconstruct_repaint_chain`), and exposes the reconstructed
//! chain the pane painted through a NEW `#[cfg(any(test, feature =
//! "widget-body"))]` structural accessor
//! `RepaintChainPaneWidget::reconstructed_chain_detailed()` (card §3
//! Step 4, mirroring `FrameFlameGraphPane::painted_bars_detailed`). Each
//! `ReconstructedRow` carries the span `name`, the `is_cascade_root` flag
//! (true on the terminal `effect::run`/`event::dispatch` row), and which
//! correlation edge reached it. THIS witness reads that accessor and
//! asserts the cascade-root row is present — reached by correlation, on a
//! REAL driven frame.
//!
//! # Why this is QUARANTINED (`#![cfg(any())]`) and not live-RED
//!
//! The band-aid-immune AC-1 observable is the pane's RENDERED reconstructed
//! chain (per the pixel-witness BINDING — assert the painted structure, NOT
//! a data-layer return value, and NOT a re-derivation of the walk in the
//! test). At HEAD the pane exposes NO accessor for the rendered chain's
//! span NAMES — only a private `last_chain_spans: RefCell<Vec<SpanId>>`
//! (`repaint_chain.rs:218`) of bare ids. The accessor that exposes the
//! reconstructed chain (with names + cascade-root flag) is THIS CARD's
//! Step-4 deliverable; it does not exist on main, so a witness that reads
//! it cannot COMPILE. Per the phase doctrine (same shape as the 6 other
//! not-yet-shipped 4.7 witnesses — e.g. `p4_7_7_chrome_json_surface.rs`)
//! this file is `#![cfg(any())]`-quarantined with its full intended body
//! ready; the maker un-gates it when the accessor lands.
//!
//! (Why not pin the witness to the EXISTING public `DirtyDiff::walk_ancestors`
//! so it compiles and runs live-RED today? Because the card §3 Step 1 lets
//! the maker green AC-1 EITHER by changing `walk_ancestors` in place OR by
//! adding a NEW `reconstruct_repaint_chain` and leaving `walk_ancestors` as
//! the pure parent walk. A witness asserting on `walk_ancestors` reaching a
//! cross-step cascade root could therefore be left structurally UN-greenable
//! by a conforming impl — a greenability trap. Asserting on the pane's
//! reconstructed-chain accessor — the rendered output the card commits to —
//! is greenable by EITHER impl route, and is the rendered fact the BINDING
//! requires. So we quarantine on that accessor rather than couple to a data
//! method the impl may bypass.)
//!
//! # Why RED-for-the-right-reason once un-gated (the documented spec-gap, F1)
//!
//! This witness drives a PRODUCTION-SHAPE frame where the cascade root is a
//! genuine CROSS-STEP SIBLING of `widget::paint` (the distinguishing case
//! AC-1 demands, NOT the degenerate SC-7 self-flag case): the button
//! handler writes the dirty-source `signal::set` INSIDE step-1
//! `event::dispatch` (via the `tick_with_events` Seam-A drain), so that
//! write's REAL within-step parent is the `event::dispatch` span — a
//! sibling sub-tree of the step-8 `widget::paint` under one `frame`
//! (`event::dispatch` opens+closes in step 1 `dispatch.rs:139-186`;
//! `widget::paint` opens in step 8 `runtime.rs:6470`). A pure parent walk
//! from `widget::paint` reaches ONLY `widget::paint → paint::pass → frame`
//! and never names a cascade-root kind. So at HEAD (were the accessor to
//! exist over the unchanged walk) the reconstructed chain would carry NO
//! `is_cascade_root` row ⇒ the assertion FAILS. It goes GREEN only when the
//! pane reconstructs the cascade root by correlation (Edge A then Edge B)
//! and surfaces the `event::dispatch`/`effect::run` terminal row.
//!
//! # Band-aid immunity (why this is not a proxy / not vacuous)
//!
//!  - It asserts the RENDERED reconstructed chain (the accessor returns what
//!    `paint()` actually built and the user sees), never "a span fired",
//!    never a `NextWake`/trace-fired/return-value proxy.
//!  - The cascade root it requires is a CROSS-STEP sibling reachable ONLY by
//!    correlation; the degenerate self-flag case (dirty write fires DURING
//!    paint, so paint itself carries `signal_id` — what SC-7 pins) is
//!    explicitly excluded by writing the signal in the dispatch handler, not
//!    in `paint()`. A pure-parent-walk band-aid cannot satisfy it.
//!  - A non-vacuity guard proves the production drive actually landed a
//!    cross-step `event::dispatch`/`effect::run` span carrying the dirty
//!    write (so a "no cascade root in the ring" FAIL can't masquerade as the
//!    spec FAIL).
//!  - It pins the target `widget::paint` span via `RepaintChainPaneWidget::pin`
//!    so the pane deterministically reconstructs THAT paint's chain (not an
//!    auto-show/in-flight paint), making the rendered-chain read deterministic.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::panes::DirtyDiff;
use openapp_devtools::{
    install_devtools_with,
    with_current_subscriber,
    DevToolsConfig,
    // P4.7.4 Step-4 deliverables (landed by P4.7.4 — this file is
    // un-quarantined now they exist):
    ReconstructedRow,
    RepaintChainPaneWidget,
};
use openapp_geo::WidgetId;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, SpanId, TraceKind};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use std::num::NonZeroU64;

// ════════════════════════════════════════════════════════════════════════
//  A production-shape inspected root whose DISPATCH handler writes the
//  dirty-source signal (NOT its paint). The write therefore parents to the
//  step-1 `event::dispatch` span — a CROSS-STEP cascade root that is a
//  SIBLING of the step-8 `widget::paint`, reachable only by correlation.
//  (Contrast the AC-2 sister witness `…preceding_writes…`, whose root
//  writes DURING paint — the degenerate self-flag case.)
// ════════════════════════════════════════════════════════════════════════

struct DispatchWritesRoot {
    /// Written INSIDE the event handler (step-1 `event::dispatch`), so its
    /// `signal::set` Event's within-step parent is the `event::dispatch`
    /// span — the cross-step cascade root for the repaint it triggers.
    dirty_src: Signal<u32>,
}

impl DispatchWritesRoot {
    fn new() -> Self {
        Self {
            dirty_src: Signal::new(0u32),
        }
    }
}

impl Renderable for DispatchWritesRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read the dirty source so the paint is a genuine reader of the
        // written signal (the §15.5 "this paint depends on that write"
        // edge), and fill so the paint pass has real work. We READ here,
        // we do NOT write — the write happens in `handle` (cross-step).
        let _ = self.dirty_src.peek();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for DispatchWritesRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Write the dirty-source signal INSIDE the dispatch handler. Driven
        // through `tick_with_events` (Seam A's step-1 drain), this
        // `signal::set` Event's within-step parent is the live
        // `event::dispatch` span — the cross-step cascade root. Mark
        // Handled so the production dispatch path treats it as a real
        // interaction (and a repaint is scheduled).
        let next = self.dirty_src.peek().wrapping_add(1);
        self.dirty_src.set(next);
        EventResult::Handled
    }

    fn type_name(&self) -> &'static str {
        "DispatchWritesRoot"
    }
}

const REPAINT_CHAIN_PANE: &str = "RepaintChainPaneWidget";

/// Sum of the `fill_pixel_count` the runtime attributed to the
/// `RepaintChainPaneWidget` paint body over records since `baseline` —
/// proves the pane actually drew pixels through the production runtime walk
/// (a non-vacuity floor: a blank pane would make the structural read
/// meaningless). Mirrors the AC-2 sister witness's `repaint_chain_fill_since`.
fn repaint_chain_fill_since(harness: &HeadlessHarness<WidgetApp>, baseline: usize) -> u64 {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .filter_map(|r| {
                let wid = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let fill = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| {
                        if k == "fill_pixel_count" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })
                    .unwrap_or(0);
                let w = arena.get(WidgetId::from_raw(wid))?;
                (w.type_name() == REPAINT_CHAIN_PANE).then_some(fill)
            })
            .sum()
    })
    .unwrap_or(0)
}

/// Borrow the root `RepaintChainPaneWidget` from a pane-root harness's live
/// arena (mirrors p4_4_6b's `with_pane` downcast + the W3 sister witness).
/// The pane-render harness's App root IS the pane, so the runtime root
/// downcasts to it — this is how the structural accessor is read AFTER the
/// pane was moved into `WidgetApp::new` (the pane is not held by the test).
fn with_repaint_chain_pane<R>(
    harness: &HeadlessHarness<WidgetApp>,
    f: impl FnOnce(&RepaintChainPaneWidget) -> R,
) -> R {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<RepaintChainPaneWidget>()
        .expect("the pane-render harness root IS a RepaintChainPaneWidget");
    f(pane)
}

// AP#15 RED structure-witness for P4.7.4 (AC-1). RED at HEAD (once un-gated
// over the unchanged pure-parent walk): the reconstructed chain for a
// cross-step cascade carries NO `is_cascade_root` row — the parent walk
// from `widget::paint` reaches only `paint::pass → frame`. GREEN only when
// the pane reconstructs the cascade root by correlation (Edge A → Edge B)
// and the accessor surfaces the terminal `event::dispatch`/`effect::run`
// row.
#[test]
fn repaint_chain_pane_reconstructs_cascade_root_by_correlation_on_real_frame() {
    on_main(|| {
        // ─── (1) PRODUCER: drive a production-shape frame whose dirty
        //     `signal::set` is written in the DISPATCH handler (step 1), so
        //     the cascade root (`event::dispatch`) is a CROSS-STEP sibling
        //     of the step-8 `widget::paint` — reachable only by correlation.
        let _ = install_devtools_with(DevToolsConfig::default());
        let producer_app = WidgetApp::new_once(|| WidgetApp::root(DispatchWritesRoot::new()));
        let mut producer: HeadlessHarness<WidgetApp> = {
            let __w606_mount_app = producer_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = producer.tick(); // warmup layout
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        // Seam A: the event hits the step-1 in-frame drain → real
        // `event::dispatch` span; the handler's `signal::set` parents to it.
        producer.tick_with_events(std::slice::from_ref(&ev));
        let _ = producer.tick(); // the repaint frame: widget::paint reads the written signal

        // Resolve the target `widget::paint` span we will pin the pane to.
        let target: Option<SpanId> =
            with_current_subscriber(|sub| DirtyDiff.most_recent_paint_span(sub)).unwrap_or(None);
        let target = target.expect(
            "[P4.7.4 AC-1 non-vacuity] the production drive must land a widget::paint span \
             in the shared ring (the chain target). Got none — the harness/drive is broken.",
        );

        // Non-vacuity: the ring must actually carry a CROSS-STEP cascade
        // root (an `event::dispatch`/`effect::run` SpanEnter) whose sub-tree
        // emitted a `signal::set` — i.e. the dirty write is parented to the
        // cascade root, NOT to the paint span (the distinguishing AC-1
        // case). A FAIL here means "no cross-step cascade in the ring",
        // which must NOT be mistaken for the spec FAIL below.
        let cascade_root_carries_write = with_current_subscriber(|sub| {
            // span_id -> parent, for every span, so we can walk the dirty
            // write's WITHIN-STEP parent chain (the §15.5 Edge B). The
            // handler's `signal::set` parents to `event::dispatch::target`
            // (the innermost open dispatch sub-span), a CHILD of
            // `event::dispatch` — so the write is in the cascade root's
            // SUB-TREE, reached by walking the chain (not by the direct
            // parent). This matches this guard's own "whose sub-tree
            // emitted a signal::set" intent + the real production topology.
            let parent_of: std::collections::HashMap<SpanId, Option<SpanId>> = sub
                .records()
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .filter_map(|r| r.id.map(|id| (id, r.parent)))
                .collect();
            let name_of: std::collections::HashMap<SpanId, String> = sub
                .records()
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .filter_map(|r| r.id.map(|id| (id, r.name.clone())))
                .collect();
            let reaches_cascade_root = |start: SpanId| -> bool {
                let mut cur = Some(start);
                let mut seen: std::collections::HashSet<SpanId> = std::collections::HashSet::new();
                while let Some(id) = cur {
                    if !seen.insert(id) {
                        break;
                    }
                    if let Some(name) = name_of.get(&id) {
                        if name == "event::dispatch" || name == "effect::run" {
                            return true;
                        }
                    }
                    cur = parent_of.get(&id).copied().flatten();
                }
                false
            };
            // any signal::set whose within-step parent chain reaches a
            // cascade-root span?
            sub.records()
                .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
                .any(|r| r.parent.map(reaches_cascade_root).unwrap_or(false))
        })
        .unwrap_or(false);
        assert!(
            cascade_root_carries_write,
            "[P4.7.4 AC-1 non-vacuity] the production drive must land a CROSS-STEP cascade root \
             (an `event::dispatch`/`effect::run` span) whose sub-tree emitted the dirty \
             `signal::set` — the sibling-of-paint topology AC-1 requires (NOT the degenerate \
             write-during-paint case). The ring carries no such cascade root; the drive is broken, \
             not the pane."
        );

        // ─── (2) RENDER: paint the real RepaintChainPaneWidget over the
        //     SAME shared ring, PINNED to the target paint span so the
        //     reconstruction is deterministic (not auto-show/in-flight).
        let pane = RepaintChainPaneWidget::new();
        pane.pin(target); // card §3 — needs the 4-a pin to fix the target deterministically
        let pane_app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
        let mut pane_harness: HeadlessHarness<WidgetApp> = {
            let __w606_mount_app = pane_app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = pane_harness.tick(); // layout
        let baseline = with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);
        let _ = pane_harness.tick(); // paint commit

        // The pane drew real pixels through the runtime (measured) — a floor
        // that makes the structural read meaningful.
        let pane_fill = repaint_chain_fill_since(&pane_harness, baseline);
        assert!(
            pane_fill >= 1,
            "[P4.7.4 AC-1 non-vacuity] the RepaintChainPaneWidget must paint real pixels through \
             the production runtime walk; runtime-measured fill_pixel_count was {pane_fill}. A \
             zero fill means the pane never rendered (harness broken), masking the real RED reason."
        );

        // ─── (3) ACCEPTANCE (rendered fact): read the reconstructed chain
        //     the pane PAINTED (the P4.7.4 §3 Step-4 structural accessor)
        //     and assert it reaches the cross-step cascade root by
        //     correlation. The accessor returns what `paint()` built — what
        //     the user sees — so this is a rendered-output assertion, not a
        //     re-derivation in the test.
        let chain: Vec<ReconstructedRow> =
            with_repaint_chain_pane(&pane_harness, |pane| pane.reconstructed_chain_detailed());

        // (3a) The reconstruction must include the target paint and reach a
        //      terminal cascade-root row flagged `is_cascade_root`, named
        //      `event::dispatch` or `effect::run` — reached via correlation
        //      (Edge A then Edge B), NOT via `widget::paint`'s parent chain.
        let reaches_paint = chain.iter().any(|r| r.id == target);
        assert!(
            reaches_paint,
            "[ARCH §15.5 L6081 — AC-1] the reconstructed Repaint Chain must START from the pinned \
             widget::paint span#{} (the clicked paint). Reconstructed chain = {:?}",
            target.as_u64(),
            chain
                .iter()
                .map(|r| (r.name.clone(), r.is_cascade_root))
                .collect::<Vec<_>>()
        );

        let cascade_root_reached = chain
            .iter()
            .any(|r| r.is_cascade_root && (r.name == "event::dispatch" || r.name == "effect::run"));
        assert!(
            cascade_root_reached,
            "[ARCH §15.5 L6081 / PLAN §8.5 #40 — AC-1] the RepaintChain pane must reconstruct the \
             `effect::run`/`event::dispatch` CASCADE ROOT for the clicked widget::paint BY \
             CORRELATION — Edge A (dirty-attribution widget::paint→signal::set) then Edge B (that \
             signal::set's real within-step parent → the cascade root). Drove a production frame \
             whose dirty `signal::set` is parented to a CROSS-STEP `event::dispatch` span (a \
             sibling of the paint, NOT on its parent chain), pinned the pane to that paint, painted \
             it through the production runtime walk, and read the reconstructed chain it rendered. \
             The chain carries NO `is_cascade_root` row named event::dispatch/effect::run — the \
             pane's pure parent walk from widget::paint reached only `paint::pass → frame` and \
             could not bridge cross-step. Reconstruct via the dirty-attribution edge + within-step \
             parent (P4.7.4 §3 Step 1) to green this. Reconstructed chain = {:?}",
            chain
                .iter()
                .map(|r| (r.name.clone(), r.is_cascade_root))
                .collect::<Vec<_>>()
        );

        // (3b) Honesty check: the cascade-root row must NOT be the pinned
        //      widget::paint itself (that would be the degenerate self-flag
        //      case, not a real cross-step cascade root). The terminal
        //      cascade root is a SIBLING of paint, reached by correlation.
        let cascade_root_is_not_paint = chain
            .iter()
            .filter(|r| r.is_cascade_root)
            .all(|r| r.id != target && r.name != "widget::paint");
        assert!(
            cascade_root_is_not_paint,
            "[P4.7.4 AC-1 honesty] the reconstructed cascade root must be a CROSS-STEP sibling of \
             the clicked widget::paint (event::dispatch/effect::run), never the paint span itself \
             — a paint-as-cascade-root row would be the degenerate self-flag case, not the \
             correlation reconstruction §15.5 mandates. Reconstructed chain = {:?}",
            chain
                .iter()
                .map(|r| (r.name.clone(), r.id.as_u64(), r.is_cascade_root))
                .collect::<Vec<_>>()
        );
    });
}
