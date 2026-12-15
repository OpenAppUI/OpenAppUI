//! Phase 4.10 — P4.10.19: Partial-repaint ENGAGED-path coverage seam (§7.5).
//!
//! ════════════════════════════════════════════════════════════════════
//! GREEN COVERAGE SEAM — *not* an AP#15 INTENTIONAL-RED witness.
//! ════════════════════════════════════════════════════════════════════
//!
//! Card: `docs/build/phase4.10/p4-10-19-partial-repaint-engaged-coverage.md`.
//! Index: `docs/build/phase4.10/INDEX.md`.
//!
//! **Why this is GREEN, not RED.** `docs/architectural_debt.md` Entry 19
//! ("Partial repaint §7.5 env-gated OFF by default; engaged path has zero
//! test coverage") is a *coverage* gap, NOT a missing-wiring gap. The
//! partial-repaint engaged path EXISTS and is CORRECT on this tree
//! (`runtime.rs` — `clip_to_damage_rects`, `clear_active_clip`, and the
//! `skip_self` off-damage gate); it is merely env-gated OFF by default
//! behind `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` and shipped UNTESTED.
//!
//! Per the card's §"Why no RED witness" the honest gate here is
//! **coverage + correctness** (`is_red = false`):
//!   - An engaged-path witness is GREEN today (the path is already
//!     correct) → it is coverage, not RED.
//!   - A default-OFF off-damage-skip witness would be RED only because the
//!     default is OFF, and greening it would require flipping the default
//!     ON — an OPEN v0.1 product question the ARCHITECT ruled is NOT in
//!     Phase-4 scope. That is the Phase-4.8 structural trap (RED-for-a-
//!     reason yet un-greenable by the phase's mechanism). FORBIDDEN — see
//!     the card §"FORBIDDEN shortcuts".
//!
//! This seam therefore drives the PRODUCTION `Runtime::paint` with the
//! flag **ON** and pins the §7.5 partial-region behavior, plus a flag-OFF
//! negative control that makes the engaged assertions non-trivial.
//!
//! # What the seam observes (the recorder)
//!
//! `clip_to_damage_rects` / `clear_active_clip` are default-impl no-ops on
//! the `Painter` trait; `MockPainter` records them in its `damage_clips` /
//! `clears` side channels (U5-13): every clip rect, every clear color, and
//! every *tagged* `fill_rect` it receives.
//! Each leaf paints a uniquely-colored `fill_rect` as its "I painted" tag;
//! the recorder reports which tags fired.
//!
//! # Engaged-path assertions (flag ON)
//!
//!   (a) The runtime applies `clip_to_damage_rects(&rects)` and the
//!       recorded clip **intersects the dirty leaf's rect** (multi-clip
//!       applied — widgets outside the DamageSet region are clipped out).
//!   (b) The runtime calls `clear_active_clip(color)` — the clear fired
//!       UNDER the active damage clip (clear-under-clip preserves prior-
//!       frame pixels outside the damage region).
//!   (c) The `skip_self` gate suppresses the off-damage leaf's
//!       `widget.paint()` body → the dirty-leaf tag is PRESENT and the
//!       off-damage tag is ABSENT. The dirty leaf (inside damage) paints;
//!       the off-damage leaf (outside damage) does not. This is the
//!       "frame-N pixels inside damage match the whole-tree reference,
//!       pixels outside are skipped" §7.5 contract.
//!
//! # Negative control (flag OFF)
//!
//! With the env flag unset, `damage_rect` is zeroed unconditionally
//! (`runtime.rs`), so BOTH leaves paint and NO damage clip / clear-under-
//! clip is applied. The recorder shows both tags PRESENT and no recorded
//! damage clip. An eventual v0.1 default-ON flip (the open product
//! question) would invert THIS expectation in lockstep while the engaged
//! test passes unchanged.
//!
//! # Mutation-resistance (band-aid-immune, AC #3)
//!
//! Forcing `damage_rect = None` unconditionally at the engagement site in
//! `runtime.rs` makes engaged assertion (c) FAIL (the off-damage leaf
//! would then paint, so its tag would be present) while the negative
//! control still passes. A seam that passes under that mutation would not
//! actually observe the partial-region skip → gate failure. The maker
//! re-runs that check by hand and reverts (no production edit lands here).
//!
//! # env is process-global → single-threaded harness
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is read via `std::env::var` at
//! paint time, which is process-global. Both tests run on the SAME
//! singleton worker thread (the `on_main` routing below) and the harness
//! is invoked with `--test-threads=1` per the card's AC #1, so the two
//! tests never race on the env var. Each test sets the var, drives one
//! frame, and removes it again within the same critical section.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Mirrors `dirty_paint_only_signal_write_doesnt_mark_layout` /
// `seam_bounds_to_paint`. A single dedicated thread serializes every
// `on_main` job, which ALSO serializes the env-var set/remove critical
// section across the two tests in this binary.

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── File-local env-var serialization lock (de-flake) ──────────────────
//
// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is read via `std::env::var` at
// paint time, which is process-GLOBAL. The default `cargo test` /
// `cargo nextest` harness runs the `#[test]` fns of THIS binary as
// concurrent threads (test-threads=8 under the canonical nextest
// config). The `on_main` singleton-worker routing below serializes the
// *paint jobs* on one worker thread, but it does NOT, by itself,
// serialize the env set/remove against a sibling test fn that has
// already submitted (or is about to submit) its own job: a test fn can
// set the flag, dispatch the warm-up frame, and have a sibling's job
// interleave its own `remove_var` on the worker between this fn's set
// and its observed paint — flipping the engaged arm under the other
// test's feet. Acquiring this lock at the top of EVERY fn that
// set/reads `ENV_FLAG` and HOLDING it across the entire
// set -> Runtime::paint -> unset critical section forces those fns to
// run strictly one-at-a-time within this binary, killing the race.
//
// No new dependency: `std::sync::{Mutex, OnceLock}` only (already in
// scope). `OnceLock` gives the const-compatible lazy init the 2021
// edition wants (a non-const `Mutex::new(())` cannot initialize a
// plain `static`).
fn engaged_env_lock() -> &'static Mutex<()> {
    static ENGAGED_ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    ENGAGED_ENV_LOCK.get_or_init(|| Mutex::new(()))
}

// Per-leaf paint tags. Each leaf fills its bounds with a uniquely-colored
// solid paint; the `MockPainter` records the fill color so the seam can
// tell which leaves' `paint()` bodies ran. The runtime's `skip_self` gate
// suppresses the off-damage leaf's body → its tag never reaches the
// recorder.
const DIRTY_TAG: Color = Color::rgba(0xAA, 0x00, 0x00, 0xFF);
const OFF_DAMAGE_TAG: Color = Color::rgba(0x00, 0x00, 0xBB, 0xFF);

// ── Local recording painter (the band-aid-immune observer) ────────────
//
// REQUIRED instead of the shared `MockPainter`: `MockPainter` inherits the
// default-impl NO-OPs for `clip_to_damage_rects` / `clear_active_clip`, so
// it cannot witness the engaged path's clip + clear at all (asserting
// through it = false green; FORBIDDEN per the card). This recorder
// captures those two methods plus the per-leaf `fill_rect` tags.

/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn any_clip_intersects(
        &self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> bool;
    fn tag_present(&self, tag: Color) -> bool;
}
impl ClipReads for MockPainter {
    /// True iff any recorded clip rect intersects `r` (assertion (a)).
    // Identity-only fixture: native clips versus the independent committed allocation.
    fn any_clip_intersects(
        &self,
        r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> bool {
        self.damage_rects().iter().any(|c| {
            if c.size.width <= 0.0
                || c.size.height <= 0.0
                || r.size.width <= 0.0
                || r.size.height <= 0.0
            {
                return false;
            }
            let ax0 = c.origin.x;
            let ay0 = c.origin.y;
            let ax1 = ax0 + c.size.width;
            let ay1 = ay0 + c.size.height;
            let bx0 = r.origin.x;
            let by0 = r.origin.y;
            let bx1 = bx0 + r.size.width;
            let by1 = by0 + r.size.height;
            ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
        })
    }

    /// True iff the given tag color was recorded as a `fill_rect`.
    fn tag_present(&self, tag: Color) -> bool {
        self.fill_rect_colors().contains(&tag)
    }
}
// ── Fixture widgets ───────────────────────────────────────────────────

/// The dirty leaf. Reads `color` in `paint()` ONLY (registers a
/// `FieldTag::PaintOnly` subscription edge — the same production
/// signal-write + `flush_signals()` PaintOnly route as
/// `dirty_paint_only_signal_write_doesnt_mark_layout`). Emits the
/// [`DIRTY_TAG`] fill as its "I painted" marker.
struct DirtyLeaf {
    color: Signal<u32>,
}

impl Renderable for DirtyLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Reading `color` here registers the `(id, color, PaintOnly)` edge
        // so a later `color.set()` flips paint_dirty on THIS leaf only.
        let _ = self.color.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(DIRTY_TAG));
    }
}

impl Widget for DirtyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "DirtyLeaf"
    }
}

/// The off-damage leaf. No signal subscription; never becomes paint-dirty
/// after the first frame. Emits the [`OFF_DAMAGE_TAG`] fill. Placed at
/// disjoint bounds so it lies OUTSIDE the dirty leaf's damage region.
struct StaticLeaf;

impl Renderable for StaticLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(OFF_DAMAGE_TAG));
    }
}

impl Widget for StaticLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "StaticLeaf"
    }
}

/// Two-child root that places its leaves at FIXED, DISJOINT parent-local
/// rects so the dirty leaf's damage region cannot intersect the off-damage
/// leaf's bounds. Places via the `structural_placement` post-solve hook
/// (P4.15.14-a2 — the ADR §(e) successor to the retired SA32
/// `__lay_out_children` pre-measure protocol).
///
/// Placement (parent-local, root at origin (0,0)):
///   - dirty leaf  → (0,   0,   40, 40)
///   - static leaf → (120, 120, 40, 40)
///     In a 200×200 viewport these never touch, so the dirty leaf's damage
///     rect (its own bounds, prev ∪ current) excludes the static leaf.
struct TwoLeafRoot {
    dirty: Option<Box<dyn Widget>>,
    stat: Option<Box<dyn Widget>>,
    dirty_id: Option<WidgetId>,
    stat_id: Option<WidgetId>,
}

const DIRTY_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 40.0,
        height: 40.0,
    },
};
const STATIC_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(120.0, 120.0),
    size: Size {
        width: 40.0,
        height: 40.0,
    },
};

impl Renderable for TwoLeafRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Root paints nothing of its own (no tag) — only the two leaves
        // emit tags, keeping the recorder's `fills` unambiguous.
    }
}

impl Widget for TwoLeafRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TwoLeafRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.dirty_id {
            out.push(id);
        }
        if let Some(id) = self.stat_id {
            out.push(id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.dirty.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.dirty_id = Some(id);
        }
        if let Some(child) = self.stat.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.stat_id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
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
        // The SAME fixed, disjoint DIRTY/STATIC parent-local rects the
        // retired `__lay_out_children` override returned, in the SAME
        // order `children()` returns the ids, re-stamped post-solve by
        // the connected structural-placement pass.
        let mut children = Vec::new();
        if let Some(id) = self.dirty_id {
            children.push(StructuralChildPlacement::new(id, DIRTY_RECT));
        }
        if let Some(id) = self.stat_id {
            children.push(StructuralChildPlacement::new(id, STATIC_RECT));
        }
        Some(StructuralPlacement::new(children))
    }
}

// ── Shared frame driver ───────────────────────────────────────────────

/// Outcome of one engaged/control frame, plus the fixture-sanity data the
/// assertions consume.
struct FrameOutcome {
    recorder: MockPainter,
    /// Absolute bounds of the dirty leaf (for assertion (a)'s intersect
    /// check).
    dirty_bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    /// Number of dirty widgets the DamageSet would contain — pinned to 1
    /// so assertion (c) isolates the single off-damage skip.
    dirty_widget_count: usize,
}

/// Build the fixture, drive an initial layout+paint to register the
/// PaintOnly edge and clear all dirty bits, then:
///   1. write the dirty-leaf signal (PaintOnly → flips paint_dirty on the
///      dirty leaf ONLY),
///   2. `flush_signals()` to drain the pending dirty queue into the arena,
///   3. paint a SECOND frame through a fresh `MockPainter` — THIS is the
///      frame the recorder observes.
///
/// `flag_on` controls whether `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1` is
/// set for the observed frame. The env var is set/removed entirely inside
/// this function, on the singleton worker thread, so the two tests never
/// observe each other's setting.
#[allow(unsafe_code)]
fn drive_frame(flag_on: bool) -> FrameOutcome {
    // De-flake: hold the file-local env lock across the WHOLE
    // set/remove -> paint -> unset critical section (the warm-up frame
    // below does a `remove_var`, and the observed frame does the
    // set/remove keyed by `flag_on`). Holding it for the entire fn body
    // serializes the two test fns of this binary against the
    // process-global `ENV_FLAG`, so neither can observe the other's
    // mutation mid-frame. `.unwrap_or_else(PoisonError::into_inner)`
    // tolerates a sibling test panicking while holding the guard (a
    // RED witness should still let the negative control run, not cascade
    // a poison panic that masks the real failure).
    let _env_guard = engaged_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Capture the prior process env so we restore it (not blindly unset)
    // after the frame — the partial-repaint default is now ON, so an unset
    // would re-engage the flag and leak ON into sibling tests.
    let saved = std::env::var(ENV_FLAG).ok();
    let scope = SignalScope::new();
    let outcome = scope.run(|| {
        let color = Signal::new(0xff_00_00_ffu32);

        let root = TwoLeafRoot {
            dirty: Some(Box::new(DirtyLeaf {
                color: color.clone(),
            })),
            stat: Some(Box::new(StaticLeaf)),
            dirty_id: None,
            stat_id: None,
        };

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(19).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);

        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };

        // ── Frame 0: register the PaintOnly edge + clear dirty bits. ──
        runtime.layout(viewport);
        {
            // Initial frame painted with the flag OFF so it is a plain
            // whole-tree paint regardless of which test calls us; the
            // observed frame is frame 1 below. The default is now ON, so OFF
            // must be EXPLICIT ("0"), not an unset.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            let mut warmup = MockPainter::new();
            runtime.paint(&mut warmup);
        }

        // Resolve the dirty leaf's id + absolute bounds (post-layout).
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            2,
            "fixture: TwoLeafRoot must register exactly two children"
        );
        let dirty_id = child_ids[0];
        let dirty_bounds = runtime
            .bounds_for_test_support()
            .get(dirty_id)
            .expect("dirty leaf must be bounded after layout");

        // Sanity: exactly one PaintOnly edge registered (the dirty leaf).
        assert_eq!(
            SignalRuntime::widget_subscription_count(dirty_id),
            1,
            "fixture: the dirty leaf must hold exactly one PaintOnly edge \
             from its paint() body"
        );

        // ── Write the PaintOnly signal → flips paint_dirty on the dirty
        //    leaf ONLY (NOT layout, NOT the static leaf). ──
        color.set(0x00_ff_00_ffu32);
        let _ = runtime.flush_signals();

        // Fixture-sanity: count how many widgets are paint-dirty now. This
        // must be exactly ONE (the dirty leaf), so the DamageSet has a
        // single entry and assertion (c) isolates the single off-damage
        // skip. We recompute it the same way `compute_damage_set` does:
        // walk the arena ids and count `paint_dirty`.
        let dirty_widget_count = {
            let mut n = 0usize;
            for id in [root_id, child_ids[0], child_ids[1]] {
                let bits = runtime
                    .arena()
                    .dirty_bits_for(id)
                    .expect("widget must have a sidecar entry");
                if bits.paint_dirty() {
                    n += 1;
                }
            }
            n
        };

        // ── Frame 1: the OBSERVED frame, through a fresh recorder. ──
        if flag_on {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        } else {
            // OFF must be EXPLICIT now that unset == ON.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        }
        let mut recorder = MockPainter::new();
        runtime.paint(&mut recorder);

        FrameOutcome {
            recorder,
            dirty_bounds,
            dirty_widget_count,
        }
    });
    // Restore the prior process env so no flag state leaks into the next
    // test on this thread (critical now that the default is ON).
    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    outcome
}

// ── Test 1: ENGAGED path (flag ON) — (a)/(b)/(c). ─────────────────────

#[test]
fn engaged_partial_repaint_clips_clears_and_skips_off_damage_leaf() {
    on_main(|| {
        let out = drive_frame(/* flag_on = */ true);
        let rec = &out.recorder;

        // Fixture-sanity: exactly one dirty widget → single-entry
        // DamageSet → assertion (c) isolates one skip.
        assert_eq!(
            out.dirty_widget_count, 1,
            "fixture: exactly one widget (the dirty leaf) must be paint-dirty \
             after the PaintOnly write — got {}. A multi-entry DamageSet \
             would defeat assertion (c)'s single-skip isolation.",
            out.dirty_widget_count
        );

        // (a) The runtime applied the damage multi-clip and the recorded
        //     clip intersects the dirty leaf's rect (widgets outside the
        //     DamageSet region are clipped out — multi-clip applied).
        assert!(
            !rec.damage_rects().is_empty(),
            "(a) ENGAGED path must call clip_to_damage_rects — recorder saw \
             ZERO clip rects. (If this is empty under the flag, the engaged \
             arm in runtime.rs did not fire.)"
        );
        assert!(
            rec.any_clip_intersects(out.dirty_bounds),
            "(a) the damage clip must intersect the dirty leaf rect {:?}; \
             recorded clip rects = {:?}",
            out.dirty_bounds,
            rec.damage_rects()
        );

        // (b) The clear fired UNDER the active damage clip (clear-under-
        //     clip preserves prior-frame pixels outside the damage region).
        assert!(
            !rec.clears.is_empty(),
            "(b) ENGAGED path must call clear_active_clip under the active \
             damage clip — recorder saw ZERO clears."
        );

        // (c) The off-damage leaf's paint() body is skipped (skip_self):
        //     dirty-leaf tag PRESENT, off-damage tag ABSENT.
        assert!(
            rec.tag_present(DIRTY_TAG),
            "(c) the dirty leaf (inside damage) must paint — its tag is \
             absent. Recorded fills = {:?}",
            rec.fill_rect_colors()
        );
        assert!(
            !rec.tag_present(OFF_DAMAGE_TAG),
            "(c) the off-damage leaf (outside damage) must be SKIPPED by \
             skip_self — its tag is PRESENT, so the partial-region skip did \
             not happen. THIS is the assertion the damage_rect=None mutation \
             (AC #3) breaks. Recorded fills = {:?}",
            rec.fill_rect_colors()
        );
    });
}

// ── Test 2: NEGATIVE CONTROL (flag OFF) — both leaves paint, no clip. ──

#[test]
fn default_off_paints_both_leaves_with_no_damage_clip() {
    on_main(|| {
        let out = drive_frame(/* flag_on = */ false);
        let rec = &out.recorder;

        // Same fixture invariant as the engaged test.
        assert_eq!(
            out.dirty_widget_count, 1,
            "fixture: exactly one widget must be paint-dirty after the \
             PaintOnly write — got {}",
            out.dirty_widget_count
        );

        // With the flag OFF, runtime.rs zeroes `damage_rect` and the
        // skip_self gate is suppressed: BOTH leaves paint.
        assert!(
            rec.tag_present(DIRTY_TAG),
            "negative control: the dirty leaf must paint with the flag OFF. \
             Recorded fills = {:?}",
            rec.fill_rect_colors()
        );
        assert!(
            rec.tag_present(OFF_DAMAGE_TAG),
            "negative control: the off-damage leaf MUST also paint with the \
             flag OFF (no skip_self) — its tag is absent. This is what makes \
             assertion (c) non-trivial: the off-damage tag is present here \
             and absent in the engaged test, so the engaged test is genuinely \
             observing the partial-region skip. Recorded fills = {:?}",
            rec.fill_rect_colors()
        );

        // And NO damage multi-clip / clear-under-clip is applied (the
        // engaged-only methods stay silent).
        assert!(
            rec.damage_rects().is_empty(),
            "negative control: NO clip_to_damage_rects must fire with the \
             flag OFF — recorder saw clip rects {:?}",
            rec.damage_rects()
        );
        assert!(
            rec.clears.is_empty(),
            "negative control: NO clear_active_clip must fire with the flag \
             OFF — recorder saw clears {:?}. (Note: the v0.1 default path \
             clears the whole canvas via begin_frame_into, NOT via \
             clear_active_clip, so the recorder sees zero here.)",
            rec.clears
        );

        // FORWARD NOTE (NOT this card): if the open v0.1 product question
        // resolves to flip the default ON, the two `OFF_DAMAGE_TAG` /
        // clip / clear expectations above invert in lockstep (the flip
        // commit's job) and the engaged test passes unchanged.
    });
}
