//! INTENTIONAL RED — Phase 5.0-i18n C6/B2 (logical layout primitives)
//! acceptance witness. The PIXEL observable that the per-window base
//! direction actually reverses a `row()`'s logical main-axis order in the
//! rendered framebuffer.
//!
//! **EXPECTED TO FAIL until Phase5.0-i18n p5i18n-19 (per-window direction
//! threaded into `LayoutCtx` at runtime) + p5i18n-20 ((Row, Rtl) → taffy
//! `RowReverse`) land.**
//!
//! Today this file does NOT COMPILE: `WidgetApp::set_layout_direction` and
//! `openapp_geo::LayoutDirection` do not exist (geo's `Alignment` is nine
//! PHYSICAL variants and there is no `LayoutDirection` enum anywhere —
//! `crates/openapp-geo/src/lib.rs` export block; `openapp-layout` has no
//! direction context). The "does not compile yet" state IS the greenfield-RED
//! status: B2 adds the production `LayoutDirection` type + the per-window
//! setter + the runtime-threaded direction + the `(Row, Rtl) → RowReverse`
//! mapping, after which this witness COMPILES and the pixel assertions below
//! either GREEN (correct wiring) or stay RED (band-aid / wrong wiring).
//!
//! # is_red classification
//!
//! `is_red = false` per the Phase-0 investigation (greenfield / coverage
//! allowance — `set_layout_direction` does not exist, so there is no live
//! production path to RED-against today; cf. the sibling greenfield witness
//! `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`).
//! This is a **greenfield acceptance gate**, not a behavioral-RED-against-
//! live-code gate: it is structurally RED only because its production subject
//! is absent. It is committed un-`#[ignore]`'d so the B2 maker has an
//! executable, painted-pixel target; the maker greens it by landing the real
//! cross-crate wiring, not by editing the test.
//!
//! # Gap (file:line, re-derived on `main`, 2026-06-11)
//!
//! - `openapp_geo::LayoutDirection` — DOES NOT EXIST. B2 (p5i18n-19) adds a
//!   zero-dep `enum LayoutDirection { Auto, Ltr, Rtl }` to `openapp-geo`
//!   beside the locale carrier (Q1's `locale.rs`); geo's `[dependencies]`
//!   stays empty (hard zero-dep invariant).
//! - `WidgetApp::set_layout_direction(window, dir)` — DOES NOT EXIST. B2
//!   (p5i18n-19) adds the per-window setter to
//!   `crates/openapp-widget/src/app.rs` (mirroring the existing per-window
//!   `window_theme_intent(window, intent)` / `theme_intent(window)` pair),
//!   storing the override per `WindowId`. The resolved direction
//!   (override > C1 locale-default) is threaded into
//!   `LayoutCtx::new_for_runtime` (`crates/openapp-widget/src/runtime.rs`
//!   :7779, :7904, :5962) and `PaintCtx::new_with_damage` (runtime.rs:5743)
//!   as a `pub` ctx field.
//! - `(FlexDirection::Row, Rtl) → taffy::FlexDirection::RowReverse` — DOES
//!   NOT EXIST. B2 (p5i18n-20) maps the logical main-axis reversal in
//!   `to_taffy_flex_direction` (`crates/openapp-layout/src/taffy_integration.rs:72`).
//!   taffy 0.7 (root `Cargo.toml:143`) has NO native direction support, so the
//!   logical reversal is the embedder's job: the resolved `ctx` direction
//!   selects `RowReverse` for a `row()` under `Rtl`.
//!
//! # Why it's RED (the genuine downstream observable, band-aid-immune AP#15)
//!
//! The load-bearing observable is a REAL framebuffer readback through the
//! production layout → paint → raster pipeline — NOT a return value, a taffy-
//! tree proxy, or a `NextWake`. Two OPAQUE, distinctly-colored flex leaves
//! (`container().background(Solid).child(spacer())` — host-INDEPENDENT solid
//! fills, no font shaping) are placed in a `row()` so they split the window
//! width into a LEFT half and a RIGHT half. The SAME body is rendered twice,
//! the ONLY difference being the per-window base direction:
//!
//!   1. **LTR control — first logical child inks the LEFT.** Under the default
//!      (or explicit `Ltr`) direction, the first `.child(...)` (RED) occupies
//!      the LEFT half and the second (BLUE) the RIGHT half. Standard
//!      left-to-right main-axis order. This is the contrast baseline.
//!   2. **RTL — first logical child inks the RIGHT.** Under
//!      `set_layout_direction(MAIN, Rtl)`, the logical start→end main axis maps
//!      right→left ((Row, Rtl) → `RowReverse`), so the FIRST logical child
//!      (RED) must occupy the RIGHT half and the SECOND (BLUE) the LEFT half —
//!      the painted order is REVERSED relative to the LTR control.
//!   3. **Direction actually moved the ink.** The RED run's left edge under
//!      RTL is strictly RIGHT of the RED run's left edge under LTR by ~half the
//!      window width: the same first-child fill crossed the box because base
//!      direction reversed the flex order. If direction is ignored, both
//!      renders place RED on the left and this Δ is ~0 → fails.
//!
//! Prongs 2 + 3 FAIL at HEAD because `row()` has no direction input: every
//! render uses the physical `FlexDirection::Row` left-to-right order
//! regardless of any (currently absent) base-direction setting, so RED inks
//! the LEFT in BOTH renders. The observable is read from
//! `HeadlessHarness::pixel_at` / `framebuffer_rgba` (`Surface::read_pixels`),
//! identical to the carried Phase-4.13 RTL pixel witness
//! `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` and the sibling
//! Row-gap pixel-band probe `tests/probe_p413_cov_layout_row_gap_pixel_band.rs`.
//!
//! # Band-aid-immunity / non-vacuity
//!
//! - Solid-fill containers (NO font rasterization): the observable is
//!   host-INDEPENDENT (which HALF carries which child color), never glyph
//!   bytes — no host-font guard is needed (unlike the text RTL witness).
//! - The LTR control renders the SAME body. A change that hardcodes "first
//!   child on the right" (instead of resolving direction) would flip the LTR
//!   control too and break prong 1 — the two-render contrast pins that the
//!   reversal is CAUSED BY the direction, not by a constant.
//! - The assertion is on which HALF (a >½-window structural displacement),
//!   never on sub-pixel edges, so AA / layout rounding can never flip it.
//!
//! # AP#18 revert-replay
//!
//! Once B2 greens this: reverting the `(Row, Rtl) → RowReverse` arm in
//! `to_taffy_flex_direction` (taffy_integration.rs:72) back to an
//! unconditional `FlexDirection::Row`, OR dropping the per-window direction
//! from the threaded `LayoutCtx` (runtime.rs:7779/:7904/:5962) so `row()`
//! never sees `Rtl`, must re-RED prongs 2 + 3 (RED falls back to the LEFT
//! half under RTL). The witness is falsifiable against each wiring sub-step.
//!
//! # Greenability trace (Phase-4.8 lesson)
//!
//! Mechanism reaches the pixel observable end-to-end:
//!   `WidgetApp::set_layout_direction(MAIN, Rtl)`     [p5i18n-19 — per-window store]
//!     → resolved direction threaded into `LayoutCtx`  [runtime.rs:7779/:7904/:5962]
//!     → `Row::layout` → `to_taffy_flex_direction(Row, ctx.direction=Rtl)`
//!         == `taffy::FlexDirection::RowReverse`        [p5i18n-20 — taffy_integration.rs:72]
//!     → taffy lays the two flex children right-to-left (first child → RIGHT half)
//!     → `paint_subtree` → `Container::paint` → `fill_rrect`
//!         fills RED into the RIGHT half, BLUE into the LEFT half
//!     → `HeadlessHarness` framebuffer: RED run is right of BLUE run.  [prongs 2+3]
//! Each step is a planned B2 artifact; none is structurally un-greenable
//! (taffy 0.7 DOES support `RowReverse` natively — only the (Row,Rtl)→
//! RowReverse SELECTION is missing, which is a pure embedder mapping).
//!
//! # DEDUP
//!
//! - `tests/probe_p413_cov_text_rtl_start_paints_right_half.rs` (the carried
//!   B1 witness) — RTL at the TEXT paragraph base-direction seam (Arabic glyph
//!   centroid), NOT the flex/layout main-axis order. Different card (B1), font-
//!   shaped (needs a host RTL-font guard), different production mechanism
//!   (`build_skia_paragraph` base direction, not taffy `RowReverse`).
//! - `tests/probe_p413_cov_layout_row_gap_pixel_band.rs` — Row GAP as an
//!   unpainted band; LTR-only; never tests base-direction order reversal.
//! - `crates/openapp-i18n/tests/misc_4/spec_p5i18n_locale_service_signal_switch.rs`
//!   — the `LayoutDirection` SIGNAL flip at the locale-service seam (Ltr→Rtl
//!   on a `set_locale(AR)` flush), NOT the LAYOUT pixel order.
//! No existing test exercises (Row, Rtl) flex-order reversal at the pixel.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! This is a committed AP#15 acceptance witness on `main`. Its
//! does-not-compile-then-RED status is intentional and is the entire mechanism
//! (RED tests on `main` are the point — see
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md`). Do not "fix" it by editing the
//! test, adding `#[ignore]`, stubbing the absent types into the test file, or
//! relaxing an assertion. It flips GREEN only when p5i18n-19 + p5i18n-20 land
//! the real per-window direction + `(Row, Rtl) → RowReverse` wiring.
//!
//! # Registry
//!
//! `docs/build/Phase5.0-i18n/INDEX.md` (RED-test registry) — cards p5i18n-19
//! (per-window direction → LayoutCtx) + p5i18n-20 ((Row, Rtl) → RowReverse).
//! Design inputs: `docs/build/Phase5.0-i18n/DECISIONS.md` Q7 (Wave B2 logical
//! primitives); `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md` entry C6.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;
use openapp::prelude::*;
use openapp_geo::LayoutDirection;
use openapp_platform::app::App;
use openapp_platform::headless::HeadlessHarness;
use openapp_widgets::spacer;

/// Window viewport (logical px). WIDE so the two flex children split into a
/// clearly-separated LEFT half and RIGHT half; tall enough that the center
/// scan line lands squarely inside both children's cross-axis stretch.
const WIN_W: f32 = 480.0;
const WIN_H: f32 = 200.0;

/// First logical child fill — opaque RED (R dominant). Distinct from the
/// second child and from the (light) window-clear.
const RED: (u8, u8, u8) = (0xE0, 0x10, 0x10);

/// Second logical child fill — opaque BLUE (B dominant). Distinct from RED.
const BLUE: (u8, u8, u8) = (0x10, 0x10, 0xE0);

/// Per-channel tolerance for "is this pixel child color `c`?". Saturated
/// fills land within a couple of LSBs of the requested color; the two child
/// colors and the light clear differ on the order of 200, so a tolerance of
/// 40 cleanly separates the three classes.
const COLOR_TOL: i32 = 40;

/// Pixel classification on the scan line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Red,
    Blue,
    Clear,
}

/// Classify a framebuffer pixel as the first child (RED), the second child
/// (BLUE), or neither (CLEAR — the unpainted window-clear).
fn classify(px: [u8; 4]) -> Class {
    let near = |p: [u8; 4], c: (u8, u8, u8)| {
        (p[0] as i32 - c.0 as i32).abs() <= COLOR_TOL
            && (p[1] as i32 - c.1 as i32).abs() <= COLOR_TOL
            && (p[2] as i32 - c.2 as i32).abs() <= COLOR_TOL
    };
    if near(px, RED) {
        Class::Red
    } else if near(px, BLUE) {
        Class::Blue
    } else {
        Class::Clear
    }
}

/// Classify every pixel on physical row `y` into RED / BLUE / CLEAR.
fn classify_line<A: App>(harness: &mut HeadlessHarness<A>, y: u32) -> Vec<Class> {
    let (pw, _ph) = harness.physical_size();
    (0..pw).map(|x| classify(harness.pixel_at(x, y))).collect()
}

/// `[first_index, last_index_exclusive)` of the first contiguous run of
/// `want` in `line`, or `None` if absent.
fn first_run(line: &[Class], want: Class) -> Option<(usize, usize)> {
    let start = line.iter().position(|&c| c == want)?;
    let mut end = start;
    while end < line.len() && line[end] == want {
        end += 1;
    }
    Some((start, end))
}

/// `[first_index, last_index_exclusive)` of the LAST contiguous run of `want`
/// in `line`, or `None` if absent.
fn last_run(line: &[Class], want: Class) -> Option<(usize, usize)> {
    let end = line.iter().rposition(|&c| c == want)? + 1;
    let mut start = end;
    while start > 0 && line[start - 1] == want {
        start -= 1;
    }
    Some((start, end))
}

/// Build a flex-grow opaque box of solid `color`. `container()` with no fixed
/// child grows to fill its flex share and stretches on the cross axis; the
/// `spacer()` child keeps it a leaf-shaped fill with no glyph ink. The
/// container paints its full bounds with the solid color. (Verbatim idiom
/// from `tests/probe_p413_cov_layout_row_gap_pixel_band.rs:191`.)
fn opaque_box(color: Color) -> Container {
    container().background(Paint::Solid(color)).body(spacer())
}

fn rgb(c: (u8, u8, u8)) -> Color {
    Color::rgb(c.0, c.1, c.2)
}

/// Render `row().child(RED).child(BLUE)` under base `direction` and return the
/// left edge (physical px) of the FIRST logical child's (RED) painted run on
/// the center scan line.
///
/// The body is identical for both directions — ONLY
/// `set_layout_direction(MAIN, direction)` differs, so any cross-direction
/// difference in the RED run's position is caused by the base direction.
fn red_run_on_center_line(direction: LayoutDirection) -> (usize, usize, u32) {
    let body = || {
        WidgetApp::root(
            row()
                .child(opaque_box(rgb(RED)))
                .child(opaque_box(rgb(BLUE))),
        )
    };
    let app = WidgetApp::new(body);
    // The witnessed production subject: the window opens with `direction`
    // (api-deref-removal).

    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: WIN_W,
            height: WIN_H,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .window_config(openapp::WindowConfig::default().layout_direction(direction))
            .install(__w606_mount_app)
    };
    // First frame carries registration-time side effects; the second is the
    // steady-state paint.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    let (pw, ph) = harness.physical_size();
    let scan_y = ph / 2;
    let line = classify_line(&mut harness, scan_y);

    let red = first_run(&line, Class::Red).unwrap_or_else(|| {
        panic!(
            "[probe p5i18n rtl-row PRECONDITION] no RED (first child) run on the center scan \
             line y={scan_y} under {direction:?}; the first child's opaque fill must paint. \
             window {pw}x{ph}. line classes (first 96): {:?}",
            &line[..line.len().min(96)]
        )
    });
    let blue = last_run(&line, Class::Blue).unwrap_or_else(|| {
        panic!(
            "[probe p5i18n rtl-row PRECONDITION] no BLUE (second child) run on the center scan \
             line y={scan_y} under {direction:?}; the second child's opaque fill must paint. \
             window {pw}x{ph}. line classes (last 96): {:?}",
            &line[line.len().saturating_sub(96)..]
        )
    });
    // Sanity: the two opaque flex children fill (near) the whole width — the
    // run-finder must see both. (Not the witnessed observable; a setup
    // invariant that the row painted two distinct halves at all.)
    assert!(
        red.1 > red.0 && blue.1 > blue.0,
        "[probe p5i18n rtl-row PRECONDITION] degenerate child runs under {direction:?}: \
         red={red:?} blue={blue:?} (window {pw}x{ph})."
    );
    (red.0, red.1, pw)
}

#[test]
fn rtl_row_reverses_flex_order_first_child_inks_right_half() {
    on_main(|| {
        // ── LTR control + RTL render of the IDENTICAL body. ──────────────
        let (ltr_red_lo, ltr_red_hi, pw) = red_run_on_center_line(LayoutDirection::Ltr);
        let (rtl_red_lo, rtl_red_hi, pw_rtl) = red_run_on_center_line(LayoutDirection::Rtl);
        assert_eq!(
            pw, pw_rtl,
            "[probe p5i18n rtl-row PRECONDITION] both renders use the same window width."
        );

        let mid_x = (pw as f32) / 2.0;
        let ltr_red_cx = (ltr_red_lo as f32 + ltr_red_hi as f32) / 2.0;
        let rtl_red_cx = (rtl_red_lo as f32 + rtl_red_hi as f32) / 2.0;

        // ── PRONG 1: LTR control — first child (RED) inks the LEFT half. ──
        //
        // Standard left-to-right main-axis order: the first `.child(...)` is
        // the leftmost. Its run-centroid sits left of mid-x. This is the
        // contrast baseline and is the EXISTING (already-correct) behavior.
        assert!(
            ltr_red_cx < mid_x,
            "[probe p5i18n rtl-row — LTR control broken] under Ltr the FIRST logical child \
             (RED) must ink the LEFT half: its run-centroid ({ltr_red_cx:.1}px) must be left of \
             mid-x ({mid_x:.1}px). RED run [{ltr_red_lo}, {ltr_red_hi}), window width {pw}. If \
             this fails the wiring resolved direction as a CONSTANT (always-reverse) rather than \
             honoring the per-window setting — breaking the LTR path."
        );

        // ── PRONG 2: RTL — first child (RED) inks the RIGHT half. ────────
        //
        // (Row, Rtl) → taffy `RowReverse` (taffy_integration.rs:72): the
        // logical start→end main axis maps right→left, so the FIRST logical
        // child (RED) must occupy the RIGHT half. This is the load-bearing
        // base-direction flex-order witness.
        assert!(
            rtl_red_cx > mid_x,
            "[probe p5i18n rtl-row — RTL order NOT reversed] under Rtl the FIRST logical child \
             (RED) must ink the RIGHT half: its run-centroid ({rtl_red_cx:.1}px) must be right of \
             mid-x ({mid_x:.1}px), got {rtl_red_cx:.1}px. RED run [{rtl_red_lo}, {rtl_red_hi}), \
             window width {pw}. RED still on the LEFT under Rtl witnesses that base direction is \
             NOT applied to the row main axis: `WidgetApp::set_layout_direction` stores nothing \
             the runtime reads (no direction threaded into LayoutCtx at \
             runtime.rs:7779/:7904/:5962), and/or `to_taffy_flex_direction` \
             (taffy_integration.rs:72) maps (Row, Rtl) to plain `FlexDirection::Row` instead of \
             `RowReverse`, so taffy lays the children left-to-right regardless of direction."
        );

        // ── PRONG 3: base direction ACTUALLY moved the first child's ink. ─
        //
        // Same first-child fill, two directions: under Rtl the RED run is
        // displaced to the RIGHT relative to the LTR control by ≥ ~⅓ of the
        // window width. With direction ignored, both renders place RED on the
        // left and Δ ≈ 0 → fails. The threshold is well below the true ≈½-
        // width displacement so AA / rounding can never flip it.
        let dir_margin = (pw as f32) * 0.33;
        assert!(
            rtl_red_cx > ltr_red_cx + dir_margin,
            "[probe p5i18n rtl-row — direction did NOT move the ink] the FIRST child (RED) \
             run-centroid under Rtl ({rtl_red_cx:.1}px) must be strictly RIGHT of its centroid \
             under Ltr ({ltr_red_cx:.1}px) by ≥ {dir_margin:.1}px (33% of width {pw}), got \
             Δ={:.1}px. With identical bodies and only the base direction differing, coinciding \
             RED centroids witness that the per-window direction never reaches the row's flex \
             order — see runtime.rs:7779/:7904/:5962 (direction not threaded into LayoutCtx) and \
             taffy_integration.rs:72 ((Row, Rtl) not mapped to RowReverse). LTR RED \
             [{ltr_red_lo}, {ltr_red_hi}), RTL RED [{rtl_red_lo}, {rtl_red_hi}).",
            rtl_red_cx - ltr_red_cx,
        );
    });
}
