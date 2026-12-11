//! Damage-pipeline trace conformance — a damage-SKIPPED widget emits
//! NO `widget::paint` records.
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! ARCH §15.3's span/event table pins the emission contract:
//!
//! > `widget::paint` | span  | **Per widget that runs `paint()`** in step 8
//! > `widget::paint` | event | **Per widget paint completion** (P1.8.8
//! >                           outcome trace; companion to the span above)
//!
//! Pre-fix, `paint_subtree` (`crates/openapp-widget/src/runtime.rs`)
//! emitted the span + companion event UNCONDITIONALLY — the P3.9
//! `skip_self` damage filter suppressed only the `widget.paint(ctx,
//! rect)` body. A damage-skipped widget therefore produced a
//! `widget::paint` span AND a companion event claiming a paint
//! "completion" that never ran (`glyph_count`/`fill_pixel_count`
//! deltas both trivially 0). Partial repaint is opt-OUT
//! (default-ON; `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` disables —
//! single-sourced in `openapp_paint::partial_repaint_engaged()`), so
//! at the DEFAULT env every frame flooded the DevTools ring with one
//! no-work record pair per CLEAN widget — the §15.5 event-flood
//! amplifier identified by the no-op-flood determination
//! (2026-06-09).
//!
//! This witness pins the §15.3 contract: records mean real work.
//!
//! ════════════════════════════════════════════════════════════════════
//! Band-aid immunity
//! ════════════════════════════════════════════════════════════════════
//!
//! - **Gate-DISABLED control arm** (`gate_disabled_control_...`): with
//!   the env var set to `"0"` the runtime zeroes `ctx.damage_rect`,
//!   nothing skips, and EVERY widget must emit exactly one span + one
//!   event. A "fix" that blanket-suppresses paint records (or keys on
//!   anything other than the real `skip_self` decision) turns this
//!   arm RED.
//! - **Engaged-path tie-in** (witness arm, DEFAULT env — var REMOVED
//!   so the opt-out default engages): the same observed frame must
//!   show `clip_to_damage_rects` called exactly once AND the skipped
//!   leaf's fill tag ABSENT — proving the record absence is caused by
//!   a genuine damage skip, not by the leaf never painting for some
//!   unrelated reason.
//! - **Live control** (witness arm): the DIRTY leaf in the same frame
//!   must still emit exactly one span + one event — the suppression is
//!   per-skipped-widget, not per-frame.
//!
//! # RED-on-disk-first (AP#15)
//!
//! The witness arm is RED against the pre-fix runtime (the skipped
//! leaf emits 1 span + 1 event today); it turns GREEN only when
//! `paint_subtree` keys the emission on the same `skip_self` decision
//! that gates the paint body. The control arm is GREEN before AND
//! after (it pins the gate-disabled no-skip path unchanged).
//!
//! # Harness
//!
//! Fixture + drivers mirror `damage_skip_self_edge_touch_boundary.rs`
//! (GridLeaf/GridRoot + singleton worker for the `openapp-signals`
//! thread-affinity contract + file-local ENV mutex with an RAII
//! restore guard per `phase3_dirty_tracking_at_scale.rs` council hole
//! #8 — restore = REMOVE, because unset IS the engaged default).
//! The trace observer is `openapp_trace::TestSubscriber`, installed on
//! the worker thread around the OBSERVED frame only.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement, Widget,
    WidgetArena,
};

// ── env critical-section lock (HARD RULE #4) ──────────────────────────

static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

/// RAII guard: ALWAYS removes the env var on drop (including assertion
/// unwinds inside the critical section), restoring the pristine
/// engaged DEFAULT — partial repaint is opt-OUT, so "restore" means
/// REMOVE, never re-set. Prevents a RED run from leaking a `"0"`
/// opt-out to a sibling test fn (council hole #8 shape).
struct EnvRestoreGuard;

impl Drop for EnvRestoreGuard {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
    }
}

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Local recording painter (skip tie-in observer) ────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ── Fixture widgets (same shape as the edge-touch sibling) ────────────

/// A leaf that reads ONE signal in `paint()` (a PaintOnly edge) and
/// emits a uniquely-colored solid `fill_rect` tag.
struct GridLeaf {
    signal: Signal<u32>,
    tag: Color,
    size: Size,
}

impl Renderable for GridLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.signal.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.tag));
    }
}

impl Widget for GridLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GridLeaf"
    }
}

/// A root that places leaves at FIXED parent-local rects (the SA32
/// pre-measure protocol).
struct GridRoot {
    pending: Vec<(
        Box<dyn Widget>,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )>,
    placed: Vec<(
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )>,
}

impl GridRoot {
    fn new(
        children: Vec<(
            Box<dyn Widget>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )>,
    ) -> Self {
        Self {
            pending: children,
            placed: Vec::new(),
        }
    }
}

impl Renderable for GridRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for GridRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GridRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        for (id, _rect) in &self.placed {
            out.push(*id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let pending = std::mem::take(&mut self.pending);
        for (child, rect) in pending {
            let (id, _h) = arena.insert_dyn(child);
            self.placed.push((id, rect));
        }
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // Taffy model: the SAME explicit, disjoint parent-local rects the
        // retired `__lay_out_children` override returned, re-stamped post-solve
        // by the connected structural-placement pass. Children are measured by
        // the runtime's solve (via each leaf's `layout`); this pass only assigns
        // their final rects. Dead ids are skipped by the pass.
        Some(StructuralPlacement::new(
            self.placed
                .iter()
                .map(|(id, rect)| StructuralChildPlacement::new(*id, *rect))
                .collect(),
        ))
    }
}

// ── Shared frame driver ───────────────────────────────────────────────

struct FrameOutcome {
    /// `clip_to_damage_rects` call count on the OBSERVED frame.
    clip_calls: usize,
    /// Solid fill tags recorded on the OBSERVED frame.
    fills: Vec<Color>,
    /// Trace records captured DURING the observed frame only.
    records: Vec<TraceRecord>,
    /// Raw `WidgetId` u64s of the leaves, in placement order.
    leaf_ids: Vec<u64>,
    /// Count of paint-dirty leaves after the writes were flushed.
    dirty_leaf_count: usize,
}

struct LeafSpec {
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
}

/// Build the fixture, run a warm-up layout+paint (gate-disabled, so
/// the whole tree paints — registers PaintOnly edges + clears dirty
/// bits), write the signals named in `dirty_indices`, flush, then
/// drive a SECOND frame with a `TestSubscriber` installed around it —
/// THAT is the observed frame. `engaged: true` drives it at the
/// DEFAULT env (var removed; opt-out default-ON); `engaged: false`
/// sets the explicit `"0"` opt-out. The env var lives entirely inside
/// the held `ENV_LOCK` on the singleton worker thread; the RAII
/// restore guard removes it on every exit path.
#[allow(unsafe_code)]
fn drive_frame(
    window: Size,
    leaves: Vec<LeafSpec>,
    dirty_indices: &[usize],
    engaged: bool,
) -> FrameOutcome {
    let _env_guard = ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _restore_guard = EnvRestoreGuard;
    let scope = SignalScope::new();
    let dirty_indices = dirty_indices.to_vec();
    scope.run(|| {
        let signals: Vec<Signal<u32>> = leaves.iter().map(|_| Signal::new(0u32)).collect();

        let children: Vec<(
            Box<dyn Widget>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )> = leaves
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let leaf = GridLeaf {
                    signal: signals[i].clone(),
                    tag: spec.tag,
                    size: spec.rect.size,
                };
                (Box::new(leaf) as Box<dyn Widget>, spec.rect)
            })
            .collect();

        let root = GridRoot::new(children);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(67).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);

        // ── Frame 0: register PaintOnly edges + clear dirty bits.
        //    Gate-DISABLED ("0") so the whole tree deterministically
        //    paints regardless of the damage state. ──
        runtime.layout(window);
        {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            let mut warmup = MockPainter::new();
            runtime.paint(&mut warmup);
        }

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            leaves.len(),
            "fixture: GridRoot must register exactly {} children",
            leaves.len()
        );

        // ── Write the targeted signals → flip paint_dirty on them. ──
        for &i in &dirty_indices {
            signals[i].set(1);
        }
        let _ = runtime.flush_signals();

        let dirty_leaf_count = child_ids
            .iter()
            .filter(|id| {
                runtime
                    .arena()
                    .dirty_bits_for(**id)
                    .expect("leaf must have a sidecar entry")
                    .paint_dirty()
            })
            .count();

        // ── Frame 1: the OBSERVED frame, traced. ──
        if engaged {
            // DEFAULT env — partial repaint is opt-OUT, so removing
            // the var IS the engaged state (pins the live default).
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        } else {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        }
        let installed = TestSubscriber::install();
        let mut recorder = MockPainter::new();
        runtime.paint(&mut recorder);
        let records = installed.subscriber().records();
        drop(installed);

        FrameOutcome {
            clip_calls: recorder.damage_clips.len(),
            fills: recorder.fill_rect_colors(),
            records,
            leaf_ids: child_ids.iter().map(|id| id.raw().get()).collect(),
            dirty_leaf_count,
        }
    })
}

// ── Record-count helpers ──────────────────────────────────────────────

/// `widget::paint` SpanEnter records whose §15.3:5931 `widget` field
/// equals `widget` (raw id).
fn paint_span_count(records: &[TraceRecord], widget: u64) -> usize {
    records
        .iter()
        .filter(|r| {
            r.kind == TraceKind::SpanEnter
                && r.name == "widget::paint"
                && r.fields
                    .iter()
                    .any(|(k, v)| k == "widget" && *v == OwnedFieldValue::U64(widget))
        })
        .count()
}

/// `widget::paint_over_children` SpanEnter records whose `widget` field equals
/// `widget` (raw id).
fn over_children_span_count(records: &[TraceRecord], widget: u64) -> usize {
    records
        .iter()
        .filter(|r| {
            r.kind == TraceKind::SpanEnter
                && r.name == "widget::paint_over_children"
                && r.fields
                    .iter()
                    .any(|(k, v)| k == "widget" && *v == OwnedFieldValue::U64(widget))
        })
        .count()
}

/// Companion `widget::paint` Event records whose §15.3:5936 `widget_id`
/// field equals `widget` (raw id).
fn paint_event_count(records: &[TraceRecord], widget: u64) -> usize {
    records
        .iter()
        .filter(|r| {
            r.kind == TraceKind::Event
                && r.name == "widget::paint"
                && r.fields
                    .iter()
                    .any(|(k, v)| k == "widget_id" && *v == OwnedFieldValue::U64(widget))
        })
        .count()
}

// ── Fixture geometry ──────────────────────────────────────────────────

const TAG_DIRTY: Color = Color::rgba(0xA0, 0x00, 0x00, 0xFF);
const TAG_FAR: Color = Color::rgba(0xD0, 0xD0, 0x00, 0xFF);

const WINDOW: Size = Size {
    width: 1000.0,
    height: 1000.0,
};

/// Two leaves: the dirty one at (10,10,20,20) (⇒ damage bbox == its
/// bounds) and a clean one far outside any damage at (500,500,20,20).
fn two_leaves() -> Vec<LeafSpec> {
    vec![
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
            tag: TAG_DIRTY,
        },
        LeafSpec {
            rect: openapp_geo::space::Rect::new(500.0, 500.0, 20.0, 20.0),
            tag: TAG_FAR,
        },
    ]
}

const DIRTY_IDX: &[usize] = &[0];

// ════════════════════════════════════════════════════════════════════
// Control arm — gate DISABLED (explicit "0" opt-out): nothing skips,
// EVERY widget emits exactly one span + one event. GREEN before AND
// after the fix (band-aid immunity: a blanket record suppression turns
// THIS arm red).
// ════════════════════════════════════════════════════════════════════

#[test]
fn gate_disabled_control_every_widget_emits_one_paint_span_and_event() {
    on_main(|| {
        let out = drive_frame(WINDOW, two_leaves(), DIRTY_IDX, /* engaged = */ false);

        assert_eq!(
            out.clip_calls, 0,
            "gate-disabled control: the multi-clip must NOT engage"
        );
        assert!(
            out.fills.contains(&TAG_DIRTY) && out.fills.contains(&TAG_FAR),
            "gate-disabled control: every leaf paints (both tags present) — fills = {:?}",
            out.fills
        );
        for (i, &leaf) in out.leaf_ids.iter().enumerate() {
            assert_eq!(
                paint_span_count(&out.records, leaf),
                1,
                "gate-disabled control: leaf #{i} (id {leaf}) must emit exactly \
                 ONE widget::paint span on the observed frame"
            );
            assert_eq!(
                paint_event_count(&out.records, leaf),
                1,
                "gate-disabled control: leaf #{i} (id {leaf}) must emit exactly \
                 ONE widget::paint companion event on the observed frame"
            );
            assert_eq!(
                over_children_span_count(&out.records, leaf),
                1,
                "gate-disabled control: leaf #{i} (id {leaf}) must emit exactly \
                 ONE widget::paint_over_children span on the observed frame"
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════
// Witness arm — DEFAULT env (opt-out default-ON): the damage-skipped
// clean leaf emits NO widget::paint span and NO companion event; the
// dirty leaf in the SAME frame still emits both. RED pre-fix (the
// skipped leaf emitted 1+1).
// ════════════════════════════════════════════════════════════════════

#[test]
fn damage_skipped_widget_emits_no_widget_paint_records() {
    on_main(|| {
        let out = drive_frame(WINDOW, two_leaves(), DIRTY_IDX, /* engaged = */ true);

        // Fixture sanity: exactly the single targeted leaf is dirty.
        assert_eq!(
            out.dirty_leaf_count, 1,
            "fixture: exactly ONE leaf must be paint-dirty after the \
             PaintOnly write — got {}",
            out.dirty_leaf_count
        );

        // Engaged-path tie-in: the multi-clip ran, the dirty leaf painted,
        // the far clean leaf was REALLY skipped (its fill tag is absent).
        // These three pins make the record assertions below non-vacuous:
        // the absence is caused by the genuine `skip_self` decision.
        assert_eq!(
            out.clip_calls, 1,
            "engaged arm: clip_to_damage_rects must run exactly once"
        );
        assert!(
            out.fills.contains(&TAG_DIRTY),
            "engaged arm: the dirty leaf must paint — fills = {:?}",
            out.fills
        );
        assert!(
            !out.fills.contains(&TAG_FAR),
            "engaged arm: the far clean leaf must be damage-SKIPPED \
             (no fill tag) — fills = {:?}",
            out.fills
        );

        let dirty_leaf = out.leaf_ids[0];
        let far_leaf = out.leaf_ids[1];

        // Live control: the dirty leaf still emits exactly one span+event.
        assert_eq!(
            paint_span_count(&out.records, dirty_leaf),
            1,
            "engaged arm: the DIRTY leaf (id {dirty_leaf}) must emit exactly \
             ONE widget::paint span — suppression is per-skipped-widget, \
             not per-frame"
        );
        assert_eq!(
            paint_event_count(&out.records, dirty_leaf),
            1,
            "engaged arm: the DIRTY leaf (id {dirty_leaf}) must emit exactly \
             ONE widget::paint companion event"
        );

        // THE WITNESS — ARCH §15.3: the span is "per widget that RUNS
        // paint()" and the event is "per widget paint COMPLETION". The
        // damage-skipped leaf ran nothing and completed nothing.
        assert_eq!(
            paint_span_count(&out.records, far_leaf),
            0,
            "ARCH §15.3 conformance: the damage-SKIPPED leaf (id {far_leaf}) \
             ran no paint() body, so it must emit NO widget::paint span. \
             (Pre-fix paint_subtree emitted the span unconditionally — the \
             §15.5 event-flood no-work-record amplifier.)"
        );
        assert_eq!(
            paint_event_count(&out.records, far_leaf),
            0,
            "ARCH §15.3 conformance: the damage-SKIPPED leaf (id {far_leaf}) \
             completed no paint, so it must emit NO widget::paint companion \
             event (a 'completion' record for a body that never ran)."
        );
        // The after-children slot follows the same decision: a span for the
        // dirty leaf, none for the skipped one. Ungated, every traversed
        // widget opened one per frame (about 375 per frame in an animating
        // widget-showcase, 90% of the DevTools ring) and the Event Log kept
        // about 0.1 s of history.
        assert_eq!(
            over_children_span_count(&out.records, dirty_leaf),
            1,
            "engaged arm: the DIRTY leaf (id {dirty_leaf}) must emit exactly \
             ONE widget::paint_over_children span"
        );
        assert_eq!(
            over_children_span_count(&out.records, far_leaf),
            0,
            "ARCH §15.3 conformance: the damage-SKIPPED leaf (id {far_leaf}) \
             must emit NO widget::paint_over_children span (a no-work record \
             per clean widget per frame floods the §15.5 DevTools ring)."
        );
    });
}
