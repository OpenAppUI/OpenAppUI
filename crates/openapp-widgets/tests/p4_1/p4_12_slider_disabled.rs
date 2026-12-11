//! **INTENTIONAL RED — Phase 4.12 Slider disabled-overlay-reaches-paint (C1).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: slider-disabled-wiring>.
//!
//! # What this witnesses
//!
//! A `Slider::new(v).disabled(true)` frame's painted accent pixel (the
//! filled-track / thumb fill) must visibly DIFFER from the enabled frame —
//! the `with_opacity(computed.color, opacity)` wash at `slider.rs:551`, where
//! `opacity = if disabled { 0.5 } else { 1.0 }` (`slider.rs:555`). This is
//! the C1 ship-gate "disabled dim reaches the painted pixel" contract, the
//! exact sibling of the Checkbox/Switch witnesses in
//! `p4_9_2_controls_disabled.rs:204-243` — mirrored here onto the Slider,
//! for which Phase 4.9 authored NO disabled witness (it ROUTED Slider to
//! Phase 4.12; see `p4_9_2_controls_disabled.rs:22-39`).
//!
//! # Why this is RED today (the gap)
//!
//! GAP: `slider.rs:527` polls a HARDCODED `false`
//! (`ctx.arena.poll_disabled(ctx.widget_id, false)`). The `Slider` struct now
//! carries an `is_disabled: MaybeSignal<bool>` field and a `.disabled()`
//! builder (both present but marked **AP#11-DEFERRED** at slider.rs:198-216 /
//! slider.rs:279-292 — the state is stored but NOT yet consulted by `paint`).
//! `poll_disabled(id, false)` = `set_pseudo_state_bit(id, DISABLED, false)`,
//! which CLEARS the DISABLED bit on every paint pass (arena.rs:1243
//! `old & !DISABLED`). So a `.disabled(true)` builder call writes the field,
//! but the paint preamble ignores it and clears any DISABLED bit before the
//! `let disabled = (bits & DISABLED) != 0` read at `slider.rs:529` —
//! `disabled` is ALWAYS `false`, `opacity` is ALWAYS `1.0`, and the disabled
//! frame is pixel-identical to the enabled frame. `distinct(enabled,
//! disabled, ...)` is therefore FALSE today and the `assert!` fires at
//! runtime (a genuine band-aid-immune Skia raster pixel comparison — NOT a
//! compile/setup error; the builder COMPILES, it just has no paint effect).
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Change `slider.rs:527` from `poll_disabled(ctx.widget_id, false)` to
//! `poll_disabled(ctx.widget_id, self.is_disabled.get())`. Then a
//! `.disabled(true)` slider's `is_disabled.get()` is `true`, so
//! `poll_disabled(id, true)` SETS the DISABLED bit, `disabled` reads `true`,
//! `opacity` becomes `0.5` (`slider.rs:555`), and the
//! `with_opacity(accent, 0.5)` wash (`slider.rs:560`) reaches the painted
//! accent pixel — the disabled frame's alpha-dimmed accent blends to a
//! distinct premultiplied pixel over the sentinel clear. Trace end-to-end:
//! `.disabled(true)` builder → `is_disabled` field → `poll_disabled(true)`
//! SETS bit → `pseudo_state_bits` carries it → `disabled = true` →
//! `opacity = 0.5` → `accent = with_opacity(color, 0.5)` →
//! `fill_rrect(filled, .., accent)` / `fill_circle(thumb, .., accent)` →
//! sampled pixel differs. GREENABLE by exactly that one-line poll change
//! (verified the seam is the DISABLED-bit-set-from-the-field channel, not a
//! return-value/trace proxy).
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the wiring lands, revert `poll_disabled(ctx.widget_id,
//! self.is_disabled.get())` (`slider.rs:527`) back to
//! `poll_disabled(ctx.widget_id, false)` — the `.disabled(true)` field is
//! ignored again, the DISABLED bit is cleared, `disabled` reverts to `false`,
//! the disabled frame collapses onto the enabled frame, the sampled accent
//! pixels are equal, and `assert!(distinct(...))` fires RED again.
//! (Equivalently, reverting `let opacity = if disabled { 0.5 } else { 1.0 }`
//! at `slider.rs:555` to a constant `1.0` re-REDs it the same way.)
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 Slider disabled-paint wiring lands. Removing or ignoring it
//! silently drops a ship-gate. Registry pointer:
//! `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

use openapp_signals::Signal;
use openapp_widgets::Slider;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

// ════════════════════════════════════════════════════════════════════════
// === C1 — disabled-overlay-reaches-paint pixel pin (Slider)
// ════════════════════════════════════════════════════════════════════════

const SURFACE_H: i32 = 40;

type Rgba = (u8, u8, u8, u8);

fn distinct(a: Rgba, b: Rgba, tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > tol || d(a.1, b.1) > tol || d(a.2, b.2) > tol || d(a.3, b.3) > tol
}

// The accent-fill sample point: the middle of the filled track for a
// `Slider::new(Signal::new(1.0))` (value at max → frac = 1.0, so the filled
// accent track spans the whole track). For the 220×40 surface, the
// horizontal track runs at the vertical center y = 20 from x = TRACK_PAD (8)
// to thumb_center.x = 8 + 1.0*204 = 212 (slider.rs:579-633). x = 100 lands
// solidly inside the accent-filled track (away from the thumb circle, the
// focus-ring outset, and the track ends).
const SLIDER_ACCENT: (i32, i32) = (100, 20);

// SEAM-TEST-TAXONOMY: cell=P4.12-C1×Slider; kind=ship-gate; mechanism=Slider .disabled(true) → is_disabled field → poll_disabled(self.is_disabled.get()) SETS DISABLED → opacity 0.5 dims the accent filled-track fill (slider.rs:555/560/633) — Skia raster accent sample distinct from enabled. AP#18: revert slider.rs:527 poll to hardcoded `false` (or slider.rs:555 `if disabled {0.5}`→`1.0`) collapses disabled→enabled → RED.
#[test]
fn slider_disabled_overlay_reaches_paint() {
    // Detached fixtures: bind + prepare the track geometry (b46801d00 moved it
    // out of paint into prepare_geometry) so the filled track paints at its
    // real span instead of the origin-collapsed default.
    let enabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        SLIDER_ACCENT,
        0,
        |ctx, b| {
            let mut s = Slider::new(Signal::new(1.0));
            let _src = crate::common::prepare_widget_geometry(&mut s, b);
            openapp_widgets_testkit::paint_node(ctx, &s, b);
        },
    );
    let disabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        SLIDER_ACCENT,
        openapp_widget::pseudo::DISABLED,
        |ctx, b| {
            let mut s = Slider::new(Signal::new(1.0)).disabled(true);
            let _src = crate::common::prepare_widget_geometry(&mut s, b);
            openapp_widgets_testkit::paint_node(ctx, &s, b);
        },
    );
    assert!(
        distinct(enabled, disabled, 2),
        "P4.12 C1 — the Slider `.disabled(true)` 0.5-opacity dim must REACH \
         the painted accent pixel: disabled {disabled:?} must differ from \
         enabled {enabled:?} at the filled-track accent sample \
         {SLIDER_ACCENT:?} (the with_opacity(accent, 0.5) wash at \
         slider.rs:555/560/633). If equal, the dim did not reach paint — \
         slider.rs:527 still polls a hardcoded `false`, ignoring the \
         `.disabled(true)` `is_disabled` field, so opacity stays 1.0. Greens \
         when slider.rs:527 polls `self.is_disabled.get()`. AP#18: reverting \
         that poll to `false` (or slider.rs:555 `if disabled {{0.5}}`→`1.0`) \
         re-REDs this."
    );
}
