//! RC1 — `Runtime::paint` disengages partial repaint when the painter
//! reports `target_retains_content() == false`.
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists (the RC1 root cause)
//! ════════════════════════════════════════════════════════════════════
//!
//! Partial repaint (the multi-clip damage path + the steady-idle skip) is
//! correct ONLY when the render target RETAINS the previous frame's pixels
//! OUTSIDE the damage region. That holds for the softbuffer raster backend
//! (`SkiaPainter`, a persistent `RasterSurface`) and is FALSE for the
//! Metal backend (`MetalSkiaPainter`): `begin_frame` acquires a fresh
//! `CAMetalLayer.nextDrawable` from a rotating pool that retains nothing
//! and unconditionally clears the whole drawable each frame. On Metal a
//! damage-clipped / idle-skipped frame leaves everything outside the
//! damage rect at the clear color — white typing flashes (RC1).
//!
//! Pre-fix, `Runtime::paint` engages partial repaint off the
//! backend-BLIND global gate `openapp_paint::partial_repaint_engaged()`
//! alone. The fix reads `painter.target_retains_content()` (a new method
//! on the PUBLIC `Painter` trait, default `true`) and computes
//!     `partial_safe = partial_repaint_engaged() && target_retains_content()`
//! substituting `partial_safe` at ALL THREE engagement sites: the
//! multi-clip gate, the steady-idle skip, and the off-damage
//! `damage_rect`-zeroing suppression.
//!
//! ════════════════════════════════════════════════════════════════════
//! What this witness pins (the runtime DECISION — legitimately headless)
//! ════════════════════════════════════════════════════════════════════
//!
//! A recording `Painter` reports a CONFIGURABLE `target_retains_content()`
//! and counts `clip_to_damage_rects` calls (multi-clip engagement) +
//! `clear_active_clip` calls + fills, and the trace ring carries the
//! `paint::idle_skip` event. Parametrized over
//!     (partial_repaint_engaged ∈ {T, F}) × (target_retains_content ∈ {T, F}):
//!   - multi_clip_applied  ⇔  (engaged && retains)
//!   - idle_skip           ⇔  (engaged && retains)
//! and, on a non-retaining target, an OFF-damage widget IS painted (the
//! `damage_rect`-zeroing suppression must lift so `skip_self` never fires).
//!
//! The `retains == true` arm is the NO-REGRESSION guard: it pins "engages
//! exactly as today" (clip applied on a bounded-damage frame; idle-skip on
//! a steady empty-damage frame). The `retains == false` arm is the RC1
//! fix: NO clip, NO idle-skip, off-damage widget paints — i.e. the full
//! walk every frame.
//!
//! ════════════════════════════════════════════════════════════════════
//! RED-on-disk-first (AP#15) + AP#18 revert-replay
//! ════════════════════════════════════════════════════════════════════
//!
//! Pre-fix the runtime ignores `target_retains_content()`, so on a
//! NON-retaining painter it STILL installs the multi-clip and STILL
//! idle-skips — the `retains == false` assertions (no clip, no idle-skip,
//! off-damage paints) are RED. AP#18: reverting the `&& target_retains_content`
//! conjunct from EITHER the multi_clip OR the idle_skip site re-REDs the
//! corresponding arm (proven out-of-band by the maker).
//!
//! ════════════════════════════════════════════════════════════════════
//! Harness
//! ════════════════════════════════════════════════════════════════════
//!
//! GridLeaf/GridRoot fixture + singleton worker + file-local ENV mutex
//! with an RAII restore guard (restore = REMOVE; unset IS the engaged
//! default) — the SAME shape as `damage_idle_skip_steady_frame.rs`. The
//! recording painter is parametrized by a `retains` bool.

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

/// RAII guard: ALWAYS removes the env var on drop (restoring the pristine
/// engaged DEFAULT — partial repaint is opt-OUT, so "restore" = REMOVE).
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

// ── Local recording painter (parametrized by `retains`) ───────────────

use openapp_paint::test_support::mock::MockPainter;
// ── Fixture widgets (GridLeaf/GridRoot, same shape as siblings) ───────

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
        Some(StructuralPlacement::new(
            self.placed
                .iter()
                .map(|(id, rect)| StructuralChildPlacement::new(*id, *rect))
                .collect(),
        ))
    }
}

// ── Per-frame observation ─────────────────────────────────────────────

struct FrameObs {
    fills: Vec<Color>,
    clear_calls: usize,
    clip_calls: usize,
    records: Vec<TraceRecord>,
}

impl FrameObs {
    fn paint_span_count(&self, widget: u64) -> usize {
        self.records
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

    fn idle_skip_event_count(&self) -> usize {
        self.records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "paint::idle_skip")
            .count()
    }

    fn tag_present(&self, tag: Color) -> bool {
        self.fills.contains(&tag)
    }
}

/// Drive ONE observed frame against a recorder with the given `retains`.
fn observe_frame(runtime: &mut Runtime, retains: bool) -> FrameObs {
    let installed = TestSubscriber::install();
    let mut recorder = MockPainter::new().retains_content(retains);
    runtime.paint(&mut recorder);
    let records = installed.subscriber().records();
    drop(installed);
    FrameObs {
        fills: recorder.fill_rect_colors(),
        clear_calls: recorder.clears.len(),
        clip_calls: recorder.damage_clips.len(),
        records,
    }
}

// ── Fixture geometry ──────────────────────────────────────────────────

const TAG_A: Color = Color::rgba(0xA0, 0x00, 0x00, 0xFF);
const TAG_B: Color = Color::rgba(0xD0, 0xD0, 0x00, 0xFF);

const WINDOW: Size = Size {
    width: 1000.0,
    height: 1000.0,
};

struct Fixture {
    runtime: Runtime,
    signals: Vec<Signal<u32>>,
    leaf_ids: Vec<u64>,
}

/// Two-leaf fixture: leaf A at (10,10,20,20), leaf B far away at
/// (500,500,20,20). Window id varied per test to avoid cross-test
/// per-window-registry interference.
fn build_fixture(window_id: u64) -> Fixture {
    let signals: Vec<Signal<u32>> = (0..2).map(|_| Signal::new(0u32)).collect();
    let children: Vec<(
        Box<dyn Widget>,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )> = vec![
        (
            Box::new(GridLeaf {
                signal: signals[0].clone(),
                tag: TAG_A,
                size: Size {
                    width: 20.0,
                    height: 20.0,
                },
            }) as Box<dyn Widget>,
            openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
        ),
        (
            Box::new(GridLeaf {
                signal: signals[1].clone(),
                tag: TAG_B,
                size: Size {
                    width: 20.0,
                    height: 20.0,
                },
            }) as Box<dyn Widget>,
            openapp_geo::space::Rect::new(500.0, 500.0, 20.0, 20.0),
        ),
    ];
    let root = GridRoot::new(children);
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_id).unwrap()));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(WINDOW);

    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present")
        .children(&mut child_ids);
    assert_eq!(child_ids.len(), 2, "fixture: exactly two leaves");
    let leaf_ids = child_ids.iter().map(|id| id.raw().get()).collect();

    Fixture {
        runtime,
        signals,
        leaf_ids,
    }
}

// ════════════════════════════════════════════════════════════════════
// PARAMETRIZED WITNESS — multi_clip arm.
//
// Scenario per cell: frame 1 is all-dirty (full paint). Then dirty
// ONLY leaf A (a bounded-damage frame). On the NEXT paint:
//   - multi_clip_applied (clip_calls == 1)        ⇔ (engaged && retains)
//   - off-damage leaf B painted (tag_present(B))   ⇔ NOT (engaged && retains)
//     (when partial-safe the bounded damage skips far leaf B; when
//      disengaged the `damage_rect`-zeroing suppression lifts and the
//      whole tree paints).
// ════════════════════════════════════════════════════════════════════

/// (engaged, retains) → the EXPECTED partial-safe decision = engaged && retains.
#[allow(unsafe_code)]
fn run_multi_clip_cell(window_id: u64, engaged: bool, retains: bool) {
    on_main(move || {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        if engaged {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) }; // DEFAULT — engaged.
        } else {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") }; // opt-out — disengaged.
        }
        let scope = SignalScope::new();
        scope.run(move || {
            let mut fx = build_fixture(window_id);
            let [leaf_a, leaf_b] = [fx.leaf_ids[0], fx.leaf_ids[1]];

            // Frame 1: all-dirty full paint (warm the surface state).
            let _f1 = observe_frame(&mut fx.runtime, retains);

            // Dirty ONLY leaf A — a bounded-damage frame.
            fx.signals[0].set(1);
            let _ = fx.runtime.flush_signals();
            let f = observe_frame(&mut fx.runtime, retains);

            let partial_safe = engaged && retains;

            if partial_safe {
                assert_eq!(
                    f.clip_calls, 1,
                    "(engaged={engaged}, retains={retains}) partial-safe: the \
                     bounded-damage frame MUST install the multi-clip exactly once"
                );
                assert_eq!(
                    f.paint_span_count(leaf_a),
                    1,
                    "(engaged={engaged}, retains={retains}) partial-safe: dirty \
                     leaf A paints"
                );
                assert_eq!(
                    f.paint_span_count(leaf_b),
                    0,
                    "(engaged={engaged}, retains={retains}) partial-safe: the \
                     clean far leaf B is damage-skipped"
                );
                assert!(
                    !f.tag_present(TAG_B),
                    "(engaged={engaged}, retains={retains}) partial-safe: leaf B \
                     must NOT fill on a bounded-damage frame"
                );
            } else {
                assert_eq!(
                    f.clip_calls, 0,
                    "(engaged={engaged}, retains={retains}) NOT partial-safe: NO \
                     multi-clip may be installed — the target does not retain \
                     off-damage pixels (RC1) OR partial repaint is opt-out"
                );
                assert!(
                    f.tag_present(TAG_A) && f.tag_present(TAG_B),
                    "(engaged={engaged}, retains={retains}) NOT partial-safe: the \
                     WHOLE tree must paint (both leaves fill) — the off-damage \
                     `damage_rect`-zeroing suppression must lift so `skip_self` \
                     never fires — fills = {:?}",
                    f.fills
                );
                assert_eq!(
                    f.paint_span_count(leaf_b),
                    1,
                    "(engaged={engaged}, retains={retains}) NOT partial-safe: the \
                     off-damage leaf B MUST paint (full walk)"
                );
            }
        });
    });
}

#[test]
fn multi_clip_engaged_retains_applies_clip() {
    // The NO-REGRESSION cell: engages exactly as today.
    run_multi_clip_cell(7101, true, true);
}

#[test]
fn multi_clip_engaged_not_retains_full_walks() {
    // THE RC1 WITNESS: engaged but a non-retaining (Metal) target — NO
    // clip, off-damage widget paints. RED on the pre-fix runtime.
    run_multi_clip_cell(7102, true, false);
}

#[test]
fn multi_clip_disengaged_retains_full_walks() {
    // Opt-out control on a retaining target — never clips. Green before
    // and after the fix.
    run_multi_clip_cell(7103, false, true);
}

#[test]
fn multi_clip_disengaged_not_retains_full_walks() {
    // Both off — never clips. Green before and after the fix.
    run_multi_clip_cell(7104, false, false);
}

// ════════════════════════════════════════════════════════════════════
// PARAMETRIZED WITNESS — idle_skip arm.
//
// Scenario per cell: frame 1 all-dirty, frame 2 ZERO writes (steady
// empty-damage). On frame 2:
//   - idle_skip (one paint::idle_skip, zero fills, zero clears) ⇔ (engaged && retains)
//   - else: the empty-damage frame whole-tree paints (the full fallback).
//
// CRITICAL (the prompt's call-out): gating ONLY multi_clip still blanks
// the whole window on idle frames — idle-skip paints NOTHING into the
// fresh-cleared Metal drawable. This arm proves idle_skip is covered too.
// ════════════════════════════════════════════════════════════════════

#[allow(unsafe_code)]
fn run_idle_skip_cell(window_id: u64, engaged: bool, retains: bool) {
    on_main(move || {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        if engaged {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        } else {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        }
        let scope = SignalScope::new();
        scope.run(move || {
            let mut fx = build_fixture(window_id);

            // Frame 1: all-dirty (arms the idle fingerprint at end-of-paint).
            let _f1 = observe_frame(&mut fx.runtime, retains);

            // Frame 2: ZERO writes — steady empty-damage.
            let f2 = observe_frame(&mut fx.runtime, retains);

            let partial_safe = engaged && retains;

            if partial_safe {
                assert_eq!(
                    f2.idle_skip_event_count(),
                    1,
                    "(engaged={engaged}, retains={retains}) partial-safe: a steady \
                     empty-damage frame MUST idle-skip (exactly one \
                     paint::idle_skip)"
                );
                assert!(
                    f2.fills.is_empty(),
                    "(engaged={engaged}, retains={retains}) partial-safe idle-skip: \
                     paints NOTHING — fills = {:?}",
                    f2.fills
                );
                assert_eq!(
                    f2.clear_calls, 0,
                    "(engaged={engaged}, retains={retains}) partial-safe idle-skip: \
                     does NOT whole-canvas clear (the persistent surface already \
                     holds the pixels)"
                );
            } else {
                assert_eq!(
                    f2.idle_skip_event_count(),
                    0,
                    "(engaged={engaged}, retains={retains}) NOT partial-safe: a \
                     steady empty-damage frame must NOT idle-skip — on a non-\
                     retaining target an idle skip would leave the fresh-cleared \
                     drawable BLANK (RC1: the whole-window white-flash on idle \
                     wakes)"
                );
                assert!(
                    f2.tag_present(TAG_A) && f2.tag_present(TAG_B),
                    "(engaged={engaged}, retains={retains}) NOT partial-safe: the \
                     empty-damage frame whole-tree paints (full fallback) — \
                     fills = {:?}",
                    f2.fills
                );
            }
        });
    });
}

#[test]
fn idle_skip_engaged_retains_skips() {
    // NO-REGRESSION cell: idle-skip engages exactly as today.
    run_idle_skip_cell(7111, true, true);
}

#[test]
fn idle_skip_engaged_not_retains_does_not_skip() {
    // THE RC1 WITNESS (idle arm): engaged but non-retaining (Metal) — NO
    // idle-skip; the whole tree repaints so the fresh drawable is not left
    // blank. RED on the pre-fix runtime (which idle-skips regardless of
    // retains).
    run_idle_skip_cell(7112, true, false);
}

#[test]
fn idle_skip_disengaged_retains_does_not_skip() {
    run_idle_skip_cell(7113, false, true);
}

#[test]
fn idle_skip_disengaged_not_retains_does_not_skip() {
    run_idle_skip_cell(7114, false, false);
}
