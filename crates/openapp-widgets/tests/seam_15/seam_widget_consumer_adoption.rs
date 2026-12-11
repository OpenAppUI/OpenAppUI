//! P3.7b — three boundary tests for the widget-consumer-adoption seam.
//!
//! **Card:** `docs/build/phase3/p3-7b-widget-consumer-adoption.md`.
//!
//! Pre-P3.7b the three Wave A producer APIs
//! (`cascade_with_accessibility`, `WidgetArena::pseudo_state_bits`,
//! `WidgetArena::poll_disabled`) shipped with ZERO production widget
//! callers — the AP#11 shipped-but-unwired silent-failure surface. This
//! file pins each consumer→producer composition through Button's paint
//! body:
//!
//! - **T1 `seam_button_paints_text_scale_1_5x_visible`** — write
//!   `text_scale = 1.5` to the accessibility prefs signal; render a
//!   Button into a [`MockPainter`]; assert the captured `DrawParagraph`
//!   reports an intrinsic width that is 1.5x the unscaled baseline.
//!   **Mutation pin:** revert Button's M1 (`cascade_with_accessibility`
//!   → `cascade`); the test FAILS because the post-cascade `font_size`
//!   no longer reflects the text_scale multiplier.
//!
//! - **T2 `seam_button_paints_hover_overlay_via_arena_sidecar`** —
//!   drive `Runtime::dispatch_event(MouseMove { inside-button-bounds })`
//!   so P3.3's T1 transition arm flips the arena's HOVER bit; trigger a
//!   paint pass through the runtime into a **real Skia raster surface**;
//!   assert the COMPOSITED background pixel reflects the hover overlay
//!   (visibly different from the no-events baseline pixel).
//!   **Mutation pin:** revert Button's M2 (`pseudo_state_bits` read →
//!   hardcoded `hovered = false`); the test FAILS because the hover
//!   overlay no longer applies.
//!
//! - **T3 `seam_button_paints_disabled_overlay_via_poll_disabled`** —
//!   construct a Button with `.disabled(true)`; trigger a paint pass into
//!   a **real Skia raster surface**; assert (a) the arena's DISABLED bit
//!   is set post-paint and (b) the COMPOSITED background pixel reflects
//!   the disabled-style overlay (visibly dimmed vs. the enabled baseline).
//!   **Mutation pin:** revert Button's M3 (remove the `poll_disabled`
//!   call); the test FAILS because the DISABLED bit stays 0 and the
//!   overlay does not apply.
//!
//! # Phase 5.8 p58-06 — observable moved from background-fill alpha to the
//! group-composite layer
//!
//! Pre-p58-06 the hover/disabled overlay's `opacity` folded into the
//! BACKGROUND fill's alpha via the per-element `paint_with_opacity` path,
//! so T2/T3 read `first_background_alpha(...)` off the recorded
//! [`MockPainter`] op-stream and asserted it dropped below the baseline.
//! p58-06 RETIRED that fold: the dim is now applied to the WHOLE widget as
//! ONE group composite via `with_disabled_dim_layer` →
//! `push_layer(opacity)` / `pop_layer()` (`pseudo_state_paint.rs`). The
//! recorded background fill is therefore now full-alpha (`0xFF`) in BOTH
//! the baseline and the hover/disabled frames — the dim lives in the Skia
//! `save_layer_alpha_f` composite, NOT in the fill paint. Asserting on the
//! recorded fill alpha would now be a FALSE-GREEN (it can never observe the
//! layer composite). T2/T3 therefore assert the REAL observable: the FINAL
//! COMPOSITED PIXEL sampled from a Skia raster surface, which is where the
//! group-opacity dim actually lands (mirrors the card-protected
//! `p4_12_toggle_button_disabled.rs` raster-pixel pattern). T1 still reads
//! the recorded paragraph intrinsic size (its observable is unchanged).
//!
//! Each test runs through a singleton main-thread worker per P1.1's
//! thread-affinity discipline (the signal runtime is `!Send`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_style::{AccessibilityPreferences, Style};
use openapp_widget::{pseudo, Runtime};
use openapp_widgets::{button, Button};

// CARD B1 — the `ButtonTheme` ctor is gone; the default Primary button pack
// (`openapp_style::defaults::button_slots`) carries the per-pseudo-state Styles.
// This reconstructs the light-mode pack's `hover` / `disabled` slots the test's
// preconditions read.
struct ButtonPack {
    hover: Style,
    disabled: Style,
}
fn button_theme_light() -> ButtonPack {
    let s = openapp_style::defaults::button_slots(
        &openapp_style::Theme::light(),
        openapp_style::ButtonVariantKind::Primary,
    );
    ButtonPack {
        hover: s.hover.expect("hover"),
        disabled: s.disabled.expect("disabled"),
    }
}
use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Per-test fixture helpers ──────────────────────────────────────────

/// Build a fresh runtime with `btn` as root and lay out to a 200x60
/// viewport (canonical button-test surface dimensions).
fn make_runtime_with(btn: Button, seed: u64) -> (Runtime, openapp_geo::WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = runtime.arena_mut().insert(Box::new(btn));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 60.0,
    });
    (runtime, id)
}

/// Drive `runtime.paint(&mut mock)` and return the captured calls.
fn paint_to_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut mock = MockPainter::default();
    runtime.paint(&mut mock as &mut dyn Painter);
    mock.calls
}

/// Find the first `DrawParagraph` call's intrinsic size (the Button
/// label paragraph). Returns `None` if no paragraph was drawn.
fn first_paragraph_intrinsic(calls: &[PaintCall]) -> Option<openapp_geo::Size> {
    calls.iter().find_map(|c| c.paragraph_intrinsic_size())
}

// ── Composited-pixel sampling through the runtime (Phase 5.8 p58-06) ──

/// Canonical seam-test button surface dimensions (matches
/// [`make_runtime_with`]'s 200x60 layout viewport).
const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 60;

/// A background-fill sample point well inside the Primary-variant blue
/// rrect, away from the left-padded label glyphs and the 6px corner
/// rounding. The Button fills the full 200x60 bounds with solid
/// system-blue (`theme.rs` `primary_light().base.background`); x=180
/// (20px from the right edge) at the vertical center y=30 lands cleanly
/// in the accent fill.
const BG_SAMPLE: (i32, i32) = (180, 30);

type Rgba = (u8, u8, u8, u8);

/// Paint `runtime` into a freshly-cleared Skia raster surface and read
/// back the RGBA of the pixel at `sample`.
///
/// This is the REAL composited observable under the Phase 5.8 p58-06
/// group-opacity reroute: the hover/disabled `opacity` dim is applied by
/// the Button paint body as a `push_layer(opacity)` / `pop_layer()`
/// bracket (`pseudo_state_paint::with_disabled_dim_layer`), which the Skia
/// painter composites via `save_layer_alpha_f` into the sampled pixel.
/// (A [`MockPainter`] only RECORDS the bracket — it cannot composite — so
/// the recorded background fill alpha is full `0xFF` in every frame; the
/// dim is observable only in the rasterized pixel.)
///
/// The surface is cleared to opaque white first so the half-opaque dimmed
/// blue blends to a deterministic premultiplied pixel.
fn sample_runtime_pixel(runtime: &mut Runtime, sample: (i32, i32)) -> Rgba {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);
    // Opaque-white clear so the dimmed (half-opaque) blue composites to a
    // stable, distinct pixel vs. the opaque-blue baseline.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)),
    );

    runtime.paint(&mut painter as &mut dyn Painter);

    let mut painted = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let canonical = ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        ColorType::RGBA8888,
        AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    let idx = ((sample.1 as usize) * (SURFACE_W as usize) + (sample.0 as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// `true` if any channel of `a` and `b` differs by more than `tol`.
fn distinct(a: Rgba, b: Rgba, tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > tol || d(a.1, b.1) > tol || d(a.2, b.2) > tol || d(a.3, b.3) > tol
}

// ── T1: text_scale 1.5x reaches Button paint via cascade_with_accessibility ──

/// **T1 — `seam_button_paints_text_scale_1_5x_visible`.**
///
/// Producer: write `text_scale = 1.5` to
/// `AccessibilityPreferences::signal()`.
///
/// Consumer: Button paint body — M1 reads the signal via `.get()` (the
/// P3.6 auto-tracking pipeline registers a `(W, prefs_signal,
/// PaintOnly)` edge) and runs `cascade_with_accessibility` which
/// multiplies `font_size` by `text_scale`. The Button paint body
/// (post-P3.7b fix) consumes `computed.font_size` for the rendered
/// paragraph.
///
/// Assertion: the paragraph's intrinsic width under text_scale=1.5 is
/// approximately 1.5x the baseline (text_scale=1.0).
///
/// **Mutation pin (M1 revert).** Change the paint body's
/// `cascade_with_accessibility(ctx.theme, &self.base_style, prefs)`
/// back to `cascade(ctx.theme, &self.base_style)`. The cascade output
/// keeps the unscaled `font_size`; the paragraph width is the same in
/// both cases; the 1.5x ratio assertion fails. (Equivalent mutation:
/// revert the Button paint body's `computed.font_size` read back to
/// `ctx.theme.font_size` — same RED behavior.)
#[test]
fn seam_button_paints_text_scale_1_5x_visible() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Reset prefs to baseline (test isolation — the prefs
            // signal is process-thread-local).
            // Clear the stale signal-cell cache. The
            // `AccessibilityPreferences::signal()` handle is
            // cached process-thread-locally; the singleton worker
            // thread accumulates state across tests, and a prior
            // test's SignalScope drop frees the slot the cached
            // handle points at. `__test_support_reset` clears the
            // cache so the first `signal()` call in this scope
            // allocates a fresh slot. (__test-support feature gated on
            // openapp-style; see Cargo.toml dev-dep.)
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

            // ── Baseline: text_scale = 1.0 ────────────────────────────
            // `AccessibilityPreferences` is `#[non_exhaustive]` so
            // struct-literal construction outside the crate is denied;
            // use `Default` as the baseline and mutate the one field we
            // care about.
            // The Default text_scale is 1.0 by contract; assert as a
            // sanity guard against a default-changing regression.
            let baseline_prefs = AccessibilityPreferences::default();
            assert!(
                (baseline_prefs.text_scale - 1.0).abs() < f32::EPSILON,
                "T1 invariant: AccessibilityPreferences::default().text_scale must be 1.0"
            );
            AccessibilityPreferences::set_system_for_test(baseline_prefs);
            let btn1 = button("ABCDEFGH"); // 8 chars — non-degenerate width
            let (mut runtime1, _id1) = make_runtime_with(btn1, 3001);
            let calls1 = paint_to_mock(&mut runtime1);
            let baseline = first_paragraph_intrinsic(&calls1)
                .expect("T1 baseline: button paint must produce a DrawParagraph call");
            assert!(
                baseline.width > 0.0,
                "T1 baseline: paragraph intrinsic width must be > 0 \
                 (got {:?}); the from_simple_string path requires the \
                 `skia` feature to be enabled and a non-empty label",
                baseline
            );

            // ── text_scale = 1.5 ───────────────────────────────────────
            let mut p2 = AccessibilityPreferences::default();
            p2.text_scale = 1.5;
            AccessibilityPreferences::set_system_for_test(p2);
            // Fresh Button + Runtime so the per-Button paragraph cache
            // is empty (the cache is keyed by font_size; changing
            // text_scale changes the resolved font_size which forces a
            // rebuild on the same Button — but a fresh Button is
            // cleaner for the test contract).
            let btn2 = button("ABCDEFGH");
            let (mut runtime2, _id2) = make_runtime_with(btn2, 3002);
            let calls2 = paint_to_mock(&mut runtime2);
            let scaled = first_paragraph_intrinsic(&calls2)
                .expect("T1 scaled: button paint must produce a DrawParagraph call");

            // Assert the scaled width is approximately 1.5x the
            // baseline. Skia's shaped-glyph width is not exactly
            // proportional to font_size at the sub-pixel level (kerning
            // tables, hinting), so we allow a generous tolerance.
            let ratio = scaled.width / baseline.width;
            assert!(
                ratio > 1.4 && ratio < 1.6,
                "T1 mutation-resistance: scaled paragraph width must be \
                 ~1.5x baseline. baseline={:?} scaled={:?} ratio={:.3}. \
                 M1 mutation (cascade_with_accessibility → cascade) would \
                 produce ratio ~1.0; the text_scale multiplier is not \
                 reaching Button's paint body.",
                baseline,
                scaled,
                ratio
            );

            // Reset to baseline so other tests in the same worker do
            // not inherit text_scale=1.5.
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
        });
    });
}

// ── T2: HOVER bit set by runtime → Button paints hover overlay ────────

/// **T2 — `seam_button_paints_hover_overlay_via_arena_sidecar`.**
///
/// Producer: `Runtime::dispatch_event(MouseMove { pos inside-bounds })`
/// — the runtime's P3.3 T1 transition arm flips the arena's HOVER bit
/// on the leaf widget under the cursor.
///
/// Consumer: Button paint body — M2 reads
/// `ctx.arena.pseudo_state_bits(ctx.widget_id) & pseudo::HOVER`. The
/// `apply_pseudo_states` cascade applies `hover_style` when the bit is
/// set.
///
/// Assertion: the COMPOSITED background pixel differs between the
/// "no-events" baseline (default state) and the "MouseMove" hover state.
/// Cross-reference: arena's HOVER bit is set post-MouseMove (sanity check
/// on the producer side).
///
/// **Card `w3-13`.** The hover is a translucent `wash` LAYER painted over
/// the fill by the shared surface sequence (it was an `opacity = 0.85`
/// `push_layer` group dim since p58-06, and a background-alpha fold before
/// that). This test samples the FINAL COMPOSITED PIXEL from a Skia raster
/// surface and asserts the hover pixel differs from the baseline pixel.
///
/// **Mutation pin (M2 revert).** Change Button's paint body
/// `(bits & pseudo::HOVER) != 0` back to a hardcoded `false`. The
/// cascade no longer applies the hover overlay; `computed.opacity` stays
/// `1.0`; no `push_layer` bracket fires; the composited pixel matches the
/// baseline; the assertion fails. (Pre-P3.7b the equivalent mutation
/// would be reverting to `self.is_hovered.get()`; since the field has
/// been removed, the source-code mutation is to hardcode `false` directly
/// in the bit-read line.)
#[test]
fn seam_button_paints_hover_overlay_via_arena_sidecar() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Clear the stale signal-cell cache. The
            // `AccessibilityPreferences::signal()` handle is
            // cached process-thread-locally; the singleton worker
            // thread accumulates state across tests, and a prior
            // test's SignalScope drop frees the slot the cached
            // handle points at. `__test_support_reset` clears the
            // cache so the first `signal()` call in this scope
            // allocates a fresh slot. (__test-support feature gated on
            // openapp-style; see Cargo.toml dev-dep.)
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
            // Card `w3-13` re-point: button_theme_light().hover carries the
            // state LAYER (`wash`) and nothing else — it used to override
            // `opacity = 0.85`, a `push_layer` group dim that faded the label
            // too. The layer composes over the fill in the shared surface
            // sequence. Sanity-check the precondition.
            let theme = button_theme_light();
            let hover_wash = theme.hover.wash.expect(
                "T2 precondition: button_theme_light().hover.wash must be set \
                 (the stock hover is a wash layer since card w3-13). If None, \
                 this test cannot observe the hover overlay in the rendered pixel.",
            );
            assert!(
                theme.hover.opacity.is_none(),
                "T2 precondition: the hover rung is a layer and must not dim the \
                 control (one field per rung); got opacity {:?}",
                theme.hover.opacity
            );

            // ── Baseline: no events ───────────────────────────────────
            let btn1 = button("Hi");
            let (mut runtime1, _id1) = make_runtime_with(btn1, 3003);
            let baseline_px = sample_runtime_pixel(&mut runtime1, BG_SAMPLE);

            // ── Drive MouseMove → HOVER set → hover overlay paints ───
            let btn2 = button("Hi");
            let (mut runtime2, id2) = make_runtime_with(btn2, 3004);
            // Dispatch MouseMove inside the button bounds (root widget
            // is the Button itself; layout pass gave it the full
            // viewport rect 200x60 → cursor at 100, 30 is inside).
            let _ = runtime2.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(100.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            // Producer sanity check: arena HOVER bit is now set.
            assert_eq!(
                runtime2.arena().pseudo_state_bits(id2) & pseudo::HOVER,
                pseudo::HOVER,
                "T2 producer sanity: MouseMove inside button bounds must \
                 set the arena's HOVER bit (P3.3 T1 transition arm)"
            );
            let hover_px = sample_runtime_pixel(&mut runtime2, BG_SAMPLE);

            assert!(
                distinct(baseline_px, hover_px, 2),
                "T2 mutation-resistance: the hover-state COMPOSITED pixel \
                 must visibly DIFFER from the baseline (the hover layer \
                 {:?} composites over the fill, card w3-13). baseline={:?} \
                 hover={:?} at {:?}. M2 mutation (replace the HOVER bit-read \
                 with hardcoded `false`) leaves the wash unresolved → no \
                 layer is painted → the hover pixel equals the baseline — \
                 the hover overlay cascade never reaches the rendered paint.",
                hover_wash,
                baseline_px,
                hover_px,
                BG_SAMPLE
            );
        });
    });
}

// ── T3: poll_disabled + arena DISABLED bit → disabled overlay ─────────

/// **T3 — `seam_button_paints_disabled_overlay_via_poll_disabled`.**
///
/// Producer: Button constructed with `.disabled(true)`; on paint,
/// Button's M3 calls
/// `ctx.arena.poll_disabled(ctx.widget_id, self.is_disabled.get())`
/// which flips the arena's DISABLED bit.
///
/// Consumer: Button paint body — M2 reads `bits & pseudo::DISABLED`,
/// passes `disabled: true` into `PseudoStates`, and
/// `apply_pseudo_states` collapses the `disabled_style` overlay
/// (opacity 0.4 in `button_theme_light().disabled`) into
/// `computed.opacity`.
///
/// Assertion: (a) post-paint, the arena's DISABLED bit is set on the
/// button (sanity check the producer/M3 side); (b) the COMPOSITED
/// background pixel is visibly dimmed compared to the enabled baseline
/// (the disabled overlay's `opacity = 0.4` composites through the
/// `push_layer(0.4)` group dim, p58-06).
///
/// **Phase 5.8 p58-06.** The disabled `opacity` no longer folds into the
/// background fill alpha (the retired `paint_with_opacity` path) — it is
/// applied to the whole widget as a `push_layer(0.4)` group composite
/// (`with_disabled_dim_layer`). The recorded background fill is
/// full-`0xFF` in both frames; the dim is observable only in the
/// rasterized pixel. So this test samples the FINAL COMPOSITED PIXEL from
/// a Skia raster surface and asserts the disabled pixel differs from the
/// enabled baseline pixel.
///
/// **Mutation pin (M3 revert).** Remove the
/// `ctx.arena.poll_disabled(ctx.widget_id, self.is_disabled.get())`
/// call from Button's paint body. The arena's DISABLED bit stays 0;
/// M2's bit-read returns `disabled = false`; the disabled_style overlay
/// does not apply; `computed.opacity` stays `1.0`; no `push_layer`
/// bracket fires; the composited pixel matches the enabled baseline. The
/// assertion fails.
#[test]
fn seam_button_paints_disabled_overlay_via_poll_disabled() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Clear the stale signal-cell cache. The
            // `AccessibilityPreferences::signal()` handle is
            // cached process-thread-locally; the singleton worker
            // thread accumulates state across tests, and a prior
            // test's SignalScope drop frees the slot the cached
            // handle points at. `__test_support_reset` clears the
            // cache so the first `signal()` call in this scope
            // allocates a fresh slot. (__test-support feature gated on
            // openapp-style; see Cargo.toml dev-dep.)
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
            // Precondition: default button_theme_light().disabled has
            // a sub-1.0 opacity (currently 0.4). Post-p58-06 this opacity
            // composites through the `push_layer(0.4)` group dim; bumping
            // the theme's disabled opacity to 1.0 would erase the visible
            // dim (and is what makes the assertion non-degenerate).
            let theme = button_theme_light();
            let disabled_opacity = theme
                .disabled
                .opacity
                .expect("T3 precondition: button_theme_light().disabled must set opacity");
            assert!(
                disabled_opacity < 1.0,
                "T3 precondition: disabled opacity must be < 1.0 so the \
                 composited-pixel assertion is non-degenerate; got {}",
                disabled_opacity
            );

            // ── Baseline: enabled Button ──────────────────────────────
            let btn1 = button("Hi");
            let (mut runtime1, _id1) = make_runtime_with(btn1, 3005);
            let baseline_px = sample_runtime_pixel(&mut runtime1, BG_SAMPLE);

            // ── Disabled Button ───────────────────────────────────────
            let btn2 = button("Hi").disabled(true);
            let (mut runtime2, id2) = make_runtime_with(btn2, 3006);
            // First paint so M3's `poll_disabled` fires and sets the bit
            // (the sample paints once); then read back the producer state.
            let disabled_px = sample_runtime_pixel(&mut runtime2, BG_SAMPLE);
            // Producer sanity check: arena DISABLED bit set post-paint
            // (M3 poll fired during the paint pass above).
            assert_eq!(
                runtime2.arena().pseudo_state_bits(id2) & pseudo::DISABLED,
                pseudo::DISABLED,
                "T3 producer sanity: post-paint, the arena's DISABLED bit \
                 must be set (M3 polled `self.is_disabled.get() == true` \
                 into the bit). If 0, M3's `poll_disabled` call was \
                 removed from the paint body."
            );

            assert!(
                distinct(baseline_px, disabled_px, 2),
                "T3 mutation-resistance: the disabled-state COMPOSITED pixel \
                 must visibly DIFFER from the enabled baseline (disabled \
                 overlay opacity {:.1} composites through the push_layer \
                 group dim, p58-06). baseline={:?} disabled={:?} at {:?}. \
                 M3 mutation (remove poll_disabled call) leaves the DISABLED \
                 bit 0 → computed.opacity 1.0 → no push_layer bracket → the \
                 disabled pixel equals the baseline.",
                disabled_opacity,
                baseline_px,
                disabled_px,
                BG_SAMPLE
            );
        });
    });
}
