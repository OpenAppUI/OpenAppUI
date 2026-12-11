//! **P4.4.4 — production `widget::handle` + `paint::pass` / `layout::pass`
//! step spans (pixel-witness BINDING).**
//!
//! Closes the producer-side gaps that `architectural_debt.md` Entry 3
//! catalogues:
//!   - **F7 producer half** — a production `widget::handle` span per
//!     `Widget::handle` invocation (`dispatch.rs::invoke_handle`),
//!     carrying the target widget id, nested under the live
//!     `event::dispatch::{capture,target,bubble}` sub-span. The Hit-Test
//!     Replay pane walks this chain by NAME (`panes.rs`, `n ==
//!     "widget::handle"`). Pre-card the ONLY `widget::handle` emitter is
//!     the __test-support harness shim (`headless.rs:413`, carrying
//!     `window_id`, one per `on_event`); production emits ZERO.
//!   - **F8** — `paint::pass` (Step 8) relocated into the REAL frame and
//!     `layout::pass` (Step 6) net-new emission, inside `Runtime::tick`'s
//!     `frame` span, restoring the §15.3:5945 three-level
//!     `frame → *::pass → widget::*` parent chain the Frame Flame Graph
//!     collector depth-stacks.
//!
//! ## Pixel-witness doctrine (INDEX §"Test doctrine — pixel-witness
//! BINDING")
//!
//! Every test here (a) drives a **production-shape** frame
//! (`install_devtools` → `WidgetApp::draw`/`Runtime::tick` via the P4.4.0
//! harness, NEVER `open_secondary_window`) and (b) asserts on **collected
//! tree STRUCTURE** (the parent-chain nesting `FrameFlameGraph::collect`
//! returns, or the SpanEnter-record parent chain the `HitTestPane`
//! propagation-path walk keys on) — NEVER on "a span fired". A
//! `records.any(|r| r.name == "widget::handle")` presence check is the
//! exact F10 mechanism-witness this phase exists to ban; the witnesses
//! below assert the NESTING.
//!
//! ## W1 is a PRODUCER-SIDE structure witness, NOT a populated query
//!
//! `HitTestPane::dispatches` (and `HitTestReplay::dispatches`) seed their
//! propagation-path walk ONLY on `r.kind == TraceKind::Event && r.name ==
//! "event::dispatch"` (`panes.rs`), while production emits `event::dispatch`
//! as a `span_enter!` **SpanEnter** (`dispatch.rs:135`). A SpanEnter never
//! matches the Event seed filter, so a production-driven
//! `HitTestReplay::dispatches(&sub)` returns an EMPTY `propagation_path`
//! both pre- AND post-card — the carrier reconciliation that closes that
//! gap is **P4.4.6's** (the named successor; see the card's "F7 carrier
//! reconciliation"). Asserting a non-empty populated query here would be a
//! never-green witness, the exact failure the doctrine targets. W1 instead
//! asserts the structural property THIS card delivers: the production
//! `widget::handle` SpanEnter records nest under the `event::dispatch`
//! SpanEnter (via its `{capture,target,bubble}` sub-spans), verified by a
//! parent-chain walk over the ring's SpanEnter records rooted at
//! `event::dispatch`. P4.4.6b re-asserts the populated query once the
//! carrier gap closes.
//!
//! ## Topology note (load-bearing)
//!
//! In PRODUCTION the `widget::handle` spans are DESCENDANTS of
//! `event::dispatch` (handle opens inside the capture/target/bubble
//! sub-span, which is inside `event::dispatch`). This is the INVERSE of
//! the synthetic shape `p4_16_hit_test_replay_path.rs` builds (where
//! `widget::handle` are ANCESTORS of an `event::dispatch` *Event*). W1
//! walks DOWN-from-`event::dispatch` by finding `widget::handle` SpanEnters
//! whose `.parent` chain leads UP to the `event::dispatch` SpanEnter — the
//! genuine production nesting.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::{FlameWitnessHarness, RingSnapshot};
use common::on_main;

use openapp_devtools::{install_devtools_with, with_current_subscriber, DevToolsConfig};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent};
use openapp_trace::{SpanId, TraceKind};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_paint::{Color, Paint};

use std::collections::HashMap;

// ─── A production-shape root that fills the surface, paints, and HANDLES ─
//
// On `MouseDown` the handler returns `Handled` — so dispatch reaches the
// TARGET phase and `invoke_handle` runs against this widget, emitting one
// production `widget::handle` span nested under
// `event::dispatch::target`. The root also paints an opaque fill so the
// frame's Step-8 paint pass has real work → a `widget::paint` span under
// the new `paint::pass`. The Step-6 layout pass runs one per-root solve →
// a `layout::solve` span (ADR §(g)) under the new `layout::pass`.

struct HandlingRoot;

impl Renderable for HandlingRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for HandlingRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Claim pointer-downs so dispatch's TARGET phase calls
        // `invoke_handle` against us (→ a production `widget::handle`
        // span). Anything else passes (no span obligation difference —
        // `invoke_handle` always wraps the call regardless of result).
        if let UiEvent::MouseDown { .. } = event {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "HandlingRoot"
    }
}

/// Production-shape producer harness: root is a [`HandlingRoot`]; the
/// witnesses read the live ring back via [`RingSnapshot`] /
/// [`with_current_subscriber`] → `FrameFlameGraph::collect`.
fn producer_harness() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = WidgetApp::new(|| WidgetApp::root(HandlingRoot));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ─── shared ring-walk helpers (over SpanEnter records, the property the
//     consumer panes key on) ──────────────────────────────────────────────

/// Take an owned `(id, parent, name)` snapshot of every SpanEnter in the
/// live ring (FIFO). Sufficient to walk parent chains exactly as the
/// consumer panes do (`panes.rs` `collect` / `dispatches`).
fn span_enters() -> Vec<(SpanId, Option<SpanId>, String)> {
    with_current_subscriber(|sub| {
        sub.records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .filter_map(|r| r.id.map(|id| (id, r.parent, r.name.clone())))
            .collect()
    })
    .unwrap_or_default()
}

/// True iff `start`'s `.parent` chain reaches `target` (inclusive of an
/// intermediate hop). Bounded against accidental cycles.
fn chain_reaches(parents: &HashMap<SpanId, Option<SpanId>>, start: SpanId, target: SpanId) -> bool {
    let mut cur = parents.get(&start).copied().flatten();
    let mut hops = 0;
    while let Some(id) = cur {
        if id == target {
            return true;
        }
        if hops > 128 {
            break;
        }
        hops += 1;
        cur = parents.get(&id).copied().flatten();
    }
    false
}

// ════════════════════════════════════════════════════════════════════════
// Witness W1 — `widget::handle` span-nesting structure under
//              `event::dispatch` (F7, production-shape, producer-side).
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: kind=structure-witness; cell=D1 × L5; mechanism=production_widget_handle_spans_nest_under_event_dispatch_phase_subspans — Seam A drives a MouseDown through the step-1 in-tick drain; dispatch::dispatch opens the production event::dispatch SpanEnter + its {capture,target,bubble} sub-spans, and invoke_handle emits a widget::handle SpanEnter nested under the active sub-span. Asserts the SpanEnter parent-chain rooted at event::dispatch REACHES the widget::handle span (the nesting the HitTestPane walk keys on by name), NOT mere presence. Does NOT assert a populated HitTestReplay::dispatches query (RED-by-carrier until P4.4.6).
#[test]
fn production_widget_handle_nests_under_event_dispatch() {
    on_main(|| {
        let mut harness = producer_harness();
        // Warmup: lay out the root so the center MouseDown hit-tests to a
        // widget (non-empty target path → production event::dispatch fires
        // in-tick).
        let _ = harness.tick();

        let before = RingSnapshot::take().expect("subscriber installed");
        // Seam A — drive the MouseDown through the IN-TICK step-1 drain
        // (inside the live `frame` span), so the PRODUCTION
        // `Runtime::dispatch_event → dispatch::dispatch` path runs and
        // emits the production `event::dispatch` SpanEnter + the new
        // `widget::handle` span — NOT the `HeadlessHarness::dispatch_event`
        // `widget::handle` shim (which W1 must never route through).
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        harness.tick_with_events(std::slice::from_ref(&ev));
        let after = RingSnapshot::take().expect("subscriber installed");

        // Sanity: the tick opened a new frame.
        assert!(
            after.frame_enter_delta(&before) >= 1,
            "[P4.4.4 W1] tick_with_events must open a `frame` span"
        );

        let enters = span_enters();
        let parents: HashMap<SpanId, Option<SpanId>> =
            enters.iter().map(|(id, p, _)| (*id, *p)).collect();

        // Locate the production `event::dispatch` SpanEnter (NOT a
        // synthesized Event — the production carrier is a span,
        // dispatch.rs:135). There must be ≥1 from the driven MouseDown.
        let dispatch_ids: Vec<SpanId> = enters
            .iter()
            .filter(|(_, _, n)| n == "event::dispatch")
            .map(|(id, _, _)| *id)
            .collect();
        assert!(
            !dispatch_ids.is_empty(),
            "[P4.4.4 W1] production drive must emit ≥1 `event::dispatch` SpanEnter \
             (dispatch.rs:135); got names={:?}",
            distinct_names(&enters)
        );

        // The structural property THIS card delivers: ≥1 `widget::handle`
        // SpanEnter whose `.parent` chain leads UP to an `event::dispatch`
        // SpanEnter — i.e. the production handle span is correctly NESTED
        // (root→leaf) under `event::dispatch` (via its {capture,target,
        // bubble} sub-span). This is the SpanEnter-record nesting the
        // `HitTestPane::dispatches` name walk (`panes.rs`, `n ==
        // "widget::handle"`) keys on. We assert the NESTING (the rooted
        // parent-chain reaches the span), NOT `records.any(name ==
        // "widget::handle")` (the banned F10 mechanism-witness).
        let nested_handles: Vec<SpanId> = enters
            .iter()
            .filter(|(_, _, n)| n == "widget::handle")
            .map(|(id, _, _)| *id)
            .filter(|hid| {
                dispatch_ids
                    .iter()
                    .any(|did| chain_reaches(&parents, *hid, *did))
            })
            .collect();
        assert!(
            !nested_handles.is_empty(),
            "[P4.4.4 W1] expected ≥1 production `widget::handle` SpanEnter NESTED under an \
             `event::dispatch` SpanEnter (its parent chain reaching event::dispatch via a \
             {{capture,target,bubble}} sub-span). Pre-card the walk collects ZERO (production \
             emits no `widget::handle`; only the headless.rs:413 shim, which this drive does NOT \
             route through). enters={:?}",
            distinct_names(&enters)
        );

        // Confirm the intermediate hop IS a dispatch phase sub-span (the
        // {capture,target,bubble} layer) — the precise §15.3 nesting, not
        // an accidental direct parent. The handle's immediate parent must
        // be one of the three phase sub-spans, which in turn parents to
        // `event::dispatch`.
        let phase_sub = |n: &str| {
            n == "event::dispatch::capture"
                || n == "event::dispatch::target"
                || n == "event::dispatch::bubble"
        };
        let name_of: HashMap<SpanId, String> =
            enters.iter().map(|(id, _, n)| (*id, n.clone())).collect();
        let through_phase_subspan = nested_handles.iter().any(|hid| {
            parents
                .get(hid)
                .copied()
                .flatten()
                .and_then(|p| name_of.get(&p))
                .map(|n| phase_sub(n))
                .unwrap_or(false)
        });
        assert!(
            through_phase_subspan,
            "[P4.4.4 W1] the production `widget::handle` span's immediate parent must be an \
             `event::dispatch::{{capture,target,bubble}}` sub-span (the §15.3 phase layer). \
             enters={:?}",
            distinct_names(&enters)
        );
    });
}

/// W1 negative-control: the production drive must NOT route through the
/// `HeadlessHarness::dispatch_event` `widget::handle` SHIM (which carries
/// `window_id`, not the §15.3 `widget` key). Seam A goes through
/// `Runtime::tick`'s step-1 drain → `Runtime::dispatch_event` →
/// `dispatch::dispatch`, which has NO `window_id` shim. We assert no
/// `widget::handle` SpanEnter carrying a `window_id` field appears from
/// the Seam-A drive — so the production span and the harness shim stay
/// distinct emitters (C1 / AC10). P4.4.5 / F9: the production
/// `widget::handle` now carries `widget` (the §15.3:5920 contract key,
/// reconciled from `widget_id`); the shim still carries `window_id` (the
/// per-window seam, left untouched).
//
// SEAM-TEST-TAXONOMY: kind=structure-witness; cell=D1 × L5; mechanism=seam_a_production_drive_emits_widget_id_handle_not_window_id_shim
#[test]
fn seam_a_drive_does_not_emit_window_id_handle_shim() {
    on_main(|| {
        let mut harness = producer_harness();
        let _ = harness.tick();
        let ev = {
            let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
            openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
                __w606_size.width / 2.0,
                __w606_size.height / 2.0,
            ))
            .build()
        };
        harness.tick_with_events(std::slice::from_ref(&ev));

        // P4.4.5 / F9: the production `widget::handle` now carries the
        // §15.3:5920 contract key `widget` (reconciled from `widget_id`).
        let (with_widget_id, with_window_id) = with_current_subscriber(|sub| {
            let mut w_id = 0usize;
            let mut win_id = 0usize;
            for r in sub.records() {
                if r.kind == TraceKind::SpanEnter && r.name == "widget::handle" {
                    if r.fields.iter().any(|(k, _)| k == "widget") {
                        w_id += 1;
                    }
                    if r.fields.iter().any(|(k, _)| k == "window_id") {
                        win_id += 1;
                    }
                }
            }
            (w_id, win_id)
        })
        .expect("subscriber installed");

        assert!(
            with_widget_id >= 1,
            "[P4.4.4 W1-neg] Seam A drive must emit ≥1 production `widget::handle` carrying a \
             `widget` field (dispatch.rs invoke_handle; §15.3:5920 contract key, P4.4.5/F9)"
        );
        assert_eq!(
            with_window_id, 0,
            "[P4.4.4 W1-neg] Seam A drive must NOT route through the `dispatch_event` \
             `widget::handle` shim (window_id field). The production span and the harness shim \
             are distinct emitters (C1/AC10)."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness W2 — flame-graph step-bar parent chain (F8, production-shape).
//   frame → paint::pass → widget::paint  AND  frame → layout::pass →
//   layout::solve  (ADR §(g); depth ≥ 3 in the collected tree).
// ════════════════════════════════════════════════════════════════════════

/// Collect bars from the live ring via the REAL producer-fed
/// `FrameFlameGraph::collect` (NOT synthesized records — the F10
/// anti-pattern). Returns `(name, id, parent)` triples.
fn collect_bars() -> Vec<(String, SpanId, Option<SpanId>)> {
    with_current_subscriber(|sub| {
        let graph = openapp_devtools::panes::FrameFlameGraph { frame_window: 2 };
        graph
            .collect(sub)
            .into_iter()
            .map(|b| (b.name, b.id, b.parent))
            .collect()
    })
    .unwrap_or_default()
}

/// True iff the collected `bars` contain a `child`-named bar whose parent
/// is a `mid`-named bar whose parent is a `top`-named bar — the exact
/// three-level chain `top → mid → child` resolved through the returned
/// bars' own `id`/`parent` (the depth the renderer P4.4.1 stacks).
fn has_three_level_chain(
    bars: &[(String, SpanId, Option<SpanId>)],
    top: &str,
    mid: &str,
    child: &str,
) -> bool {
    let name_of: HashMap<SpanId, String> = bars.iter().map(|(n, id, _)| (*id, n.clone())).collect();
    let parent_of: HashMap<SpanId, Option<SpanId>> =
        bars.iter().map(|(_, id, p)| (*id, *p)).collect();
    bars.iter()
        .filter(|(n, _, _)| n == child)
        .any(|(_, _, child_parent)| {
            let Some(mid_id) = child_parent else {
                return false;
            };
            if name_of.get(mid_id).map(String::as_str) != Some(mid) {
                return false;
            }
            let Some(Some(top_id)) = parent_of.get(mid_id).copied() else {
                return false;
            };
            name_of.get(&top_id).map(String::as_str) == Some(top)
        })
}

// SEAM-TEST-TAXONOMY: kind=structure-witness; cell=D1 × L5; mechanism=production_step_spans_restore_frame_paint_pass_widget_paint_three_level_chain — a real frame via Runtime::tick opens the frame span, the layout::pass (Step 6) + paint::pass (Step 8) spans inside it, and the per-widget widget::paint spans + the ADR §(g) per-root layout::solve span under those; FrameFlameGraph::collect returns bars in which widget::paint→paint::pass→frame and layout::solve→layout::pass→frame resolve through the bars' own id/parent (depth ≥ 3). Asserts the collected-tree STRUCTURE, not the emit.
#[test]
fn production_step_spans_restore_three_level_frame_chain() {
    on_main(|| {
        let mut harness = producer_harness();
        // Drive ≥2 full frames so `collect` (frame_window=2) has at least
        // one COMPLETED frame whose `*::pass` + `widget::*` descendants are
        // all present (SpanEnter + SpanExit landed).
        let _ = harness.tick();
        // Warm idle frames skip widget paint. Make the observed frame dirty
        // so the witness actually requests the paint chain it inspects.
        harness
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime")
            .mark_root_paint_dirty_window_scoped();
        let _ = harness.tick();

        let bars = collect_bars();
        let names: Vec<&str> = bars.iter().map(|(n, _, _)| n.as_str()).collect();

        // (a) frame → paint::pass → widget::paint  (depth ≥ 3).
        assert!(
            has_three_level_chain(&bars, "frame", "paint::pass", "widget::paint"),
            "[P4.4.4 W2] collected tree must contain the three-level chain \
             `frame → paint::pass → widget::paint` (the §15.3:5945 restoration). Pre-card \
             `widget::paint` parents DIRECTLY to `frame` (depth 2, no `paint::pass`). \
             collected names={names:?}"
        );

        // (b) frame → layout::pass → layout::solve  (depth ≥ 3).
        //
        // **P4.15.17 re-anchor (ADR §(g)).** The per-widget `widget::layout`
        // span is RETIRED; under one-solve-per-root the layout-phase span on
        // the layout::pass chain is the per-root `layout::solve` span (always
        // emitted, even on a nothing-dirty skip). The per-node `layout::commit`
        // spans ALSO chain `frame → layout::pass → layout::commit` on a cold
        // (non-skipped) frame, but a steady root's warm frames skip the commit
        // walk — `layout::solve` is the robust always-present layout link, so
        // the three-level chain restoration is asserted through it. (Per-node
        // commit-bar attribution is gated by the per-node-attribution fixture
        // `seam_p415_devtools_per_node_attribution`.)
        assert!(
            has_three_level_chain(&bars, "frame", "layout::pass", "layout::solve"),
            "[P4.4.4 W2] collected tree must contain the three-level chain \
             `frame → layout::pass → layout::solve` (ADR §(g) layout-phase link). \
             collected names={names:?}"
        );

        // The `*::pass` bars themselves are present and parent to `frame`
        // (the step-row layer the renderer derives a depth row from).
        let frame_ids: Vec<SpanId> = bars
            .iter()
            .filter(|(n, _, _)| n == "frame")
            .map(|(_, id, _)| *id)
            .collect();
        for pass in ["paint::pass", "layout::pass"] {
            let pass_under_frame = bars
                .iter()
                .filter(|(n, _, _)| n == pass)
                .any(|(_, _, p)| p.map(|pid| frame_ids.contains(&pid)).unwrap_or(false));
            assert!(
                pass_under_frame,
                "[P4.4.4 W2] the `{pass}` step bar must have a `frame` parent. names={names:?}"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness W3 — no-subscriber budget (cost-witness).
//
// Per the card (§Tests W3): "A micro-benchmark is NOT required... The
// honest witness here is structural: a code-reading note in the impl doc
// confirming the macro short-circuit (openapp-trace/src/lib.rs:161,239)
// plus the workspace-root soak ship-gate (tests/p0_14_phase0_soak.rs)
// staying GREEN. Do not over-engineer this into a flaky timing test."
//
// A RUNTIME no-subscriber assertion is NOT viable in this devtools test
// binary: `install_devtools` installs the DevToolsSubscriber into the
// PROCESS-GLOBAL trace slot (`subscriber.rs:123` AtomicPtr +
// `subscriber.rs:206` OnceLock — first-call-wins, process-wide), so once
// W1/W2 (or any sibling test in this binary) installs it, `is_active()` is
// true for the whole process — an order-dependent, flaky condition. W3 is
// therefore discharged as the card prescribes: the impl-doc code-reading
// note + the GREEN soak gate. The three new sites
// (dispatch.rs::invoke_handle widget::handle; runtime.rs Step 6
// layout::pass; runtime.rs Step 8 paint::pass) each use only `span_enter!`
// / `span_exit!`, which guard their bodies behind `if is_active()` and
// otherwise return a placeholder id (`openapp-trace/src/lib.rs:161,179,239,
// 250`) — so with no subscriber each adds exactly one atomic-load-plus-
// branch and no allocation / no field computation (§15.1 ~3ns/emit budget,
// ARCH:5622). See the impl doc for the full reading.

// ─── diagnostics ─────────────────────────────────────────────────────────

/// Distinct SpanEnter names (for assertion failure messages).
fn distinct_names(enters: &[(SpanId, Option<SpanId>, String)]) -> Vec<String> {
    let mut v: Vec<String> = enters.iter().map(|(_, _, n)| n.clone()).collect();
    v.sort();
    v.dedup();
    v
}
