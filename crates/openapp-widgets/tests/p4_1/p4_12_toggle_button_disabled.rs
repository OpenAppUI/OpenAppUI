//! **INTENTIONAL RED — Phase 4.12 ToggleButton disabled-overlay-reaches-paint (C1).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: toggle-button-disabled-builder>.
//!
//! # What this witnesses
//!
//! A `toggle_button("X").disabled(true)` frame's painted background-fill
//! pixel (the rounded-rect accent fill drawn at `button.rs:959-960`) must
//! visibly DIFFER from the enabled frame — the
//! `paint_with_opacity(&computed.background, computed.opacity)` wash at
//! `button.rs:959`, where `computed.opacity` collapses to `0.5` once the
//! `:disabled` overlay (`opacity: Some(0.5)`, theme.rs:522 / cascade.rs:422)
//! is merged in by `apply_pseudo_states(.., PseudoStates { disabled, .. })`
//! at `button.rs:935-954`. This is the C1 ship-gate "disabled dim reaches
//! the painted pixel" contract, the exact sibling of the Checkbox/Switch
//! witnesses in `p4_9_2_controls_disabled.rs:204-242` and the Slider witness
//! in `p4_12_slider_disabled.rs` — mirrored here onto the ToggleButton, for
//! which Phase 4.9 authored NO disabled witness (it ROUTED ToggleButton to
//! Phase 4.12; see `p4_9_2_controls_disabled.rs:22-39`).
//!
//! # Why this is RED today (the gap)
//!
//! GAP: `button.rs:898` polls a HARDCODED `false`
//! (`ctx.arena.poll_disabled(ctx.widget_id, false)`). The `is_disabled`
//! field (button.rs:718) and `.disabled()` builder (button.rs:802) now
//! EXIST on `ToggleButton`, but the paint body's poll DOES NOT READ THEM —
//! it still passes the hardcoded `false`. `poll_disabled(id, false)` =
//! `set_pseudo_state_bit(id, DISABLED, false)`, which CLEARS the DISABLED
//! bit on every paint. So even though the seeded sidecar entry holds a
//! DISABLED bit (and the `.disabled(true)` builder set `is_disabled`), the
//! toggle button's own poll wipes the bit before the
//! `let disabled = (bits & DISABLED) != 0` read at `button.rs:901` —
//! `disabled` is ALWAYS `false`, the `:disabled` overlay is never merged,
//! `computed.opacity` is ALWAYS `1.0`, and the disabled frame is
//! pixel-identical to the enabled frame (both the opaque
//! `SYSTEM_BLUE_PRIMARY_LIGHT` accent fill `(0,122,255,255)`).
//! `distinct(enabled, disabled, ...)` is therefore FALSE today and the
//! `assert!` fires at runtime (a genuine band-aid-immune Skia raster pixel
//! comparison — NOT a compile/setup error).
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! The `is_disabled: MaybeSignal<bool>` field (default
//! `MaybeSignal::value(false)`, button.rs:718/744, mirroring
//! `Button::is_disabled`) and the `pub fn disabled(self, on: impl
//! Into<MaybeSignal<bool>>) -> Self` builder (button.rs:802, mirroring
//! `Button::disabled`) already exist. The remaining wiring: change
//! `button.rs:898` from `poll_disabled(ctx.widget_id, false)` to
//! `poll_disabled(ctx.widget_id, self.is_disabled.get())`. Then a
//! `.disabled(true)` toggle button SETS the DISABLED bit, `disabled` reads
//! `true` at button.rs:901, `apply_pseudo_states(.., PseudoStates {
//! disabled: true, .. })` (button.rs:935-954) merges the `:disabled` overlay
//! whose `opacity: Some(0.5)` collapses into `computed.opacity = 0.5`, and
//! the `paint_with_opacity(&computed.background, 0.5)` wash (button.rs:959 /
//! button.rs:1568-1573) halves the background fill's alpha — the disabled
//! frame's alpha-dimmed accent blends to a distinct premultiplied pixel over
//! the opaque sentinel clear. Trace end-to-end: builder → field →
//! poll_disabled SETS bit → pseudo_state_bits reads bit → `disabled = true`
//! → apply_pseudo_states merges `:disabled` overlay → `computed.opacity =
//! 0.5` → `bg = paint_with_opacity(background, 0.5)` → `fill_rrect(bounds,
//! .., bg)` → sampled pixel differs. This is GREENABLE by exactly that
//! mechanism.
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the wiring lands, revert `poll_disabled(ctx.widget_id,
//! self.is_disabled.get())` (button.rs:898) back to
//! `poll_disabled(ctx.widget_id, false)` (OR delete the `:disabled` overlay's
//! `opacity: Some(0.5)` at theme.rs:522 / cascade.rs:422 so the merged
//! opacity stays `1.0`). Either revert collapses the disabled frame onto the
//! enabled frame → the sampled background pixels are equal →
//! `assert!(distinct(...))` fires RED again.
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 ToggleButton `.disabled()` production wiring lands. Removing or
//! ignoring it silently drops a ship-gate. Registry pointer:
//! `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

use openapp_widgets::toggle_button;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

// ════════════════════════════════════════════════════════════════════════
// === C1 — disabled-overlay-reaches-paint pixel pin (ToggleButton)
// ════════════════════════════════════════════════════════════════════════

const SURFACE_H: i32 = 40;

type Rgba = (u8, u8, u8, u8);

fn distinct(a: Rgba, b: Rgba, tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > tol || d(a.1, b.1) > tol || d(a.2, b.2) > tol || d(a.3, b.3) > tol
}

// The background-fill sample point. ToggleButton's default `Primary` variant
// paints a solid accent-blue rounded-rect filling the whole `bounds`
// (button.rs:921-922; corner_radius = 6.0 — theme.rs:277). The label "X" is
// drawn on top near the left 12px padding (button.rs:935-938), so x = 200
// (only 20px from the right edge, far beyond the 6px corner rounding) at the
// vertical center y = 20 lands solidly inside the clean accent-blue fill,
// away from the glyph and the corner radius.
const TOGGLE_BG: (i32, i32) = (200, 20);

// SEAM-TEST-TAXONOMY: cell=P4.12-C1×ToggleButton; kind=ship-gate; mechanism=ToggleButton .disabled(true) → is_disabled field (button.rs:718/802) → poll_disabled(self.is_disabled.get()) SETS DISABLED (button.rs:898) → apply_pseudo_states merges :disabled overlay → computed.opacity 0.5 dims the background rrect fill (button.rs:935-954/959) — Skia raster background sample distinct from enabled. AP#18: revert poll_disabled to hardcoded false (button.rs:898) collapses disabled→enabled → RED.
#[test]
fn toggle_button_disabled_overlay_reaches_paint() {
    let enabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        TOGGLE_BG,
        0,
        |ctx, b| {
            openapp_widgets_testkit::paint_node(
                ctx,
                &toggle_button("X", openapp_signals::Signal::new(false)),
                b,
            );
        },
    );
    let disabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        TOGGLE_BG,
        openapp_widget::pseudo::DISABLED,
        |ctx, b| {
            openapp_widgets_testkit::paint_node(
                ctx,
                &toggle_button("X", openapp_signals::Signal::new(false)).disabled(true),
                b,
            );
        },
    );
    assert!(
        distinct(enabled, disabled, 2),
        "P4.12 C1 — the ToggleButton `.disabled(true)` 0.5-opacity dim must \
         REACH the painted background pixel: disabled {disabled:?} must differ \
         from enabled {enabled:?} at the rounded-rect fill sample {TOGGLE_BG:?} \
         (the paint_with_opacity(background, 0.5) wash at button.rs:959). If \
         equal, the dim did not reach paint — `button.rs:898` still polls a \
         hardcoded `false` (the `is_disabled` field / `.disabled()` builder \
         exist but the poll ignores them), or AP#18 reverting poll_disabled \
         to hardcoded \
         `false` collapses disabled onto enabled → this assert fires."
    );
}
