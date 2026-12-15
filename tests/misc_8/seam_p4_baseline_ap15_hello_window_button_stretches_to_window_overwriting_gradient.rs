//! **P4 baseline-audit #3 — AP#15 diagnostic for `smoke_hello_window`.**
//!
//! Pins the mechanism behind the failing
//! `tests/phase1_8_demo_apps_smoke.rs::smoke_hello_window` baseline on
//! `main` HEAD `6b0569d`. The smoke captures hello-window's first
//! frame at 1600×1200 and asserts 5 named ROIs (4 corners + center)
//! match `tests/goldens/demo_apps/hello_window_baseline.regions.toml`
//! per-channel mean+std tolerance bands. Every ROI fails identically:
//!
//! ```text
//! actual_mean = (0.0, 122.0, 255.0, 255.0)   // uniform SF-Blue
//! actual_std  = (0.0, 0.0, 0.0, 0.0)         // zero variance — solid fill
//! expected_*  varies per ROI (gradient stops + midpoint)
//! ```
//!
//! ## Phase 1 evidence
//!
//! - **Host appearance at audit time:** Light mode
//!   (`defaults read -g AppleInterfaceStyle` reports
//!   "the domain/default pair … does not exist", the macOS sentinel
//!   for Light). H1 (Dark default-flip from `p4-theme-fix3`) is
//!   therefore DISCONFIRMED — the host is in the mode the fix3
//!   sub-C audit declared byte-stable.
//! - **Captured frame content:** a uniform
//!   `openapp_style::palette::SYSTEM_BLUE_PRIMARY_LIGHT`
//!   (`#007AFF` = `Color::rgb(0x00, 0x7A, 0xFF)` = `(0, 122, 255, 255)`)
//!   surface, with the string "Hello, World!" rendered as plain text
//!   near the top-left corner (no rounded-rect chrome, no padding).
//!   File: `/var/folders/.../openapp_smoke/hello-window_0.png`.
//!   See `Read` of the PNG during the audit transcript.
//! - **Golden expected content:** a smooth blue→red diagonal
//!   gradient covering the full window (`hello_window_baseline.png`),
//!   with the 5 ROIs sampling four corners + center of the gradient.
//!   Golden file commit: `f1c43ca [P3.7.4] Demo-app golden ROI
//!   migration` — pre-dates `04edb9c [P3.7.26 REWORK] hello-window
//!   Wave G3 — add Primary Button (Option A: WidgetApp)`.
//! - **4 of 5 sibling smokes PASS** under the same harness
//!   (counter, multi_window_counter, text_playground,
//!   widget_showcase). Only `smoke_hello_window` fails. H3 (capture
//!   pipeline broken) DISCONFIRMED.
//!
//! ## Hypothesis (verified RED on disk)
//!
//! The Wave G3 rework (`04edb9c`) replaced the pre-G3 custom
//! `impl App for HelloWindow` (which painted a full-window gradient
//! via `painter.skia_scope()`) with a `WidgetApp` whose root is
//!
//! ```ignore
//! container()
//!     .background(Paint::LinearGradient(...))
//!     .padding(Insets { top: 350.0, left: 350.0, ..ZERO })
//!     .child(button("Hello, World!"))   // ButtonVariant::Primary (default)
//! ```
//!
//! The `Container::__lay_out_children` override
//! (`crates/openapp-widgets/src/container.rs:513-516`) returns a
//! single child rect of
//!
//! ```ignore
//! Rect { origin: Point::new (  0.0,  0.0 ), size: parent_size }
//! ```
//!
//! — i.e. the child Button is placed at the window origin sized to
//! the FULL window, **ignoring `self.padding`**. The Container's
//! own paint body (`container.rs:273-314`) paints the gradient first;
//! the child Button then paints its `ButtonTheme::primary_light()`
//! base fill (`SYSTEM_BLUE_PRIMARY_LIGHT` rounded-rect) over the
//! ENTIRE window, **overwriting the gradient** at every ROI sample
//! point. The button's text overlay lands at the button's
//! intrinsic text-padding origin (`6px top`, `12px left`), which is
//! ~top-left of the window — matching the captured "Hello, World!"
//! text position.
//!
//! The hello-window source rustdoc (`examples/hello-window/src/main.rs`
//! lines 75-82) explicitly anticipated golden-regen need for the
//! button-occluded patch, but did NOT anticipate the
//! `__lay_out_children`-stretches-child-to-parent compound effect.
//! No golden regen has occurred since `f1c43ca` (P3.7.4, May 2026).
//!
//! ## Hypotheses considered
//!
//! - **H1 — Host Dark + `p4-theme-fix3` default-flip flipped
//!   hello-window's theme.** DISCONFIRMED. `defaults read -g
//!   AppleInterfaceStyle` reports Light; hello-window does not call
//!   `.follow_system_theme()` / `.theme(...)` so `theme_signal=None`
//!   and the per-window `Runtime.theme.background` stays at
//!   `Paint::TRANSPARENT` (the `ComputedStyle::root_default` value);
//!   `WidgetApp::clear_color` falls through to
//!   `NEUTRAL_BACKDROP_LIGHT = #F5F5F7`. The captured frame is
//!   `#007AFF`, NOT `#F5F5F7` — the clear-color is not the source
//!   of the SF-Blue.
//! - **H2 — Separate code path (e.g. clear-color override,
//!   Skia paint-state corruption).** Refined and CONFIRMED at a
//!   narrower seam: the path is the Container child-placement
//!   override (`__lay_out_children`) stretching the Primary button
//!   to fill the window. This file is the witness.
//! - **H3 — Capture pipeline broken.** DISCONFIRMED. Subprocess
//!   launches cleanly (`/var/folders/.../openapp_smoke/hello-window_0.log`
//!   shows the example's `eprintln!` first line). 4 of 5 sibling
//!   smokes pass under the SAME harness. The PNG is real
//!   (13731 bytes, decodes correctly, dimensions 1600×1200 — see
//!   `load_png_into_surface` invariant at
//!   `phase1_8_demo_apps_smoke.rs:165-171`).
//! - **H4 — Golden stale (pre-G3 rendering vs post-G3 source).**
//!   PARTIAL CAUSE. The golden was generated pre-G3 (pure gradient);
//!   post-G3 the example wraps a Container+Button. But H4 alone
//!   would predict a gradient WITH a Primary button rounded-rect
//!   patch somewhere in the middle of the frame — NOT uniform
//!   SF-Blue with text at top-left. The H2-narrowed mechanism
//!   (button stretches to full window) explains the actual captured
//!   content; H4 explains why no one regenerated.
//!
//! ## Pre-fix expectation
//!
//! **RED on `main 6b0569d`.** Both assertions below verify the
//! CORRECT post-fix behavior: the center of the captured frame
//! should be the gradient midpoint `(128, 64, 134, 255)` (the 50%
//! blend of `HELLO_WINDOW_GRADIENT_START` + `_END`), within the
//! same tolerance band the smoke golden uses. Under the
//! hypothesized mechanism (Primary button stretches to full window
//! via `Container::__lay_out_children` placing child at
//! `Rect::new(0, 0, parent.w, parent.h)` regardless of
//! `self.padding`), the center pixel is `SYSTEM_BLUE_PRIMARY_LIGHT`
//! — NOT the gradient midpoint — so witness #1's `assert!` is
//! RED with a panic message naming the mechanism. Witness #2 is
//! the inverse: it asserts the center is NOT
//! `SYSTEM_BLUE_PRIMARY_LIGHT` (the broken-state value); also RED
//! pre-fix and GREEN post-fix.
//!
//! This `RED-pre-fix / GREEN-post-fix` shape mirrors the canonical
//! AP#15 doctrine in `tests/v23_theme_cascade_window_repaint.rs`
//! and `tests/seam_caret_units_diagnostic.rs` — the diagnostic
//! asserts what we WANT, panic-messages the mechanism, and tracks
//! its closure as the fix lands.
//!
//! ## Post-fix expectation
//!
//! **GREEN after any of the following remediations:**
//!
//! 1. **Fix `Container::__lay_out_children`** to honor `self.padding`
//!    when sizing the child rect — return
//!    `Rect::new(padding.left, padding.top, parent.w - pad_w, parent.h - pad_h)`
//!    rather than `Rect::new(0, 0, parent.w, parent.h)`. After this
//!    fix the button paints its ~133×30 rounded-rect at
//!    `(350, 350)`; the gradient remains visible at every ROI
//!    sample point.
//! 2. **Regenerate the golden** on a Light-mode host AFTER fix 1
//!    above lands. Without fix 1, the golden would just bake in
//!    the broken-button-stretches-to-window appearance.
//! 3. **Rewrite hello-window** to not use `Container.child(button)`
//!    at all (e.g. use a `Stack` widget or paint the button
//!    via a different parent) — sidesteps the Container layout
//!    bug entirely. Less surgical than fix 1.
//!
//! The choice between (1) and (3) is a Phase 4 architecture
//! decision; this diagnostic only pins the mechanism so the
//! decision is informed.
//!
//! ## Why this test is a CARRIER for the bug
//!
//! `tests/phase1_8_demo_apps_smoke.rs::smoke_hello_window` is the
//! existing carrier — it fails on `main 6b0569d`. This file is the
//! AP#15 RED-on-disk DIAGNOSTIC: it states the mechanism as a
//! direct pixel assertion against a reconstructed widget tree (no
//! `cargo run` subprocess, no PNG golden — direct heap pixels),
//! so the panic message names the mechanism explicitly rather than
//! the symptom.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::paint::LinearGradient;
use openapp::prelude::*;
use openapp::Insets;
use openapp::Paint;
use openapp_platform::headless::HeadlessHarness;

/// Reference frame dimensions used by the golden + ROI sampling.
/// Matches `tests/goldens/demo_apps/hello_window_baseline.regions.toml`'s
/// "Frame dimensions: 1600 × 1200 RGBA" header and the
/// `examples/hello-window/src/main.rs` `gradient.end = (1600.0, 1200.0)`
/// reference.
const HELLO_WINDOW_SIZE: Size = Size {
    width: 1600.0,
    height: 1200.0,
};

/// Per-channel tolerance for the `SYSTEM_BLUE_PRIMARY_LIGHT` pin —
/// matches the smoke's per-ROI `mean_tolerance = 4.0` envelope and
/// the V-23 `COLOR_TOLERANCE` convention used by other diagnostics
/// (e.g. `tests/v23_theme_cascade_window_repaint.rs:77`).
const COLOR_TOLERANCE: u8 = 4;

/// Warmup ticks — match `tests/v23_theme_cascade_window_repaint.rs`
/// + sibling V-23 ship-gates. Three ticks ensure
///   `pending_bodies` flush, signal-runtime settles, and the per-
///   widget `paint_dirty` graph stabilises.
const WARMUP_FRAMES: u64 = 3;

/// Construct the EXACT widget tree built by
/// `examples/hello-window/src/main.rs::build_app` post-`04edb9c`
/// REWORK. We rebuild here (rather than `use hello_window::build_app`)
/// because `examples/hello-window` is a binary-only package (no
/// `[lib]` half) and the workspace's hard rule for this audit is
/// "DO NOT modify Cargo.toml/Cargo.lock". The shape MUST stay
/// byte-identical to the example's `build_app` body; any drift
/// silently weakens this diagnostic. If a future maker changes
/// hello-window, they MUST mirror the change here.
/// The example's own gradient stops (`GRADIENT_START` / `GRADIENT_END` in
/// `examples/hello-window/src/main.rs`).
const HELLO_WINDOW_GRADIENT_START: openapp::Color = openapp::Color::rgba(26, 77, 217, 255);
const HELLO_WINDOW_GRADIENT_END: openapp::Color = openapp::Color::rgba(230, 51, 51, 255);

fn reconstruct_hello_window_app() -> WidgetApp {
    let gradient_backdrop = Paint::LinearGradient(LinearGradient::new(
        openapp_geo::space::Point::new(0.0, 0.0),
        openapp_geo::space::Point::new(1600.0, 1200.0),
        vec![
            (0.0, HELLO_WINDOW_GRADIENT_START),
            (1.0, HELLO_WINDOW_GRADIENT_END),
        ],
    ));

    let primary_button = {
        let __w = button("Hello, World!");
        __w.clicked()
            .listen(|_| println!("hello-window: Primary button clicked"));
        __w
    };

    // sizing-ssot-21/-34 MIRROR: `examples/hello-window/src/main.rs::build_app`
    // adds `.align(Alignment::TopLeft)` so the Primary button hugs at the
    // padding origin instead of filling the padded content box under the
    // `.fill()`-means-fill regime (sizing-ssot-21). This reconstruction MUST
    // stay byte-identical to the example, so the anchor is mirrored here. The
    // assertions below are UNCHANGED — the diagnostic still pins the real
    // historical bug (Primary button overpainting the gradient); the scene
    // opts out with the sanctioned explicit anchor rather than the seam being
    // weakened or re-blessed to accept the stretched state.
    let root = || {
        WidgetApp::root(
            container()
                .background(gradient_backdrop)
                .padding(Insets {
                    top: 350.0,
                    right: 0.0,
                    bottom: 0.0,
                    left: 350.0,
                })
                .align(Alignment::TopLeft)
                .body(primary_button),
        )
    };

    WidgetApp::new_once(root)
}

fn within_tolerance(actual: [u8; 4], expected: [u8; 4], tol: u8) -> bool {
    actual
        .iter()
        .zip(expected.iter())
        .all(|(a, b)| a.abs_diff(*b) <= tol)
}

/// **Mechanism witness #1 — RED-on-disk: the captured frame's
/// CENTER pixel should be the gradient midpoint `(128, 64, 134)`,
/// but under the hypothesized mechanism it is
/// `SYSTEM_BLUE_PRIMARY_LIGHT`.**
///
/// The golden's `gradient_center_purple` ROI at `(770, 570)` (a
/// 60×60 sample window inside the 1600×1200 frame) expects
/// `expected_r=128, expected_g=64, expected_b=134` — the gradient's
/// 50% mix of `HELLO_WINDOW_GRADIENT_START (26, 77, 217)` and
/// `HELLO_WINDOW_GRADIENT_END (230, 51, 51)`. This test asserts
/// the CORRECT behavior (center pixel within tolerance of the
/// gradient midpoint).
///
/// **RED on main 6b0569d:** under the hypothesized mechanism
/// (Primary button stretches to full window via
/// `Container::__lay_out_children` placing child at
/// `Rect::new(0, 0, parent.w, parent.h)` regardless of
/// `self.padding`), the center pixel is the button's
/// `ButtonTheme::primary_light()` base — `(0, 122, 255, 255)` —
/// NOT the gradient midpoint. The assertion's panic message names
/// the mechanism so the failure-mode is captured on the panic
/// path.
///
/// **GREEN after the Container-padding-honored fix:** the button
/// paints at `(350, 350)` sized to its intrinsic ~133×30; the
/// gradient is visible at the window center; this assertion
/// holds.
// SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=hello-window-container-child-rect-equals-parent-size-stretches-primary-button-over-gradient
#[test]
fn ap15_diagnostic_hello_window_center_pixel_should_be_gradient_midpoint_not_primary_button_base() {
    on_main(|| {
        let app = reconstruct_hello_window_app();
        let mut harness = HeadlessHarness::new(app, HELLO_WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = WARMUP_FRAMES;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Sample the center pixel — the golden's `gradient_center_purple`
        // ROI's anchor at `(770, 570)`. We sample the top-left of the
        // ROI box (matching the smoke's `assert_regions_match` x/y
        // origin convention).
        let center_pixel = harness.pixel_at(770, 570);

        // The golden's `gradient_center_purple` ROI expected_*
        // values, taken verbatim from
        // `tests/goldens/demo_apps/hello_window_baseline.regions.toml`
        // lines 73-82 (golden commit `f1c43ca [P3.7.4]`).
        let golden_gradient_midpoint: [u8; 4] = [128, 64, 134, 255];

        // Pre-Wave-G3 (commit 89f0c14 era), hello-window painted a
        // pure full-window gradient via `painter.skia_scope()` —
        // the center sampled the 50% gradient midpoint and the
        // golden ROI matched. Post-Wave-G3 (commit 04edb9c), the
        // example wraps `container(gradient).child(button)`; the
        // hypothesized Container layout bug makes the button cover
        // the gradient, including the center.
        let primary_base = openapp::palette::SYSTEM_BLUE_PRIMARY_LIGHT;
        let primary_base_rgba = [
            primary_base.r(),
            primary_base.g(),
            primary_base.b(),
            primary_base.a(),
        ];
        let is_primary_base_witnessed =
            within_tolerance(center_pixel, primary_base_rgba, COLOR_TOLERANCE);

        assert!(
            within_tolerance(center_pixel, golden_gradient_midpoint, COLOR_TOLERANCE),
            "AP#15 diagnostic — center pixel at (770, 570) was {center_pixel:?}, \
             expected within {COLOR_TOLERANCE}/channel of the golden's \
             gradient_center_purple expected_mean {golden_gradient_midpoint:?} \
             (50% blend of HELLO_WINDOW_GRADIENT_START + _END). \
             is_primary_base_witnessed = {is_primary_base_witnessed} \
             (SYSTEM_BLUE_PRIMARY_LIGHT = {primary_base_rgba:?}). \n\n\
             MECHANISM: hello-window's Container.background(gradient).padding(350,350).child(button) \
             stretches the Primary button to the FULL window because Container's \
             __lay_out_children override (crates/openapp-widgets/src/container.rs:513-516) \
             returns openapp_geo::space::Rect {{ origin: (0,0), size: parent_size }}, IGNORING self.padding. \
             The button's ButtonTheme::primary_light() base \
             (SYSTEM_BLUE_PRIMARY_LIGHT = #007AFF) paints across every \
             pixel including the center, overwriting the gradient.\n\n\
             FIX: honor self.padding in Container::__lay_out_children — return \
             openapp_geo::space::Rect::new(padding.left, padding.top, parent.w - pad_w, parent.h - pad_h)."
        );
    });
}

/// **Mechanism witness #2 — RED-on-disk: the captured frame's
/// CENTER pixel is NOT `SYSTEM_BLUE_PRIMARY_LIGHT`.**
///
/// Inverse companion to witness #1: asserts the BROKEN-state value
/// `SYSTEM_BLUE_PRIMARY_LIGHT` is NOT present at the center. The
/// gradient midpoint `(128, 64, 134)` is far from
/// SF-Blue `(0, 122, 255)` on every channel, so this assertion
/// only fails when the button base is at the center — exactly the
/// mechanism witness #1 predicts.
///
/// **RED on main 6b0569d:** center pixel IS
/// `SYSTEM_BLUE_PRIMARY_LIGHT` (within tolerance); assertion
/// FAILS with the mechanism named in the panic. **GREEN after
/// the Container-padding-honored fix:** center is the gradient
/// midpoint, NOT SF-Blue; assertion holds.
// SEAM-TEST-TAXONOMY: cell=foundation-vr-infra; kind=mechanism-witness; mechanism=hello-window-center-pixel-not-equal-to-system-blue-primary-light-buggy-state
#[test]
fn ap15_diagnostic_hello_window_center_pixel_should_not_be_system_blue_primary_light_buggy_state() {
    on_main(|| {
        let app = reconstruct_hello_window_app();
        let mut harness = HeadlessHarness::new(app, HELLO_WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = WARMUP_FRAMES;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let center_pixel = harness.pixel_at(770, 570);

        let primary_base = openapp::palette::SYSTEM_BLUE_PRIMARY_LIGHT;
        let primary_base_rgba = [
            primary_base.r(),
            primary_base.g(),
            primary_base.b(),
            primary_base.a(),
        ];

        assert!(
            !within_tolerance(center_pixel, primary_base_rgba, COLOR_TOLERANCE),
            "AP#15 diagnostic — center pixel at (770, 570) was {center_pixel:?}, \
             which IS within {COLOR_TOLERANCE}/channel of SYSTEM_BLUE_PRIMARY_LIGHT \
             {primary_base_rgba:?} (Primary button base, ButtonTheme::primary_light). \
             Under the CORRECT (gradient-visible) state, the center should be \
             the gradient midpoint (128, 64, 134, 255) and SF-Blue is far away \
             on every channel (Δ ≥ 58 on G + B).\n\n\
             MECHANISM: the Primary button is covering the gradient at the \
             window center because hello-window's \
             Container.padding(350,350).child(button) is laid out with \
             child rect = full parent (Container::__lay_out_children at \
             crates/openapp-widgets/src/container.rs:513-516 returns \
             openapp_geo::space::Rect {{ origin: (0,0), size: parent_size }}, IGNORING self.padding). \
             The same mechanism makes 4 of 5 gradient ROIs in \
             tests/goldens/demo_apps/hello_window_baseline.regions.toml \
             read uniform SF-Blue in the smoke_hello_window failure.\n\n\
             FIX: honor self.padding in Container::__lay_out_children."
        );
    });
}
