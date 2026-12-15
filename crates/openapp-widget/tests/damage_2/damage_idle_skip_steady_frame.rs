//! Steady-idle skip — an engaged frame with an EMPTY `DamageSet` and an
//! unchanged frame fingerprint paints NOTHING (no clear, no widget
//! walk, no `widget::paint` records) and announces itself via ONE
//! `paint::idle_skip` event.
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! `openapp_paint::damage::DamageSet` state 1 documents the intent:
//! "Empty (zero rects, no damage, paint pass may skip entirely)". Pre-
//! fix, `Runtime::paint`'s empty-set arm instead fell through to a
//! whole-canvas `clear_active_clip` + whole-tree `paint_subtree` walk —
//! repainting (and re-recording, per ARCH §15.3) every widget on a
//! frame in which NOTHING changed. Under the opt-out default
//! (partial repaint engaged) every pure wake — the window-unattributed
//! global `pending_paint` flag, a sibling window's pseudo-state
//! activity, a timer — produced a full no-change frame: the dominant
//! §15.5 ring-flood contributor on idle-ish windows (no-op-flood
//! determination, 2026-06-09/10).
//!
//! The skip is fingerprint-gated because the whole-tree fallback was
//! silently load-bearing for every re-render trigger that does NOT
//! flow through widget dirty bits: window resize / DPI change (the
//! raster surface is recreated), FindBar / popup dismissal (overlay
//! pixels need erasing from the base), menu-bar registration, DevTools
//! overlay toggles. Each fingerprint arm below pins one such trigger.
//!
//! ════════════════════════════════════════════════════════════════════
//! Band-aid immunity
//! ════════════════════════════════════════════════════════════════════
//!
//! - **Dirty-frame live control** (witness test, frame 3): a signal
//!   write between idle frames MUST paint + record the dirty leaf and
//!   emit NO `paint::idle_skip`. A "fix" that blanket-skips engaged
//!   frames (or latches the skip permanently) turns this RED.
//! - **Re-arm control** (frame 4): the skip resumes after a damage
//!   frame — pins that the fingerprint store at end-of-paint re-arms
//!   rather than one-shots.
//! - **Fingerprint-void arms** (viewport / epoch tests): a fingerprint
//!   mismatch MUST produce the full pre-fix fallback frame (whole-tree
//!   fills + whole-canvas clear + no idle_skip event). A "fix" that
//!   skips on emptiness alone turns these RED.
//! - **Gate-disabled control** (`"0"`): the disabled path never skips
//!   and never emits `paint::idle_skip` — pins the no-skip path
//!   unchanged.
//!
//! # RED-on-disk-first (AP#15)
//!
//! The witness assertions (frame 2: zero fills, zero clears, zero
//! `widget::paint` records, one `paint::idle_skip`) are RED against
//! the pre-fix runtime, which whole-canvas-clears + whole-tree-paints
//! the empty-damage frame. Confirmed via revert-replay before landing.
//!
//! # Harness
//!
//! GridLeaf/GridRoot fixture + singleton worker + file-local ENV mutex
//! with an RAII restore guard (restore = REMOVE; unset IS the engaged
//! default) — same shape as `damage_skip_emits_no_paint_trace_records.rs`.
//! Per-frame observation: a fresh `TestSubscriber` + recording painter
//! around each observed frame.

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
/// unwinds), restoring the pristine engaged DEFAULT — partial repaint
/// is opt-OUT, so "restore" means REMOVE.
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

// ── Local recording painter ───────────────────────────────────────────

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

    fn frame_complete_count(&self) -> usize {
        self.records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "frame::complete")
            .count()
    }

    fn tag_present(&self, tag: Color) -> bool {
        self.fills.contains(&tag)
    }
}

/// Drive ONE observed frame: fresh `TestSubscriber` + fresh recorder
/// around a single `Runtime::paint` call.
fn observe_frame(runtime: &mut Runtime) -> FrameObs {
    let installed = TestSubscriber::install();
    let mut recorder = MockPainter::new();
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

const WINDOW_GROWN: Size = Size {
    width: 1100.0,
    height: 1000.0,
};

struct Fixture {
    runtime: Runtime,
    signals: Vec<Signal<u32>>,
    leaf_ids: Vec<u64>,
}

/// Build the two-leaf fixture inside the CALLER's signal scope, run the
/// first layout, and resolve leaf ids. Leaf A at (10,10,20,20), leaf B
/// far away at (500,500,20,20).
fn build_fixture() -> Fixture {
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
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(68).unwrap()));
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
// WITNESS — default env (opt-out engaged): the steady idle frame skips
// clear + walk + records and emits ONE paint::idle_skip; a dirty frame
// in between paints normally; the skip re-arms after it.
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn steady_idle_frame_skips_clear_walk_and_records() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) }; // DEFAULT env — engaged.
        let scope = SignalScope::new();
        scope.run(|| {
            let mut fx = build_fixture();
            let [leaf_a, leaf_b] = [fx.leaf_ids[0], fx.leaf_ids[1]];

            // ── Frame 1: fresh tree, all-dirty → FULL paint. ──
            let f1 = observe_frame(&mut fx.runtime);
            assert!(
                f1.tag_present(TAG_A) && f1.tag_present(TAG_B),
                "frame 1 (all-dirty): both leaves paint — fills = {:?}",
                f1.fills
            );
            assert_eq!(
                f1.idle_skip_event_count(),
                0,
                "frame 1 must NOT idle-skip (fingerprint not yet armed)"
            );

            // ── Frame 2: ZERO writes — THE WITNESS. ──
            let f2 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f2.idle_skip_event_count(),
                1,
                "steady idle frame must emit exactly ONE paint::idle_skip event"
            );
            assert!(
                f2.fills.is_empty(),
                "steady idle frame must paint NOTHING — fills = {:?}",
                f2.fills
            );
            assert_eq!(
                f2.clear_calls, 0,
                "steady idle frame must NOT whole-canvas clear (the persistent \
                 surface already holds the correct pixels)"
            );
            assert_eq!(
                f2.paint_span_count(leaf_a) + f2.paint_span_count(leaf_b),
                0,
                "steady idle frame must emit ZERO widget::paint records \
                 (§15.3: records mean real work; §15.5: this was the \
                 idle-wake ring flood)"
            );
            assert_eq!(
                f2.frame_complete_count(),
                0,
                "steady idle frame must NOT emit frame::complete — \
                 paint::idle_skip is its per-frame record (§15.3 mutual \
                 exclusion; a ratio-0 frame::complete would alias the SA29 \
                 silent-render-failure class)"
            );

            // ── Frame 3: dirty leaf A — live control. ──
            fx.signals[0].set(1);
            let _ = fx.runtime.flush_signals();
            let f3 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f3.idle_skip_event_count(),
                0,
                "a dirty frame must NOT idle-skip"
            );
            assert!(
                f3.tag_present(TAG_A),
                "dirty leaf A must paint on frame 3 — fills = {:?}",
                f3.fills
            );
            assert_eq!(
                f3.paint_span_count(leaf_a),
                1,
                "dirty leaf A must emit exactly ONE widget::paint span on frame 3"
            );
            assert_eq!(
                f3.paint_span_count(leaf_b),
                0,
                "clean far leaf B is damage-skipped on the bounded frame 3 \
                 (companion §15.3 conformance — no record without work)"
            );
            assert_eq!(
                f3.clip_calls, 1,
                "frame 3 is a bounded-damage frame: multi-clip applied once"
            );
            assert_eq!(
                f3.frame_complete_count(),
                1,
                "a painted frame emits exactly ONE frame::complete (§15.3 \
                 mutual exclusion — the painted side)"
            );

            // ── Frame 4: zero writes again — the skip re-arms. ──
            let f4 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f4.idle_skip_event_count(),
                1,
                "the idle skip must RE-ARM after a damage frame"
            );
            assert!(
                f4.fills.is_empty() && f4.clear_calls == 0,
                "re-armed idle frame paints nothing — fills = {:?}, clears = {}",
                f4.fills,
                f4.clear_calls
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Fingerprint arm — viewport change (resize stand-in): an empty-damage
// frame after `layout(new_size)` must run the FULL fallback (the
// raster surface is recreated on resize; persistent pixels are void).
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn viewport_change_voids_the_skip() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        let scope = SignalScope::new();
        scope.run(|| {
            let mut fx = build_fixture();

            let _f1 = observe_frame(&mut fx.runtime);
            let f2 = observe_frame(&mut fx.runtime);
            assert_eq!(f2.idle_skip_event_count(), 1, "sanity: frame 2 skips");

            // Resize — relayout at the grown viewport. No widget dirty
            // bits flip (compute_damage_set is bit-driven), so damage
            // stays EMPTY: only the fingerprint protects this frame.
            fx.runtime.layout(WINDOW_GROWN);
            let f3 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f3.idle_skip_event_count(),
                0,
                "the first frame after a viewport change must NOT idle-skip \
                 (resize recreates the raster surface — persistent pixels \
                 are void)"
            );
            assert!(
                f3.tag_present(TAG_A) && f3.tag_present(TAG_B),
                "post-resize frame must whole-tree paint — fills = {:?}",
                f3.fills
            );
            assert_eq!(
                f3.clear_calls, 1,
                "post-resize frame must whole-canvas clear (engaged empty-\
                 damage fallback)"
            );

            // And the skip re-arms at the NEW fingerprint.
            let f4 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f4.idle_skip_event_count(),
                1,
                "the skip must re-arm once a frame has painted at the new \
                 viewport"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Fingerprint arm — DevTools overlay epoch: a toggle bump voids the
// skip for exactly one frame (the erase/first-paint frame).
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn devtools_overlay_epoch_bump_voids_the_skip() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        let scope = SignalScope::new();
        scope.run(|| {
            let mut fx = build_fixture();

            let _f1 = observe_frame(&mut fx.runtime);
            let f2 = observe_frame(&mut fx.runtime);
            assert_eq!(f2.idle_skip_event_count(), 1, "sanity: frame 2 skips");

            // The devtools overlay setters call this on every toggle.
            openapp_widget::bump_devtools_overlay_epoch();
            let f3 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f3.idle_skip_event_count(),
                0,
                "the first frame after an overlay-epoch bump must NOT \
                 idle-skip (the toggled overlay's pixels need erasing / \
                 first-painting on the base)"
            );
            assert!(
                f3.tag_present(TAG_A) && f3.tag_present(TAG_B),
                "post-bump frame must whole-tree paint — fills = {:?}",
                f3.fills
            );

            let f4 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f4.idle_skip_event_count(),
                1,
                "the skip must re-arm at the new epoch"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Fingerprint arm — the same epoch bump on a frame that ALSO has a
// dirty widget: the mismatch still owes the whole-tree frame. A
// non-empty damage set must not narrow it to the dirty widget's clip —
// the toggled overlay's pixels (and a DevTools status-bar chip that
// mirrors the flag) sit outside that clip. (w5-68: the DevTools
// Cmd+Shift+D chip stayed inactive while any pane was dirty.)
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn devtools_overlay_epoch_bump_with_dirty_widget_still_whole_tree_paints() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        let scope = SignalScope::new();
        scope.run(|| {
            let mut fx = build_fixture();

            let _f1 = observe_frame(&mut fx.runtime);
            let f2 = observe_frame(&mut fx.runtime);
            assert_eq!(f2.idle_skip_event_count(), 1, "sanity: frame 2 skips");

            // Premise: a lone leaf-A write is a PARTIAL frame (B untouched),
            // so B painting below is the bump's doing, not the write's.
            fx.signals[0].set(1);
            let f3 = observe_frame(&mut fx.runtime);
            assert!(
                f3.tag_present(TAG_A) && !f3.tag_present(TAG_B),
                "premise: a leaf-A write repaints A only — fills = {:?}",
                f3.fills
            );

            fx.signals[0].set(2);
            openapp_widget::bump_devtools_overlay_epoch();
            let f4 = observe_frame(&mut fx.runtime);
            assert!(
                f4.tag_present(TAG_A) && f4.tag_present(TAG_B),
                "an overlay-epoch bump on a frame with a dirty widget must still \
                 whole-tree paint (leaf B lies outside leaf A's damage clip) — \
                 fills = {:?}",
                f4.fills
            );

            fx.signals[0].set(3);
            let f5 = observe_frame(&mut fx.runtime);
            assert!(
                f5.tag_present(TAG_A) && !f5.tag_present(TAG_B),
                "the whole-tree frame is owed ONCE: the next leaf-A write is \
                 partial again — fills = {:?}",
                f5.fills
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Immediate-mode escape hatch — a `wants_continuous_repaint` widget in
// the arena (the §15.5 DevTools-pane shape: paint() reads the live
// trace ring, which dirties no widget) disables the skip for the WHOLE
// window: every idle frame still whole-tree paints.
// ════════════════════════════════════════════════════════════════════

/// Minimal immediate-mode leaf: paints a tag and declares
/// `wants_continuous_repaint` (its real-world analogue reads the trace
/// ring / a Cell / wall-clock in paint()).
struct ContinuousLeaf {
    tag: Color,
    size: Size,
}

impl Renderable for ContinuousLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.tag));
    }
}

impl Widget for ContinuousLeaf {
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
        "ContinuousLeaf"
    }
    fn wants_continuous_repaint(&self) -> bool {
        true
    }
}

const TAG_CONTINUOUS: Color = Color::rgba(0x00, 0xC0, 0xC0, 0xFF);

#[test]
#[allow(unsafe_code)]
fn continuous_repaint_widget_disables_the_skip() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) }; // DEFAULT env — engaged.
        let scope = SignalScope::new();
        scope.run(|| {
            // Two reactive leaves + ONE immediate-mode leaf.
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
                    Box::new(ContinuousLeaf {
                        tag: TAG_CONTINUOUS,
                        size: Size {
                            width: 20.0,
                            height: 20.0,
                        },
                    }) as Box<dyn Widget>,
                    openapp_geo::space::Rect::new(200.0, 200.0, 20.0, 20.0),
                ),
            ];
            let root = GridRoot::new(children);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(69).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(WINDOW);

            let _f1 = observe_frame(&mut runtime);
            // Frame 2: zero writes, fingerprint unchanged — but the
            // immediate-mode leaf must veto the skip for the window.
            let f2 = observe_frame(&mut runtime);
            assert_eq!(
                f2.idle_skip_event_count(),
                0,
                "a window hosting a wants_continuous_repaint widget must \
                 NEVER idle-skip (its pixels can change with zero dirty \
                 widgets — the §15.5 immediate-mode pane shape)"
            );
            assert!(
                f2.tag_present(TAG_CONTINUOUS) && f2.tag_present(TAG_A),
                "the no-skip frame whole-tree paints (continuous leaf + \
                 reactive leaf both fill) — fills = {:?}",
                f2.fills
            );
            assert_eq!(
                f2.frame_complete_count(),
                1,
                "a painted frame emits frame::complete as ever"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Gate-disabled control — explicit "0" opt-out: the disabled path
// NEVER skips and never emits paint::idle_skip. GREEN before AND after
// the fix.
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn gate_disabled_control_never_skips() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        let scope = SignalScope::new();
        scope.run(|| {
            let mut fx = build_fixture();
            let [leaf_a, leaf_b] = [fx.leaf_ids[0], fx.leaf_ids[1]];

            let _f1 = observe_frame(&mut fx.runtime);
            // Frame 2, zero writes — disabled gate: full repaint as ever.
            let f2 = observe_frame(&mut fx.runtime);
            assert_eq!(
                f2.idle_skip_event_count(),
                0,
                "gate-disabled control: never emits paint::idle_skip"
            );
            assert!(
                f2.tag_present(TAG_A) && f2.tag_present(TAG_B),
                "gate-disabled control: every leaf paints on every frame — \
                 fills = {:?}",
                f2.fills
            );
            assert_eq!(
                f2.paint_span_count(leaf_a),
                1,
                "gate-disabled control: leaf A emits exactly ONE span per frame"
            );
            assert_eq!(
                f2.paint_span_count(leaf_b),
                1,
                "gate-disabled control: leaf B emits exactly ONE span per frame"
            );
        });
    });
}
