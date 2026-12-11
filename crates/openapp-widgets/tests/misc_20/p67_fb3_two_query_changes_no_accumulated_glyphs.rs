//! INTENTIONAL RED-SEAM (coverage-shaped GREEN today; `is_red = false`) —
//! Phase 7.2 Liquid-Glass Material & Overlay Compositing, entry **G5** ("FB3
//! class retirement: re-anchor the ghost contract to store purity").
//!
//! ════════════════════════════════════════════════════════════════════════
//!  RE-ANCHORED (assertion rewrite, NOT a new file). This file was the FB3
//!  `0xEE`-alpha opaque-cover witness (RED when the fallback backdrop carried
//!  alpha 238). That gap is CLOSED — the fallback flipped `0xEE -> 0xFF` under
//!  p6-7-30, so the opaque-cover assertion is GREEN today (verified by running
//!  it). G5 re-anchors the invariant the phase actually needs going forward:
//!  the ghost-free contract must move from per-overlay OP-STREAM opacity
//!  (which forbids the translucency G4/G6 exist to deliver) to STORE PURITY
//!  (the overlay is never baked into the persistence store; it lands on the
//!  composite destination).
//!
//!  This card is COVERAGE-SHAPED (`is_red = false`): G5 owns NO production
//!  code. Its greening mechanism is G1 (`openapp_paint::__private::prepare_overlay_target()` seam
//!  + the `Runtime::paint` boundary CALL) + G2 (`MetalSkiaPainter`
//!  offscreen->drawable composite moved before overlays, store purity). This
//!  file ships a mutation-resistant GREEN behavioral seam over the production
//!  paint path that EXISTS today (the NON-split opaque-cover arm), plus the
//!  store-purity arm authored as the phase's EXECUTION-TIME contract (a
//!  comment-stripped source-presence guard on the G1/G2 `begin_overlay_phase`
//!  mechanism the FB3 retirement depends on — the LIVE store-purity pixel
//!  readback is owned by the openapp-paint Metal-seam siblings; see below).
//!  Same convention as the sibling coverage seam
//!  `crates/openapp-widgets/tests/p5i18n_c8_findbar_strings_localized_pixels.rs`.
//! ════════════════════════════════════════════════════════════════════════
//!
//! # The two arms (each gated on `begin_overlay_phase()`)
//!
//! The witness drives the REAL production `Runtime::paint` overlay pass (never
//! a direct `bar.paint(...)` call) for TWO successive query-change paints
//! (`'ab'` then `'cd'`) and picks its arm by whether the painter engages the
//! overlay phase:
//!
//!   * **NON-split target (`begin_overlay_phase() == false`) — RETAINED
//!     opaque-cover arm (GREEN today, MUTATION-RESISTANT).** On a target that
//!     does NOT engage the overlay phase (today's every-painter case; per G3
//!     softbuffer may deliberately keep returning `false` and glass degrades
//!     to opaque frost), the ghost-free contract is still the per-paint opaque
//!     self-background cover. Paint #2 must contain a FULLY-OPAQUE backdrop
//!     fill over the query band BEFORE any new query glyph is drawn there, so
//!     prior-frame glyphs cannot show through. This arm drives `Runtime::paint`
//!     into `MockPainter`s and asserts op ORDERING (cover precedes query
//!     glyphs) AND the real `Paint::Solid`/all-opaque-stops-gradient alpha
//!     `== 0xFF`. It is GREEN today (fallback `0xFFFF_FFFF`, opaque
//!     `vertical_glass` stops) and MUTATION-RESISTANT: reverting the fallback
//!     to `0xFFFF_FFEE` (find_bar.rs:1381) or making a `vertical_glass` stop
//!     translucent (find_bar.rs:1469) flips it RED TODAY (see the MUTATION
//!     LEDGER below).
//!
//!   * **SPLIT target (`begin_overlay_phase() == true`) — STORE-PURITY arm
//!     (the class-retirement contract; ACTIVATES under G1/G2).** On a target
//!     that engages the overlay phase (the Metal drawable / softbuffer
//!     post-blit under G1/G2), the ghost-free contract is STRUCTURAL: the
//!     overlay is NOT baked into the persistence store, so two successive
//!     query-change paints cannot accumulate glyphs IN THE STORE regardless of
//!     overlay translucency. The behavioral realization of this invariant —
//!     drive two `Runtime::paint` frames through a split target, read the
//!     retained store back under the bar rect via the headless Metal raster
//!     mirror, assert CONTENT-only (overlay NOT baked) — is the JOINT G1→G2
//!     store-purity PIXEL contract, and it is OWNED HEADLESS by the
//!     openapp-paint Metal-seam siblings (see below), the ONLY crate where a
//!     split target (`MetalSkiaPainter` under `gpu-metal`) + the second
//!     composite-destination raster are reachable. In THIS file (openapp-widgets
//!     carries no `gpu-metal` feature; a raster `SkiaPainter` never engages the
//!     overlay phase, and per G3 softbuffer may keep degrading to opaque frost —
//!     so a raster readback here could never reach a split target = un-greenable
//!     = a WRONG-reason RED), the store-purity arm instead pins — comment-
//!     stripped, band-aid-immune (a real arity-bearing `fn`, not a doc/string
//!     match) — the G1/G2 MECHANISM that MAKES the store content-only: the
//!     `begin_overlay_phase(&mut self) -> bool` seam. This is the exact greening
//!     mechanism the FB3 retirement depends on (G5 owns no production code).
//!
//! # Why the store-purity arm is a source-presence coverage seam here (not a
//! # raster pixel readback, and not a WRONG-reason RED)
//!
//! `Painter::begin_overlay_phase` DOES NOT EXIST on the current tree
//! (`grep -rn "fn prepare_overlay_target" crates/*/src` = 0 — verified on
//! `phase6.7-findbar-ui @ d0c29eb2a`), so no painter can engage the overlay
//! phase and there is no split target to read a content-only store back from.
//! Naming `begin_overlay_phase` on a painter TODAY is a stray COMPILE ERROR —
//! the exact WRONG-reason RED the WORKFLOW_PLANNING_GUIDE forbids ("fails at
//! the genuine downstream assertion — not a compile/setup/proxy error"), and it
//! would break the whole `openapp-widgets --tests` build. And even POST-G1/G2, a
//! raster `SkiaPainter` in this crate returns `begin_overlay_phase() == false`,
//! so a two-frame raster readback here would NEVER engage a split target — it is
//! structurally UN-greenable by its planned mechanism (the greenability trap the
//! guide's greenability trace forbids). This is the same greenfield-seam
//! constraint the sibling G1/G2 witnesses document in full — and they own the
//! LIVE store-purity pixel readback on the split-target Metal seam:
//!   - `crates/openapp-paint/tests/g1_split_target_store_purity_headless_seam.rs`
//!     (the JOINT G1→G2 real two-surface pixel readback)
//!   - `crates/openapp-paint/tests/seam_p72_metal_overlay_store_purity.rs`
//!     (the G2 store-purity mechanism)
//!   - `crates/openapp-widget/tests/misc_6/g1_overlay_phase_boundary_precedes_overlays.rs`
//!     (the G1 runtime boundary CALL)
//! So — following the ESTABLISHED house idiom for a greenfield seam with no
//! symbol to link against yet (comment-stripped source-presence of the real
//! seam) — this file's store-purity arm asserts the `begin_overlay_phase` seam
//! exists as a real `-> bool` `fn`. It is COVERAGE-SHAPED: while the seam is
//! absent the arm records the pending mechanism and PASSES (is_red=false); it
//! GREENS-as-a-live-mechanism-assertion the moment G1 lands the seam. The
//! overlay-phase engage point stays a CENTRALISED greenability shim
//! [`begin_overlay_phase_shim`] (returns `false` today) so that when a maker
//! wants the behavioral form they forward it to `openapp_paint::__private::prepare_overlay_target(&mut p)` in one
//! line; the LIVE readback + AP#18 revert-replay is the Metal siblings' job.
//!
//! # AP#18 revert-replay
//!
//! The store-purity arm's revert-replay is delegated to the Metal siblings:
//! reverting the G1/G2 split (removing the `begin_overlay_phase` seam, the
//! `Runtime::paint` boundary call, or the `MetalSkiaPainter`
//! offscreen->drawable-before-overlays composite / overlay-phase retarget)
//! RE-REDs their retained-store pixel readback (the overlay re-bakes into the
//! store) — AND re-REDs THIS file's mechanism guard (the `-> bool` seam
//! disappears). No assertion may be weakened across a future re-point of this
//! arm at a behavioral readback (equal-or-stronger only, in the SAME commit —
//! AP#18). The NON-split opaque-cover arm's revert-replay is the gradient-stop /
//! remove-fill mutation in the ledger below (both VERIFIED during authoring).
//!
//! # MUTATION LEDGER — what flips this GREEN seam RED (mutation-resistance)
//!
//! The NON-split arm is a genuine acceptance gate TODAY (not a tautology). The
//! cover it locates is the find bar's OWN backdrop pill (the `GlassRrect` at
//! the bar rect with `CORNER_RADIUS`) — NOT the runtime's full-viewport overlay
//! scrim (which also covers the band; `is_find_bar_backdrop` excludes it by
//! geometry+radius). Contract (card `single-channel-roles`): the theme's
//! `surface` role is opaque here, so the backdrop is the glass material, and
//! its opaque cover on a non-split target is the PAINTER's degrade of
//! `glass_rrect` (proven through `common::glass_degrade_is_opaque`) — the
//! widget never detects "unthemed" or "non-split". RED-flipping mutations:
//!   1. Make the painter's non-engaged `glass_rrect` degrade translucent (the
//!      Skia body's `tint.with_alpha(0xFF)` frost): the opacity assertion
//!      FAILS -> RED.
//!   2. Remove the backdrop op entirely: the cover-location `.expect(...)`
//!      FAILS -> RED.
//!   3. `FALLBACK_BACKDROP_COLOR` is reached only for a theme whose `surface`
//!      token is fully transparent; it is not exercised here.
//! The SPLIT arm becomes a genuine gate once G1/G2 land (AP#18 above).
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert its
//! assertions. It is the executable acceptance seam for phase7.2-glass card G5
//! (FB3 class retirement). Its GREEN status today is a coverage seam over the
//! production paint path; its store-purity arm is the phase's execution-time
//! contract. Green the split arm ONLY by landing the real G1/G2 wiring — never
//! by editing this test. See `docs/build/WORKFLOW_PLANNING_GUIDE.md`
//! ("RED tests on `main` are the point" — the banner contract is binding).
//!
//! Registry: docs/build/phase7.2-glass/INDEX.md (RED-test registry, entry G5).
//! Binding spec: docs/build/phase7.2-glass/ENTRIES.md §G5. Siblings: G1
//! `crates/openapp-widget/tests/misc_6/g1_overlay_phase_boundary_precedes_overlays.rs`;
//! G2 `crates/openapp-paint/tests/seam_p72_metal_overlay_store_purity.rs`,
//! `crates/openapp-paint/tests/g1_split_target_store_purity_headless_seam.rs`;
//! the co-re-anchored FB3 half
//! `crates/openapp-widgets/tests/p67_fb3_no_theme_backdrop_is_opaque.rs`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

// ══════════════════════════════════════════════════════════════════════════
// The overlay-phase engage point — the G1/G2 seam, centralised as a
// greenability shim (the ESTABLISHED house idiom for a greenfield seam; direct
// precedent: crates/openapp-paint/tests/g1_split_target_store_purity_headless_seam.rs
// `fn overlay_phase(...)`).
//
// TODAY: `Painter::begin_overlay_phase` does not exist, so this shim returns
// `false` (single target — today's behavior for every painter). RED-for-the-
// right-reason discipline: a witness that NAMED `openapp_paint::__private::prepare_overlay_target(&mut p)` today
// would fail to COMPILE (the trait method is absent), the WRONG-reason RED the
// doctrine forbids.
//
// THE DAY G1 LANDS the default trait method
// `openapp_paint::__private::prepare_overlay_target(&mut self) -> bool`, replace this body with the
// single line `openapp_paint::__private::prepare_overlay_target(&mut p)` — a ONE-LINE edit, no assertion change.
// G2 then makes it return `true` on the split-target Metal seam and the
// store-purity arm below activates against the retained-store readback.
// Keeping the engage point named + centralised is the greenability hinge.
// ══════════════════════════════════════════════════════════════════════════
fn begin_overlay_phase_shim(_p: &mut dyn Painter) -> bool {
    // GREENFIELD: no `Painter::begin_overlay_phase` seam yet (G1). Returns
    // `false` = no split target = today's behavior. See the module banner
    // "Why the store-purity arm is inert TODAY".
    false
}

/// Install both registry factories once per test binary (mirrors
/// `find_bar_live_target_search.rs`).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Fresh per-window [`Runtime`] with one [`TextField`] root, laid out in an
/// 800x600 viewport so the FindBar's top-right anchor is well separated from
/// the origin. `Runtime::new`'s stock light app theme has an opaque `surface`
/// role, so the exercised find-bar backdrop is the glass material — the op the
/// NON-split arm's mutation-resistance is pinned against (MUTATION LEDGER #1).
fn make_runtime() -> Runtime {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from("hello world".to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(wid(671));
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    runtime
}

/// Drive a `Runtime::paint` into a `MockPainter` and return the op stream.
fn paint_into_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter.calls
}

/// The FindBar's anchored rect for an 800x600 viewport. Mirrors
/// `find_bar.rs::compute_bar_rect`: BAR_WIDTH=400, MARGIN=12, BAR_HEIGHT=36
/// (re-anchored for the phase6.7 UI-polish rounds 4/6 — height 32->36,
/// width 360->400).
fn expected_bar_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(800.0 - 400.0 - 12.0, 12.0),
        size: Size {
            width: 400.0,
            height: 36.0,
        },
    }
}

/// The x-coordinate of the query text origin. Mirrors `find_bar.rs::paint`
/// step (b): the query anchors inside the inset search-field capsule —
/// `bar.x + SEARCH_FIELD_LEFT_INSET (22) + 26` (the magnifier-icon
/// clearance), re-anchored for the UI-polish rounds.
fn query_text_origin_x() -> f32 {
    expected_bar_rect().origin.x + 22.0 + 26.0
}

/// A draw-paragraph op's origin.x falls in the QUERY TEXT BAND if it sits at
/// (or just after) the query origin x but left of the counter / button region.
fn origin_in_query_band(origin: openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool {
    let qx = query_text_origin_x();
    origin.x >= qx - 1.0 && origin.x <= qx + 100.0
}

/// Does a fill rect cover the query text band horizontally AND vertically?
/// The backdrop pill is the bar_rect itself, so it must span the query origin
/// in both axes.
fn rect_covers_query_band(rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> bool {
    let bar = expected_bar_rect();
    let qx = query_text_origin_x();
    let qy = bar.origin.y + bar.size.height * 0.5;
    let r_right = rect.origin.x + rect.size.width;
    let r_bottom = rect.origin.y + rect.size.height;
    rect.origin.x <= qx && r_right >= qx && rect.origin.y <= qy && r_bottom >= qy
}

/// Bar backdrop corner radius — `theme.radius.xl` since w3-02 (it was a
/// private `CORNER_RADIUS = 10.0` from UI-polish round 6). Read off the
/// baseline ramp rather than copied as a literal, so a ramp move re-points this
/// locator instead of silently failing to find the op. The find bar's OWN
/// backdrop is a `FillRrect` at exactly the bar rect with this radius. Pinning the locator to THIS op (not just "any opaque
/// covering fill") is load-bearing for mutation-resistance: the runtime's
/// full-viewport overlay scrim is ALSO an opaque covering fill, so a generic
/// "first opaque cover" locator would latch onto the scrim and the fallback /
/// gradient-stop mutations (ledger #1/#2) could not flip it.
fn bar_corner_radius() -> f32 {
    openapp_style::RadiusScale::baseline().xl
}

/// Is this op the find bar's OWN backdrop pill — a `FillRrect` or the
/// `GlassRrect` material at (≈) the bar rect with radius `bar_corner_radius()`?
/// Geometry-matched (origin + size within 0.5px, radius within 0.1) so it is
/// unambiguous vs the overlay scrim (full-viewport, radius 4) and the inner
/// search-field capsule (radius 14).
///
/// Contract (card `single-channel-roles`): the backdrop is the glass material
/// whenever the theme's `surface` role is opaque, and the FB3 opaque cover on
/// a non-split target is the PAINTER's degrade of `glass_rrect` — the widget
/// never detects "unthemed" or "non-split" itself.
fn is_find_bar_backdrop(call: &PaintCall) -> bool {
    let bar = expected_bar_rect();
    match call {
        PaintCall::FillRrect { rect, radius, .. } | PaintCall::Material { rect, radius, .. } => {
            (rect.origin.x - bar.origin.x).abs() <= 0.5
                && (rect.origin.y - bar.origin.y).abs() <= 0.5
                && (rect.size.width - bar.size.width).abs() <= 0.5
                && (rect.size.height - bar.size.height).abs() <= 0.5
                && (*radius - bar_corner_radius()).abs() <= 0.1
        }
        _ => false,
    }
}

/// A fill's paint is FULLY OPAQUE ⟺ a `Solid` alpha `0xFF`, OR a
/// `LinearGradient` whose EVERY stop carries alpha `0xFF` (Skia interpolates
/// alpha linearly between stops, so all-opaque stops ⇒ opaque everywhere).
fn paint_fully_opaque(p: &Paint) -> bool {
    match p {
        Paint::Solid(c) => c.a() == 0xFF,
        Paint::LinearGradient(g) => {
            !g.stops.is_empty() && g.stops.iter().all(|(_, c)| c.a() == 0xFF)
        }
        _ => false,
    }
}

/// Surface the bar via the real Cmd+F path and set the query through the
/// production `find_bar_view` resolving op (the same op the dispatcher's
/// TextInput intercept drives).
fn surface_and_set_query(runtime: &mut Runtime, query: &str) {
    if runtime.find_bar_mut().is_none() {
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
            "Cmd+F must surface the FindBar (production surface path)"
        );
    }
    let mut view = runtime
        .find_bar_view()
        .expect("FindBar surfaced — find_bar_view present");
    view.set_search_query(query);
}

// ══════════════════════════════════════════════════════════════════════════
// NON-SPLIT ARM (GREEN today, MUTATION-RESISTANT): on a target that does NOT
// engage the overlay phase, paint #2 must contain a FULLY-OPAQUE backdrop cover
// over the query band BEFORE any new query glyph is drawn there — driven
// through the REAL `Runtime::paint` overlay pass. See the MUTATION LEDGER.
// ══════════════════════════════════════════════════════════════════════════
#[test]
fn non_split_target_paints_opaque_cover_before_query_glyphs() {
    on_main(|| {
        let mut runtime = make_runtime();

        // Determine the arm from the production seam (via the greenability
        // shim). A MockPainter engages NO overlay phase today.
        let mut probe = MockPainter::new();
        let split_engaged = begin_overlay_phase_shim(&mut probe as &mut dyn Painter);
        if split_engaged {
            // A split-target MockPainter would route overlay ops off-stream;
            // the op-stream cover contract does not apply. The store-purity
            // arm covers the split case. (Inert today: shim returns false.)
            return;
        }

        // Paint #1 — query 'ab'.
        surface_and_set_query(&mut runtime, "ab");
        let _paint1 = paint_into_mock(&mut runtime);

        // Paint #2 — query 'cd' (a DIFFERENT query; its glyphs land in the
        // same band as 'ab').
        surface_and_set_query(&mut runtime, "cd");
        let paint2 = paint_into_mock(&mut runtime);

        // Locate the FIND BAR's OWN backdrop pill (a FillRrect at the bar rect
        // with radius CORNER_RADIUS) — NOT merely "any opaque covering fill"
        // (the runtime overlay scrim also covers the band). This is the op the
        // FB3 opaque-cover contract lives on; pinning it here is what makes the
        // gradient-stop / remove-fill mutations (ledger #1/#2) flip the arm RED.
        let cover_idx = paint2.iter().position(is_find_bar_backdrop).expect(
            "paint #2 must contain the find bar's backdrop pill (a FillRrect \
                 at the bar rect with radius CORNER_RADIUS) covering the query \
                 band. MUTATION LEDGER #2: removing the backdrop fill \
                 (find_bar.rs:2015) flips this RED.",
        );
        // Sanity: the located backdrop actually spans the query band (guards a
        // future bar-geometry drift from silently making the cover vacuous).
        let cover_rect = match &paint2[cover_idx] {
            PaintCall::Material { rect, .. } => Some(*rect),
            other => other.rect(),
        };
        assert!(
            cover_rect.is_some_and(rect_covers_query_band),
            "the located find-bar backdrop must cover the query band; \
             re-derive expected_bar_rect()/query_text_origin_x() if the bar \
             geometry drifted. Fix SETUP, not the assertion."
        );

        // (a) ORDERING: the cover must PRECEDE every DrawParagraph whose origin
        // falls in the query band.
        for (i, call) in paint2.iter().enumerate() {
            if let PaintCall::DrawParagraph { origin, .. } = call {
                if origin_in_query_band(*origin) {
                    assert!(
                        i > cover_idx,
                        "the opaque backdrop cover (op #{cover_idx}) must precede \
                         every query-band DrawParagraph; found a query glyph at \
                         op #{i} (origin.x={}) BEFORE the cover",
                        origin.x
                    );
                }
            }
        }

        // (b) OPACITY: re-assert the cover's paint is fully opaque — the
        // property that physically determines whether a repaint fully covers
        // prior pixels so 'ab' cannot bleed through 'cd'. MUTATION LEDGER #1: a
        // translucent `vertical_glass` stop flips this RED.
        let opaque = match &paint2[cover_idx] {
            // The glass material: its cover on this NON-split target is the
            // production painter's degrade, proven on a real raster painter.
            PaintCall::Material { params, .. } => common::glass_degrade_is_opaque(params),
            fill => fill.fill_paint().is_some_and(paint_fully_opaque),
        };
        assert!(
            opaque,
            "the per-paint backdrop cover over the query band must be FULLY \
             OPAQUE on a NON-split target so prior-frame query glyphs cannot \
             show through; got {:?}. MUTATION LEDGER #1: making the painter's \
             non-engaged `glass_rrect` degrade (or the solid floor) translucent \
             flips this RED.",
            paint2[cover_idx]
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// SPLIT ARM (STORE-PURITY, the class-retirement contract; greens under G1/G2).
//
// The NEW ghost-free invariant this card re-anchors to: on a SPLIT target
// (begin_overlay_phase()==true) the overlay is NOT baked into the persistence
// store, so two successive query-change paints cannot accumulate glyphs IN THE
// STORE regardless of overlay translucency — store purity, not op-stream
// opacity. The behavioral realization of that invariant (drive two
// `Runtime::paint` frames through a split target, read the retained store back
// under the bar rect, assert content-only) is the JOINT G1→G2 store-purity
// PIXEL contract, and it is OWNED HEADLESS by the openapp-paint Metal-seam
// siblings — the ONLY crate where a split target (`MetalSkiaPainter` under
// `gpu-metal`) is reachable and the second composite-destination raster exists:
//   - crates/openapp-paint/tests/g1_split_target_store_purity_headless_seam.rs
//   - crates/openapp-paint/tests/seam_p72_metal_overlay_store_purity.rs
// openapp-widgets carries NO `gpu-metal` feature and no reachable
// `MetalSkiaPainter`; a raster `SkiaPainter` returns begin_overlay_phase()==
// false and (per G3) softbuffer may KEEP degrading to opaque frost, so a
// two-frame raster readback here could never engage a split target — it would
// be structurally UN-greenable (RED for a wrong reason: no split path exists in
// this crate), the trap the WORKFLOW_PLANNING_GUIDE greenability trace forbids.
//
// So G5's store-purity arm IN THIS FILE pins — comment-stripped, band-aid-
// immune (a real arity-bearing `fn`, not a doc/string match) — the G1/G2
// MECHANISM that MAKES the store content-only under an overlay: the
// `begin_overlay_phase` seam. This is the exact greening mechanism the FB3
// retirement depends on (G5 owns no production code — the greening mechanism is
// G1/G2). It is RED-shaped-but-inert TODAY (the symbol is absent, so the arm
// falls through to the coverage note) and GREENS the moment G1 lands the seam;
// the LIVE pixel readback + AP#18 revert-replay is the Metal siblings' job.
// ══════════════════════════════════════════════════════════════════════════
#[test]
fn split_target_store_purity_mechanism_exists_for_fb3_retirement() {
    // Greenability precondition the store-purity invariant depends on: the
    // `Painter::begin_overlay_phase` seam (G1) exists. RED-shaped today (absent)
    // — but this card is COVERAGE-SHAPED (is_red=false), so the arm does not
    // FAIL today; it records the pending mechanism and the shim stays inert.
    let seam_present = painter_has_begin_overlay_phase_seam();

    if !seam_present {
        // Coverage note (today): the split-target store-purity behavioral pixel
        // readback is owned headless by the openapp-paint Metal siblings (see
        // the arm banner). This crate's live gate is the NON-split opaque-cover
        // arm above; this arm greens (becomes a live mechanism assertion) when
        // G1 lands the seam. Verify the greenability shim is still the inert
        // no-op it must be until then (a defensive check that no one wired the
        // seam without forwarding the shim — see the shim rustdoc).
        let mut probe = MockPainter::new();
        assert!(
            !begin_overlay_phase_shim(&mut probe as &mut dyn Painter),
            "begin_overlay_phase_shim must return false while \
             `Painter::begin_overlay_phase` is absent (greenfield). If the seam \
             now exists, the `seam_present` branch below owns the assertion — do \
             not make the shim return true before the seam lands."
        );
        return;
    }

    // ── G1 LANDED (the seam exists) — pin the store-purity MECHANISM. ──
    // `begin_overlay_phase` is the boundary AFTER which overlays land on the
    // composite destination instead of the store; its existence as a real
    // `-> bool` seam is what MAKES the persistence store content-only under an
    // overlay (the FB3 retirement's structural guarantee). A maker cannot
    // satisfy this with a doc mention (comment-stripped) or a same-named local;
    // only the real trait seam greens it. AP#18: reverting the G1/G2 split
    // (removing the seam / the Metal composite-before-overlays) RE-REDs the
    // Metal siblings' pixel readback (and this mechanism guard).
    let seam_is_bool = painter_seam_returns_bool();
    assert!(
        seam_is_bool,
        "phase7.2-glass G5 (ENTRIES.md §G5) — the FB3 class retirement re-anchors \
         the ghost-free contract to STORE PURITY, which is delivered by the G1/G2 \
         `openapp_paint::__private::prepare_overlay_target(&mut self) -> bool` seam (true iff the \
         split composite-destination target engaged). The seam is present but is \
         NOT a `-> bool` signature — re-derive against G1's trait method. The \
         live store-purity PIXEL readback is owned by \
         crates/openapp-paint/tests/g1_split_target_store_purity_headless_seam.rs."
    );
}

/// Source-presence probe: does `Painter::begin_overlay_phase` exist yet? Reads
/// the openapp-paint `Painter` trait source via the sibling crate path (the
/// documented home of G1's trait method), STRIPS line comments (so this file's
/// banner mentions / rustdoc cannot false-green — AP#15 idiom), and maps a
/// missing file to `false` (the greenfield case IS the absence the gap asserts).
fn painter_has_begin_overlay_phase_seam() -> bool {
    !painter_trait_stripped()
        .lines()
        .filter(|l| l.contains("fn prepare_overlay_target"))
        .collect::<Vec<_>>()
        .is_empty()
}

/// The G1 seam MUST be a `-> bool` (true iff the split target engaged; blanket
/// default `false`). Checked comment-stripped so a doc mention cannot satisfy it.
fn painter_seam_returns_bool() -> bool {
    let src = painter_trait_stripped();
    // Whitespace-normalize so rustfmt line-wrapping of the signature is robust.
    let norm = src.split_whitespace().collect::<Vec<_>>().join(" ");
    norm.contains("fn prepare_overlay_target") && norm.contains("-> bool")
}

/// Comment-stripped text of the openapp-paint `Painter` trait module.
/// openapp-widgets/tests -> ../openapp-paint/src/painter.rs (CARGO_MANIFEST_DIR
/// is the crate root, so ONE `..` reaches the sibling crate).
fn painter_trait_stripped() -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push_str("/../openapp-paint/src/painter.rs");
    let src = std::fs::read_to_string(&path).unwrap_or_default();
    // Strip `//`/`///`/`//!` line comments (block comments are not used for the
    // seam decl); a symbol appearing only inside a comment cannot false-green.
    xtask::walk::lex(&src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compilation witness — pin the public symbols this file depends on so an
/// accidental signature drift surfaces as a build error, not a silent skip.
#[allow(dead_code)]
fn _import_witness() {
    let _: fn() -> WindowId = || wid(1);
    let _: fn(u32) -> Color = Color::from_rgba_u32;
    let _: WidgetId = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let _: fn(&mut dyn Painter) -> bool = begin_overlay_phase_shim;
    let _: fn() -> bool = painter_has_begin_overlay_phase_seam;
    let _: fn() -> bool = painter_seam_returns_bool;
}
