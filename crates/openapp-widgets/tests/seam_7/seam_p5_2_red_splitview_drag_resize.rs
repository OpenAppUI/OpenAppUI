//! **Phase 5.2 (p5-2-1) — `SplitView` interactive divider-resize — INTENTIONAL RED.**
//!
//! ════════════════════════════════════════════════════════════════════════
//!  INTENTIONAL RED — EXPECTED TO FAIL until phase5.2 p5-2-1.
//! ════════════════════════════════════════════════════════════════════════
//!
//! These three behavioral witnesses pin the v0.1 contract WIDGETS.md §26
//! already advertises — "Resizable panes separated by a drag handle. Stable
//! from v0.1." — against the production runtime. At HEAD the contract is a
//! lie at the implementation level:
//!
//!   - `SplitView::handle` is a NO-OP STUB returning `EventResult::Ignored`
//!     for every event (`crates/openapp-widgets/src/sidebar.rs:1672-1684`),
//!     so a MouseDown→Move→Up over the divider seam NEVER writes the
//!     user-owned `fraction` signal and NEVER re-splits the two region rects.
//!   - `SplitView` has NO `cursor_icon` override, so it inherits the trait
//!     default `None` (`crates/openapp-widget/src/widget.rs:58-61`) and shows
//!     no resize cursor over the seam.
//!
//! ## Why RED (the genuine assertion each test fails at, at HEAD)
//!
//! 1. `splitview_divider_drag_moves_fraction_and_resplits` — drives
//!    MouseMove→MouseDown→MouseMove→MouseUp through the PRODUCTION
//!    `Runtime::dispatch_event` hit-test+dispatch path at the computed seam
//!    pixel, then asserts (a) the bound `fraction` Signal moved by ~Δ/extent
//!    AND (b) the two production-stamped region Rects re-split accordingly.
//!    At HEAD the stub never writes `fraction` → the signal stays at its seed
//!    and the rects never move → both asserts fire. (REAL observables: the
//!    user-owned `Signal<f32>` value + the two region `Rect`s read off
//!    `Runtime::bounds_for_test_support()` — the SAME bounds production paint
//!    walks. NOT a return-value / trace / NextWake proxy.)
//!
//! 2. `splitview_drag_past_min_writes_clamped_fraction` — with
//!    `min_leading` / `min_trailing` set, drags the seam PAST the min and
//!    asserts the WRITTEN `fraction` equals the Option-B clamp-the-write
//!    result `clamp_leading_extent(raw, extent, min_l, min_t) / extent`
//!    (LOCKED DECISION R3 — the drag clamp and the render clamp are literally
//!    ONE function, no dead zone), NOT the raw past-limit fraction. At HEAD
//!    `fraction` never moves at all → the assert fires.
//!
//! 3. `splitview_seam_cursor_is_resize` — after a production layout+paint,
//!    asserts `Widget::cursor_icon(local_pos near the seam)` returns
//!    `Some(CursorIcon::EwResize)` for a Horizontal split and
//!    `Some(CursorIcon::NsResize)` for a Vertical split. At HEAD there is no
//!    override → the trait default `None` is returned → the assert fires.
//!    (REAL observable: the `Option<CursorIcon>` the trait method returns —
//!    the exact value the runtime cursor walk at `runtime.rs:4072-4089`
//!    reads and forwards to `WindowHandle::set_cursor_icon`.)
//!
//! ## What greens them (p5-2-1)
//!
//! Implementing `SplitView::handle` as the MouseDown→Move→Up seam-band
//! RELATIVE-drag state machine (LOCKED R5) that writes
//! `fraction.set(clamp_leading_extent(new_frac*extent, extent, min_leading,
//! min_trailing) / extent)` (LOCKED R3), seam grab computed from a
//! `cached_bounds: Cell<Rect>` set in `paint()` (LOCKED R5 — the Slider
//! idiom, mandatory for nested/offset SplitViews; never Sidebar's
//! window-origin shortcut), plus the `cursor_icon` override returning
//! `EwResize` (Horizontal) / `NsResize` (Vertical) within the same seam band.
//! Test 1's region-rect half greens off the UNCHANGED `compute_split_rects`
//! geometry once `fraction` actually moves; test 3's half greens off the
//! cursor override. All greenable by the planned mechanism (Phase-4.8
//! greenability trace: drag→`fraction.set`→layout subscription→re-split
//! re-stamps the production rects; cursor→trait override→runtime walk).
//!
//! ## AP#18 revert-replay note
//!
//! After p5-2-1 lands: reverting the `fraction.set(...)` write inside
//! `SplitView::handle`'s MouseMove arm re-REDs tests 1 + 2 (the signal and
//! region rects stop moving); reverting the `cursor_icon` override re-REDs
//! test 3 (the trait default `None` returns). These are the replay-stable
//! proofs that the genuine wiring — not a band-aid — is in place.
//!
//! ## DO NOT delete or `#[ignore]` this witness.
//! It is the registered RED artifact for phase5.2 p5-2-1. It lands
//! UN-`#[ignore]`'d and STAYS RED until execution wires the production code.
//! Registry → `docs/build/phase5.2/INDEX.md`.
//!
//! Gap (the no-op stub being replaced): `sidebar.rs:1672-1684` (`handle`) +
//! the absent `cursor_icon` override (trait default at `widget.rs:58-61`).

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{container, Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

// A surface wide/tall enough that a 0.5 split gives each region a comfortable
// band and the seam pixel sits well inside the frame.
const SURFACE_W: f32 = 400.0;
const SURFACE_H: f32 = 200.0;

/// Prime the process-global `AccessibilityPreferences::signal()`
/// inside a deliberately-leaked `SignalScope` so its cached thread-local
/// handle never dangles across the shared `on_main` worker thread (mirrors
/// the `slider_behavior.rs` / `checkbox_behavior.rs` precedent — any paint of
/// a controls-foundation widget reads the prefs signal).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Mount a single `SplitView` as the runtime root, laid out + painted to the
/// standard surface so production layout stamps the two region rects (into
/// `Runtime::bounds_for_test_support`) and production paint runs (greened:
/// caches the painted bounds the drag/cursor seam math reads). Returns the
/// runtime + the root id.
fn mount_painted(rt_seed: u64, sv: impl FnOnce() -> Splitter) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let sv = runtime.scope_run(sv);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(sv));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    // Paint once so the (greened) SplitView caches its painted bounds — the
    // seam-band hit-test the drag `handle` arm reads. The MockPainter keeps
    // foreign Skia types out of this body.
    let _mock = paint_into_mock_root(&mut runtime);
    (runtime, root_id)
}

/// Drive the runtime's production paint over a `MockPainter`. We can't borrow
/// the root widget out of the arena to call `paint_into_mock` directly (the
/// arena owns it), so we run the runtime paint pass — which walks
/// `paint_subtree` and invokes each widget's `paint`. Returns the painter so
/// the caller can drop it.
fn paint_into_mock_root(runtime: &mut Runtime) -> openapp_paint::test_support::mock::MockPainter {
    let mut mock = openapp_paint::test_support::mock::MockPainter::new();
    runtime.paint(&mut mock);
    mock
}

/// Read the two production-stamped region rects (leading, trailing) for the
/// SplitView root, in declaration order (leading first). These are the SAME
/// `WidgetBounds` rects `Runtime::paint` walks — the band-aid-immune geometry
/// observable. Returns `None` if either region id is missing (pre-registration).
fn region_rects(
    runtime: &Runtime,
    root_id: WidgetId,
) -> Option<(
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present")
        .children(&mut child_ids);
    if child_ids.len() != 2 {
        return None;
    }
    let bounds = runtime.bounds_for_test_support();
    Some((bounds.get(child_ids[0])?, bounds.get(child_ids[1])?))
}

/// Two distinct background-filled `Container`s for the two regions (so paint
/// runs real child ink; the colors don't matter to these behavioral asserts).
fn leading_child() -> impl Widget {
    container().background(openapp_paint::Paint::Solid(openapp_paint::Color::rgb(
        0xE0, 0x10, 0x10,
    )))
}
fn trailing_child() -> impl Widget {
    container().background(openapp_paint::Paint::Solid(openapp_paint::Color::rgb(
        0x10, 0x10, 0xE0,
    )))
}

/// Canonical seam-drag sequence: hover the seam, press, move by `delta` along
/// the split axis, release — all through the PRODUCTION `Runtime::dispatch_event`
/// three-phase dispatch (the slider/checkbox behavioral-test idiom).
fn drag_seam(rt: &mut Runtime, seam: Point, delta: Point) {
    let moved = openapp_geo::space::Point::new(seam.x + delta.x, seam.y + delta.y);
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: seam,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: seam,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: moved,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: moved,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (1) Drag the divider → the fraction Signal moves by ~Δ/extent AND the two
//     region rects re-split accordingly. RED at HEAD: handle() is the no-op
//     stub (sidebar.rs:1672-1684), so nothing moves.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn splitview_divider_drag_moves_fraction_and_resplits() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Horizontal split at 0.5 → seam at x = 0.5 * 400 = 200.
                let fraction = Signal::<Vec<f32>>::new(vec![0.5, 0.5]);
                let value = fraction.clone();
                let sv = move || {
                    Splitter::new_boxed(vec![
                        (leading_child()).into_boxed_widget(),
                        (trailing_child()).into_boxed_widget(),
                    ])
                    .orientation(Orientation::Horizontal)
                    .sizes(value.clone())
                };

                let (mut runtime, root_id) = mount_painted(0x5201, sv);

                let extent = SURFACE_W; // Horizontal split axis = x.
                let start_frac = fraction.peek()[0];
                let seam = openapp_geo::space::Point::new(
                    start_frac * extent, // 200.0
                    SURFACE_H * 0.5,
                );

                // Sanity: the two regions abut at the seam BEFORE the drag.
                let (lead0, trail0) =
                    region_rects(&runtime, root_id).expect("two region rects stamped after layout");
                assert!(
                    (lead0.size.width - start_frac * extent).abs() < 1.0,
                    "p5-2-1 pre-drag sanity: leading width ≈ frac*extent. \
                     leading={lead0:?}, expected width ≈ {}.",
                    start_frac * extent
                );

                // Drag the seam +80px to the RIGHT (Δfrac = 80/400 = 0.20 →
                // fraction should land near 0.70).
                let delta_x = 80.0_f32;
                drag_seam(
                    &mut runtime,
                    seam,
                    openapp_geo::space::Point::new(delta_x, 0.0),
                );

                // (a) THE USER-OWNED FRACTION SIGNAL MOVED by ~Δ/extent.
                let after = fraction.peek()[0];
                let expected = start_frac + delta_x / extent; // 0.70
                assert!(
                    (after - expected).abs() < 0.02,
                    "p5-2-1 (1a): dragging the SplitView divider +{delta_x}px must \
                     move the bound `fraction` Signal by ~Δ/extent: {start_frac} → \
                     ~{expected}. Got {after}. RED at HEAD — `SplitView::handle` is \
                     the no-op stub (sidebar.rs:1672-1684) and never writes \
                     `self.fraction`."
                );

                // (b) THE TWO PRODUCTION REGION RECTS RE-SPLIT accordingly.
                //     Re-run layout so the `fraction.set` subscription re-stamps
                //     the region rects (the production re-split path).
                runtime.layout(Size {
                    width: SURFACE_W,
                    height: SURFACE_H,
                });
                let (lead1, trail1) = region_rects(&runtime, root_id)
                    .expect("two region rects stamped after re-layout");
                assert!(
                    lead1.size.width > lead0.size.width + 40.0,
                    "p5-2-1 (1b): after dragging the seam right, the LEADING region \
                     must grow. before={lead0:?}, after={lead1:?}. RED at HEAD — the \
                     fraction never moved, so the rects never re-split."
                );
                assert!(
                    trail1.size.width < trail0.size.width - 40.0,
                    "p5-2-1 (1b): after dragging the seam right, the TRAILING region \
                     must shrink. before={trail0:?}, after={trail1:?}."
                );
                // The regions still abut at the new seam (non-overlap preserved).
                assert!(
                    (trail1.origin.x - (lead1.origin.x + lead1.size.width)).abs() < 1.0,
                    "p5-2-1 (1b): the two regions must still abut at the new seam \
                     after the re-split. leading={lead1:?}, trailing={trail1:?}."
                );
                assert!(
                    (lead1.size.width - after * extent).abs() < 2.0,
                    "p5-2-1 (1b): the re-split leading width must equal the new \
                     fraction × extent. leading={lead1:?}, fraction={after}, \
                     expected width ≈ {}.",
                    after * extent
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) Drag the seam PAST the min → the WRITTEN fraction equals the Option-B
//     clamp-the-write result (clamp_leading_extent(raw)/extent), NOT the raw
//     past-limit fraction. RED at HEAD: the fraction never moves at all.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn splitview_drag_past_min_writes_clamped_fraction() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Horizontal, seed 0.5. min_leading 120px, min_trailing 100px.
                let fraction = Signal::<Vec<f32>>::new(vec![0.5, 0.5]);
                let min_leading = 120.0_f32;
                let min_trailing = 100.0_f32;
                let value = fraction.clone();
                let sv = move || {
                    Splitter::new_boxed(vec![
                        (leading_child()).into_boxed_widget(),
                        (trailing_child()).into_boxed_widget(),
                    ])
                    .orientation(Orientation::Horizontal)
                    .sizes(value.clone())
                    .mins(vec![min_leading, min_trailing])
                };

                let (mut runtime, _root_id) = mount_painted(0x5202, sv);

                let extent = SURFACE_W; // 400.0
                let start_frac = fraction.peek()[0]; // 0.5
                let seam = openapp_geo::space::Point::new(
                    start_frac * extent, // 200.0
                    SURFACE_H * 0.5,
                );

                // Drag HARD LEFT (−170px) → raw new leading extent
                // = (0.5 - 170/400)*400 = 200 - 170 = 30px, far below
                // min_leading=120. The clamp-the-write (Option B / R3) floors
                // the written extent to min_leading, so the written fraction is
                // clamp_leading_extent(30, 400, 120, 100)/400.
                let delta_x = -170.0_f32;
                drag_seam(
                    &mut runtime,
                    seam,
                    openapp_geo::space::Point::new(delta_x, 0.0),
                );

                // Mirror production `clamp_leading_extent` (sidebar.rs:1632-1640):
                // upper = (extent - min_trailing).max(min_leading); lower =
                // min_leading.clamp(0, extent); raw.clamp(lower, upper).
                let raw_extent = (start_frac + delta_x / extent) * extent; // 30.0
                let upper = (extent - min_trailing).max(min_leading);
                let lower = min_leading.clamp(0.0, extent);
                let clamped_extent = raw_extent.clamp(lower, upper); // -> 120.0
                let expected_frac = clamped_extent / extent; // 0.30

                let after = fraction.peek()[0];
                assert!(
                    (after - expected_frac).abs() < 0.01,
                    "p5-2-1 (2): dragging the seam PAST min_leading must write the \
                     CLAMPED fraction (Option B / R3 — clamp_leading_extent(raw)/\
                     extent), NOT the raw past-limit fraction. raw_extent={raw_extent}, \
                     clamped_extent={clamped_extent}, expected fraction ≈ \
                     {expected_frac}. Got {after}. RED at HEAD — `SplitView::handle` \
                     is the no-op stub and never writes `self.fraction` (it stays at \
                     the {start_frac} seed)."
                );
                // And it is NOT the raw (un-clamped) past-limit fraction.
                let raw_frac = start_frac + delta_x / extent; // 0.075
                assert!(
                    (after - raw_frac).abs() > 0.05,
                    "p5-2-1 (2): the written fraction must be the CLAMPED value, not \
                     the raw past-limit fraction {raw_frac}. Got {after}."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3) The seam cursor is a resize cursor: EwResize (Horizontal) / NsResize
//     (Vertical). RED at HEAD: no cursor_icon override → trait default None.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn splitview_seam_cursor_is_resize() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let bounds = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(0.0, 0.0),
                    size: Size {
                        width: SURFACE_W,
                        height: SURFACE_H,
                    },
                };

                // ── Horizontal: seam at local x = 0.5 * 400 = 200, full-height. ──
                let h_fraction = Signal::<Vec<f32>>::new(vec![0.5, 0.5]);
                let mut h_split = openapp_widget::build_arena::paint_build(|| {
                    Splitter::new_boxed(vec![
                        (leading_child()).into_boxed_widget(),
                        (trailing_child()).into_boxed_widget(),
                    ])
                    .orientation(Orientation::Horizontal)
                    .sizes(h_fraction)
                });
                // b46801d00 moved SplitView's seam geometry off the paint-stamped
                // bounds and onto the runtime-published prepared-geometry signal
                // (`prepared_regions` = `self.geometry.peek()`, read by both
                // `cursor_icon` and paint). A detached fixture that only paints
                // never binds it, so the cursor query compared against empty
                // regions and returned the trait-default None. Finish the lane's
                // own remedy — bind + prepare geometry the sanctioned way
                // (docs/geometry-implementation-report.md), exactly as R4 did for
                // the ~20 ScrollArea/Slider/Menu/Chip/List detached siblings.
                // Assertions unchanged; `paint_into_mock` retained below.
                let _h_bounds_source = common::prepare_widget_geometry(&mut h_split, bounds);
                // Run production paint at known bounds (harmless; the prepared
                // regions above are what the cursor query reads).
                let _ = paint_into_mock(&h_split, bounds);
                let h_local = openapp_geo::space::Point::new(
                    0.5 * SURFACE_W, // 200.0 — the seam
                    SURFACE_H * 0.5,
                );
                let h_cursor = <Splitter as Widget>::cursor_icon(&h_split, h_local);
                assert_eq!(
                    h_cursor,
                    Some(CursorIcon::EwResize),
                    "p5-2-1 (3): a Horizontal SplitView must return \
                     Some(CursorIcon::EwResize) for a pointer near the divider seam \
                     (local x ≈ {}, y ≈ {}). Got {h_cursor:?}. RED at HEAD — \
                     SplitView has NO cursor_icon override, so it inherits the trait \
                     default None (widget.rs:58-61).",
                    h_local.x,
                    h_local.y
                );

                // ── Vertical: seam at local y = 0.5 * 200 = 100, full-width. ──
                let v_fraction = Signal::<Vec<f32>>::new(vec![0.5, 0.5]);
                let mut v_split = openapp_widget::build_arena::paint_build(|| {
                    Splitter::new_boxed(vec![
                        (leading_child()).into_boxed_widget(),
                        (trailing_child()).into_boxed_widget(),
                    ])
                    .orientation(Orientation::Vertical)
                    .sizes(v_fraction)
                });
                // Same prepared-geometry remedy as the Horizontal arm above.
                let _v_bounds_source = common::prepare_widget_geometry(&mut v_split, bounds);
                let _ = paint_into_mock(&v_split, bounds);
                let v_local = openapp_geo::space::Point::new(
                    SURFACE_W * 0.5,
                    0.5 * SURFACE_H, // 100.0 — the seam
                );
                let v_cursor = <Splitter as Widget>::cursor_icon(&v_split, v_local);
                assert_eq!(
                    v_cursor,
                    Some(CursorIcon::NsResize),
                    "p5-2-1 (3): a Vertical SplitView must return \
                     Some(CursorIcon::NsResize) for a pointer near the divider seam \
                     (local x ≈ {}, y ≈ {}). Got {v_cursor:?}. RED at HEAD — no \
                     cursor_icon override (trait default None at widget.rs:58-61).",
                    v_local.x,
                    v_local.y
                );
            });
        });
    });
}
