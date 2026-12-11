//! **P4.7-completion REDX — the Frame Flame Graph header carries a THREE-mode
//! SELECTOR (`Worst | Aggregate | Timeline`) whose chips, clicked through the
//! production hit-test, flip the pane's reactive `flame_mode` and re-render the
//! active-chip highlight.**
//!
//! INTENTIONAL RED at the pre-14b baseline. GREEN since Phase 4.7-completion card
//! **P4.7.14b** (Header mode-selector UI + `flame_mode` / `selected_frame`
//! signals + accessors + chip hit-test).
//!
//! # Mode-bar update (the flame "Recent" mode removal)
//!
//! This witness pre-dated the redesign that **removed `Recent` from the
//! mode-bar selector**. `Recent` re-renders the newest frame on every paint, so
//! under a busy trace stream it flashed/stuttered; it is retained only as a
//! programmatic variant (no chip). The user-selectable chips are now the three
//! STABLE views in
//! [`ALL_FLAME_MODES`](openapp_devtools) order — `Worst | Aggregate | Timeline`
//! — and [`FlameMode::Worst`] (the slowest frame, which does not change every
//! paint) is the constructed `#[default]` view + first-paint active chip.
//!
//! The selector MECHANISM this witness pins is unchanged: each painted chip,
//! clicked through the production hit-test, flips `flame_mode()` and MOVES the
//! painted active highlight. The witness is re-pointed at the three-chip reality
//! (default `Worst`, no `Recent` chip).
//!
//! # The two observables (band-aid-immune — never a proxy)
//!
//!   (a) **`flame_mode()` flips on a real production chip click.** The witness
//!       reads `mode_chip_rect(mode)` (= `compute_mode_chip_rect(last_painted_
//!       bounds, mode)`, the single source of truth the paint pass draws AND the
//!       hit-test resolves against), synthesizes a `MouseDown` at the chip's
//!       center, and drives it through the **production `Widget::handle`**
//!       (`harness.dispatch_event`). It asserts `flame_mode()` flipped to that
//!       mode — a real production click flipping real reactive state through the
//!       real hit-test, never "the setter was called" / "the field == X" by
//!       direct write.
//!   (b) **The re-render edge is live (a painted observable).** After a chip
//!       click, a tick re-runs the paint pass (the `flame_mode_get()` /
//!       `Signal::get` seam registered the subscription edge, so the
//!       `set_flame_mode` write enqueued the one-state repaint). The witness
//!       reads the rendered framebuffer pixel at each mode chip's fill region and
//!       asserts the painted ACTIVE accent (the system-blue `ACCENT_MUTED` wash
//!       `chrome_fallback::paint_chip` draws for the active state, vs the neutral
//!       `SURFACE_ELEVATED` inactive fill) MOVED to the clicked chip — proving
//!       the flip caused a REAL re-render, not a state-only toggle.
//!
//! # AP#18 revert-replay
//!
//! Reverting the Step-5 hit-test branch makes the chip click fall through (it
//! hits a bar or returns Ignored) → `flame_mode()` stays `Worst` → (a) re-REDs.
//! Reverting the Step-4 `flame_mode_get()` paint read (or the chip paint block)
//! leaves the active accent on `Worst` after the tick → (b) re-REDs.
//!
//! # DO NOT delete or `#[ignore]` this witness.
//! It is the acceptance gate for Phase 4.7-completion card P4.7.14b. Registry:
//! `docs/build/phase4.7-completion/INDEX.md`.

// SEAM-TEST-TAXONOMY: cell=devtools-flame-render × L5; kind=ap15-red-witness; mechanism=header_mode_selector_chip_click_flips_flame_mode_and_moves_active_highlight via production-shape drive (install_devtools -> WidgetApp::draw -> Runtime::tick, the pane mounted as the App root; NEVER open_secondary_window) + a synthesized MouseDown at each mode chip's EXACT painted rect (mode_chip_rect = compute_mode_chip_rect(last_painted_bounds)) driven through the production Widget::handle (harness.dispatch_event) — asserts flame_mode() flips to the clicked mode AND, after a re-tick, the painted active-highlight chip fill (sampled from the rendered framebuffer) moved to that chip; the user-selectable chips are the THREE stable modes (Worst | Aggregate | Timeline), default Worst, no Recent chip; NOT a setter-was-called / field-equals / span-fired proxy.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::flame_witness::new_pane_harness;
use common::on_main;

use openapp_devtools::{FlameMode, FrameFlameGraphPane};
use openapp_geo::{Point, Rect};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_widget::WidgetApp;

/// The three USER-SELECTABLE mode chips, in chip order
/// (`Worst | Aggregate | Timeline`). `Recent` is deliberately NOT here — it was
/// removed from the mode bar (it flashes under load) and is retained only as a
/// programmatic variant with no chip. This array MUST match the production
/// `openapp_devtools::inner::…::ALL_FLAME_MODES` (the single source of truth the
/// paint pass + hit-test iterate over); a Recent chip is never painted, so a
/// click at `mode_chip_rect(FlameMode::Recent)` would hit no chip.
const ALL_CHIP_MODES: [FlameMode; 3] =
    [FlameMode::Worst, FlameMode::Aggregate, FlameMode::Timeline];

/// Borrow the root `FrameFlameGraphPane` (the App root in `new_pane_harness`).
fn with_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("[P4.7c-REDX 14b] the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

/// Center of a logical-pixel rect.
fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Sample the rendered framebuffer pixel in a chip's FILL region — near the
/// chip's RIGHT edge at mid-height, converting logical → physical via the
/// harness scale factor. Returns the RGBA pixel the production paint left
/// there. Takes `&mut` because `framebuffer_rgba` reads back the live surface.
///
/// **Why the right edge, not the center.** The chip's span-name label is
/// LEFT-aligned (drawn at `chip.x + 8`); the longest label ("Aggregate", 9
/// glyphs at 12px ≈ 54px) ends well left of the chip's right edge (88px wide).
/// Sampling at the center would land on the label glyphs, mixing text pixels
/// into the fill signal. Sampling the right-edge fill region isolates the chip's
/// BACKGROUND fill — the active chip's system-blue `ACCENT_MUTED` wash vs the
/// neutral `SURFACE_ELEVATED` inactive fill (`chrome_fallback::paint_chip`).
fn sample_chip_fill(
    h: &mut HeadlessHarness<WidgetApp>,
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
) -> [u8; 4] {
    let rect = crate::common::flame_native::local_rect(h, rect);
    let (pw, ph) = h.physical_size();
    let sf = {
        let lw = h.size().width.max(1.0);
        (pw as f32) / lw
    };
    let x_logical = rect.origin.x + rect.size.width - 6.0;
    let y_logical = rect.origin.y + rect.size.height / 2.0;
    let cx = ((x_logical * sf).round() as i64).clamp(0, pw as i64 - 1) as u32;
    let cy = ((y_logical * sf).round() as i64).clamp(0, ph as i64 - 1) as u32;
    let rgba = h.framebuffer_rgba();
    let row_bytes = (pw as usize) * 4;
    let off = (cy as usize) * row_bytes + (cx as usize) * 4;
    [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]]
}

/// Accent-blueness (`B − R`) of a chip-fill pixel — the discriminator for the
/// active chip under the Graphite chrome. `chrome_fallback::paint_chip` fills the
/// ACTIVE chip with the system-blue `ACCENT_MUTED` (blue-dominant: high B, low R)
/// and the INACTIVE chips with the neutral `SURFACE_ELEVATED` (near-grey, B≈R),
/// so `B − R` cleanly separates them (live: active ≈ 49, inactive ≈ 17) while a
/// raw R+G+B luminance sum is degenerate here (the two fills are near-equal in
/// total brightness). We compare a channel-difference rather than exact color so
/// the probe survives the ±1/channel Skia readback noise + antialiasing.
fn accent_blueness(px: [u8; 4]) -> i32 {
    px[2] as i32 - px[0] as i32
}

/// Drive the production-shape pane harness to first paint (so the chips +
/// bounds are recorded) and return it. `new_pane_harness(8)` + ≥8 ticks is the
/// proven `flame_witness` production-drive shape.
fn driven_harness() -> HeadlessHarness<WidgetApp> {
    let mut h = new_pane_harness(8);
    for _ in 0..8 {
        let _ = h.tick();
    }
    h
}

/// Identify the rendered ACTIVE chip among the THREE selectable chips: the mode
/// whose chip-fill pixel has the highest accent-blueness (the system-blue
/// `ACCENT_MUTED` active wash). Returns the mode + its accent score, and the
/// runner-up score so the caller can assert a clear margin (the active accent is
/// unambiguous, not within readback noise).
fn active_chip(h: &mut HeadlessHarness<WidgetApp>) -> (FlameMode, i32, i32) {
    // Resolve all three chip rects first (immutable pane borrow), then sample
    // (mutable surface readback) — so the two borrow kinds don't overlap.
    let rects: Vec<(
        FlameMode,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )> = with_pane(h, |p| {
        ALL_CHIP_MODES
            .iter()
            .map(|&m| (m, p.mode_chip_rect(m)))
            .collect()
    });
    let mut scored: Vec<(FlameMode, i32)> = rects
        .into_iter()
        .map(|(m, rect)| (m, accent_blueness(sample_chip_fill(h, rect))))
        .collect();
    scored.sort_by_key(|&(_, blueness)| std::cmp::Reverse(blueness));
    let (mode, top) = scored[0];
    let runner_up = scored[1].1;
    (mode, top, runner_up)
}

// ════════════════════════════════════════════════════════════════════════
//  AC-2 — default mode is Worst AND the Worst chip paints active first
// ════════════════════════════════════════════════════════════════════════

/// GREEN since 14b (re-pointed for the Recent mode-bar removal): the
/// constructed default `flame_mode()` is `FlameMode::Worst`, and on first paint
/// the Worst chip carries the active accent (the bluest mode-chip fill).
#[test]
fn default_mode_is_worst_and_worst_chip_is_active_on_first_paint() {
    on_main(|| {
        let mut h = driven_harness();

        // (a) The constructed default mode is Worst (the `#[default]` variant
        // since `Recent` was removed from the mode bar).
        let mode = with_pane(&h, |p| p.flame_mode());
        assert_eq!(
            mode,
            FlameMode::Worst,
            "[P4.7c-REDX 14b / AC-2] the default Frame Flame Graph view mode must be \
             `FlameMode::Worst` (the stable `#[default]` since `Recent` was removed from the mode \
             bar — `Recent` flashes under a busy trace stream); got {mode:?}."
        );

        // (b) On first paint the Worst chip is the active (bluest-accent) chip —
        // proving the paint pass reads `flame_mode_get()` and highlights the
        // active mode (not, e.g., always the first chip, or no highlight).
        let (active, top, runner_up) = active_chip(&mut h);
        assert_eq!(
            active,
            FlameMode::Worst,
            "[P4.7c-REDX 14b / AC-2] on first paint the active (bluest-accent) mode chip must be \
             Worst (accent {top} vs runner-up {runner_up}). The paint pass must highlight \
             the active mode (`flame_mode_get()`)."
        );
        assert!(
            top - runner_up >= 12,
            "[P4.7c-REDX 14b / AC-2] the active chip's accent must be UNAMBIGUOUSLY bluer \
             than the inactive chips (the system-blue `ACCENT_MUTED` wash vs the neutral \
             `SURFACE_ELEVATED` fill). Active accent {top}, runner-up {runner_up} (margin {} < \
             12) — the accent is within readback noise, so it is not actually painted.",
            top - runner_up
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  AC-1 — each mode chip, clicked via the production hit-test, flips flame_mode
// ════════════════════════════════════════════════════════════════════════

/// GREEN since 14b: clicking each of the three selectable mode chips through the
/// production `Widget::handle` flips `flame_mode()` to that chip's mode.
///
/// Band-aid-immune: the click is synthesized at the EXACT painted chip rect
/// (`mode_chip_rect`, the single source of truth) and driven through the real
/// hit-test (`harness.dispatch_event`), and the assertion reads the real
/// reactive state (`flame_mode()`). A setter stub or a hardcoded return could
/// not pass a click on EACH of the three distinct chip rects.
#[test]
fn each_mode_chip_click_flips_flame_mode_through_production_hit_test() {
    on_main(|| {
        let mut h = driven_harness();

        // Click the modes in a non-default order so an "always returns Worst"
        // stub cannot pass: Timeline, Aggregate, Worst.
        for target in [FlameMode::Timeline, FlameMode::Aggregate, FlameMode::Worst] {
            let chip = with_pane(&h, |p| p.mode_chip_rect(target));
            let (cx, cy) = rect_center(crate::common::flame_native::local_rect(&h, chip));
            let result = h.dispatch_event(&{
                let __w606_input_0 = cx;
                let __w606_input_1 = cy;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                result,
                openapp_platform::EventResult::Handled,
                "[P4.7c-REDX 14b / AC-1] a MouseDown inside the {target:?} mode chip (center \
                 {cx:.1},{cy:.1}) must return Handled — the mode-chip hit-test branch handles \
                 it. Got {result:?}."
            );
            let now = with_pane(&h, |p| p.flame_mode());
            assert_eq!(
                now, target,
                "[P4.7c-REDX 14b / AC-1] clicking the {target:?} mode chip through the \
                 production `Widget::handle` must flip `flame_mode()` to {target:?}; got \
                 {now:?}. The hit-test must call `set_flame_mode(that chip's mode)`."
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  AC-3 — the re-render edge is live: the active accent MOVES after a tick
// ════════════════════════════════════════════════════════════════════════

/// GREEN since 14b: after a chip click + a tick, the painted active accent
/// (read from the rendered framebuffer) MOVED to the clicked mode — proving the
/// flip caused a REAL re-render, not a state-only toggle.
///
/// This is the painted (b) observable. It does NOT assert a per-mode bar-tree
/// difference (that is 14c/14d's witness) — only that the accent, a real
/// rendered output, tracks the selected mode.
#[test]
fn mode_chip_click_moves_painted_active_highlight_after_re_render() {
    on_main(|| {
        let mut h = driven_harness();

        // Baseline: Worst (the default) is active on first paint.
        let (active0, _, _) = active_chip(&mut h);
        assert_eq!(
            active0,
            FlameMode::Worst,
            "[P4.7c-REDX 14b / AC-3] precondition: the active chip starts on Worst (the default)."
        );

        // Click Timeline (the far chip), then drive a tick so the one-state
        // repaint enqueued by `set_flame_mode`'s `Signal::set` re-runs the
        // paint pass. The paint pass reads `flame_mode_get()` (`Signal::get`),
        // which registered the subscription edge.
        let chip = with_pane(&h, |p| p.mode_chip_rect(FlameMode::Timeline));
        let (cx, cy) = rect_center(crate::common::flame_native::local_rect(&h, chip));
        let _ = h.dispatch_event(&{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let _ = h.tick();

        // The painted active accent must now be on Timeline (a rendered
        // observable read from the framebuffer) — proving the flip caused a
        // real re-render. RED if the accent stays on Worst (no re-render /
        // paint does not read the mode).
        let (active1, top1, runner_up1) = active_chip(&mut h);
        assert_eq!(
            active1,
            FlameMode::Timeline,
            "[P4.7c-REDX 14b / AC-3] after clicking the Timeline chip + a re-tick, the painted \
             active accent (bluest chip fill, read from the rendered framebuffer) must have \
             MOVED to Timeline (accent {top1} vs runner-up {runner_up1}). It is still on \
             {active1:?} — the flip did NOT re-render (the paint pass must read `flame_mode_get()` \
             so the `set_flame_mode` write enqueues a repaint)."
        );
        assert!(
            top1 - runner_up1 >= 12,
            "[P4.7c-REDX 14b / AC-3] the moved active accent must be UNAMBIGUOUSLY bluer \
             than the now-inactive chips (active {top1}, runner-up {runner_up1}, margin {} < 12).",
            top1 - runner_up1
        );

        // And the Worst chip is no longer the active one (the accent truly
        // MOVED, it did not merely add a second accent).
        let worst_rect = with_pane(&h, |p| p.mode_chip_rect(FlameMode::Worst));
        let worst_b = accent_blueness(sample_chip_fill(&mut h, worst_rect));
        assert!(
            top1 - worst_b >= 12,
            "[P4.7c-REDX 14b / AC-3] after switching to Timeline the Worst chip must no longer \
             carry the active accent (Timeline active {top1} vs Worst {worst_b}, margin {} < \
             12) — the accent MOVED, it was not merely added.",
            top1 - worst_b
        );
    });
}
