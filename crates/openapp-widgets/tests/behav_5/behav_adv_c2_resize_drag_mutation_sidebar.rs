//! Adversarial-conformance card **K** — C2 (mutation DURING interaction):
//! **resize-drag pane mutation on `Sidebar`** (the `resizable_width` rail).
//!
//! # The adversarial axis (census card K)
//!
//! Begin a `Sidebar` resize drag, mutate the `resizable_width` `Signal<f32>`
//! MID-DRAG (to a wild value, to hostile `NaN`), then continue. The DOCUMENTED
//! oracle (`sidebar.rs` `DragState` + the `MouseMove` clamp):
//!
//!  - the drag is a RELATIVE state machine off the PRESS-TIME `start_width`
//!    (captured at `MouseDown` from `current_rendered_width()`), so a concurrent
//!    external `resizable_width.set` is overwritten by the next `MouseMove`;
//!  - the write is clamped into `[min_width, max_width]` on EVERY move;
//!  - the rendered width stays FINITE even when the live signal holds `NaN`.
//!
//! # Findings
//!
//! `K5a` (mid-drag mutation overwrite + clamp) is **GREEN**.
//! `K5b` (`resizable_width.set(NaN)` → finite rendered width) is **RED_CODE**:
//! `Sidebar` resolves its target width as `self.width.peek().clamp(min, max)`
//! (`ensure_animated` / `compute_target_width` / `layout`), and
//! `NaN.clamp(min, max) == NaN`, so a `NaN` width seeds a `NaN` rendered width —
//! non-finite geometry. `Splitter::weights_clamped` finitizes at the SSOT;
//! `Sidebar` does not. The witness asserts the correct finite reading and stays
//! RED against the un-finitized code.
//!
//! # Why band-aid-immune (real observables — NOT proxies)
//!
//! `K5a` reads the user-owned `width` `Signal` (the documented SSOT the drag
//! writes and layout reads) after driving `MouseDown`→`MouseMove`→`MouseUp`
//! through `Runtime::dispatch_event`. `K5b` reads the rendered-width SSOT via the
//! `__p3_11_current_width()` hook (what paint/layout size the rail from). Never a
//! bool / return value / trace.
//!
//! Card K, condition C2. Scope: this worktree only; the wave integrator commits.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{sidebar, Sidebar};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box, TestBox};

const VIEW_W: f32 = 800.0;
const VIEW_H: f32 = 400.0;
const INIT_WIDTH: f32 = 400.0;
const MIN_WIDTH: f32 = 120.0;
const MAX_WIDTH: f32 = 500.0;
const EPS: f32 = 2.5;

fn mount_painted(
    seed: u64,
    build: impl FnOnce() -> Sidebar<TestBox>,
    viewport: Size,
) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let sb = runtime.scope_run(build);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(sb));
    runtime.set_root(root_id);
    runtime.layout(viewport);
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    (runtime, root_id)
}

/// **K5a — the RELATIVE drag off the PRESS-TIME `start_width` WINS over a
/// concurrent external `resizable_width.set`, and the write is clamped into
/// `[min_width, max_width]`.**
///
/// Rail starts at 400px (handle at x≈400). AFTER `MouseDown` captures
/// `start_width = 400`, an external actor slams `resizable_width` to `480`. The
/// next `MouseMove` LEFT recomputes `(start_width + Δ).clamp(120, 500)` off the
/// captured start, so the width tracks the pointer — NOT the `480` mutation. A
/// hard-left move floors at `min_width = 120`.
#[test]
fn relative_drag_off_start_width_wins_and_clamps() {
    // (1) Mid-drag mutation is overwritten by the move off start_width.
    let (overwrite_premise_ok, width_after) = on_main(|| {
        let width: Signal<f32> = Signal::new(INIT_WIDTH);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let width_build = width.clone();
        let build = move || {
            sidebar(test_box(50.0, 50.0))
                .resizable(true)
                .resizable_width_range(MIN_WIDTH..=MAX_WIDTH)
                .resizable_width(width_build.clone())
        };
        let viewport = Size {
            width: VIEW_W,
            height: VIEW_H,
        };
        let (mut runtime, _root) = mount_painted(0x4b05, build, viewport);

        // Handle sits at the rail's right edge (rendered width = 400). Press
        // just inside the 4px hit band, and keep every move INSIDE the rail
        // AABB (drag LEFT) so the drag routes without relying on capture.
        let press = Point::new(INIT_WIDTH - 2.0, VIEW_H * 0.5);
        let moved = Point::new(200.0, VIEW_H * 0.5);

        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // ── MID-DRAG ADVERSARIAL MUTATION ──
        width.set(480.0);

        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: moved,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: moved,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        let w = width.peek();
        // Premise: the drag genuinely moved the width off 400 (so a drag DID run).
        let premise = (w - INIT_WIDTH).abs() > EPS;
        (premise, w)
    });

    assert!(
        overwrite_premise_ok,
        "K5a premise: the resize drag must have actually run (width moved off {INIT_WIDTH}); \
         got {width_after} — if unchanged, the MouseDown did not hit the resize handle"
    );
    assert!(
        width_after.is_finite() && (MIN_WIDTH..=MAX_WIDTH).contains(&width_after),
        "K5a: width after the drag must be clamped into [{MIN_WIDTH}, {MAX_WIDTH}], got {width_after}"
    );
    // The move-off-start_width WON: the width tracks the pointer (x≈200 → ~202),
    // NOT the mid-drag external mutation to 480.
    assert!(
        (width_after - 480.0).abs() > 50.0,
        "K5a: the mid-drag external resizable_width.set(480) must be OVERWRITTEN by the \
         move off start_width (width should track the pointer, ~202, not 480); got {width_after}"
    );

    // (2) Clamp arm — a hard-left drag floors at min_width.
    let width_min = on_main(|| {
        let width: Signal<f32> = Signal::new(INIT_WIDTH);
        // V2 signals are owning handles (no `Copy`): the app body keeps its own
        // handle onto the SAME cell the assertions drive.
        let width_build = width.clone();
        let build = move || {
            sidebar(test_box(50.0, 50.0))
                .resizable(true)
                .resizable_width_range(MIN_WIDTH..=MAX_WIDTH)
                .resizable_width(width_build.clone())
        };
        let viewport = Size {
            width: VIEW_W,
            height: VIEW_H,
        };
        let (mut runtime, _root) = mount_painted(0x4b06, build, viewport);

        let press = Point::new(INIT_WIDTH - 2.0, VIEW_H * 0.5);
        let moved = Point::new(10.0, VIEW_H * 0.5); // far left → below min
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: press,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        // Mutate mid-drag too — must not defeat the clamp.
        width.set(f32::MAX);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: moved,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: moved,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        width.peek()
    });
    assert!(
        (width_min - MIN_WIDTH).abs() <= EPS,
        "K5a: a hard-left drag (even with a mid-drag resizable_width.set(f32::MAX)) must FLOOR \
         at min_width {MIN_WIDTH}; got {width_min}"
    );
}

/// **K5b — the rendered rail width must stay FINITE when `resizable_width` holds
/// `NaN`.** RED_CODE: `Sidebar` seeds its `Animated<f32>` target as
/// `width.peek().clamp(min, max)`, and `NaN.clamp(min, max) == NaN`, so the
/// rendered width is `NaN` — non-finite geometry escapes the clamp. This witness
/// asserts the correct finite reading (via the rendered-width SSOT hook) and
/// stays RED against the un-finitized code.
///
/// `+Inf` is exercised as a GREEN control (`.clamp` bounds it to `max_width`),
/// isolating `NaN` as the sole escape.
#[test]
fn rendered_width_finite_under_hostile_resizable_width_signal() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4b07).unwrap()));

        // GREEN control: +Inf clamps to max_width — finite.
        let inf_rendered = runtime.scope_run(|| {
            let width: Signal<f32> = Signal::new(f32::INFINITY);
            let sb = sidebar(test_box(50.0, 50.0))
                .resizable(true)
                .resizable_width_range(MIN_WIDTH..=MAX_WIDTH)
                .resizable_width(width);
            sb.__p3_11_current_width()
        });
        assert!(
            inf_rendered.is_finite(),
            "K5b control: +Inf resizable_width must clamp to a FINITE rendered width \
             (max_width {MAX_WIDTH}), got {inf_rendered}"
        );

        // THE FINDING: a NaN resizable_width must NOT seed a NaN rendered width.
        let nan_rendered = runtime.scope_run(|| {
            let width: Signal<f32> = Signal::new(f32::NAN);
            let sb = sidebar(test_box(50.0, 50.0))
                .resizable(true)
                .resizable_width_range(MIN_WIDTH..=MAX_WIDTH)
                .resizable_width(width);
            sb.__p3_11_current_width()
        });
        assert!(
            nan_rendered.is_finite(),
            "K5b RED_CODE: a NaN `resizable_width` must not produce a non-finite rendered \
             width — Sidebar should finitize the width at the clamp SSOT (as \
             Splitter::weights_clamped does), but `width.peek().clamp(min,max)` returns NaN \
             for NaN. Got rendered width {nan_rendered}"
        );
    });
}
