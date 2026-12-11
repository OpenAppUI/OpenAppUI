//! **V02-A — a frame this window OWED a pending-paint wake for MUST paint
//! even when the computed `DamageSet` is EMPTY (the D3 no-Signal
//! subscription-boundary contract).**
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! The `SignalRuntime::mark_pending_paint*` family documents "causes a
//! repaint". A widget that redraws off state the reactive graph never
//! subscribes to — the canonical case is `SheetView`, whose paint body
//! walks a `GridModel` mutated through a plain `Rc<RefCell<_>>` and whose
//! repaint is driven by a `GridChange` subscription that fires
//! `mark_pending_paint_for(owner)` WITHOUT dirtying any arena widget —
//! rides that channel. Under the opt-out engaged partial-repaint default
//! such a frame has ZERO dirty widgets ⇒ `compute_damage_set` is EMPTY;
//! with an unchanged frame fingerprint the steady-idle skip
//! (ARCH §15.3 `paint::idle_skip`) SWALLOWS the frame: the model updated
//! but the window painted nothing until the NEXT genuinely-dirty input.
//! That is the owner's live Cmd+V paste-repaint stall (instrumented:
//! `dirty_widgets == 0` on paste vs `1` on click) — the
//! `mark_pending_paint*` "causes a repaint" contract silently failing.
//!
//! The fix (P3.5.8 `whole_window_paint_dirty` precedent, generalized to
//! the pending-paint channel): capture — AT TICK-TOP, before `flush`
//! clears the owner set — whether THIS window owed a pending-paint wake
//! this frame, and when it did AND the damage set is empty, force the
//! full-window repaint instead of idle-skipping.
//!
//! ════════════════════════════════════════════════════════════════════
//! Band-aid immunity
//! ════════════════════════════════════════════════════════════════════
//!
//! - The assertion is on REAL PAINTED OUTPUT (the recorder's fills), not
//!   on an internal flag: the owed frame must fill the NEW model color.
//!   A "fix" that flips a bit without driving the widget walk fails it.
//! - **Steady-idle sanity** (pre-owed frame): a frame with no owed mark
//!   and no dirty widget MUST still idle-skip (paint nothing, emit
//!   `paint::idle_skip`). A "fix" that blanket-disables the skip trips
//!   this — forcing the surgical owed-gated behavior.
//! - **Re-arm** (post-owed frame): once the owed frame has painted, the
//!   NEXT no-owed idle frame re-arms the skip — pins that the owed flag
//!   is consumed per-frame, never latched.
//!
//! # RED-on-disk-first (AP#15)
//!
//! RED against the pre-fix runtime: the owed empty-damage frame
//! idle-skips, so the NEW model color never enters the recorder's fills
//! and the frame emits `paint::idle_skip` instead of `frame::complete`.
//! Confirmed via revert-replay before landing.
//!
//! # Harness
//!
//! Singleton worker + file-local ENV mutex with an RAII restore guard
//! (restore = REMOVE; unset IS the engaged default) — the
//! `damage_idle_skip_steady_frame.rs` shape. The window is driven
//! through the REAL `Runtime::tick` surface (not a bare `paint` call) so
//! the tick-top capture the fix installs is genuinely exercised.

#![deny(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;

use openapp_geo::{Rect, Size};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_trace::{TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── env critical-section lock ─────────────────────────────────────────

static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

struct EnvRestoreGuard;
impl Drop for EnvRestoreGuard {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
    }
}

// ── Singleton worker (thread-affinity routing) ────────────────────────

use openapp_test_worker::on_main;

// ── Recording painter (captures solid fills) ──────────────────────────

struct FillRecorder {
    fills: Vec<Color>,
}

impl FillRecorder {
    fn new() -> Self {
        Self { fills: Vec::new() }
    }
}

impl openapp_paint::PainterSealForTest for FillRecorder {}
impl Painter for FillRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        if let Paint::Solid(c) = paint {
            self.fills.push(*c);
        }
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    fn clip_to_damage_rects(&mut self, _rects: &[Rect]) {}
    fn clear_active_clip(&mut self, _color: Color) {}
}

// ── Fixture — a leaf whose fill color encodes a NON-signal model ──────
//
// The `model` is a bare `Rc<Cell<u32>>` — the reactive graph never
// subscribes to it, so mutating it dirties NO arena widget (the D3
// no-Signal boundary the `SheetView` GridModel rides). `paint` reads the
// live model and fills a color derived from it; a full repaint therefore
// shows the CURRENT model value, an idle-skip shows nothing.

fn color_for(value: u32) -> Color {
    // Distinct, unambiguous per-value colors.
    match value {
        0 => Color::rgba(0x10, 0x10, 0x10, 0xFF),
        1 => Color::rgba(0xE0, 0x20, 0x20, 0xFF),
        _ => Color::rgba(0x20, 0xE0, 0x20, 0xFF),
    }
}

struct ModelLeaf {
    model: Rc<Cell<u32>>,
}

impl Renderable for ModelLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Reads the model through a plain Cell — NO Signal::get, so this
        // read registers no reactive edge and no paint-dirty ever flips
        // from a model mutation.
        let v = self.model.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(color_for(v)));
    }
}

impl Widget for ModelLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ModelLeaf"
    }
}

const WINDOW: Size = Size {
    width: 400.0,
    height: 400.0,
};

fn idle_skip_count(records: &[TraceRecord]) -> usize {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "paint::idle_skip")
        .count()
}

fn frame_complete_count(records: &[TraceRecord]) -> usize {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "frame::complete")
        .count()
}

// ════════════════════════════════════════════════════════════════════
// WITNESS — an owed pending-paint frame with an empty damage set paints
// the new model value; the steady-idle frames around it still skip.
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn owed_pending_paint_forces_repaint_of_empty_damage_frame() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) }; // DEFAULT env — partial repaint engaged.

        let scope = SignalScope::new();
        scope.run(|| {
            let window = WindowId::from_raw(NonZeroU64::new(77).unwrap());
            let owner = window.raw().get();
            let model = Rc::new(Cell::new(0u32));

            let mut runtime = Runtime::new(window);
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(ModelLeaf {
                model: Rc::clone(&model),
            }));
            runtime.set_root(root_id);

            let mut painter = FillRecorder::new();

            // ── Frame 1: fresh insert, all-dirty → full paint of value 0. ──
            runtime.tick(&[], WINDOW, &mut painter);
            assert!(
                painter.fills.contains(&color_for(0)),
                "frame 1 (all-dirty) must paint the initial model color — fills = {:?}",
                painter.fills
            );

            // ── Frame 2: steady idle (no owed mark, no dirty widget). ──
            painter.fills.clear();
            let sub2 = TestSubscriber::install();
            runtime.tick(&[], WINDOW, &mut painter);
            let recs2 = sub2.subscriber().records();
            drop(sub2);
            assert_eq!(
                idle_skip_count(&recs2),
                1,
                "frame 2 (no owed mark) must idle-skip exactly once"
            );
            assert!(
                painter.fills.is_empty(),
                "frame 2 (steady idle) must paint NOTHING — fills = {:?}",
                painter.fills
            );

            // ── Frame 3: THE WITNESS. Mutate the model through the plain
            //    Cell (no Signal write → no widget dirtied) and record an
            //    OWED pending-paint for THIS window, exactly as the
            //    SheetView GridChange subscription does. Then tick once. ──
            model.set(1);
            SignalRuntime::mark_pending_paint_for(owner);
            painter.fills.clear();
            let sub3 = TestSubscriber::install();
            runtime.tick(&[], WINDOW, &mut painter);
            let recs3 = sub3.subscriber().records();
            drop(sub3);

            assert!(
                painter.fills.contains(&color_for(1)),
                "OWED empty-damage frame must force a full repaint that paints the \
                 NEW model color (value 1) — fills = {:?}",
                painter.fills
            );
            assert!(
                !painter.fills.contains(&color_for(0)),
                "the owed repaint must show ONLY the new model value, not the stale one \
                 — fills = {:?}",
                painter.fills
            );
            assert_eq!(
                idle_skip_count(&recs3),
                0,
                "the owed frame must NOT idle-skip"
            );
            assert_eq!(
                frame_complete_count(&recs3),
                1,
                "the owed frame paints, so it emits exactly ONE frame::complete"
            );

            // ── Frame 4: no new owed mark → the skip re-arms. ──
            painter.fills.clear();
            let sub4 = TestSubscriber::install();
            runtime.tick(&[], WINDOW, &mut painter);
            let recs4 = sub4.subscriber().records();
            drop(sub4);
            assert_eq!(
                idle_skip_count(&recs4),
                1,
                "with no fresh owed mark the idle skip must RE-ARM (the owed flag is \
                 consumed per-frame, never latched)"
            );
            assert!(
                painter.fills.is_empty(),
                "re-armed idle frame paints nothing — fills = {:?}",
                painter.fills
            );
        });
    });
}
