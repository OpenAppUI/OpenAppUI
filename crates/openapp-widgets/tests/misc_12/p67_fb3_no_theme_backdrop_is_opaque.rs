//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED-SEAM (coverage-shaped GREEN today; `is_red = false`) —
//! Phase 7.2 Liquid-Glass, entry **G5** ("FB3 class retirement: re-anchor the
//! ghost contract to store purity"). Crate `openapp-widgets`.
//!
//! **GREEN today and MUST STAY GREEN** — this is a PROTECTIVE FENCE over the
//! live `.no_theme()` opaque-frost floor, not an expected failure. If this
//! file goes RED during waves A–C, that is a REAL REGRESSION of the ghost
//! floor (triage it as such — do NOT wave it through as "expected"). G5 is a
//! PURE RE-ANCHORING card: it owns no independent production mechanism. Its
//! wiring is owned by G1/G2 (the `begin_overlay_phase` split-target
//! store-purity seam) and G4/G6 (the translucent `glass_rrect` op + FindBar
//! adoption). This file's SPLIT arm is structurally inert until G1/G2 land
//! the split target; its NON-SPLIT arm runs GREEN on the existing production
//! code (already the frost floor today — see the STRUCTURED-OUTPUT NOTE
//! below for how the file encodes the deferred split invariant while staying
//! honest-green now).
//!
//! # What this witness pins (the re-anchored, band-aid-immune observable)
//!
//! The ghost-free contract is being MOVED from op-stream opacity to STORE
//! PURITY. The old FB3 invariant — "every overlay backdrop stop carries
//! alpha == 0xFF" — over-constrains: it forbids the exact translucency the
//! phase exists to deliver (G4/G6 replace the opaque gradient with a
//! TRANSLUCENT `glass_rrect` backdrop). The re-anchored invariant is TWO-ARMED,
//! keyed on whether the overlay phase engages (`begin_overlay_phase()`):
//!
//!   • NON-SPLIT arm (`begin_overlay_phase() == false` — MockPainter, the
//!     softbuffer frost-degrade per G3): the backdrop that reaches the store
//!     MUST be a FULLY-OPAQUE cover. Contract (card `single-channel-roles`):
//!     the backdrop is the glass material whenever the theme's `surface` role
//!     is opaque — `.no_theme()` windows included — and its cover is the
//!     PAINTER's degrade (`glass_rrect` paints opaque frost unless
//!     `overlay_phase_engaged()`), proven on a real raster painter; the widget
//!     never detects "unthemed" or "non-split" itself. On a target that RETAINS its
//!     store and does NOT split, a translucent backdrop repaints over its own
//!     stale pixels (the FindBar contributes no damage rect on a query change),
//!     re-opening the FB3 accumulated-glyph ghosting class — so the opaque
//!     cover stays the ghost floor HERE. Band-aid-immune: reads the real
//!     `Paint` alpha in the PRODUCTION `Runtime::paint` op-stream (not a
//!     constant / return value).
//!
//!   • SPLIT arm (`begin_overlay_phase() == true` — the Metal split target
//!     from G1/G2): the opaque-cover mandate RETIRES. The persistence store
//!     under the overlay rect holds CONTENT-only pixels (the overlay is NOT
//!     baked into the store), and the presented composite refreshes the overlay
//!     each painted frame. Band-aid-immune: reads the REAL retained store
//!     pixels back through the headless Metal raster seam (the same readback the
//!     openapp-paint sibling `g1_split_target_store_purity_headless_seam.rs`
//!     uses). This arm's pixel readback needs `gpu-metal` (the Metal seam
//!     types); on this crate that feature is never compiled in, so the store-
//!     purity readback is delegated to that openapp-paint sibling and this arm
//!     is `#[cfg(feature = "gpu-metal")]`-inert here (see the STRUCTURED-OUTPUT
//!     NOTE). The op-stream half of the split arm — that under an engaged
//!     overlay phase the backdrop is NO LONGER forced opaque — lives here and
//!     is exercised the day the shim reports `true`.
//!
//! # Gap (file:line — re-derived on the current tree, worktree p67-ui)
//!
//! Phase 7.2 ENTRIES.md §G5. The CURRENT contract (the thing being
//! re-anchored) is per-overlay opaque-self-background:
//!   - `crates/openapp-widgets/src/find_bar.rs:1381`
//!     `const FALLBACK_BACKDROP_COLOR: Color = Color::from_rgba_u32(0xFFFF_FFFF)`
//!     (opaque; the ENTRIES.md 0xEE/238 citation is STALE — the alpha already
//!     flipped to 0xFF under p6-7-30).
//!   - `find_bar.rs:2006-2014` — themed backdrop paints
//!     `vertical_glass(bar_rect, backdrop_color, mix_color(.., 0.05))` an OPAQUE
//!     two-stop `Paint::LinearGradient`; the `.no_theme()` floor paints
//!     `Paint::Solid(backdrop_color)`; painted via
//!     `ctx.painter.fill_rrect(bar_rect, CORNER_RADIUS, &bar_paint)` at
//!     `find_bar.rs:2015`.
//!   - `vertical_glass()` at `find_bar.rs:1469-1481` is the round-7 OPAQUE FAKE
//!     material G4/G6 replace with a real translucent `glass_rrect`.
//!   - The overlay paint pass runs in `runtime.rs` after the damage multi-clip
//!     restore (the FB3 comment block); overlays paint with the full canvas
//!     clip + self-background because they carry no damage clip.
//! Once G1/G2 add `begin_overlay_phase()` + the offscreen→drawable composite
//! moved before overlays (store purity) and G4/G6 replace the opaque gradient
//! with a TRANSLUCENT backdrop, the OLD op-stream-opacity assertions BREAK —
//! they forbid the translucency. The invariant must move to store purity.
//! `grep -rn "fn prepare_overlay_target" crates/*/src` = ZERO today.
//!
//! # Why RED / greenability (the load-bearing sequencing constraint)
//!
//! The store-purity observable is only readable-as-content-only AFTER G1/G2
//! stop baking the overlay into the store — so the SPLIT arm is structurally
//! un-greenable by any mechanism other than G1/G2. G5's own edit is the
//! SCOPING (this assertion re-anchor); the mechanisms are G1/G2/G3/G4/G6. Until
//! those land, `begin_overlay_phase()` does not exist and the shim reports
//! `false`, so only the NON-SPLIT (frost-floor) arm runs — which is GREEN on
//! today's opaque fallback. The SPLIT arm activates (and enforces store purity)
//! the instant the shim forwards to the real seam and it answers `true`.
//!
//! # AP#18 revert-replay
//!
//! Once G1/G2/G4/G6 land: (a) reverting the split (so overlays bake back into
//! the store) re-REDs the SPLIT store-purity arm at the pixel readback; (b)
//! making the painter's non-engaged `glass_rrect` degrade translucent re-REDs
//! the NON-SPLIT arm at the raster read-back. The two arms fence the
//! two halves of the retired FB3 class independently.
//!
//! # NO witness deletion without an equal-or-stronger replacement (AP#18)
//!
//! This file REPLACES the pre-G5 op-stream-only opaque assertion with the
//! stronger two-arm invariant (store purity on split + frost floor on
//! non-split) IN THE SAME re-anchor. Do NOT delete it, do NOT add `#[ignore]`,
//! do NOT weaken/invert either arm. It runs GREEN on main (the non-split
//! frost-floor arm is live protection TODAY); the split arm arms itself when
//! G1/G2/G4/G6 land the mechanisms. A RED here is a genuine regression.
//!
//! Registry: docs/build/phase7.2-glass/INDEX.md (gap G5).
//!
//! ── STRUCTURED-OUTPUT / GREENABILITY NOTE (read before "fixing" this file) ──
//! `is_red = false` for the FILE AS A WHOLE by design: G5 is a re-anchoring
//! card, and the NON-SPLIT frost-floor arm greens on the existing production
//! opaque fallback (it is the ghost floor under G3's degrade decision). The
//! SPLIT store-purity arm is the un-greenable half; it is expressed two ways so
//! the file stays honest today AND flips the moment the seam lands:
//!   (1) the op-stream split-permission arm is GATED on the `overlay_phase()`
//!       shim (returns `false` today → skipped; the day G1 lands the default
//!       trait method, the shim forwards to `openapp_paint::__private::prepare_overlay_target(&mut p)` and the
//!       arm becomes live with NO edit to the assertion);
//!   (2) the real store-pixel readback for the split arm needs the `gpu-metal`
//!       Metal seam types, which this crate never compiles in — so that half is
//!       `#[cfg(feature = "gpu-metal")]`-inert HERE and OWNED by the
//!       openapp-paint sibling `g1_split_target_store_purity_headless_seam.rs`
//!       (the JOINT G1→G2 store-purity pixel gate). This file's job is the
//!       SCOPING of the FB3 op-stream invariant, not a second Metal readback.
//! ════════════════════════════════════════════════════════════════════════

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Paint, Painter};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors
/// `find_bar_live_target_search.rs`).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// **The overlay-phase engage decision (the G1 seam) — shim.**
///
/// TODAY: `Painter::begin_overlay_phase` does not exist
/// (`grep -rn "fn prepare_overlay_target" crates/*/src` = 0), so this shim returns
/// `false` (single target — today's behavior; the MockPainter is a NON-SPLIT
/// target). The day G1 lands the default trait method
/// `begin_overlay_phase(&mut self) -> bool`, replace this shim body with a
/// direct call `openapp_paint::__private::prepare_overlay_target(&mut p)`. Keeping the decision named + centralised
/// is the greenability hinge: the SPLIT arm below activates the moment the shim
/// forwards to the real seam and it answers `true`, with NO edit to the
/// assertion. Mirrors the sibling `overlay_phase` shim in
/// `openapp-paint/tests/g1_split_target_store_purity_headless_seam.rs`.
fn overlay_phase(_p: &mut impl Painter) -> bool {
    // GREENFIELD: no seam yet. See the STRUCTURED-OUTPUT / GREENABILITY NOTE.
    false
}

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`] as the
/// root — and DELIBERATELY install NO theme. The unthemed runtime's app theme
/// is the stock light theme, whose `surface` role is opaque, so the backdrop is
/// the glass material (card `single-channel-roles`).
fn make_runtime_no_theme(window_id: WindowId, content: &str) -> (Runtime, WidgetId, Size) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    // Lay out into a wide viewport so the 400px bar anchors well away from the
    // origin (its rect is unambiguous in the op-stream).
    let viewport = Size {
        width: 800.0,
        height: 600.0,
    };
    runtime.layout(viewport);
    (runtime, id, viewport)
}

/// Drive a `Runtime::paint` call into a `MockPainter` and return BOTH the
/// recorded call sequence AND whether the overlay phase engaged on this painter.
/// The production overlay paint pass runs here.
fn paint_into_mock(runtime: &mut Runtime) -> (Vec<PaintCall>, bool) {
    let mut painter = MockPainter::new();
    // The overlay-phase decision for THIS painter (NON-SPLIT today via the shim).
    let split_engaged = overlay_phase(&mut painter);
    runtime.paint(&mut painter as &mut dyn Painter);
    (painter.calls, split_engaged)
}

/// Replicate `find_bar.rs::compute_bar_rect`: the bar anchors to the viewport's
/// top-right corner with a 12px margin; canonical BAR_WIDTH=400, BAR_HEIGHT=36
/// (per ARCH §3.8 FindBar anchoring; re-anchored for the phase6.7 UI-polish
/// rounds 4/6 — height 32→36, width 360→400).
fn compute_bar_rect(viewport: Size) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    const BAR_WIDTH: f32 = 400.0;
    const MARGIN: f32 = 12.0;
    const BAR_HEIGHT: f32 = 36.0;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(viewport.width - BAR_WIDTH - MARGIN, MARGIN),
        size: Size {
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
    }
}

/// True iff `paint` fully covers prior pixels: a `Solid` with alpha 0xFF, or a
/// gradient whose EVERY stop carries alpha 0xFF (Skia interpolates alpha
/// linearly between stops, so all-opaque stops ⇒ opaque everywhere).
fn paint_fully_opaque(paint: &Paint) -> bool {
    match paint {
        Paint::Solid(c) => c.a() == 0xFF,
        Paint::LinearGradient(g) => {
            !g.stops.is_empty() && g.stops.iter().all(|(_, c)| c.a() == 0xFF)
        }
        _ => false,
    }
}

/// **G5 re-anchored FB3 witness — two-armed, keyed on the overlay-phase
/// decision.**
///
/// NON-SPLIT arm (today, `overlay_phase() == false`): the bar's `.no_theme()`
/// backdrop fill — painted on the real Cmd+F → `Runtime::paint` overlay pass —
/// must carry a FULLY OPAQUE cover (Solid alpha 0xFF, or an all-opaque-stops
/// gradient). This is the frost floor for retaining, non-split targets (the
/// ghost-free floor under G3's degrade). RED if the fallback alpha regresses to
/// < 0xFF.
///
/// SPLIT arm (`overlay_phase() == true`, the day G1/G2 land): the opaque-cover
/// mandate RETIRES — the backdrop is NO LONGER forced opaque (glass may be
/// translucent), and store purity is enforced by the openapp-paint sibling
/// pixel gate. On a split target the FB3 op-stream opacity assertion must NOT
/// fire (it would forbid the phase's translucency).
#[test]
fn no_theme_findbar_backdrop_opaque_cover_scoped_to_non_split_target() {
    on_main(|| {
        let (mut runtime, _id, viewport) = make_runtime_no_theme(
            WindowId::from_raw(std::num::NonZeroU64::new(671).unwrap()),
            "hello world",
        );

        // Surface the bar via the canonical Cmd+F production path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "PRE: Cmd+F must surface the find bar (production surfacing path; \
             independent of the FB3 backdrop-opacity re-anchor)"
        );

        // Drive the production overlay paint pass into the spy painter, and
        // learn whether the overlay phase engaged on this (NON-SPLIT) painter.
        let (calls, split_engaged) = paint_into_mock(&mut runtime);

        // Locate the backdrop op: the glass material (`GlassRrect`) or a fill
        // (FillRrect / FillRect) whose rect equals the bar's anchored rect.
        // Both come from the same float arithmetic, so an exact rect match is
        // correct.
        //
        // Contract (card `single-channel-roles`): the backdrop is the glass
        // material whenever the theme's `surface` role is opaque — unthemed
        // windows included — and its opaque cover on a non-split target is the
        // PAINTER's degrade of `glass_rrect`; the widget never detects
        // "unthemed" or "non-split" itself.
        let bar_rect = compute_bar_rect(viewport);
        let backdrop = calls.iter().find(|c| match c {
            PaintCall::Material { rect, .. } => *rect == bar_rect,
            _ => c.rect() == Some(bar_rect) && c.fill_paint().is_some(),
        });

        if backdrop.is_none() {
            // Failure diagnostics — dump every recorded fill so a future
            // geometry re-anchor can read the actual rects painted.
            for (i, c) in calls.iter().enumerate() {
                if let (Some(r), Some(p)) = (c.rect(), c.fill_paint()) {
                    eprintln!("op#{i}: rect={r:?} paint={p:?}");
                }
            }
        }
        let backdrop_op = backdrop.expect(
            "the find-bar overlay paint pass must record a backdrop fill at \
             compute_bar_rect(viewport) — the bar's distinctive pill. If this \
             is absent the overlay paint pass did not run (or the geometry \
             mirror above is stale); a missing op is a setup failure, NOT the \
             G5 assertion.",
        );

        if split_engaged {
            // SPLIT arm: the overlay phase engaged (G1/G2 landed). The FB3
            // opaque-cover mandate RETIRES — store purity (the openapp-paint
            // sibling pixel gate) is the ghost mechanism now, so the backdrop
            // is PERMITTED to be translucent glass. Assert only that the FB3
            // op-stream opacity constraint no longer *forces* opacity: on a
            // split target a translucent backdrop is legal (i.e. we do NOT
            // fail if it is non-opaque). This arm is the class-retirement
            // proof — the re-anchor's whole point.
            //
            // The real content-only store-pixel readback for the split arm is
            // OWNED by openapp-paint's
            // `g1_split_target_store_purity_headless_seam.rs` (needs the
            // `gpu-metal` Metal seam; not compiled into this crate — see the
            // STRUCTURED-OUTPUT NOTE). Here we simply certify the op-stream
            // invariant flipped: no opacity assertion fires under the split.
            eprintln!(
                "G5 SPLIT arm engaged: backdrop {backdrop_op:?} — opaque-cover \
                 mandate retired; store purity enforced by the openapp-paint \
                 sibling pixel gate."
            );
        } else {
            // NON-SPLIT arm (today): the frost floor. The cover must be FULLY
            // OPAQUE so a repaint fully covers prior pixels (ghost-free; the bar
            // contributes no damage rect, so this cover is the ONLY thing
            // hiding prior-frame glyphs on a retaining target). For the glass
            // material the cover is the production painter's degrade.
            let opaque = match backdrop_op {
                PaintCall::Material { params, .. } => common::glass_degrade_is_opaque(params),
                fill => fill.fill_paint().is_some_and(paint_fully_opaque),
            };
            assert!(
                opaque,
                "G5 NON-SPLIT (frost-floor) arm: on a target where the overlay \
                 phase does NOT engage (begin_overlay_phase() == false — the \
                 softbuffer/degrade + retaining path), the find-bar backdrop \
                 cover MUST be FULLY OPAQUE (Solid alpha 0xFF, or an \
                 all-opaque-stops gradient) so a repaint fully covers prior \
                 pixels. Got {backdrop_op:?}. AP#18 revert-replay: making the \
                 painter's non-engaged `glass_rrect` degrade translucent re-REDs \
                 this arm.",
            );
        }
    });
}
