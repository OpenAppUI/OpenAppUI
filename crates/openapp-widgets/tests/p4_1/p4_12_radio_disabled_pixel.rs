//! **INTENTIONAL RED — Phase 4.12 RadioGroup disabled-overlay-reaches-paint (C1).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: radio-disabled-builder>.
//!
//! # What this witnesses
//!
//! A `radio_group(sel).option(..).disabled(true)` frame's painted accent
//! pixel — the Skia raster center of the selected option's dot (the inner
//! filled accent dot at `radio.rs:533`, which sits atop the outer accent
//! ring at `radio.rs:524`) — must visibly DIFFER from the enabled frame. The
//! dim is the `with_opacity(computed.color, opacity)` accent wash at
//! `radio.rs:454`, where `opacity = if disabled { 0.5 } else { 1.0 }`
//! (`radio.rs:451`); the unselected ring interior is washed identically at
//! `radio.rs:462`. This is the C1 ship-gate "disabled dim reaches the painted
//! pixel" contract, the exact sibling of the Checkbox/Switch C1 witnesses in
//! `p4_9_2_controls_disabled.rs:204-243` and of the Slider C1 witness in
//! `p4_12_slider_disabled.rs` — mirrored here onto the RadioGroup, for which
//! Phase 4.9 authored NO disabled VISUAL witness (it ROUTED RadioGroup to
//! Phase 4.12; see `p4_9_2_controls_disabled.rs:22-39`, which records that a
//! RadioGroup disabled witness "can only green with a product fix (add a
//! `.disabled()` builder + paint/handle gate)"). The companion behavioral
//! (C2) witness lives in `p4_12_radio_disabled.rs`; THIS is the pixel arm.
//!
//! # Why this is RED today (the gap)
//!
//! GAP: `RadioGroup` has NO `is_disabled` field and NO `pub fn disabled(self,
//! on: bool) -> Self` builder — the §6 builder surface (`radio.rs:226-256`)
//! stops at `.orientation`. So the `.disabled(true)` call below does not even
//! resolve (the surface is absent — the AP#15 surface-absent RED, the exact
//! state the C2 sibling `p4_12_radio_disabled.rs:184-194` and the Slider C1
//! sibling `p4_12_slider_disabled.rs:217` are in). And even once a builder
//! lands, `radio.rs:424` polls a HARDCODED `false`
//! (`ctx.arena.poll_disabled(ctx.widget_id, false)`), which equals
//! `set_pseudo_state_bit(id, DISABLED, false)` and CLEARS the DISABLED bit on
//! every paint BEFORE the `let disabled = (bits & DISABLED) != 0` read at
//! `radio.rs:426`. So `disabled` would still be `false`, `opacity` still
//! `1.0` (`radio.rs:451`), and the disabled frame pixel-identical to the
//! enabled frame: `distinct(enabled, disabled, ..)` FALSE, the `assert!`
//! fires at the genuine downstream band-aid-immune Skia raster pixel
//! comparison (a real read_pixels sample of the painted dot — NOT a
//! return-value / trace / NextWake proxy).
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Add an `is_disabled: Cell<bool>` field to `RadioGroup` (default `false`),
//! a `pub fn disabled(self, on: bool) -> Self` builder that sets it, AND
//! change `radio.rs:424` from `poll_disabled(ctx.widget_id, false)` to
//! `poll_disabled(ctx.widget_id, self.is_disabled.get())`. Then a
//! `.disabled(true)` group SETS the DISABLED bit, `disabled` reads `true`,
//! `opacity` becomes `0.5` (`radio.rs:451`), and the
//! `with_opacity(accent, 0.5)` wash (`radio.rs:454`) reaches the inner
//! accent dot fill (`fill_circle(dot_center, outer_r * INNER_DOT_FRAC, ..,
//! accent)`, `radio.rs:533`) and the outer accent ring (`radio.rs:524`) — the
//! disabled frame's alpha-dimmed accent blends to a distinct premultiplied
//! pixel over the sentinel clear. Trace end-to-end: builder → `is_disabled`
//! field → `poll_disabled` SETS bit → `pseudo_state_bits` reads bit →
//! `disabled = true` → `opacity = 0.5` → `accent = with_opacity(color, 0.5)`
//! → `fill_circle(dot_center, .., accent)` → the sampled dot-center pixel
//! differs. This is GREENABLE by exactly that mechanism, the precise mirror
//! of the Slider C1 wiring (`p4_12_slider_disabled.rs:31-45`).
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the wiring lands, revert `let opacity = if disabled { 0.5 } else
//! { 1.0 }` (`radio.rs:451`) to a constant `1.0` (OR revert
//! `poll_disabled(ctx.widget_id, self.is_disabled.get())` back to
//! `poll_disabled(ctx.widget_id, false)` at `radio.rs:424`). Either revert
//! collapses the disabled frame onto the enabled frame → the sampled
//! dot-center accent pixels are equal → `assert!(distinct(...))` fires RED
//! again. (Reverting the builder/field is the other arm: without
//! `.disabled()` the `.disabled(true)` call below no longer resolves — the
//! surface-absent AP#15 RED.)
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 RadioGroup `.disabled()` production wiring (builder + field +
//! the `radio.rs:424` poll change) lands. Removing or ignoring it silently
//! drops a ship-gate. Registry pointer: `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

use openapp_signals::Signal;
use openapp_widgets::radio_group;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

// ════════════════════════════════════════════════════════════════════════
// === C1 — disabled-overlay-reaches-paint pixel pin (RadioGroup)
// ════════════════════════════════════════════════════════════════════════

const SURFACE_H: i32 = 48;

type Rgba = (u8, u8, u8, u8);

fn distinct(a: Rgba, b: Rgba, tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > tol || d(a.1, b.1) > tol || d(a.2, b.2) > tol || d(a.3, b.3) > tol
}

// The accent-fill sample point: the dead center of the SELECTED single
// option's dot. For a vertical `radio_group(Signal::new(1u8)).option(1, ..)`
// with the only option selected (`opt.value == selected.get()`), `paint`
// (radio.rs:466-538) lays the lone cell at the bounds origin and centers its
// dot at `dot_center = (OPTION_PAD + dot*0.5, cell.height*0.5)`. Under the
// test theme (`ComputedStyle::from_theme(Theme::light())`: font_size = 14.0,
// line_height = 1.2 → line_h = 16.8, dot = 16.8 * DOT_DIAMETER_FRAC(0.62) =
// 10.416 → spans the dot bbox x[3..13] y[6..16], center (8, 11)) the painted
// dot center is (8, 11) — EMPIRICALLY CONFIRMED by sampling the rendered
// surface (the enabled-frame center pixel is `(0,0,0,255)`, the full-opacity
// light-theme accent). (8, 11) lands inside BOTH the inner filled accent dot
// (radius outer_r * INNER_DOT_FRAC(0.5), radio.rs:533) AND the outer accent
// ring (radio.rs:524) — it is `accent` in both, so the ONLY thing that can
// change it is the disabled 0.5 opacity wash. Away from the label glyphs (which
// begin near x≈16), the surface-color ring interior, and the cell edges.
const RADIO_DOT: (i32, i32) = (8, 11);

// SEAM-TEST-TAXONOMY: cell=P4.12-C1×RadioGroup; kind=ship-gate; mechanism=RadioGroup .disabled(true) → is_disabled field → poll_disabled(self.is_disabled.get()) SETS DISABLED (radio.rs:424) → opacity 0.5 (radio.rs:451) dims the accent dot fill via with_opacity (radio.rs:454/462) reaching the inner accent dot (radio.rs:533) — Skia raster dot-center sample distinct from enabled. AP#18: `if disabled {0.5}`→`1.0` (radio.rs:451), or revert radio.rs:424 poll_disabled to hardcoded false, collapses disabled→enabled → RED.
#[test]
fn radio_group_disabled_overlay_reaches_paint() {
    let enabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        RADIO_DOT,
        0,
        |ctx, b| {
            // D6 — prepare the option-cell cache before painting (mounted-runtime
            // ordering; the R2 paint-time recompute fallback was removed).
            let w = radio_group(Signal::new(1u8)).option(1u8, "One");
            crate::common::refresh_widget_geometry(&w, b);
            openapp_widgets_testkit::paint_node(ctx, &w, b);
        },
    );
    let disabled = openapp_widgets_testkit::sample_disabled_pixel_rgba8888_premul(
        SURFACE_H,
        RADIO_DOT,
        openapp_widget::pseudo::DISABLED,
        |ctx, b| {
            let w = radio_group(Signal::new(1u8))
                .option(1u8, "One")
                .disabled(true);
            crate::common::refresh_widget_geometry(&w, b);
            openapp_widgets_testkit::paint_node(ctx, &w, b);
        },
    );
    assert!(
        distinct(enabled, disabled, 2),
        "P4.12 C1 — the RadioGroup `.disabled(true)` 0.5-opacity dim must \
         REACH the painted accent pixel: disabled {disabled:?} must differ \
         from enabled {enabled:?} at the selected option's dot-center accent \
         sample {RADIO_DOT:?} (the with_opacity(accent, 0.5) wash at \
         radio.rs:451/454 reaching the inner accent dot fill at \
         radio.rs:533). If equal, the dim did not reach paint — either the \
         `.disabled()` builder / `is_disabled` field is missing, or \
         `radio.rs:424` still polls a hardcoded `false`, or AP#18 \
         `if disabled {{0.5}}`→`1.0` collapses disabled onto enabled → this \
         assert fires."
    );
}
