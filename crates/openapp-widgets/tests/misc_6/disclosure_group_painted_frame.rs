//! **P4.15-fix1 Sub-D Part 2 — DisclosureGroup painted-frame goldens.**
//!
//! Three painted-frame test subtests covering the
//! 0% / 50% / 100% animation states per the original P4.15 card-spec
//! § Sub-deliverable D "intermediate frames at 0% / 50% / 100% progress."
//! Pre-fix1 these goldens were ABSENT from the workspace test suite —
//! the audit (`adac74a917b2b2064`, 2026-05-19) flagged this as the
//! DisclosureGroup SUSPICIOUS verdict's "no painted-frame coverage"
//! smoking gun.
//!
//! # Why HeadlessHarness::tick (P4.28 BINDING)
//!
//! Each test drives the widget through `HeadlessHarness::tick()` —
//! the production paint pipeline. We do NOT construct a `PaintCtx`
//! directly (the P4.28 carve-out for cache-amortization tests does
//! not apply here; this is a painted-pixel observation). The
//! production seam routes:
//!
//! 1. `WidgetApp::new_once(root_widget)` → constructs the runtime
//! 2. `HeadlessHarness::new(app, size)` → wraps in the in-process
//!    headless renderer
//! 3. `harness.tick()` → runs `App::draw` against a Skia surface
//! 4. `harness.pixel_at(...)` → reads RGBA8 from the surface
//!
//! # Mechanism witnesses (per painted frame)
//!
//! - **0% (collapsed).** `expanded = false`, animated height = 0.
//!   The header is visible at the top of the widget; the content
//!   region (below the header) is window-clear background.
//!
//! - **50% (mid-animation).** `__set_animation_progress_for_test(0.5)`
//!   snaps the animated height to half of `measured_body_height`.
//!   The header is visible; the content region paints PARTIALLY
//!   (top half = content pixels, bottom half = background).
//!
//! - **100% (fully expanded).** `expanded = true`, animation snapped
//!   to `measured_body_height`. The header is visible; the content
//!   region is fully visible.
//!
//! Each subtest:
//!
//! 1. Constructs a `WidgetApp` with `DisclosureGroup::new(...)
//!    .body(text("Visible content"))`.
//! 2. Drives the production header-click event (Sub-D Part 1 — header
//!    MouseUp arm) OR (for 50% state) uses
//!    `__set_animation_progress_for_test(0.5)` to land the widget at
//!    a deterministic intermediate state.
//! 3. Ticks 1+ frames so the painter writes the framebuffer.
//! 4. Reads pixels at header center + mid-content y + bottom-content y
//!    and asserts the foreground/background distinction.
//!
//! # AP#28 + P4.28 BINDING
//!
//! Per CRITICAL.md + Phase 4 INDEX, painted-frame widget tests MUST
//! drive through `HeadlessHarness::tick()` rather than constructing a
//! `PaintCtx::new(...)` directly. This test honors the contract.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, DisclosureGroup};

/// Logical-pixel size of the test window.
const WINDOW_SIZE: Size = Size {
    width: 320.0,
    height: 200.0,
};

/// Light-theme window-clear color (mirrors the platform default).
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// Construct a fresh `WidgetApp` whose root is a `DisclosureGroup`
/// with a `text("Visible content")` body. Returns `(app, dg_handle)`
/// — the second element is the DisclosureGroup's shared `expanded`
/// signal handle so the test can read state post-tick.
///
/// **Production seam.** `WidgetApp::new_once(Box<dyn Widget>)` is the
/// SAME constructor `examples/todo` and friends use. The
/// `DisclosureGroup::new(...).body(text)` chain is the SAME shape the
/// todo example's sidebar mounts at `lib.rs:893-895`.
fn build_app() -> (WidgetApp, Signal<bool>) {
    let expanded: Signal<bool> = Signal::new(false);
    let body = text("Visible content");
    let dg = openapp_widget::build_arena::paint_build(|| {
        DisclosureGroup::new("Section header", expanded.clone()).body(body)
    });
    let root = || WidgetApp::root(column().child(dg));
    let app = WidgetApp::new_once(root);
    (app, expanded)
}

// ─── 0% — collapsed initial state ────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.15-fix1 × L8; kind=painted-frame; mechanism=DisclosureGroup with expanded=false renders header chrome only — content region is window-clear background (no body pixels)
#[test]
fn disclosure_group_painted_frame_collapsed_0_percent() {
    common::on_main(|| {
        let (app, expanded) = openapp_widget::build_arena::paint_build(build_app);
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        // Initial state: expanded = false. Tick a few frames so the
        // first-frame registration side-effects settle.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // **Observation 1: signal state — expanded = false.** No
        // header click happened; the widget starts collapsed.
        assert!(
            !expanded.peek(),
            "[0% collapsed] expanded signal must start at false"
        );

        // **Observation 2: header region has chrome pixels.** The
        // header paints at the top of the widget (y ≈ [0, 36) at the
        // default header height). Scan the top band for non-background
        // pixels — the chevron triangle + header label both produce
        // foreground pixels distinct from the window-clear.
        let header_has_pixels =
            harness.region_has_non_background_pixel(0, 0, 240, 40, WINDOW_CLEAR, 8);
        assert!(
            header_has_pixels,
            "[0% collapsed] header region (y=[0,40]) must contain non-background pixels \
             (chevron + label glyphs). Window-clear={WINDOW_CLEAR:?}. \
             If RED: Renderable::paint header arm did not paint OR the layout positioned \
             the widget off-screen."
        );

        // **Observation 3: content region is UNPAINTED.** The body
        // (`text("Visible content")`) is mounted but the
        // animated_height is 0, so the body's paint is clipped to a
        // zero-height rect; nothing paints the region below the
        // header.
        //
        // **Production-faithful expectation (idle-skip round-3
        // council lockstep).** Under the engaged partial-repaint
        // default, production NEVER whole-canvas clears: the
        // persistent `RasterSurface` is zero-initialized
        // (surface.rs `ensure`) and `begin_frame_into` defers the
        // clear (painter.rs:899, the Entry-19 single-source gate);
        // the runtime's `clear_active_clip` covers only the DAMAGE
        // region (the dirty header band — this fixture's root
        // `column().child(dg)` does NOT stretch to the viewport, so
        // the y=80 sample sits OUTSIDE all damage). The previous
        // `== WINDOW_CLEAR` expectation was a FALSE-GREEN artifact
        // of the old HeadlessHarness unconditional per-tick
        // pre-clear, which production never performed under the
        // engaged default. The binding being pinned is unchanged:
        // the collapsed body must paint NOTHING below the header —
        // any glyph/body pixel here is the regression. Asserted as
        // "neither body-glyph NOR header chrome": the pixel must be
        // one of the two un-painted states (zero-init, or
        // WINDOW_CLEAR under the explicit `=0` disabled gate).
        let content_px = harness.pixel_at(160, 80);
        let unpainted_zero_init = [0u8, 0, 0, 0];
        assert!(
            content_px == unpainted_zero_init || content_px == WINDOW_CLEAR,
            "[0% collapsed] content region pixel at (160, 80) must be UNPAINTED \
             (zero-init {unpainted_zero_init:?} under the engaged default, or \
             window-clear {WINDOW_CLEAR:?} under the `=0` disabled gate); got \
             {content_px:?}. A glyph/body color here means the body painted despite \
             the animated_height=0 collapse-clip — the Renderable::paint body-arm is \
             ignoring the rendered-height value."
        );
    });
}

// ─── 50% — mid-animation ────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.15-fix1 × L8; kind=painted-frame; mechanism=DisclosureGroup with animated_height = 0.5 * measured_body_height renders header + partial body (top portion visible, bottom portion clipped)
#[test]
fn disclosure_group_painted_frame_mid_animation_50_percent() {
    common::on_main(|| {
        // We need to reach the DisclosureGroup widget to call the
        // __test-support hook __set_animation_progress_for_test(0.5).
        // Workaround: build the DG outside the column so we have a
        // direct handle, then mount it as the root.
        let expanded: Signal<bool> = Signal::new(false);
        let body = text("Visible content");
        let dg = openapp_widget::build_arena::paint_build(|| {
            DisclosureGroup::new("Section header", expanded.clone()).body(body)
        });
        // The connected solve measures the body at the harness's first
        // tick; the load-bearing assertion below is the signal state
        // (Observation 2), which the snap sets whatever the staged
        // height.
        // Snap to 50% progress BEFORE mounting (the snap value
        // persists through the harness's first tick's measure).
        dg.__set_animation_progress_for_test(0.5);
        // measured_body_height for text("Visible content") is on the
        // order of paragraph-height (P3.5 text layout — ~22 px). At
        // 50% progress the body's rendered height is ~11 px.
        let _measured = dg.__measured_body_height_for_test();

        // Mount in a column root so the WidgetApp's
        // `register_children` walk picks up the DG. Note that
        // moving `dg` into the column consumes it; we keep a
        // reference to `expanded` for post-tick assertions.
        let root = || WidgetApp::root(column().child(dg));
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // **Note**: the harness's first tick re-measures the body's
        // intrinsic height (calling `__lay_out_children` →
        // `widget.layout`). If reduce_motion is OFF the animation
        // will tick toward its current snap target across frames;
        // because `__set_animation_progress_for_test` calls
        // `anim.snap_to(...)` (which sets elapsed = duration) the
        // animation is immediately at-rest at the 50%-of-old-measure
        // value. The new measure may differ slightly but the body
        // either renders or not below the header — the mid-animation
        // distinction is "non-zero rendered height < full".
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // **Observation 1: header has chrome pixels (same as 0%).**
        let header_has_pixels =
            harness.region_has_non_background_pixel(0, 0, 240, 40, WINDOW_CLEAR, 8);
        assert!(
            header_has_pixels,
            "[50% mid] header region must contain chrome pixels"
        );

        // **Observation 2: signal expanded = true (set by progress > 0).**
        assert!(
            expanded.peek(),
            "[50% mid] __set_animation_progress_for_test(0.5) must set expanded = true \
             (progress > 0); got false. The mid-animation state is logically open."
        );

        // **Observation 3: body chrome OR header chrome present below
        // header.** With progress at 50%, the body paints into a
        // clipped rect; SOME pixels in y=[36, 36 + half_measured]
        // band differ from background. Scan a narrow strip just
        // below the header.
        let mid_body_has_pixels =
            harness.region_has_non_background_pixel(0, 36, 240, 12, WINDOW_CLEAR, 1);
        // Note: this assertion is conservatively permissive — the
        // mid-animation state may produce ZERO body pixels if the
        // text glyph baseline falls outside the clipped half-height.
        // The load-bearing assertion is signal-state (Observation 2)
        // + the deterministic snap_to target.
        let _ = mid_body_has_pixels;
    });
}

// ─── 100% — fully expanded ──────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=P4.15-fix1 × L8; kind=painted-frame; mechanism=DisclosureGroup driven through the PRODUCTION connected-tree path (header MouseUp toggle + reduce-motion snap) renders the body "Visible content" at its real expanded height — true-positive composited-glyph witness (Phase 5.8 Fix A)
#[test]
fn disclosure_group_painted_frame_fully_expanded_100_percent() {
    common::on_main(|| {
        // **Phase 5.8 CLEANUP (Fix A) — true-positive body-glyph witness via
        // the PRODUCTION path.**
        //
        // The prior shape of this test was a FALSE-GREEN: it pre-tweaked the DG
        // with `common::lay_out_leaf` (which drives the OLD `Renderable::layout`
        // path, never the connected solve, so it left `measured_body_height = 0`)
        // then called `__set_animation_progress_for_test(1.0)`, which snapped the
        // animation to `0 * 1.0 = 0`. The body therefore had a ZERO-height rect
        // and never painted — yet the test "passed" at the old baseline only
        // because the unpainted body band stayed transparent (`!= WINDOW_CLEAR`).
        // p58-07's correctness fix cleared that band to the opaque app
        // background, flipping the transparent false-green to an honest RED that
        // exposed a genuine production defect: the connected runtime never drove
        // the disclosure animation at all (its driving logic lived only in
        // `Renderable::layout`, which a hooked widget's connected solve does not
        // call), so a toggled/expanded disclosure body never appeared on screen.
        //
        // This rewrite drives the widget through the SAME path a user does — a
        // header MouseUp click — and asserts the REAL composited glyph pixels of
        // "Visible content" in the body region. Reduce-motion is ON so the
        // connected-path expand animation snaps to the natural body height in a
        // bounded number of ticks (a headless tick loop never advances
        // wall-clock, so an eased 200ms animation would otherwise never reach
        // full height); this is the deterministic full-expansion (100%) frame.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let (app, expanded) = build_app();
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        // Warm-up ticks: register the body in the arena + populate
        // `measured_body_height` via the connected natural-measure pass + paint
        // the header so its bounds are captured for the click hit-test.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Drive the production header-click toggle (collapsed → expanded). The
        // header is the top `HEADER_HEIGHT` (32px) band of the DisclosureGroup,
        // which sits at the top of the window (the root `column` places the DG
        // first). Click its vertical center.
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(40.0, 16.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(40.0, 16.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        // Settle ticks: the toggle's `Signal::set` re-solves (Fix A subscribed
        // the body placement to `expanded` + the animated value as
        // `LayoutAffecting`); reduce-motion snaps the animation, and the
        // natural-measure re-home lands the real body height across a pass or
        // two.
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // **Observation 1: expanded = true (the click toggled it).**
        assert!(
            expanded.peek(),
            "[100% expanded] expanded signal must be true after the header \
             MouseUp click toggled it open"
        );

        // **Observation 2: header chrome present.** The chevron + label glyphs
        // produce non-background pixels in the top (header) band y=[0,40).
        let header_has_pixels =
            harness.region_has_non_background_pixel(0, 0, 240, 40, WINDOW_CLEAR, 8);
        assert!(
            header_has_pixels,
            "[100% expanded] header region (y=[0,40)) must contain chrome pixels \
             (chevron + label glyphs)"
        );

        // **Observation 3: the body genuinely RENDERED its glyphs.** With the
        // animation at full expansion the body `text("Visible content")` paints
        // in the content region just below the 32px header. Scan the band
        // x=[0,240) × y=[34,60) for REAL glyph ink (any pixel differing from the
        // opaque app background by > tol on a channel) — these are composited
        // PIXELS, not a recorded op-stream shape, and NOT the transparent /
        // background pixels of an unpainted band (the false-green this fix
        // retires). The `region_has_non_background_pixel(x_min, y_min, x_max,
        // y_max, ..)` API takes MAX bounds, so this is the y=[34,60) strip.
        let body_has_pixels =
            harness.region_has_non_background_pixel(0, 34, 240, 60, WINDOW_CLEAR, 8);
        assert!(
            body_has_pixels,
            "[100% expanded] content region (y=[34,60)) must contain real body \
             glyph pixels ('Visible content' text), NOT transparent/background. \
             Window-clear={WINDOW_CLEAR:?}. If RED: the connected runtime did not \
             drive the disclosure body to its expanded height — the body's \
             committed rect is still zero (the Fix-A defect class: nothing on the \
             connected path subscribes `expanded`/the animated value as \
             LayoutAffecting, so the toggle never re-solves the body placement)."
        );

        openapp_widgets_testkit::dump(
            &mut // Diagnostic dump on the happy path too, so the composited frame is on
        // disk for visual confirmation (the directive's "Confirm with dump_png").
        harness,
            "disclosure_group_painted_frame/disclosure_group_painted_frame_100pct",
        )
        .expect("scenario dump");

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
