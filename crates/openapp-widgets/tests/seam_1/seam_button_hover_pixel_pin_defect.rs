//! P3.7.2 — Button hover-state pixel-pin defect diagnostic
//! (AP#15 case #4 pure-shape; lands RED on `main`).
//!
//! # User-reported defect
//!
//! "When hovered over, the buttons turn completely white, same as
//! when clicked." (Phase 3.7 INDEX line 14-15; user-driven walkthrough.)
//!
//! # AP#15 case #4 framing
//!
//! Per `docs/build/phase3.7/INDEX.md` D1 + the compaction doc's AP#15
//! fix-discipline-only framing-correction, this diagnostic lands on
//! disk RED BEFORE Wave F1's production fix dispatches. No prior
//! false-fix required; the test is a free-standing load-bearing
//! mechanism witness for the surfaced defect.
//!
//! # Test shape
//!
//! For each of three viewports (600×450 compact, 1000×700 standard,
//! 1400×900 widescreen):
//!
//! 1. Construct a `Button::new("OK")` with default Primary-variant
//!    cascade under `Theme::light()`.
//! 2. Render to an offscreen Skia raster surface (`build_test_painter`
//!    + `surfaces::raster(ImageInfo::new_n32_premul(...))`).
//! 3. For each pseudo-bit triple {base=0, hover, active}: set the bit
//!    on the arena sidecar via
//!    `WidgetArena::__test_set_pseudo_state_bit(id, bit, true)`.
//! 4. Paint the button at viewport-centered bounds (120 × 36) and
//!    sample an interior pixel safely left of the centered "OK" label.
//! 5. Assert:
//!    - **Sanity:** the BASE (no pseudo bits) painted pixel matches
//!      [`palette::PRIMARY_FILL_LIGHT`] within tolerance —
//!      witnesses the test harness itself produces the design-intent
//!      Primary fill. If sanity fails the maker investigates the
//!      harness, NOT the production defect.
//!    - **Arm (a):** the hover-state sampled RGBA does NOT match
//!      pure white `(0xFF, 0xFF, 0xFF, 0xFF)` — the user's verbatim
//!      "buttons turn completely white" fingerprint.
//!    - **Arm (b):** the hover-state sampled RGBA does NOT match the
//!      sentinel clear value — i.e., the rounded-rect background
//!      fill actually ran. Empirically on `main` HEAD this is the
//!      load-bearing arm: the production cascade-as-overlay-merger
//!      at `crates/openapp-style/src/cascade.rs:53` reset
//!      `ComputedStyle.background` to `Paint::TRANSPARENT` when the
//!      `pseudo::HOVER` overlay omitted `background` (the Primary /
//!      Secondary / Destructive `hover` overlays at `theme.rs:253-256`
//!      etc. set only `opacity: Some(0.85)`), so
//!      `paint_with_opacity(TRANSPARENT, 0.85)` produced alpha-0
//!      and `fill_rrect(..., TRANSPARENT)` was a no-op, leaving the
//!      underlying surface visible (the user's running app's
//!      underlying surface IS white, producing the user-reported
//!      symptom). Per spec §5 Pitfall 9 the arm shape is widened
//!      from "literal-white" to "non-sentinel" so this mechanism is
//!      pinned regardless of which underlying surface the user
//!      observes against. Wave F1 (P3.7.21) replaces the
//!      `cascade`-as-overlay-merger with a dedicated `merge_overlay`
//!      helper at `cascade.rs:226-264` that uses
//!      override-or-preserve semantics for ALL fields including
//!      `background` — so an overlay that omits `background`
//!      preserves the base value instead of resetting it.
//!    - **Arm (c):** the hover-state sampled RGBA differs from the
//!      active-state sampled RGBA at the same viewport / sample point
//!      — the user's verbatim observation: "same as when clicked."
//!
//! # Expected pixel under design intent
//!
//! Per `ButtonTheme::primary_light()` (post-P3.7.1 promotion):
//! - **Base background:** [`palette::PRIMARY_FILL_LIGHT`] =
//!   `Color::rgb(0x00, 0x69, 0xDB)`.
//! - **Hover overlay:** `opacity: Some(0.85)` — collapses into the
//!   alpha channel of the background via `paint_with_opacity` per
//!   `button.rs:930-943`, producing
//!   `Color::rgba(0x00, 0x69, 0xDB, ~0xD8)` at the source pixel.
//! - **Active overlay:** `opacity: Some(0.7)` — produces
//!   `Color::rgba(0x00, 0x69, 0xDB, ~0xB3)` at the source pixel.
//!
//! Both overlays alpha-blend over the sentinel teal-cyan
//! `(0x10, 0xFE, 0xDC, 0xFF)` clear via Skia's premul source-over.
//! Neither produces pure white. The user-reported defect is therefore
//! NOT the design-intent path — Wave F1 owns the production fix.
//!
//! # Maker-honesty: empirical RED disposition on landing
//!
//! Per spec §5 Pitfall 9 + Risk 2, the maker probed the actual
//! pre-fix pixel disposition on `main` HEAD `c2fb4a1` before
//! committing this test. Findings:
//!
//! - **Base (no pseudo bits):** produces
//!   `(0x00, 0x69, 0xDB, 0xFF)` = `palette::PRIMARY_FILL_LIGHT`
//!   opaque. Design-intent — sanity assertion GREEN.
//! - **Hover (`pseudo::HOVER`):** produces the sentinel-clear
//!   value `(0x10, 0xFE, 0xDC, 0xFF)`. The Button does NOT paint
//!   its background-rounded-rect under HOVER because the
//!   cascade-as-overlay-merger reset `computed.background` to
//!   `Paint::TRANSPARENT` (the hover overlay supplied only
//!   `opacity: Some(0.85)`; the RESET-mode `background` field
//!   on the cascade at `cascade.rs:53` defaulted to TRANSPARENT).
//!   Arm (a) "not white" passes (sentinel is teal, not white) — this
//!   is expected, since the user-reported "completely white" is a
//!   downstream symptom of "paints nothing" against a white
//!   underlying surface. Arm (b) "not sentinel" trips RED —
//!   load-bearing. Arm (c) "hover ≠ active" trips RED —
//!   load-bearing.
//! - **Active (`pseudo::ACTIVE`):** ALSO produces the sentinel.
//!   Both pseudo-states share the same cascade-reset-on-overlay
//!   defect. See `theme.rs:253-256` (Primary light hover) /
//!   `theme.rs:257-260` (Primary light active) — both Styles set
//!   ONLY `opacity` and leave `background` as `None`.
//!
//! Two of three arms trip RED across all three viewports per the
//! AP#15 case #4 contract. Wave F1's production fix restores
//! `fill_rrect` under both pseudo-states with the design-intent
//! cascaded opacity; the diagnostic flips GREEN atomically.
//!
//! # Atomic GREEN flip post-Wave-F1
//!
//! When Wave F1's production fix lands, both arms flip GREEN at every
//! viewport. Per closure-sharing protocol §5 the F1 commit ALSO
//! re-annotates the `SEAM-TEST-TAXONOMY` headers below from
//! `kind=diagnostic` → `kind=mechanism-witness` atomically with the
//! fix landing (the AP#19 closure-sharing rotation). A subsequent
//! `git revert <F1>` flips the tests RED again, satisfying the
//! AP#18 load-bearing audit Wave F2 cold verifier consumes.
//!
//! # Sample-point geometry
//!
//! Button bounds: 120 × 36 centered in each viewport. Label "OK"
//! renders centered horizontally; sampling near the LEFT edge
//! (8 px in from the left edge, 18 px down = vertical centerline)
//! clears both the rounded-corner alpha-blend band (radius = 6) AND
//! the centered label glyph rectangle. The sampled pixel is in the
//! flat-fill background region — the load-bearing surface for the
//! defect-fingerprint check.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{palette, Theme};
use openapp_widget::{pseudo, Renderable, WidgetArena};
use openapp_widgets::button;
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Mirrors `seam_d3_l5_per_widget_per_theme_pixel_color.rs` verbatim.
// Required for any test body that touches the `openapp-signals`
// runtime (`button()` constructs a `Signal<String>` for the label;
// the `__test_support_reset()` + `SignalScope::run` shape pins
// affinity to one process-global worker thread).

use openapp_widgets_testkit::on_main;

// ─── Sentinel + sample geometry ────────────────────────────────────────

/// Cleared-background sentinel (uniform teal-cyan not equal to any
/// widget color OR pure white). If the widget short-circuits and
/// paints nothing, the sample stays at this value (which the
/// "not white" arm (a) would still pass — but arm (b) "hover ≠
/// active" catches the no-paint case because both would equal
/// sentinel). Mirrors `seam_d3_l5_per_widget_per_theme_pixel_color.rs`.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Fixed button geometry across all three viewports (per spec §5
/// Pitfall 6: "MUST NOT vary the Button size between viewports"; the
/// viewport scan asserts the defect is theme/pseudo-state-side, NOT
/// geometry-side).
const BUTTON_W: f32 = 120.0;
const BUTTON_H: f32 = 36.0;

/// Pure-white defect fingerprint per the user's verbatim observation.
const WHITE: (u8, u8, u8, u8) = (0xFF, 0xFF, 0xFF, 0xFF);

/// Per-channel L1 distance with caller-supplied tolerance band.
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

// ─── Render harness ────────────────────────────────────────────────────

/// Render a `Button::new("OK")` into a fresh offscreen Skia raster
/// surface of `(viewport_w, viewport_h)` dimensions, with `pseudo_bits`
/// set on the button's arena sidecar entry. Sample the painted pixel
/// at `(sample_x, sample_y)`. Returns the canonical RGBA8 byte tuple.
fn render_button_with_pseudo(
    viewport_w: i32,
    viewport_h: i32,
    pseudo_bits: openapp_widget::PseudoBits,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((viewport_w, viewport_h), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Clear to sentinel so the painted-pixel band is distinguishable
    // from "widget short-circuited and painted nothing."
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::default(),
            size: Size {
                width: viewport_w as f32,
                height: viewport_h as f32,
            },
        },
        &Paint::Solid(SENTINEL_CLEAR),
    );

    // Theme::light() — the user-observed defect's theme (per spec
    // §5 Pitfall 5; dark-theme + variants are Wave D.D1's scope).
    let theme = Theme::light();
    let computed = (theme).clone();

    // Drive the pseudo-state bit via the __test-support accessor.
    // `__test_set_pseudo_state_bit` is `#[doc(hidden)] pub` per
    // `arena.rs:651` precisely so cross-crate tests can seed the
    // sidecar without exposing the production mutation API; the
    // pre-existing `tests/button_pseudo_state_cascade.rs` uses the
    // runtime-event path, but for a paint-body-only diagnostic the
    // direct sidecar write is the load-bearing minimum.
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let arena = WidgetArena::for_detached_paint(widget_id, pseudo_bits);

    // Button bounds: 120 × 36 centered in viewport.
    let bx = (viewport_w as f32 - BUTTON_W) / 2.0;
    let by = (viewport_h as f32 - BUTTON_H) / 2.0;
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(bx, by),
        size: Size {
            width: BUTTON_W,
            height: BUTTON_H,
        },
    };

    let widget = button("OK");
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &computed,
            1.0,
            widget_id,
            &arena,
        );
        widget.paint(&mut ctx, bounds);
    }

    let mut painted = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let canonical = ImageInfo::new(
        (viewport_w, viewport_h),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (viewport_w as usize) * 4;
    let mut bytes = vec![0u8; row_bytes * (viewport_h as usize)];
    let ok = painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");

    let idx = (sample_y as usize) * row_bytes + (sample_x as usize) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

// ─── Per-viewport diagnostic ────────────────────────────────────────────

/// Drive both `pseudo::HOVER` and `pseudo::ACTIVE` paints at the same
/// sample point and pin the two-arm assertion shape per the test
/// rustdoc.
fn diagnostic_for_viewport(viewport_w: i32, viewport_h: i32) {
    // Sample 8 px in from the LEFT edge of the centered button
    // (clear of the rounded-corner alpha-blend band; corner_radius =
    // 6 per `ButtonTheme::primary_light().base.corner_radius`), at
    // the vertical centerline (clear of the centered "OK" label
    // glyph rectangle).
    let bx = ((viewport_w as f32 - BUTTON_W) / 2.0) as i32;
    let by = ((viewport_h as f32 - BUTTON_H) / 2.0) as i32;
    let sx = bx + 8;
    let sy = by + (BUTTON_H as i32) / 2;

    // Render base, hover, and active passes inside the same
    // singleton-main-thread + SignalScope hop. `button("OK")`
    // constructs a `Signal<String>` for the label; reading it in
    // `Button::paint` (`self.label.get()`) requires the signal's
    // owning scope to be alive on the same thread (P1.1 affinity).
    // Mirrors `build_button_test` in `seam_d3_l5_per_widget_per_theme_pixel_color.rs`.
    let (base, hover, active) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let b = render_button_with_pseudo(viewport_w, viewport_h, 0, sx, sy);
            let h = render_button_with_pseudo(viewport_w, viewport_h, pseudo::HOVER, sx, sy);
            let a = render_button_with_pseudo(viewport_w, viewport_h, pseudo::ACTIVE, sx, sy);
            (b, h, a)
        })
    });

    let sentinel = (
        SENTINEL_CLEAR.r(),
        SENTINEL_CLEAR.g(),
        SENTINEL_CLEAR.b(),
        SENTINEL_CLEAR.a(),
    );

    // Sanity: base (no pseudo bits) MUST paint the design-intent
    // background — `palette::PRIMARY_FILL_LIGHT` (#0069DB
    // opaque). If this fails the test harness itself is broken (not
    // the production defect); the maker investigates before assuming
    // the hover arms below mean anything.
    let expected_base = (
        palette::PRIMARY_FILL_LIGHT.r(),
        palette::PRIMARY_FILL_LIGHT.g(),
        palette::PRIMARY_FILL_LIGHT.b(),
        0xFF,
    );
    assert!(
        close_enough(base, expected_base, 4),
        "Button BASE at viewport {viewport_w}x{viewport_h} sample ({sx},{sy}) painted \
         {base:?} — expected `palette::PRIMARY_FILL_LIGHT` opaque \
         {expected_base:?}. Test harness broken (NOT the production hover defect); \
         maker investigates before reading arms (a)/(b)/(c).",
    );

    // Arm (a): hover MUST NOT be near-white. White is the user's
    // verbatim defect fingerprint ("buttons turn completely white").
    // Tolerance Δ ≤ 4 covers Skia's premul-roundtrip rounding.
    assert!(
        !close_enough(hover, WHITE, 4),
        "Arm (a) — Button hover at viewport {viewport_w}x{viewport_h} sample \
         ({sx},{sy}) painted near-white {hover:?} — direct user defect fingerprint \
         per Phase 3.7 INDEX line 14-15 ('buttons turn completely white'). \
         Design-intent hover is `palette::PRIMARY_FILL_LIGHT` \
         ({base_r:#x},{base_g:#x},{base_b:#x}) at 85% opacity. AP#15 case #4 \
         RED-on-landing: Wave F1 owns the fix.",
        base_r = palette::PRIMARY_FILL_LIGHT.r(),
        base_g = palette::PRIMARY_FILL_LIGHT.g(),
        base_b = palette::PRIMARY_FILL_LIGHT.b(),
    );

    // Arm (b): hover MUST NOT be the sentinel-clear value. The
    // empirical defect fingerprint on `main` is that
    // `Button::paint`'s background-fill short-circuits entirely
    // when `pseudo::HOVER` is set — the rasterizer leaves the
    // sentinel-cleared underlying surface visible. In the user's
    // running app the underlying surface IS white (the platform
    // clear color cascaded into `examples/todo`), which explains
    // the user's verbatim "completely white" observation. Per
    // spec §5 Pitfall 9: "the user-reported 'completely white' may
    // be one specific symptom of a broader hover-paint defect, and
    // the test arm shape may need re-targeting OR widening." Arm
    // (b) is the widened load-bearing arm — pinning "hover paint
    // must produce a non-sentinel pixel" catches BOTH the literal-
    // white symptom (when the underlying surface is white) AND
    // the no-paint mechanism witnessed here against the teal
    // sentinel.
    assert!(
        !close_enough(hover, sentinel, 4),
        "Arm (b) — Button hover at viewport {viewport_w}x{viewport_h} sample \
         ({sx},{sy}) painted {hover:?} — IDENTICAL to the sentinel-clear \
         backdrop {sentinel:?}. Mechanism: the cascade at \
         `crates/openapp-style/src/cascade.rs:53` uses RESET semantics for \
         `background` (a `None` overlay field resets the cascaded value to \
         `Paint::TRANSPARENT`). The Primary-variant `hover` overlay at \
         `theme.rs:253-256` sets only `opacity: Some(0.85)` and leaves \
         `background` as `None`, so `apply_pseudo_states` -> \
         `cascade(out, hover)` reset `computed.background` to TRANSPARENT, \
         `paint_with_opacity(TRANSPARENT, 0.85)` propagated alpha-0, and \
         `fill_rrect(..., TRANSPARENT)` was a no-op. In the user's running \
         app the underlying surface IS white (platform clear color), \
         producing the user-reported 'completely white' observation per \
         Phase 3.7 INDEX line 14-15. AP#15 case #4 RED-on-landing; Wave F1 \
         (P3.7.21) owns the production fix — replace the \
         cascade-as-overlay-merger with `merge_overlay` (override-or-\
         preserve semantics for ALL fields).",
    );

    // Arm (c): hover MUST differ from active. The user's verbatim
    // observation: "same as when clicked." Tolerance Δ ≤ 4 ditto.
    assert!(
        !close_enough(hover, active, 4),
        "Arm (c) — Button hover at viewport {viewport_w}x{viewport_h} sample \
         ({sx},{sy}) painted INDISTINGUISHABLE from active state \
         (hover={hover:?} vs active={active:?}) — direct user defect \
         fingerprint per Phase 3.7 INDEX line 14-15 ('same as when clicked'). \
         Design intent: hover overlay is 85% opacity, active overlay is 70% \
         opacity — distinct alpha-blended pixels. AP#15 case #4 \
         RED-on-landing; Wave F1 owns the fix.",
    );
}

// ─── Per-viewport `#[test]` functions ──────────────────────────────────
//
// Three viewports demonstrate the defect is theme / pseudo-state-side,
// NOT a sub-pixel geometry quirk at one specific surface size.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=diagnostic; mechanism=button-hover-paints-non-sentinel-non-white-distinct-from-active
#[test]
fn button_hover_pixel_pin_compact_viewport() {
    diagnostic_for_viewport(600, 450);
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=diagnostic; mechanism=button-hover-paints-non-sentinel-non-white-distinct-from-active
#[test]
fn button_hover_pixel_pin_standard_viewport() {
    diagnostic_for_viewport(1000, 700);
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=diagnostic; mechanism=button-hover-paints-non-sentinel-non-white-distinct-from-active
#[test]
fn button_hover_pixel_pin_widescreen_viewport() {
    diagnostic_for_viewport(1400, 900);
}

// ─── Compile-time witness: A1 palette constant exists ──────────────────
//
// Pins the test's reference to the `palette::*` constant landed by A1
// per AC 7 (the design-intent expected-pixel computation MUST consume
// the palette constant, not a raw `Color::rgb` literal). If A1's
// constant is renamed / removed, this compile-time pin fires before
// the runtime assertion path even runs.
#[allow(dead_code)]
const _A1_PALETTE_CONSTANT_REFERENCED: Color = palette::PRIMARY_FILL_LIGHT;

// ─── Signal import guard ───────────────────────────────────────────────
//
// `Signal` + `SignalScope` are referenced via the `reset_signal_cache`
// helper above. Listed here so a future refactor that removes the
// helper surfaces an unused-import warning rather than silently
// drifting the test's runtime affinity.
#[allow(dead_code)]
fn _signal_imports_referenced() {
    let _scope = SignalScope::new();
    let _sig: Signal<u8> = Signal::new(0);
}
