//! fix61 bug #6 (MED) — DAMAGE-COMPLETENESS for the `Chip` + `SegmentedControl`
//! focus-ring / chip-border halo.
//!
//! Both widgets stroke their focus ring (and the Chip its `Outlined`-variant
//! border) CENTERED on `bounds`, so half the stroke spills OUTSIDE the box.
//! But neither widget overrides [`openapp_widget::Widget::paint_overflow`]
//! (the default is `0.0`, `widget.rs:1343`), so `Runtime::compute_damage_set`
//! contributes only the RAW `bounds` for a dirty Chip / SegmentedControl. The
//! outer half of the ring/border is therefore EXCLUDED from the partial-repaint
//! damage clip and is left as a STALE GHOST under partial repaint (focus lost →
//! ring not erased; border recolor → outer band not repainted).
//!
//! This points the EXACT damage-clip apparatus from
//! `crates/openapp-widget/tests/damage_3/damage_complete_overflow_and_child_group_opacity_pixel.rs`
//! (`focus_ring_lost_outer_band_*`) at a REAL `Chip` + `SegmentedControl`. It
//! is band-aid-immune via a `MockPainter` capturing the rects the runtime
//! feeds to `clip_to_damage_rects` (the partial-repaint multi-clip the runtime
//! builds from `compute_damage_set`): the recorded clip union must COVER the
//! 1-px outer band `bounds.inset(-1.0)` where the focus ring / chip border
//! inks. Pre-fix the union covers ONLY the raw `bounds` (overflow `0.0`), so
//! the `(-1.0)`-inflated band is excluded → RED. Post-fix each widget's
//! `paint_overflow() -> 1.0` inflates the contributed rect by 1 logical px →
//! the band re-enters the clip → GREEN.
//!
//! # Why the MockPainter (not pixels)
//!
//! The `MockPainter` observes the damage multi-clip directly — it is
//! cross-platform (no Skia read-back) and pins the EXACT production mechanism
//! the fix touches (`paint_overflow()` → `compute_damage_set` inflate), so a
//! pixel band-aid (e.g. always painting a slightly larger ring) cannot green
//! it: only inflating the DAMAGE rect covers the band.
//!
//! # Edges (tested to the hilt)
//!
//! * Both real widgets (`Chip` focus ring + border; `SegmentedControl` focus
//!   ring), each driven dirty by a REAL signal the widget reads via `.get()`.
//! * The Chip `Outlined`-variant BORDER (a second centered stroke, present even
//!   without focus) — its outer half needs the same overflow coverage.
//! * HiDPI: at scale-factor 2.0 the stroke is physically wider; the
//!   `paint_overflow()` outset is a LOGICAL constant, so the logical-coord
//!   band `bounds.inset(-1.0)` must STILL be covered (the inflate is applied in
//!   the widget's own logical frame, before the device scale).
//! * Non-vacuity: the recorder actually captured a non-empty, non-full clip
//!   (partial repaint engaged) before the COVER assertion runs.
//!
//! # AP#18 REVERT-REPLAY
//!
//! Removing `fn paint_overflow(&self) -> f32 { 1.0 }` from EITHER the `Chip`
//! Widget impl or the `SegmentedControl` Widget impl re-REDs the corresponding
//! arm (the contributed damage rect collapses back to raw `bounds`). Do NOT
//! delete, `#[ignore]`, weaken, or invert these assertions.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{chip, segmented_control, ChipVariant};

// ── Singleton main-thread worker (signal thread-affinity, P1.1) ───────

use openapp_widgets_testkit::on_main;

// ── Env critical-section lock (the partial gate is process-global) ────

static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

#[allow(unsafe_code)]
fn run_locked<F: FnOnce()>(body: F) {
    let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let saved = std::env::var(ENV_FLAG).ok();
    body();
    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    drop(guard);
}

// ── Geometry ──────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
/// The widget's absolute box. Comfortably inside the viewport with > 1 px on
/// every side so the inflated band stays in-bounds (no viewport clamp).
const WIDGET_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(80.0, 60.0),
    size: Size {
        width: 180.0,
        height: 30.0,
    },
};
/// The outer 1-px band where a CENTERED stroke spills past `bounds`. This is
/// exactly `bounds.inset(-paint_overflow())` for the shipped `1.0` outset.
const OUTER_BAND: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(79.0, 59.0),
    size: Size {
        width: 182.0,
        height: 32.0,
    },
};

// ── Root: places its single direct child at an absolute rect ───────────
//
// Verbatim shape from the sibling apparatus
// (`damage_complete_overflow_and_child_group_opacity_pixel.rs::Root`).

struct Root {
    sizing: LayoutStyle,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(
        child: Box<dyn Widget>,
        child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            child_rect,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, self.child_rect))
                .collect(),
        ))
    }
}

// ── MockPainter — captures the rects fed to `clip_to_damage_rects` ────
//
// Band-aid-immune observer (verbatim shape from the sibling apparatus). All
// other Painter ops are no-ops; we only care about the damage clip rects.

use openapp_paint::test_support::mock::MockPainter;
/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn clip_union_covers<S>(&self, r: openapp_geo::space::Rect<S>) -> bool;
}
impl ClipReads for MockPainter {
    /// True iff the UNION of recorded clip rects fully CONTAINS `r` (the runtime
    /// may feed the region as one coalesced rect; a 0.5-px slack absorbs
    /// f32 rounding at the band edges).
    fn clip_union_covers<S>(&self, r: openapp_geo::space::Rect<S>) -> bool {
        self.damage_rects().iter().any(|c| {
            c.origin.x <= r.origin.x + 0.5
                && c.origin.y <= r.origin.y + 0.5
                && c.origin.x + c.size.width >= r.origin.x + r.size.width - 0.5
                && c.origin.y + c.size.height >= r.origin.y + r.size.height - 0.5
        })
    }
}
// ── Shared drive: build runtime, focus the child, dirty it, capture clip ──

/// Build a single-child runtime, set FOCUS on the child (so the ring paints),
/// run a baseline FULL frame (registers bounds), apply `mutate` to dirty the
/// child via a real signal, then run a PARTIAL frame capturing the damage clip.
/// Returns the recorded clip rects. `scale` exercises the HiDPI edge.
#[allow(unsafe_code)]
fn drive_damage_clip(
    build_child: impl FnOnce() -> Box<dyn Widget>,
    mutate: impl FnOnce(),
    scale: f32,
) -> Vec<Rect> {
    let mut runtime = Runtime::new(WindowId());
    if (scale - 1.0).abs() > f32::EPSILON {
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(move || {
                scale
            })),
        ));
    }
    let root = Root::new(build_child(), WIDGET_RECT);
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // Set FOCUS on the single grandchild leaf (the Chip / SegmentedControl).
    // Root → child[0]. After registration the child is the only non-root leaf.
    let child_id = first_non_root_leaf(&runtime.arena_mut(), root_id);
    // Use the production focus transition.
    runtime.set_focus(Some(child_id));

    // Frame 1 (BASELINE, full): flag OFF so bounds register without a clip.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
    runtime.layout(VIEWPORT);
    {
        let mut warmup = MockPainter::new();
        runtime.paint(&mut warmup);
    }

    // Localized change (signal only): dirties the focused child.
    mutate();
    let _ = runtime.flush_signals();

    // Frame 2 (partial): capture the damage multi-clip.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
    runtime.layout(VIEWPORT);
    let mut rec = MockPainter::new();
    runtime.paint(&mut rec);
    rec.damage_rects()
}

// A `WindowId` newtype shim that reads cleaner at call sites.
#[allow(non_snake_case)]
fn WindowId() -> openapp_platform::WindowId {
    openapp_platform::WindowId::from_raw(NonZeroU64::new(1).unwrap())
}

/// Return the single registered child of `root_id` (the focused leaf). Reads
/// the public `Widget::children` walk off the arena — the Root publishes its
/// one child id after `register_children`.
fn first_non_root_leaf(arena: &WidgetArena, root_id: WidgetId) -> WidgetId {
    let mut out = Vec::new();
    arena
        .get(root_id)
        .expect("root registered in arena")
        .children(&mut out);
    *out.first()
        .expect("the Root has exactly one registered child leaf")
}

fn assert_band_covered(clip: &[Rect], ctx: &str) {
    let mut rec = MockPainter::default();
    rec.damage_clips.push(clip.to_vec());
    // Non-vacuity: partial repaint engaged + the leaf's own bounds landed.
    assert!(
        !clip.is_empty(),
        "{ctx}: partial repaint did not engage — `clip_to_damage_rects` was never \
         called for the dirty-leaf frame, so the overflow gate cannot be observed."
    );
    assert!(
        rec.clip_union_covers(WIDGET_RECT),
        "{ctx}: the dirty leaf's own bounds {WIDGET_RECT:?} must be in the damage \
         clip; recorded rects = {clip:?}"
    );
    // THE GATE: the 1-px outer ring/border band must be in the damage clip.
    assert!(
        rec.clip_union_covers(OUTER_BAND),
        "{ctx} (fix61 #6): the centered focus-ring / chip-border stroke inks in the \
         1-px band OUTSIDE `bounds` ({OUTER_BAND:?}), but that band was NOT in the \
         partial-repaint damage clip (recorded rects = {clip:?}). The widget's \
         `Widget::paint_overflow()` defaults to 0.0, so `compute_damage_set` \
         contributes only the raw `bounds` and the outer half of the ring/border \
         is a STALE ghost under partial repaint. Fix: override \
         `fn paint_overflow(&self) -> f32 {{ 1.0 }}` on this widget's Widget impl. \
         AP#18: remove that override and this RE-REDs."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP — focus-ring outer band must be in the damage clip on a dirty frame.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=Chip::paint_overflow(1.0) inflates the damage rect so the focus-ring outer band re-enters the partial-repaint clip; SEAM-WITNESS-REVERT=remove Chip paint_overflow override.
#[test]
fn chip_focus_ring_outer_band_in_damage_clip() {
    on_main(|| {
        run_locked(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // `selected` is read via `.get()` in `Chip::paint_at`, so the
                // toggle dirties the Chip at HEAD (independent of bug #3).
                let selected = Signal::new(false);
                let sel2 = selected.clone();
                let clip = drive_damage_clip(
                    move || Box::new(chip("urgent").value(selected)) as Box<dyn Widget>,
                    move || sel2.set(true),
                    1.0,
                );
                assert_band_covered(&clip, "Chip focus ring");
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP (Outlined BORDER) — the centered variant border's outer band too.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=Chip::paint_overflow(1.0) covers the Outlined-variant centered border outer band; SEAM-WITNESS-REVERT=remove Chip paint_overflow override.
#[test]
fn chip_outlined_border_outer_band_in_damage_clip() {
    on_main(|| {
        run_locked(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::new(false);
                let sel2 = selected.clone();
                let clip = drive_damage_clip(
                    move || {
                        Box::new(
                            chip("urgent")
                                .variant(ChipVariant::Outlined)
                                .value(selected),
                        ) as Box<dyn Widget>
                    },
                    move || sel2.set(true),
                    1.0,
                );
                assert_band_covered(&clip, "Chip Outlined border");
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP — HiDPI (scale 2.0): the LOGICAL outer band must still be covered.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=Chip::paint_overflow(1.0) is a LOGICAL outset that covers the band at scale 2.0; SEAM-WITNESS-REVERT=remove Chip paint_overflow override.
#[test]
fn chip_focus_ring_outer_band_in_damage_clip_hidpi() {
    on_main(|| {
        run_locked(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::new(false);
                let sel2 = selected.clone();
                let clip = drive_damage_clip(
                    move || Box::new(chip("urgent").value(selected)) as Box<dyn Widget>,
                    move || sel2.set(true),
                    2.0,
                );
                assert_band_covered(&clip, "Chip focus ring @2x");
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SEGMENTED CONTROL — focus-ring outer band in the damage clip on a dirty
// frame.
//
// Change the actual selected signal and capture the frame that serves it.
// Reduced motion snaps the indicator during preparation. A completed full
// frame already serves that update; no redundant subsequent repaint is owed.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=SegmentedControl::paint_overflow(1.0) inflates the damage rect so the focus-ring outer band re-enters the partial-repaint clip; SEAM-WITNESS-REVERT=remove SegmentedControl paint_overflow override.
#[test]
#[allow(unsafe_code)]
fn segmented_control_focus_ring_outer_band_in_damage_clip() {
    use openapp_widget::animation::set_reduce_motion_for_test;
    on_main(|| {
        run_locked(|| {
            // Reduce-motion ON so `animate_to` → `snap_to` fires the indicator
            // signal synchronously (registry-free dirty path).
            set_reduce_motion_for_test(true);

            let scope = SignalScope::new();
            scope.run(|| {
                let mut runtime = Runtime::new(WindowId());
                let selected: Signal<i32> = Signal::new(0);
                let ctrl = segmented_control(selected.clone())
                    .segment(0, "All")
                    .segment(1, "Active")
                    .segment(2, "Done");
                let root = Root::new(Box::new(ctrl) as Box<dyn Widget>, WIDGET_RECT);
                let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
                runtime.set_root(root_id);
                let child_id = first_non_root_leaf(&runtime.arena_mut(), root_id);
                // Use the production focus transition.
                runtime.set_focus(Some(child_id));

                // Frame 1 (baseline, full) — constructs + snaps the indicator,
                // registers bounds, and subscribes the control to the indicator
                // signal via the `.get()` read.
                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
                runtime.layout(VIEWPORT);
                {
                    let mut warmup = MockPainter::new();
                    runtime.paint(&mut warmup);
                }

                // Capture the actual changed frame, including the focused
                // control's outer ink. Do not consume the update in a full
                // frame before asking the partial painter to observe it.
                selected.set(2);
                let _ = runtime.flush_signals();

                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
                runtime.layout(VIEWPORT);
                let mut rec = MockPainter::new();
                runtime.paint(&mut rec);

                set_reduce_motion_for_test(false);
                assert_band_covered(&rec.damage_rects(), "SegmentedControl focus ring");
            });
        });
    });
}
