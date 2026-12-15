//! **P4.2.0c Sub-C / Phase 4.3 TC.3a — Scrollbar paint-body pixel probe
//! (the real D2.5 / D9 paint-body witness).**
//!
//! # Why this probe exists
//!
//! `p4-theme-fix4` Sub-E.3 made the Scroll overlay scrollbar derive its
//! ink from the theme instead of the pre-fix4 hardcoded pure black;
//! rule-stragglers made it the ROLE ink `defaults::scroll_thumb`
//! (`on_background` at `SCROLL_THUMB_ALPHA`) over `defaults::scroll_track`.
//! The fix4
//! sibling (`seam_p4_theme_fix4_scrollbar_meets_visibility_floor.rs`)
//! asserts only a palette differential and stays GREEN under a
//! paint-body revert (the D2.5 overclaim the cold verifier
//! `af43b53e1bf7521fc` caught).
//!
//! This probe is the paint-body witness. It mounts a `ScrollArea` with
//! content taller than the viewport through the production runtime path
//! (`WidgetApp::new` → `window_created` default-flip →
//! `HeadlessHarness::tick`), samples the rendered framebuffer at the
//! scrollbar **thumb** center via `pixel_at`, and asserts the sampled
//! pixel is the white-ink-blended dark value (`NEUTRAL_BACKDROP_DARK`
//! under the track, under the thumb — both the dark `on_background`, white),
//! NOT a black-ink-blended value (`≈ #121212`).
//!
//! # Why the THUMB, not the track
//!
//! Per P4.2.0c Sub-C: the track alpha is only 15/255 (≈6%), so a
//! black/white composited track pair differs by ~14/channel — below
//! tolerance. The thumb alpha is 0x78/255 (≈47%), so the pair differs by
//! ~100/channel — well above tolerance. The probe samples the thumb.
//!
//! # AP#18 revert-replay arm (load-bearing)
//!
//! Point `scroll.rs`'s thumb at a fixed black ink → the thumb paints
//! black-ink-blended (`≈ #121212`) and the assertion below fires RED with
//! the sampled-pixel diagnostic. Restore → GREEN.
//!
//! # Production caller (AP#11)
//!
//! `scroll_area(content)` is mounted as the arena root and
//! painted by `Runtime::paint`'s `paint_subtree` walk →
//! `<ScrollArea as Renderable>::paint` → `Self::paint_scrollbar` — the
//! same overlay path `examples/*` scroll areas use. No synthetic widget
//! copy.
//!
//! # De-flake (ORCHESTRATOR RULING #23, 2026-06-14)
//!
//! The scrollbar overlay auto-hides 2s after the last scroll/interaction
//! (`SCROLLBAR_AUTOHIDE = 2s`, `scroll.rs:223`; gated at
//! `paint_scrollbar`, `scroll.rs:640-646`). This is intentional,
//! pre-existing macOS overlay-scrollbar UX (git-proven to predate the
//! Taffy swap — Phase 4.2 `04f4c960` / P1.8.2 `688dacda`), shared by ALL
//! ScrollAreas. `build()` seeds the deadline at `now + 2s`; if the
//! painting tick lands AFTER the deadline (a slow/contended run), the
//! overlay self-suppresses and the sample reads the bare dark clear
//! `#1E1E1E` — a wall-clock FLAKE, NOT a paint-walk regression.
//!
//! To make this witness DETERMINISTIC without any production behavior
//! change and without disturbing the asserted geometry, it re-arms the
//! visibility window via the PUBLIC event surface immediately before the
//! sampling paint: a real `UiEvent::Scroll` with `delta_y = 0.0` at the
//! viewport center fires `ScrollArea::handle`'s production
//! `rearm_scrollbar()` (deadline ← `now + 2s`) while the zero delta
//! clamps `controller.offset.y` back to 0, keeping the thumb top-anchored
//! at `y = 0`. The 2s autohide is UNCHANGED; no __test-support accessor was
//! needed. The pixel assertion (track + thumb present at the sampled
//! right-edge coords) is PRESERVED — a genuine no-overlay regression
//! still reddens it. AP#18 holds on BOTH arms: (1) reverting the
//! `ink_base` discriminator above paints a black-blended thumb → RED;
//! (2) neutralizing the re-arm (so the scrollbar stays hidden at sample
//! time) yields the bare `#1E1E1E` dark clear → RED. The de-flake only
//! guarantees the overlay is VISIBLE at sample time; it does not assert
//! a fixed pixel.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, UiEvent, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{palette, Theme};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, scroll_area, text};

/// Per-channel tolerance for the thumb sample. Unlike the opaque
/// FindBar/MenuBar backdrops, the thumb is a 40%-alpha ink composited
/// over the dark clear — the linear-blend prediction can drift a few
/// channels from Skia's premul/sRGB pipeline. `16` (per P4.2.0c Sub-C)
/// absorbs that while still catching the ~91/channel discrimination gap
/// between the white-blended (#6D6D6D) and black-blended (#121212) thumb.
const TOLERANCE: u8 = 16;

fn within(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

// SEAM-TEST-TAXONOMY: kind=paint-body-pixel-witness; cell=D2 × L4; mechanism=scrollbar_paint_body_reads_ctx_theme_in_dark_mode
/// **TC.3a AC6 / P4.2.0c AC6 — Scrollbar thumb paint body samples the
/// dark-cascade white-ink-blended value at the thumb center.**
#[test]
fn seam_p4_2_0c_scrollbar_paint_body_samples_dark_theme() {
    common::on_main(|| {
        // Force a dark host appearance. Ghost-let bound as `dark_guard`
        // (AP#20) so audit-ap11 counts the production caller.
        #[allow(unused_variables)]
        let dark_guard = force_system_theme_for_test(Theme::dark());

        // Content taller than the 400px viewport so the overlay
        // scrollbar paints (content.height > bounds.height gate). ~80
        // text rows easily exceed 400px → a thumb anchored at the top.
        let tall = openapp_widget::build_arena::paint_build(|| {
            let mut tall = column();
            for i in 0..80 {
                tall = tall.child(text(format!("scrollbar probe row {i}")));
            }
            tall
        });
        // `build()` seeds `scrollbar_visible_until = now + 2s`. The
        // sampling tick below is preceded by a public re-arm (a
        // zero-delta scroll event) so the deadline is freshly `now + 2s`
        // at paint time, regardless of wall-clock elapsed since build()
        // (see the de-flake note in the module header / ruling #23).
        let scroll = || WidgetApp::root(scroll_area(tall));

        // Production runtime path; NO theme chain → default-flip
        // auto-installs the system signal resolved to dark.
        let mut app = WidgetApp::new_once(scroll);
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p4-2-0c-scrollbar-dark");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        let viewport = Size {
            width: 600.0,
            height: 400.0,
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = viewport;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Two settle ticks: first flushes the theme-signal effect +
        // measures layout (content_size, last_bounds); second resolves
        // the dark cascade. The overlay may or may not still be painting
        // at this point depending on wall-clock — that does NOT matter,
        // because the deterministic re-arm below precedes the final
        // sampling paint.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── De-flake (ruling #23): re-arm scrollbar visibility via the
        // PUBLIC event surface, then paint, so the overlay is
        // deterministically visible at sample time. ───────────────────
        //
        // `build()` seeds `scrollbar_visible_until = now + 2s`; the
        // 2s autohide (`SCROLLBAR_AUTOHIDE`) self-suppresses the overlay
        // paint once the deadline is in the past (`scroll.rs:640-646`).
        // On a contended/slow run the elapsed time before the painting
        // tick can exceed 2s, expiring the deadline → `paint_scrollbar`
        // early-returns → the right-edge strip reads the bare dark clear
        // (`#1E1E1E`) → a wall-clock FLAKE (NOT a paint-walk regression;
        // see ruling #23 + the module header).
        //
        // Neutralize the wall-clock dependency WITHOUT any production
        // behavior change and WITHOUT disturbing the asserted geometry:
        // dispatch a real `UiEvent::Scroll` with `delta_y = 0.0` at the
        // viewport center. This is the exact production re-arm path —
        // `ScrollArea::handle`'s `Scroll` arm fires `rearm_scrollbar()`
        // (`scroll.rs:790`), writing `scrollbar_visible_until = now + 2s`
        // — but the zero delta means `set_offset_y(cur_y + 0.0)` clamps
        // back to the same value, so `controller.offset.y` STAYS 0 and
        // the thumb stays top-anchored at `y = 0` (the geometry the
        // assertion samples). No __test-support accessor is needed.
        let result = harness.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: Point::new(300.0, 200.0),
            delta_x: 0.0,
            delta_y: 0.0,
            modifiers: Default::default(),
        });
        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "the zero-delta Scroll at the viewport center must reach the \
             root ScrollArea's `handle` and be consumed (re-arming the \
             scrollbar visibility window). If this is Ignored, the public \
             re-arm path did not fire and the de-flake is inert — fix the \
             dispatch, do NOT weaken the pixel assertion."
        );

        // One more tick: the `rearm_scrollbar()` `Signal::set` enqueued
        // a dirty-signals repaint (the paint body subscribes to
        // `scrollbar_visible_until` via `Signal::get`); this tick paints
        // the overlay with the freshly-armed (`now + 2s`) deadline live.
        harness.tick();

        // Track is the right-edge 12px strip: x ∈ [588, 600), center
        // x = 594. With offset_y = 0 the thumb anchors at the track top
        // (y = 0); its height is max(24, viewport/content * 400) ≥ 24px.
        // Sampling y = 8 lands inside the thumb for any content height
        // that triggers the overlay (thumb_height ≥ 24, anchored at top).
        let [r, g, b, _a] = harness.pixel_at(594, 8);

        // Expected: NEUTRAL_BACKDROP_DARK (#1E1E1E) under the track
        // (`defaults::scroll_track`) under the thumb
        // (`defaults::scroll_thumb`) — both the dark `on_background`
        // (white) at their alphas (per P4.2.0c Sub-C alpha-composite math).
        let backdrop: Color = palette::NEUTRAL_BACKDROP_DARK;
        let dark = Theme::dark();
        let over = |src: Color, bg: u8, ch: u8| -> u8 {
            let a = src.a() as u16;
            ((ch as u16 * a + bg as u16 * (255 - a)) / 255) as u8
        };
        let (track, thumb) = (
            openapp_style::defaults::scroll_track(&dark),
            openapp_style::defaults::scroll_thumb(&dark),
        );
        let blend = |bg: u8, track_ch: u8, thumb_ch: u8| -> u8 {
            over(thumb, over(track, bg, track_ch), thumb_ch)
        };
        let pred_r = blend(backdrop.r(), track.r(), thumb.r());
        let pred_g = blend(backdrop.g(), track.g(), thumb.g());
        let pred_b = blend(backdrop.b(), track.b(), thumb.b());

        let thumb_matches = within(r, pred_r, TOLERANCE)
            && within(g, pred_g, TOLERANCE)
            && within(b, pred_b, TOLERANCE);

        assert!(
            thumb_matches,
            "[P4.2.0c Sub-C / TC.3a] Scrollbar thumb paint body MUST sample \
             the dark white-ink-blended value (≈ \
             #{pred_r:02X}{pred_g:02X}{pred_b:02X}, NEUTRAL_BACKDROP_DARK \
             under the dark `defaults::scroll_track` and `scroll_thumb`) at \
             the thumb center (594, 8). Got sampled pixel \
             #{r:02X}{g:02X}{b:02X} (tolerance {TOLERANCE}/channel). AP#18 \
             mutation target: point the thumb at a fixed black ink → the \
             thumb paints black-ink-blended (≈ #121212) and this assertion \
             fires RED with the dark-thumb sampled-pixel diagnostic."
        );

        // Discrimination guard — the thumb must NOT be a near-black
        // black-ink-blended value (≈ #121212). A black-ink thumb over
        // #1E1E1E is darker than the dark clear; the
        // white-ink thumb is materially lighter. Catch the dark case.
        let near_black_thumb = r < 0x30 && g < 0x30 && b < 0x30;
        assert!(
            !near_black_thumb,
            "[P4.2.0c Sub-C / TC.3a] Scrollbar thumb sampled near-black \
             #{r:02X}{g:02X}{b:02X} — a black ink reached the thumb. The \
             paint body did NOT read the dark theme's role; in dark mode a \
             black thumb is \
             invisible against the dark backdrop (the exact user-reported \
             defect). This is the D2.5 regression the probe witnesses \
             (AP#18 revert observed)."
        );
    });
}
