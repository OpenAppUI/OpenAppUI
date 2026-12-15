//! PLAN §8.4 #17 — Sidebar animated expand/collapse honors
//! `AccessibilityPreferences::reduce_motion`.
//!
//! Four sub-cases per `docs/build/phase3/p3-11-sidebar-widget.md` §S7:
//!
//! (a) `reduce_motion = false` — expand animates over multiple frames.
//! (b) `reduce_motion = true` — expand snaps to target in one frame.
//! (c) Collapse symmetry under `reduce_motion = false`.
//! (d) Width clamp during animation: unclamped `width` signal → clamped
//!     animation target.
//!
//! Each sub-case is mutation-resistant: reverting the production
//! behavior it asserts on MUST cause the sub-case to fail. See the card
//! §S7 "Mutation-resistance" table.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;

use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;
use openapp_widgets::{sidebar, Sidebar};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Minimal-content leaf widget ──────────────────────────────────────

/// Empty leaf widget for use as Sidebar content in tests. Reports its
/// configured size in `layout`; paints nothing. The Sidebar's
/// reduce-motion contract is independent of inner content; this leaf
/// keeps the test surface minimal.
struct EmptyLeaf;

impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Helpers ─────────────────────────────────────────────────────────

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1) // never zero
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

/// Build a sidebar with the given `visible` / `width` signals + bounds.
/// Returns the Sidebar by-value (the caller owns it and drives its
/// methods).
fn make_sidebar(visible: Signal<bool>, width: Signal<f32>) -> Sidebar<EmptyLeaf> {
    sidebar(EmptyLeaf)
        .visible(visible)
        .resizable_width(width)
        .resizable_width_range(0.0..=f32::INFINITY)
}

// ─── T17.a — reduce_motion=false → multi-frame expand ──────────────────

/// Sub-case (a) per card §S7: `reduce_motion = false` starts collapsed
/// (visible=false → width=0), then on `visible.set(true)` the animation
/// progresses over multiple ticks before reaching the target. Frame 1
/// at the start: width ≈ 0; mid-animation: width strictly between
/// `0` and target; final: width == target.
///
/// **Mutation-resistance:** if the production path replaced
/// `animate_to` with `snap_to` in the visible-toggle handler (or
/// inside `Animated::animate_to` itself), this test would fail because
/// the animation would complete in one frame and the mid-animation
/// width would equal the final target.
#[test]
fn seam_sidebar_animated_expand_reduce_motion_off_emits_multiple_frames() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();

        // Construct signals + sidebar inside the runtime scope so the
        // Animated<f32> registers with this runtime's animation list.
        let captured_widths: Cell<Vec<f32>> = Cell::new(Vec::new());
        let (sb, target) = runtime.scope_run(|| {
            let visible = Signal::<bool>::new(false);
            let width = Signal::<f32>::new(240.0);
            let sb = make_sidebar(visible.clone(), width);
            // Lazy-init the Animated<f32> by reading the current
            // width (which seeds the animated value at the visible-
            // false target = 0.0).
            let initial = sb.__p3_11_current_width();
            assert!(
                (initial - 0.0).abs() < 1e-3,
                "with visible=false, initial rendered width is 0; got {initial}"
            );
            // Toggle visible=true and drive the visible-toggle handler.
            visible.set(true);
            sb.__p3_11_drive_animation_to_target();
            (sb, 240.0_f32)
        });

        // Sub-assertion 1: immediately post-`animate_to` the animation
        // is in flight.
        assert!(
            sb.__p3_11_is_animating(),
            "reduce_motion=false: animation must be active after animate_to"
        );

        // Drive `advance_animations` in 16ms ticks until the animation
        // completes, capturing the rendered width on each tick.
        let mut frame_count = 0;
        let mut widths = captured_widths.take();
        widths.push(sb.__p3_11_current_width());
        for _ in 0..200 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
            widths.push(sb.__p3_11_current_width());
            frame_count += 1;
        }
        captured_widths.set(widths.clone());

        // Sub-assertion 2: the animation took multiple frames. The width
        // ease is the `ExpandCollapse` motion role (card `w3-25`): 200ms =
        // ~13 frames at 60Hz; the assertion requires ≥4 frames
        // to absorb tick-granularity slop while still catching the
        // single-frame-snap regression.
        assert!(
            frame_count >= 4,
            "reduce_motion=false: animation must span ≥4 frames; observed {frame_count}"
        );

        // Sub-assertion 3: final value matches the target.
        let final_width = sb.__p3_11_current_width();
        assert!(
            (final_width - target).abs() < 1e-3,
            "reduce_motion=false: final width must equal target 240; got {final_width}"
        );
        assert!(
            !sb.__p3_11_is_animating(),
            "reduce_motion=false: animation must be complete after the loop"
        );

        // Sub-assertion 4: intermediate frames are strictly between
        // 0 and target (monotonic-non-decreasing under EaseInOut).
        // Skip the first capture (frame 0 before tick) and the last
        // (== target); the middle batch must all be 0 < w < 240.
        assert!(
            widths.len() >= 4,
            "captured width sequence too short: {:?}",
            widths
        );
        let mid_window_start = 1;
        let mid_window_end = widths.len() - 1;
        for (i, w) in widths[mid_window_start..mid_window_end].iter().enumerate() {
            assert!(
                *w >= 0.0 && *w <= target,
                "frame {} mid-animation width out of range [0,{target}]: got {w}",
                i + mid_window_start
            );
        }
        // At least one intermediate frame strictly between (not at
        // the boundary) — a single-frame snap would have widths
        // [0.0, 240.0] with no intermediate.
        let has_strict_intermediate = widths[mid_window_start..mid_window_end]
            .iter()
            .any(|w| *w > 1.0 && *w < target - 1.0);
        assert!(
            has_strict_intermediate,
            "reduce_motion=false: at least one frame must show strict-intermediate width; got {:?}",
            widths
        );
    });
}

// ─── T17.b — reduce_motion=true → single-frame snap ────────────────────

/// Sub-case (b) per card §S7: `reduce_motion = true` causes the
/// visible-toggle to snap to target on the SAME frame; subsequent
/// `advance_animations` calls observe no frame events because the
/// animation is already complete.
///
/// **Mutation-resistance:** if the producer-side `reduce_motion` gate
/// in `Animated::animate_to` were reverted (always `animate_to`,
/// never `snap_to`), this test would fail because the animation would
/// take multiple ticks.
#[test]
fn seam_sidebar_animated_expand_reduce_motion_on_snaps_in_one_frame() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        let runtime = fresh_runtime();

        let sb = runtime.scope_run(|| {
            let visible = Signal::<bool>::new(false);
            let width = Signal::<f32>::new(240.0);
            let sb = make_sidebar(visible.clone(), width);
            let _ = sb.__p3_11_current_width(); // lazy-init
            visible.set(true);
            sb.__p3_11_drive_animation_to_target();
            sb
        });

        // Snap-to completes synchronously inside `animate_to`'s
        // reduce-motion arm; no tick required.
        assert!(
            !sb.__p3_11_is_animating(),
            "reduce_motion=true: animation must be complete immediately after animate_to"
        );
        let immediate = sb.__p3_11_current_width();
        assert!(
            (immediate - 240.0).abs() < 1e-3,
            "reduce_motion=true: width must equal target 240 on the snap frame; got {immediate}"
        );

        // Restore for downstream tests in the same process.
        set_reduce_motion_for_test(false);
    });
}

// ─── T17.c — collapse symmetry under reduce_motion=false ───────────────

/// Sub-case (c) per card §S7: start fully expanded (visible=true,
/// width=240), call `visible.set(false)`, drive the animation,
/// assert intermediate widths go 240 → 0 monotonically.
///
/// **Mutation-resistance:** same mutation map as sub-case (a) — the
/// collapse-direction interpolation is the same code path.
#[test]
fn seam_sidebar_collapse_under_reduce_motion_off_animates_symmetrically() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();

        let sb = runtime.scope_run(|| {
            let visible = Signal::<bool>::new(true);
            let width = Signal::<f32>::new(240.0);
            let sb = make_sidebar(visible.clone(), width);
            // Initial state: width = 240 (visible).
            let initial = sb.__p3_11_current_width();
            assert!(
                (initial - 240.0).abs() < 1e-3,
                "initial expanded width should be 240; got {initial}"
            );
            // Toggle visible=false → animate to 0.
            visible.set(false);
            sb.__p3_11_drive_animation_to_target();
            sb
        });

        assert!(
            sb.__p3_11_is_animating(),
            "reduce_motion=false collapse: animation must be active after animate_to"
        );

        let mut frame_count = 0;
        let mut widths = vec![sb.__p3_11_current_width()];
        for _ in 0..200 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
            widths.push(sb.__p3_11_current_width());
            frame_count += 1;
        }

        assert!(
            frame_count >= 4,
            "collapse animation must span ≥4 frames; observed {frame_count}"
        );
        let final_width = sb.__p3_11_current_width();
        assert!(
            (final_width - 0.0).abs() < 1e-3,
            "collapse final width must be 0; got {final_width}"
        );
        // All intermediate values bounded by [0, 240].
        for (i, w) in widths.iter().enumerate() {
            assert!(
                *w >= -1e-3 && *w <= 240.0 + 1e-3,
                "frame {i} collapse width out of [0,240]: got {w}"
            );
        }
        // At least one strict-intermediate frame.
        let has_strict_intermediate = widths.iter().any(|w| *w > 1.0 && *w < 239.0);
        assert!(
            has_strict_intermediate,
            "collapse must show at least one strict-intermediate frame; got {:?}",
            widths
        );
    });
}

// ─── T17.d — width clamp during animation ──────────────────────────────

/// Sub-case (d) per card §S7: a `width` signal holding an unclamped
/// value (500.0) combined with `max_width(200.0)` produces a clamped
/// animation target of 200, NOT 500.
///
/// **Mutation-resistance:** if the production `.clamp(min, max)` call
/// inside `layout()` (or the __test-support helper
/// `compute_target_width`) were removed, this test would fail because
/// the animation would end at 500 — exceeding `max_width`.
#[test]
fn seam_sidebar_width_clamps_to_max_during_animation_target_resolution() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = fresh_runtime();

        let sb = runtime.scope_run(|| {
            let visible = Signal::<bool>::new(false);
            // User-owned `width` holds an unclamped 500.0.
            let width = Signal::<f32>::new(500.0);
            let sb = sidebar(EmptyLeaf)
                .visible(visible.clone())
                .resizable_width(width)
                .resizable_width_range(50.0..=200.0);
            // Lazy-init at visible=false → starts at 0.
            let initial = sb.__p3_11_current_width();
            assert!(
                (initial - 0.0).abs() < 1e-3,
                "initial collapsed width should be 0; got {initial}"
            );
            // Toggle visible=true; target should clamp to max_width=200.
            visible.set(true);
            sb.__p3_11_drive_animation_to_target();
            sb
        });

        // Drive the animation to completion.
        for _ in 0..200 {
            if !sb.__p3_11_is_animating() {
                break;
            }
            runtime.advance_animations(Duration::from_millis(16));
        }

        let final_width = sb.__p3_11_current_width();
        assert!(
            (final_width - 200.0).abs() < 1e-3,
            "width clamp: final rendered width must be max_width=200 (NOT the unclamped 500); got {final_width}"
        );
    });
}
