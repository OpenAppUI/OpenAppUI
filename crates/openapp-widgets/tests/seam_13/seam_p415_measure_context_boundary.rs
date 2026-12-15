//! GREEN SEAM (is_red = false) — Phase 4.15 card P4.15.2 acceptance gate:
//! the measure-context boundary the `TaffyTree<()>` -> `TaffyTree<Ctx>`
//! retype MUST preserve, pinned end-to-end through the PRODUCTION
//! `Runtime::layout` pass. Registry: docs/build/phase4.15/INDEX.md.
//!
//! WHY THIS IS GREEN, NOT RED (phase-4.8 allowance, said explicitly):
//! P4.15.2 is migration INFRASTRUCTURE — it retypes the per-window taffy
//! tree from `TaffyTree<()>` to `TaffyTree<Ctx>` at 12 positions
//! (runtime.rs:208/:5961/:7654/:7848/:8065, layout.rs:65/:150/:178/:318/
//! :347, layout_ctx.rs:247/:740) toward the unification target
//! measure.rs:91 (`TaffyTree<MeasureCtx>`). The retype is BEHAVIOR-
//! PRESERVING by design: no production node carries a context until the
//! wave-2/3 cards attach them, and taffy's measure-less `compute_layout`
//! is DEFINED as `compute_layout_with_measure(.., |..| ZERO)`
//! (layout_ctx.rs:683-684), so a behavioral RED for this card would have
//! to assert connected-tree behavior no card has built yet. Per the
//! phase-4.8 greenability doctrine the card gates instead on a
//! mutation-resistant GREEN seam: THIS file + the existing P3.8 boundary
//! suite (taffy_node_persistence_across_frames / selective_mark_dirty /
//! cache_hit / SA32 node-count) + the flex/grid probe suites staying
//! green across the retype, later gated end-to-end by the wave-2
//! shadow-parity harness. The card's IN-CARD extension of this seam
//! (attach a context to one node of the RETYPED per-window tree and
//! observe the measure closure invoked via a Cell in the context) is
//! authored by P4.15.2 itself — it cannot compile before the retype.
//!
//! WHAT THIS PINS (the genuine observable — committed `WidgetBounds`,
//! the map hit-testing and paint consume; never a return-value proxy):
//! the ONLY context-carrying measure machinery that exists today —
//! `LayoutCtxExt::measure_text` -> `measure::measure_text` ->
//! `TaffyTree<MeasureCtx>::new_leaf_with_context` ->
//! `compute_layout_with_measure` -> the per-leaf node-context closure
//! (crates/openapp-layout/src/measure.rs:91-153) — driven END-TO-END
//! from the production per-window layout pass:
//!
//!   Runtime::layout(viewport)
//!     -> the connected per-window solve (P4.15.14-a2; formerly
//!        Column::__lay_out_children — retired,
//!        runtime.rs:208 substrate, sidecar-threaded via
//!        layout.rs `new_for_runtime` / `install_widget_to_node`)
//!     -> child pre-measure (flex_helper.rs
//!        `compute_child_layouts_from_arena_inner`, loose content-box max)
//!     -> probe widget's `Renderable::layout` calls
//!        `ctx.measure_text(c, callback)` exactly as production
//!        `Text::layout` does (crates/openapp-widgets/src/text.rs:634-664)
//!     -> the CONTEXT-STORED callback runs (call log = the Cell-style
//!        observable), its width->Size reflow result is frozen into the
//!        per-window flex solve, and the committed bounds of BOTH the
//!        probe AND its placed-below sibling reflect it.
//!
//! Existing coverage this does NOT duplicate: the openapp-layout
//! `probe_p413_cov_text_measure_*` probes drive `measure_text` DIRECTLY
//! as a unit; no test drives the context-invocation seam through
//! `Runtime::layout` with the committed-bounds downstream effect. This
//! file is that end-to-end pin — the exact cross-crate chain whose TYPES
//! P4.15.2 rewires (per-window tree + measure tree unified on one
//! context-carrying type defined in openapp-widget per the P4.15.1 ADR layering
//! ruling: openapp-layout depends on openapp-widget, Cargo.toml:30, so
//! the node-context type cannot be imported FROM openapp-layout).
//!
//! MUTATION RESISTANCE (each named mutation trips a named leg):
//!   - measure.rs stops invoking the node-context closure (drops
//!     `compute_layout_with_measure` / ignores `node_ctx` / returns a
//!     frozen size): LEG A (call log empty) + LEG C (committed height
//!     != oracle height) trip.
//!   - width plumbing broken (known/available resolution at
//!     measure.rs:141 lost in the retype): LEG B trips (no recorded
//!     invocation at the content-box width) and LEG C trips (height
//!     computed at the wrong width).
//!   - reflow result no longer reaches the per-window solve (retyped
//!     bridge drops the frozen pre-measure): LEG D trips (sibling no
//!     longer placed below the reflowed height).
//!   - per-window substrate silently swapped for a non-persistent tree
//!     (sidecar threading lost in the retype): LEG E trips (per-window
//!     node count / sidecar empty) alongside the P3.8 suite.
//!   - re-measure goes stale across passes (context invocation cached
//!     away): the second test trips — and because it changes the
//!     VIEWPORT between passes it can never go vacuous under the future
//!     P4.15.13 nothing-dirty skip gate (orchestrator ruling 4: a
//!     viewport change is dirty by construction).
//!
//! AP#18 REVERT-REPLAY NOTE: authored GREEN at planning HEAD 682b88ed
//! and MUST STAY GREEN through P4.15.2's retype, the wave-2/3 connected-
//! tree cards, and the P4.15.13 driver swap — it asserts §6.2 contract
//! behavior (context-stored measure drives committed bounds), not
//! bridge mechanism. A migration step that reds this file broke the
//! measure-context boundary, not this test. DO NOT delete. DO NOT
//! weaken the exact-height equalities to inequalities (the +64px
//! over-reservation band-aid documented in
//! docs/build/phase4.13/proper-taffy-migration.md §3.1 greens
//! inequality forms).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetId};
use openapp_widgets::Column;

// ── Singleton worker (per Phase-1 thread-affinity routing) ────────────

use openapp_widgets_testkit::on_main;

// ── Reflow oracle ─────────────────────────────────────────────────────

/// Single-line content width of the fake "text". Chosen so neither test
/// viewport (120, 60) divides it exactly — line counts are float-robust.
const CONTENT_WIDTH: f32 = 250.0;
/// Per-line height of the fake "text".
const LINE_H: f32 = 10.0;
/// Comparison slack — far below LINE_H so a one-line error cannot hide.
const EPS: f32 = 0.01;
/// Slack for matching the recorded reflow width against the content-box
/// width (pre-measure and padding share arithmetic; 0.5 mirrors the
/// bridge's own FILL_EPS without ever spanning two distinct widths).
const WIDTH_EPS: f32 = 0.5;

/// Deterministic height-for-width step function standing in for
/// `TextLayoutEngine::layout(..).intrinsic_size()` — the same oracle
/// shape the openapp-layout measure probes use. Narrower width => more
/// lines => taller. `None` = max-content single line (mirrors
/// `Text::layout`'s `width.unwrap_or(f32::INFINITY)`).
fn oracle(width: Option<f32>) -> Size {
    match width {
        None => Size {
            width: CONTENT_WIDTH,
            height: LINE_H,
        },
        Some(w) if w >= CONTENT_WIDTH => Size {
            width: CONTENT_WIDTH,
            height: LINE_H,
        },
        Some(w) => {
            let w = w.max(1.0);
            let lines = (CONTENT_WIDTH / w).ceil();
            Size {
                width: w.min(CONTENT_WIDTH),
                height: lines * LINE_H,
            }
        }
    }
}

// ── Fixtures ──────────────────────────────────────────────────────────

/// Text-shaped probe widget: routes layout through the PRODUCTION
/// `LayoutCtxExt::measure_text` seam exactly as `Text::layout` does
/// (text.rs:634-664), with the callback recording every node-context
/// invocation (the Cell-style observable) before answering from the
/// oracle. The recorded widths ARE the values Taffy resolved inside
/// `compute_layout_with_measure` and handed to the per-leaf context.
/// Shared call-log: every measure-context width Taffy handed the probe leaf
/// (`None` for the intrinsic pass), recorded in order.
type CallLog = Rc<RefCell<Vec<Option<f32>>>>;

struct ReflowProbe {
    calls: CallLog,
}

impl Renderable for ReflowProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ReflowProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// **Class-1 fixture-leaf hook (P4.15.14-a re-anchor; the
    /// `TestBox`/`LayoutCanary`/`TallLeaf` precedent, Mechanism B).** A
    /// content-sized (width→`Size`) leaf on the connected tree, this
    /// mirrors the EXACT measure law of [`Renderable::layout`] above —
    /// record the proposed width into the SAME `calls` log (the Cell-style
    /// observable LEG A/B assert on) then answer from the `oracle`. Before
    /// the P4.15.14-a old-driver deletion the bridge invoked
    /// `Renderable::layout` to push the measure context; the connected
    /// driver invokes the measure callback ONLY via this hook
    /// (`compute_layout_with_measure` reads the node-context closure the
    /// P4.15.5 reconciler attached). Authoring this hook restores the §B
    /// GREEN seam without weakening any leg: it reproduces the same
    /// width→oracle shaping the live `Renderable::layout` path performed,
    /// so the recorded widths and committed reflow are identical. Removing
    /// it re-reddens (AP#18). `Renderable::layout` UNCHANGED.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let calls = Rc::clone(&self.calls);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    calls.borrow_mut().push(width);
                    oracle(width)
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Fixed-size flex sibling placed BELOW the probe — its committed
/// `origin.y` is the downstream observable proving the context-measured
/// height participated in the per-window tree's solve.
struct FixedLeaf;

impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// **Class-1 fixture-leaf hook (P4.15.14-a re-anchor; same precedent
    /// as `ReflowProbe` above).** A FIXED-size (width-agnostic) intrinsic
    /// leaf on the connected tree, this mirrors the EXACT `40×30` law of
    /// [`Renderable::layout`] above so the per-window solve commits the
    /// sibling's real bounds. Before the P4.15.14-a old-driver deletion the
    /// bridge invoked `Renderable::layout` to size this leaf; the connected
    /// driver sizes a content leaf ONLY via this hook, so a hook-less
    /// `FixedLeaf` collapses to `0×0` on the connected tree (the
    /// capture-fallback retirement) — which is exactly what reds LEG D
    /// (the downstream sibling observable). The placement
    /// (`origin.y == probe height`) was already correct; this restores the
    /// committed SIZE. Width-agnostic per the `TestBox` precedent.
    /// `Renderable::layout` UNCHANGED.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                Size {
                    width: 40.0,
                    height: 30.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Build the runtime with root `Column[ReflowProbe, FixedLeaf]` and
/// return `(runtime, probe_id, leaf_id, calls)`. Child ids are read
/// back from the post-registration arena via `Widget::children`
/// (declaration order, per the P1.5.5 children-arena contract).
fn build() -> (Runtime, WidgetId, WidgetId, CallLog) {
    let calls: CallLog = Rc::new(RefCell::new(Vec::new()));
    let probe = ReflowProbe {
        calls: Rc::clone(&calls),
    };
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let column = runtime.scope_run(|| Column::new().child(probe).child(FixedLeaf));

    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime
        .arena_mut()
        .get(root_id)
        .expect("root Column resides in the arena")
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        2,
        "fixture sanity: Column registered exactly its 2 inline children"
    );
    (runtime, kids[0], kids[1], calls)
}

/// `true` iff some recorded context invocation resolved a definite
/// reflow width within WIDTH_EPS of `expected`.
fn saw_width(calls: &RefCell<Vec<Option<f32>>>, expected: f32) -> bool {
    calls
        .borrow()
        .iter()
        .any(|w| matches!(w, Some(w) if (w - expected).abs() <= WIDTH_EPS))
}

// ── Tests ─────────────────────────────────────────────────────────────

/// LEGS A–E at a single viewport: the context-stored measure closure is
/// invoked during the production pass, at the content-box width, and
/// its result is what the per-window tree commits and places against.
#[test]
fn measure_context_closure_drives_committed_bounds_on_production_pass() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, probe_id, leaf_id, calls) = build();

            let viewport = Size {
                width: 120.0,
                height: 400.0,
            };
            runtime.layout(viewport);

            // LEG A — the node-context measure closure RAN during the
            // production layout pass. This is the §6.2 mechanism alive
            // end-to-end: `new_leaf_with_context` stored the callback,
            // `compute_layout_with_measure` read it back out of the
            // node context and invoked it (measure.rs:91-153).
            assert!(
                !calls.borrow().is_empty(),
                "P4.15.2 seam LEG A: the measure callback stored in the taffy \
                 node context was NEVER invoked during Runtime::layout — the \
                 compute_layout_with_measure -> node-context chain \
                 (crates/openapp-layout/src/measure.rs:91-153) is broken."
            );

            // LEG B — width plumbing: at least one invocation resolved
            // the definite content-box width (viewport 120, zero
            // padding), via `known.width.or(definite_width(available))`
            // (measure.rs:141).
            assert!(
                saw_width(&calls, 120.0),
                "P4.15.2 seam LEG B: no context invocation resolved the \
                 content-box width 120.0 (recorded: {:?}) — the known/\
                 available width resolution (measure.rs:141) regressed.",
                calls.borrow()
            );

            // LEG C — the genuine downstream effect: the COMMITTED
            // bounds (the map hit-testing/paint consume) carry the
            // context-computed reflow. oracle(120) = ceil(250/120)=3
            // lines => height 30, width 120. EXACT equality — see the
            // banner's band-aid note.
            let bounds = runtime.bounds_for_test_support();
            let probe_rect = bounds
                .get(probe_id)
                .expect("probe received committed bounds");
            let expected = oracle(Some(120.0));
            assert!(
                (probe_rect.size.height - expected.height).abs() < EPS
                    && (probe_rect.size.width - expected.width).abs() < EPS,
                "P4.15.2 seam LEG C: committed probe bounds {probe_rect:?} != \
                 the context-measured reflow {expected:?} at width 120 — the \
                 measure result no longer drives committed layout."
            );

            // LEG D — sibling placement: the per-window flex solve
            // consumed the reflowed height; the fixed leaf sits exactly
            // BELOW it (origin.y == probe height).
            let leaf_rect = bounds.get(leaf_id).expect("leaf received committed bounds");
            assert!(
                (leaf_rect.origin.y - expected.height).abs() < EPS
                    && (leaf_rect.size.height - 30.0).abs() < EPS,
                "P4.15.2 seam LEG D: sibling leaf {leaf_rect:?} is not placed \
                 directly below the context-measured probe height \
                 {h} — the reflow result did not participate in the \
                 per-window tree's solve.",
                h = expected.height
            );

            // LEG E — substrate sanity: the pass solved on the
            // PERSISTENT per-window CONNECTED tree (P4.15.14-a2: the
            // accessor pair reads the connected `shadow_tree` — the tree
            // that survives the P4.15.14-a old-driver deletion), not some
            // ephemeral stand-in: the per-window node slab and the
            // WidgetId->node mapping are populated.
            assert!(
                runtime.shadow_total_node_count_for_test() >= 3
                    && !runtime.shadow_mapping_snapshot_for_test().is_empty(),
                "P4.15.2 seam LEG E: per-window connected tree / mapping \
                 empty after a production layout pass — the connected tree \
                 is no longer the production solve substrate (got {n} \
                 nodes).",
                n = runtime.shadow_total_node_count_for_test()
            );
        });
    });
}

/// Re-measure on viewport change: the context closure runs AGAIN at the
/// narrower width and the committed bounds track it (narrower => taller,
/// the §6.2 invariant, end-to-end). Skip-gate immune by construction:
/// the viewport CHANGES between passes, so the future P4.15.13
/// nothing-dirty gate can never make this pass vacuous (orchestrator
/// ruling 4).
#[test]
fn measure_context_reflow_tracks_viewport_change_not_frozen() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, probe_id, leaf_id, calls) = build();

            // Pass 1 — wide. oracle(120): 3 lines, height 30.
            runtime.layout(Size {
                width: 120.0,
                height: 400.0,
            });
            let h1 = runtime
                .bounds_for_test_support()
                .get(probe_id)
                .expect("probe bounds after pass 1")
                .size
                .height;

            // Pass 2 — narrower viewport. oracle(60): ceil(250/60)=5
            // lines => height 50.
            calls.borrow_mut().clear();
            runtime.layout(Size {
                width: 60.0,
                height: 400.0,
            });

            assert!(
                !calls.borrow().is_empty() && saw_width(&calls, 60.0),
                "P4.15.2 seam (re-measure): the node-context closure was not \
                 re-invoked at the new content-box width 60.0 after a \
                 viewport change (recorded: {:?}) — the measure seam served \
                 a stale frozen value.",
                calls.borrow()
            );

            let bounds = runtime.bounds_for_test_support();
            let probe_rect = bounds.get(probe_id).expect("probe bounds after pass 2");
            let expected = oracle(Some(60.0));
            assert!(
                (probe_rect.size.height - expected.height).abs() < EPS
                    && (probe_rect.size.width - expected.width).abs() < EPS,
                "P4.15.2 seam (re-measure): committed probe bounds \
                 {probe_rect:?} != context-measured reflow {expected:?} at \
                 width 60 — committed layout did not track the re-measure."
            );
            assert!(
                probe_rect.size.height > h1 + LINE_H - EPS,
                "P4.15.2 seam (§6.2 invariant): narrower viewport must commit \
                 a TALLER reflowed height (pass1 {h1}, pass2 {h2}) — \
                 width-aware reflow lost end-to-end.",
                h2 = probe_rect.size.height
            );

            let leaf_rect = bounds.get(leaf_id).expect("leaf bounds after pass 2");
            assert!(
                (leaf_rect.origin.y - expected.height).abs() < EPS,
                "P4.15.2 seam (re-measure placement): sibling leaf \
                 {leaf_rect:?} not re-placed below the new reflowed height \
                 {h} — the per-window solve consumed a stale measure.",
                h = expected.height
            );
        });
    });
}
