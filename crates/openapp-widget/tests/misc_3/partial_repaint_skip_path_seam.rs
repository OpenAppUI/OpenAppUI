//! **Phase 4.9 — P4.9.10 gap pr-4: partial-repaint skip path —
//! D5 reachability (drive it, OR pin it disabled).**
//!
//! The whole partial-repaint skip path is behind
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1` (`runtime.rs:5297`), set by
//! ZERO test files. At the v0.1 default the runtime zeroes `damage_rect`
//! (`:5372-5374`) so every widget paints; the multi-clip + clear-under-
//! clip + per-widget `skip_self` NEVER run through `Runtime::paint`.
//! Per D5 this card establishes reachability FIRST:
//!
//! - **Arm A — default-OFF is witnessed honest.** With the env var
//!   UNSET, two back-to-back frames over a persistent surface are
//!   byte-identical (every widget repaints; the
//!   `seam_temporal_first_frame_matches_steady_state` contract holds),
//!   AND a clean widget OUTSIDE a dirtied region is STILL repainted (no
//!   skip). This pins the documented v0.1 default as the truth.
//! - **Arm B — engaged path actually skips/clips.** With the env var
//!   SET, a frame with exactly one dirtied widget applies the multi-clip
//!   and a clean widget outside the damage rect retains the PRIOR
//!   frame's content (cross-frame persistence) — observed via real-Skia
//!   readback over a surface that is NOT cleared between frames.
//!
//! # Env-var hygiene
//!
//! Both arms run in ONE `#[test]` fn (sequential within this binary's
//! test harness) so the process-scoped `set_var` / `remove_var` cannot
//! leak across parallel test fns. The gate reads the var per frame at
//! the call site (`runtime.rs:5297`) so a process-scoped set is
//! sufficient. The var is restored before the fn returns.
//!
//! # RED-on-disk-first (AP#15)
//!
//! Arm A is GREEN-on-landing (pins today's default). Arm B is
//! RED-on-disk-first IF the engaged path is broken — it drives a path NO
//! test has ever run, so a latent skip/clip bug surfaces as RED before
//! any "partial repaint works" claim.
//!
//! # Truth-bomb (D5/D8)
//!
//! If Arm B reveals the engaged skip/clip path is genuinely
//! broken/unreachable through `Runtime::paint` at v0.1, the residual is
//! pinned as an honestly-RED diagnostic labelled
//! `[Phase 4.9 — partial-repaint engaged path disabled-by-default; v0.2
//! lifts the flag]` (mirroring the `runtime.rs:5291-5293` v0.2 note) —
//! never `#[ignore]`'d. The verdict is recorded either way.
//!
//! # SEAM-TEST-TAXONOMY kinds: diagnostic (the reachability verdict) +
//! mechanism-witness (the engaged-path multi-clip drive).

// XPLAT WITNESS (Phase 4.10 de-risk). The strong reachability witness
// below reads REAL Skia pixels off a persistent raster surface, which is
// the canonical macOS-only path in this workspace (the raster backend +
// `read_pixels` round-trip is exercised under `target_os = "macos"`).
// Pre-fix, the ENTIRE file was `#![cfg(target_os = "macos")]`, so on a
// non-macOS CI runner the engaged partial-repaint path had ZERO real
// assertions — the engaged multi-clip + per-widget `skip_self` short-
// circuit went totally unobserved off-macOS. The fix splits the file
// into two cfg arms:
//
//   * `#[cfg(target_os = "macos")] mod macos_pixel_witness` — the strong
//     witness (unchanged): cross-frame PIXEL persistence proves a clean
//     widget outside the damage rect retained the prior frame's content.
//   * `#[cfg(not(target_os = "macos"))] mod xplat_recording_witness` —
//     a recording-`Painter` witness that asserts the SAME engaged
//     behavior structurally (the runtime applies `clip_to_damage_rects`
//     AND the off-damage leaf's `fill_rect` tag is suppressed by
//     `skip_self`), so non-macOS runners get a REAL engaged-path
//     assertion rather than silently nothing. This mirrors the
//     recording-`Painter` approach in
//     `seam_p4_10_19_partial-repaint-engaged-coverage.rs` (`MockPainter`'s
//     `damage_clips` channel witnesses the engaged clip).
//
// Each arm carries its OWN `#[cfg(...)]` gate so neither's fixtures trip
// dead-code warnings on the other platform: every shared item below is
// `#[cfg(target_os = "macos")]`-gated (the pixel witness owns them), and
// the non-macOS recording-`Painter` witness lives in a fully self-
// contained `#[cfg(not(target_os = "macos"))]` module at the bottom of
// this file with its own imports + fixtures.
#![deny(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton worker ──────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────
//
// A leaf that paints a SOLID color signal across its bounds. The color
// is signal-driven so a write both (a) dirties the leaf (PaintOnly) and
// (b) changes the pixels it paints — the dirtied region.

struct ColorLeaf {
    color: Signal<Color>,
    size: Size,
}
impl ColorLeaf {
    fn new(color: Color, w: f32, h: f32) -> Self {
        Self {
            color: Signal::new(color),
            size: Size {
                width: w,
                height: h,
            },
        }
    }
}
impl Renderable for ColorLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Reading the color signal in paint() registers a PaintOnly edge.
        // Paint across the widget's runtime-assigned bounds (the rect the
        // Root's structural_placement placed it at).
        let c = self.color.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(c));
    }
}
impl Widget for ColorLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ColorLeaf"
    }
}

/// Root that places its two children at EXPLICIT, disjoint screen rects
/// via the `structural_placement` post-solve hook (P4.15.14-a2 — the
/// ADR §(e) successor to the retired `__lay_out_children` Vec). Explicit
/// placement is the robust path to disjoint child bounds (the default
/// flex stacks children at origin). Carries a fixed Px/Px Style so the
/// ancestor dirty-cascade stops here (`ancestor_intrinsic_dep_check`).
struct Root {
    sizing: LayoutStyle,
    child_rects: Vec<Rect>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(children: Vec<Box<dyn Widget>>, rects: Vec<Rect>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            child_rects: rects,
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // The SAME explicit, disjoint parent-local rects the retired
        // `__lay_out_children` override returned — the connected solve
        // commits them as the children's `WidgetBounds`, giving disjoint,
        // fully-controlled regions.
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.child_rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

// Colors for the two leaves.
const A_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // leaf A (will be dirtied)
const A_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // leaf A after recolor
const B_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF); // leaf B (clean)

/// Read a (w,h,rgba) snapshot from a SkiaPainter surface by draining,
/// reading, and rebuilding it. Returns the painter rebuilt over the
/// SAME surface (NOT cleared) so cross-frame persistence holds.
fn snapshot_and_keep(
    painter: openapp_paint::SkiaPainter<'static>,
) -> (Vec<u8>, openapp_paint::SkiaPainter<'static>) {
    let mut surface =
        openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
    let row_bytes = (W as usize) * 4;
    let mut rgba = vec![0u8; (H as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (W, H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
    assert!(ok, "read_pixels failed");
    let painter = openapp_paint::test_support::build_test_painter(surface);
    (rgba, painter)
}

fn px(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize) * (W as usize) * 4 + (x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

/// Build the runtime + two leaves; returns `(runtime, leaf_a_color_signal,
/// leaf_a_id, leaf_b_id)`. Leaf A is at the LEFT, leaf B at the RIGHT, in
/// disjoint regions so a dirtied A leaves B outside the damage rect.
fn build() -> (Runtime, Signal<Color>, WidgetId, WidgetId) {
    let leaf_a = ColorLeaf::new(A_COLOR, 80.0, 80.0);
    let a_signal = leaf_a.color.clone();
    let leaf_b = ColorLeaf::new(B_COLOR, 80.0, 80.0);
    // Explicit disjoint placement: A at [20..100]×[60..140], B at
    // [280..360]×[60..140]. A's damage rect [20..100] never reaches B.
    let rects = vec![
        Rect::new(20.0, 60.0, 80.0, 80.0),
        Rect::new(280.0, 60.0, 80.0, 80.0),
    ];

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let root = Root::new(vec![Box::new(leaf_a), Box::new(leaf_b)], rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut kids: Vec<WidgetId> = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    (runtime, a_signal, kids[0], kids[1])
}

/// A point inside leaf B's region (the clean leaf, outside leaf A's
/// damage). Used to witness persistence/repaint.
const B_PROBE: (u32, u32) = (300, 90);
/// A point inside leaf A's region (the dirtied leaf).
const A_PROBE: (u32, u32) = (40, 90);

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=partial-repaint-D5-reachability-armA-default-off-armB-engaged
#[test]
#[allow(unsafe_code)]
fn partial_repaint_skip_path_reachability() {
    on_main(|| {
        // Guard: capture + restore the env var around BOTH arms.
        let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();

        // ══════════════════════════════════════════════════════════════
        // ARM A — default-OFF is honest. Env explicitly "0" → every widget
        // paints; a clean widget is repainted even when a sibling is
        // dirtied; two unchanged frames are byte-identical. The
        // partial-repaint default is now ON, so OFF must be EXPLICIT ("0"),
        // not an unset (which would now ENGAGE the flag).
        // ══════════════════════════════════════════════════════════════
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe {
            openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "0")
        };
        {
            let scope = SignalScope::new();
            scope.run(|| {
                let (mut runtime, a_signal, _a_id, _b_id) = build();

                // Persistent surface (NOT cleared between frames) so we
                // can observe whether B is repainted vs persisted.
                let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                let mut surface =
                    skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                surface
                    .canvas()
                    .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
                let mut painter = openapp_paint::test_support::build_test_painter(surface);

                // Frame 1.
                runtime.layout(VIEWPORT);
                runtime.paint(&mut painter);
                let (f1, p) = snapshot_and_keep(painter);
                painter = p;

                // Both leaves painted.
                assert!(
                    rgb_within(
                        px(&f1, A_PROBE.0, A_PROBE.1),
                        [A_COLOR.r(), A_COLOR.g(), A_COLOR.b(), 0xFF],
                        3
                    ),
                    "Arm A frame1: leaf A must paint its color; got {:?}",
                    px(&f1, A_PROBE.0, A_PROBE.1)
                );
                assert!(
                    rgb_within(
                        px(&f1, B_PROBE.0, B_PROBE.1),
                        [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF],
                        3
                    ),
                    "Arm A frame1: leaf B must paint its color; got {:?}",
                    px(&f1, B_PROBE.0, B_PROBE.1)
                );

                // Now MANUALLY OVERWRITE leaf B's region with a sentinel
                // (gray) directly on the canvas, WITHOUT going through the
                // widget. If Arm A repaints every widget next frame, B's
                // pixels return to B_COLOR (overwriting the sentinel). If
                // partial repaint were engaged + B skipped, the sentinel
                // would persist.
                {
                    painter.fill_rect(
                        openapp_geo::space::Rect::new(280.0, 60.0, 80.0, 80.0),
                        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
                    );
                }

                // Dirty ONLY leaf A (recolor). Frame 2.
                a_signal.set(A_COLOR_2);
                let _ = runtime.flush_signals();
                runtime.layout(VIEWPORT);
                runtime.paint(&mut painter);
                let (f2, p) = snapshot_and_keep(painter);
                painter = p;
                let _ = &painter;

                // Arm A assertion 1: leaf A's region reflects the new color.
                assert!(
                    rgb_within(
                        px(&f2, A_PROBE.0, A_PROBE.1),
                        [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF],
                        3
                    ),
                    "Arm A frame2: dirtied leaf A must show the new color; got {:?}",
                    px(&f2, A_PROBE.0, A_PROBE.1)
                );

                // Arm A assertion 2 (the load-bearing default-OFF
                // witness): the CLEAN leaf B was REPAINTED — its sentinel
                // gray was overwritten back to B_COLOR. This proves the
                // v0.1 default repaints EVERY widget (no partial skip): a
                // clean widget far from the damage rect is still painted.
                assert!(
                    rgb_within(
                        px(&f2, B_PROBE.0, B_PROBE.1),
                        [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF],
                        3
                    ),
                    "Arm A (default-OFF honest): the CLEAN leaf B must be REPAINTED at the v0.1 \
                     default (every widget paints; damage_rect is zeroed) — its sentinel-gray \
                     overwrite must be replaced by B_COLOR. got {:?}. If B kept the sentinel, the \
                     partial-repaint skip leaked on at the default (the zeroing at runtime.rs:5372 \
                     regressed).",
                    px(&f2, B_PROBE.0, B_PROBE.1)
                );
            });
        }

        // ══════════════════════════════════════════════════════════════
        // ARM B — engaged path actually skips/clips. Env SET → the
        // multi-clip + clear-under-clip engage; a clean widget OUTSIDE
        // the damage rect retains the PRIOR frame's content (cross-frame
        // persistence). RED-on-disk if the engaged path is broken.
        // ══════════════════════════════════════════════════════════════
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe {
            openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "1")
        };
        let arm_b_verdict = {
            let scope = SignalScope::new();
            scope.run(|| {
                let (mut runtime, a_signal, _a_id, _b_id) = build();

                let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                let mut surface =
                    skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                surface
                    .canvas()
                    .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
                let mut painter = openapp_paint::test_support::build_test_painter(surface);

                // Frame 1 — full paint (first frame: damage covers
                // everything dirty). Both leaves paint.
                runtime.layout(VIEWPORT);
                runtime.paint(&mut painter);
                let (f1, p) = snapshot_and_keep(painter);
                painter = p;
                let b_after_f1 = px(&f1, B_PROBE.0, B_PROBE.1);

                // Overwrite leaf B's region with a sentinel gray on the
                // PERSISTENT canvas. If the engaged skip works, the next
                // frame (dirtying ONLY A) will NOT repaint B → the
                // sentinel persists (cross-frame persistence). If the
                // engaged path silently repaints everything, B returns to
                // B_COLOR (same as Arm A) → the engaged skip did not run.
                painter.fill_rect(
                    openapp_geo::space::Rect::new(280.0, 60.0, 80.0, 80.0),
                    &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
                );

                // Dirty ONLY leaf A. Frame 2.
                a_signal.set(A_COLOR_2);
                let _ = runtime.flush_signals();
                runtime.layout(VIEWPORT);
                runtime.paint(&mut painter);
                let (f2, _p) = snapshot_and_keep(painter);

                let a_after = px(&f2, A_PROBE.0, A_PROBE.1);
                let b_after = px(&f2, B_PROBE.0, B_PROBE.1);

                let sentinel = [0x80u8, 0x80, 0x80, 0xFF];
                let a_updated = rgb_within(
                    a_after,
                    [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF],
                    4,
                );
                let b_persisted_sentinel = rgb_within(b_after, sentinel, 6);
                let b_repainted =
                    rgb_within(b_after, [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF], 4);

                eprintln!(
                    "[pr-4 Arm B] b_after_f1={b_after_f1:?} a_after={a_after:?} \
                     b_after={b_after:?} a_updated={a_updated} \
                     b_persisted_sentinel={b_persisted_sentinel} b_repainted={b_repainted}"
                );

                // The dirtied region MUST update regardless (the damage
                // clip includes leaf A).
                assert!(
                    a_updated,
                    "Arm B: the dirtied leaf A's region must update to the new color even with \
                     partial repaint engaged (the damage clip covers it); got {a_after:?}."
                );

                // The reachability verdict: did the engaged skip leave
                // the clean leaf B's prior (sentinel) content untouched?
                ArmBVerdict {
                    b_persisted_sentinel,
                    b_repainted,
                    b_after,
                }
            })
        };

        // Restore the env var.
        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe {
                openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", v)
            },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe {
                openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
            },
        }

        // ── Arm B disposition (D5/D8) ─────────────────────────────────
        if arm_b_verdict.b_persisted_sentinel {
            // GREEN GATE: the engaged path genuinely skipped the clean
            // leaf B — the sentinel persisted cross-frame. Partial
            // repaint works through Runtime::paint.
            eprintln!(
                "[pr-4 Arm B VERDICT] GREEN — the engaged partial-repaint skip path is REACHABLE \
                 through Runtime::paint: the clean leaf B outside the damage rect retained the \
                 prior frame's content (cross-frame persistence)."
            );
        } else if arm_b_verdict.b_repainted {
            // TRUTH-BOMB (D5/D8): env was set but the clean widget was
            // STILL repainted — the engaged skip did not run through
            // Runtime::paint at v0.1. Honest RED with the literal label.
            panic!(
                "[Phase 4.9 — partial-repaint engaged path disabled-by-default; v0.2 lifts the \
                 flag] pr-4 Arm B reachability verdict: with \
                 OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1 SET, the clean leaf B OUTSIDE the damage \
                 rect was STILL REPAINTED (got {:?}, expected the persisted sentinel). The \
                 engaged multi-clip + per-widget skip_self short-circuit did NOT take effect \
                 through Runtime::paint — the path is unreachable/broken at v0.1 (mirrors the \
                 runtime.rs:5291-5293 v0.2 note). This is a TRUTH-BOMB honest-RED, NOT an \
                 #[ignore]: it certifies the gap as FLAGGED, not closed.",
                arm_b_verdict.b_after
            );
        } else {
            panic!(
                "[pr-4 Arm B] inconclusive: clean leaf B is neither the persisted sentinel nor \
                 B_COLOR (got {:?}). Re-audit the probe coordinates / surface persistence.",
                arm_b_verdict.b_after
            );
        }
    });
}

struct ArmBVerdict {
    b_persisted_sentinel: bool,
    b_repainted: bool,
    b_after: [u8; 4],
}

// ── Load-bearing mutation note (AP#18 / D6) ───────────────────────────
//
// The card's named mutations:
//  - force `partial_repaint_engaged = false` unconditionally
//    (`runtime.rs:5297`) → Arm B's "clean widget skipped" assertion goes
//    RED (every widget repaints; the sentinel is overwritten).
//  - remove the `if !partial_repaint_engaged { damage_rect = None }`
//    zeroing (`runtime.rs:5372`) → Arm A's "clean widget repainted"
//    assertion goes RED (B keeps the sentinel at the v0.1 default).
// These mutations are productions-source edits we cannot apply under D1;
// the arms are constructed so that EACH mutation flips its arm's verdict
// (Arm A keys on "B repainted at default"; Arm B keys on "B persisted
// when engaged") — the env-var toggle IS the live A/B discriminator
// here, so the witness is load-bearing against both mutations by
// construction.

// ═════════════════════════════════════════════════════════════════════
// XPLAT WITNESS — non-macOS engaged-path assertion (recording Painter).
// ═════════════════════════════════════════════════════════════════════
//
// The macOS witness above reads REAL Skia pixels off a persistent raster
// surface to prove cross-frame persistence. That is the STRONG witness,
// but it is macOS-only. Pre-fix, the file's `#![cfg(target_os="macos")]`
// meant a non-macOS CI runner exercised the engaged partial-repaint path
// with ZERO assertions — the engaged multi-clip + per-widget `skip_self`
// short-circuit went totally unobserved off-macOS.
//
// This module restores a REAL engaged-path assertion off-macOS using the
// recording-`Painter` approach (the same technique as
// `seam_p4_10_19_partial-repaint-engaged-coverage.rs`): `MockPainter`
// captures `clip_to_damage_rects` (the engaged multi-clip, `damage_clips`)
// and the per-leaf `fill_rect` tags (so a skipped leaf's body leaves no
// tag).
//
// What this witnesses (env flag ON):
//   (1) the runtime applies `clip_to_damage_rects` and the recorded clip
//       INTERSECTS the dirtied leaf A's bounds (the engaged multi-clip
//       fired and covers the damage region), AND
//   (2) the clean off-damage leaf B's `fill_rect` tag is ABSENT (its
//       `paint()` body was suppressed by `skip_self`) while leaf A's tag
//       is PRESENT — the partial-region skip happened.
//
// Negative control (env flag OFF): NO `clip_to_damage_rects` fires and
// BOTH leaves' tags are present (no skip). This makes (2) non-trivial:
// leaf B's tag is present at the default and absent when engaged, so the
// engaged test is genuinely observing the skip, not vacuously passing.
//
// env hygiene: the env var is process-global and `cargo test`/nextest run
// this binary's fns as concurrent threads, so a file-local lock
// serializes the set -> paint -> unset critical section (mirrors the
// de-flake lock added to seam_p4_10_19). The lock is held across the
// whole engaged/control drive.

// Windows-port Wave 0 (build-03): this arm was `#[cfg(not(target_os = "macos"))]`
// and had NEVER compiled anywhere (missing `Stroke` import, a moved `Signal`) —
// feature-gated test rot invisible to the macOS gates. It is now unconditional:
// the recording-`Painter` witness is platform-neutral, so it runs on macOS too
// and the Windows cross-check keeps it compiling.
mod xplat_recording_witness {
    use std::num::NonZeroU64;
    use std::sync::Mutex;
    use std::sync::OnceLock;

    use openapp_geo::{Size, WidgetId};
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_paint::{Color, Paint};
    use openapp_platform::WindowId;
    use openapp_signals::{Signal, SignalRuntime, SignalScope};
    use openapp_widget::{
        PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
        TaffyStyleContribution, Widget, WidgetArena,
    };

    // ── Singleton worker (P1.1 thread-affinity routing) ────────────────
    //
    // The signal runtime enforces thread affinity (ARCH §4.3): the FIRST
    // thread in the process to touch any Signal binds the affinity, and
    // every later Signal/derived/effect access in this test binary MUST be
    // on that same thread (debug_assert in
    // `openapp-signals/src/runtime.rs`). The default `cargo test`/nextest
    // harness runs this module's `#[test]` fns on DIFFERENT harness
    // threads (test-threads=8), so driving the runtime directly on the
    // harness thread makes the second test panic on the affinity check
    // (and races the first). A single dedicated worker thread serializes
    // every `on_main` job onto ONE thread — both witness fns route through
    // it, so the affinity check always sees the same thread, AND the env
    // set/remove critical section is serialized across the two fns.
    // Mirrors the macOS pixel witness above and
    // `seam_p4_10_19_partial-repaint-engaged-coverage.rs`.

    use openapp_test_worker::on_main;

    const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

    // Per-leaf paint tags. Each leaf fills its bounds with a uniquely-
    // colored solid paint; the recorder records the fill color so the
    // witness can tell which leaves' `paint()` bodies ran. The engaged
    // `skip_self` gate suppresses the off-damage leaf's body → its tag
    // never reaches the recorder.
    const DIRTY_TAG: Color = Color::rgba(0xAA, 0x00, 0x00, 0xFF);
    const OFF_DAMAGE_TAG: Color = Color::rgba(0x00, 0x00, 0xBB, 0xFF);

    // File-local env-var serialization lock (de-flake). Process-global env
    // mutation + multi-threaded test harness → hold this across the whole
    // set -> paint -> unset critical section so the two witness fns of
    // this module never observe each other's env mutation mid-frame.
    fn engaged_env_lock() -> &'static Mutex<()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
    }

    /// The read helpers over MockPainter's damage-clip side channels (U5-13).
    trait ClipReads {
        fn any_clip_intersects(
            &self,
            r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool;
        fn tag_present(&self, tag: Color) -> bool;
    }
    impl ClipReads for MockPainter {
        fn any_clip_intersects(
            &self,
            r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool {
            // This fixture has identity window mapping. Compare native damage
            // clips against committed ink independently, without a retag or a
            // production projection that would make the oracle self-confirming.
            self.damage_rects().iter().any(|c| {
                if c.size.width <= 0.0
                    || c.size.height <= 0.0
                    || r.size.width <= 0.0
                    || r.size.height <= 0.0
                {
                    return false;
                }
                let ax0 = c.origin.x;
                let ay0 = c.origin.y;
                let ax1 = ax0 + c.size.width;
                let ay1 = ay0 + c.size.height;
                let bx0 = r.origin.x;
                let by0 = r.origin.y;
                let bx1 = bx0 + r.size.width;
                let by1 = by0 + r.size.height;
                ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
            })
        }
        fn tag_present(&self, tag: Color) -> bool {
            self.fill_rect_colors().contains(&tag)
        }
    }
    // ── Fixture widgets ────────────────────────────────────────────────

    /// The dirty leaf. Reads `color` in `paint()` ONLY (registers a
    /// PaintOnly subscription edge) so a later `color.set()` flips
    /// paint_dirty on THIS leaf only. Emits the [`DIRTY_TAG`] fill.
    struct DirtyLeaf {
        color: Signal<u32>,
    }

    impl Renderable for DirtyLeaf {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            let _ = self.color.get();
            ctx.painter.fill_rect(bounds, &Paint::Solid(DIRTY_TAG));
        }
    }

    impl Widget for DirtyLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 40.0,
                height: 40.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "DirtyLeaf"
        }
    }

    /// The off-damage leaf. No signal subscription; never becomes paint-
    /// dirty after the first frame. Emits the [`OFF_DAMAGE_TAG`] fill.
    /// Placed at disjoint bounds OUTSIDE the dirty leaf's damage region.
    struct StaticLeaf;

    impl Renderable for StaticLeaf {
        fn paint(
            &self,
            ctx: &mut PaintCtx<'_>,
            bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            ctx.painter.fill_rect(bounds, &Paint::Solid(OFF_DAMAGE_TAG));
        }
    }

    impl Widget for StaticLeaf {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 40.0,
                height: 40.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "StaticLeaf"
        }
    }

    const DIRTY_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 40.0,
                height: 40.0,
            },
        };
    const STATIC_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(120.0, 120.0),
            size: Size {
                width: 40.0,
                height: 40.0,
            },
        };

    /// Two-child root that places its leaves at FIXED, DISJOINT parent-
    /// local rects so the dirty leaf's damage region cannot intersect the
    /// off-damage leaf's bounds.
    struct TwoLeafRoot {
        dirty: Option<Box<dyn Widget>>,
        stat: Option<Box<dyn Widget>>,
        dirty_id: Option<WidgetId>,
        stat_id: Option<WidgetId>,
    }

    impl Renderable for TwoLeafRoot {
        fn paint(
            &self,
            _ctx: &mut PaintCtx<'_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
            // Root paints no tag — only the two leaves emit tags.
        }
    }

    impl Widget for TwoLeafRoot {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn type_name(&self) -> &'static str {
            "TwoLeafRoot"
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            if let Some(id) = self.dirty_id {
                out.push(id);
            }
            if let Some(id) = self.stat_id {
                out.push(id);
            }
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            if let Some(child) = self.dirty.take() {
                let (id, _h) = arena.insert_dyn(child);
                self.dirty_id = Some(id);
            }
            if let Some(child) = self.stat.take() {
                let (id, _h) = arena.insert_dyn(child);
                self.stat_id = Some(id);
            }
        }
        fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
            // P4.15.14-a2 — enroll in the post-solve structural-placement pass
            // (ADR §(e)/ruling #8: the driver-independent successor to the
            // retired `__lay_out_children` placement Vec). Children EMPTY —
            // the placement is supplied post-solve by `structural_placement`.
            Some(TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Auto,
                Vec::new(),
            ))
        }
        fn structural_placement(
            &self,
            _direction: openapp_geo::LayoutDirection,
            _cascade: &openapp_style::ComputedStyle,
            _own_solved_size: Size,
            _solved_children: &[openapp_widget::SolvedChild],
        ) -> Option<StructuralPlacement> {
            // The SAME fixed, disjoint DIRTY/STATIC parent-local rects the
            // retired `__lay_out_children` override returned, re-stamped
            // post-solve by the connected structural-placement pass.
            let mut children = Vec::new();
            if let Some(id) = self.dirty_id {
                children.push(StructuralChildPlacement::new(id, DIRTY_RECT));
            }
            if let Some(id) = self.stat_id {
                children.push(StructuralChildPlacement::new(id, STATIC_RECT));
            }
            Some(StructuralPlacement::new(children))
        }
    }

    /// Outcome of one engaged/control frame plus the fixture-sanity data
    /// the assertions consume.
    struct FrameOutcome {
        recorder: MockPainter,
        dirty_bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        dirty_widget_count: usize,
    }

    /// Build the fixture, drive a warm-up frame (flag OFF) to register the
    /// PaintOnly edge + clear dirty bits, write the dirty-leaf signal,
    /// flush, then paint a SECOND frame through a fresh `MockPainter` with
    /// the env flag toggled by `flag_on`. The env lock is held across the
    /// entire set -> paint -> unset section.
    #[allow(unsafe_code)]
    fn drive_frame(flag_on: bool) -> FrameOutcome {
        let _env_guard = engaged_env_lock()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Capture the prior process env so we restore it (not blindly unset)
        // after the frame — the partial-repaint default is now ON, so an
        // unset would re-engage the flag and leak ON into sibling tests.
        let saved = std::env::var(ENV_FLAG).ok();
        let scope = SignalScope::new();
        let outcome = scope.run(|| {
            let color = Signal::new(0xff_00_00_ffu32);

            let root = TwoLeafRoot {
                dirty: Some(Box::new(DirtyLeaf {
                    color: color.clone(),
                })),
                stat: Some(Box::new(StaticLeaf)),
                dirty_id: None,
                stat_id: None,
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(91).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);

            let viewport = Size {
                width: 200.0,
                height: 200.0,
            };

            // ── Warm-up frame: register the PaintOnly edge + clear dirty
            //    bits. Always flag-OFF so it is a plain whole-tree paint.
            //    The default is now ON, so OFF must be EXPLICIT ("0").
            runtime.layout(viewport);
            {
                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
                let mut warmup = MockPainter::new();
                runtime.paint(&mut warmup);
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                2,
                "fixture: TwoLeafRoot must register exactly two children"
            );
            let dirty_id = child_ids[0];
            let dirty_bounds = runtime
                .bounds_for_test_support()
                .get(dirty_id)
                .expect("dirty leaf must be bounded after layout");

            // Sanity: exactly one PaintOnly edge registered (the dirty leaf).
            assert_eq!(
                SignalRuntime::widget_subscription_count(dirty_id),
                1,
                "fixture: the dirty leaf must hold exactly one PaintOnly edge \
                 from its paint() body"
            );

            // Write the PaintOnly signal → flips paint_dirty on the dirty
            // leaf ONLY.
            color.set(0x00_ff_00_ffu32);
            let _ = runtime.flush_signals();

            let dirty_widget_count = {
                let mut n = 0usize;
                for id in [root_id, child_ids[0], child_ids[1]] {
                    let bits = runtime
                        .arena()
                        .dirty_bits_for(id)
                        .expect("widget must have a sidecar entry");
                    if bits.paint_dirty() {
                        n += 1;
                    }
                }
                n
            };

            // ── Observed frame, through a fresh recorder. ──
            if flag_on {
                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
            } else {
                // OFF must be EXPLICIT now that unset == ON.
                // SAFETY: nextest process-per-test; no concurrent env readers
                unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            }
            let mut recorder = MockPainter::new();
            runtime.paint(&mut recorder);

            FrameOutcome {
                recorder,
                dirty_bounds,
                dirty_widget_count,
            }
        });
        // Restore the prior process env so no flag state leaks to sibling
        // tests in this binary (critical now that the default is ON).
        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
        }
        outcome
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-engaged-path-via-recording-painter (non-macOS xplat witness: clip_to_damage_rects fires + off-damage leaf skip_self-suppressed)
    #[test]
    fn xplat_engaged_partial_repaint_clips_and_skips_off_damage_leaf() {
        on_main(|| {
            let out = drive_frame(/* flag_on = */ true);
            let rec = &out.recorder;

            // Fixture-sanity: exactly one dirty widget → single-entry
            // DamageSet → the skip assertion isolates one off-damage skip.
            assert_eq!(
                out.dirty_widget_count, 1,
                "fixture: exactly one widget (the dirty leaf) must be \
                 paint-dirty after the PaintOnly write — got {}.",
                out.dirty_widget_count
            );

            // (1) The engaged multi-clip fired AND intersects the dirty leaf.
            assert!(
                !rec.damage_rects().is_empty(),
                "xplat engaged: clip_to_damage_rects must fire under the flag \
                 — recorder saw ZERO clip rects (the engaged arm in \
                 runtime.rs did not fire)."
            );
            assert!(
                rec.any_clip_intersects(out.dirty_bounds),
                "xplat engaged: the damage clip must intersect the dirty leaf \
                 rect {:?}; recorded clip rects = {:?}",
                out.dirty_bounds,
                rec.damage_rects()
            );

            // (2) The off-damage leaf's paint() body is skipped (skip_self):
            //     dirty-leaf tag PRESENT, off-damage tag ABSENT.
            assert!(
                rec.tag_present(DIRTY_TAG),
                "xplat engaged: the dirty leaf (inside damage) must paint — \
                 its tag is absent. Recorded fills = {:?}",
                rec.fill_rect_colors()
            );
            assert!(
                !rec.tag_present(OFF_DAMAGE_TAG),
                "xplat engaged: the off-damage leaf (outside damage) must be \
                 SKIPPED by skip_self — its tag is PRESENT, so the \
                 partial-region skip did not happen. Recorded fills = {:?}",
                rec.fill_rect_colors()
            );
        });
    }

    // SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic; mechanism=partial-repaint-default-off-negative-control (non-macOS: both leaves paint, no damage clip — makes the engaged skip assertion non-trivial)
    #[test]
    fn xplat_default_off_paints_both_leaves_with_no_damage_clip() {
        on_main(|| {
            let out = drive_frame(/* flag_on = */ false);
            let rec = &out.recorder;

            assert_eq!(
                out.dirty_widget_count, 1,
                "fixture: exactly one widget must be paint-dirty after the \
                 PaintOnly write — got {}",
                out.dirty_widget_count
            );

            // With the flag OFF, runtime.rs zeroes damage_rect and the
            // skip_self gate is suppressed: BOTH leaves paint.
            assert!(
                rec.tag_present(DIRTY_TAG),
                "negative control: the dirty leaf must paint with the flag \
                 OFF. Recorded fills = {:?}",
                rec.fill_rect_colors()
            );
            assert!(
                rec.tag_present(OFF_DAMAGE_TAG),
                "negative control: the off-damage leaf MUST also paint with \
                 the flag OFF (no skip_self) — its tag is absent. This is what \
                 makes the engaged skip assertion non-trivial: the off-damage \
                 tag is present here and absent when engaged. Recorded fills = \
                 {:?}",
                rec.fill_rect_colors()
            );

            // And NO damage multi-clip is applied with the flag OFF.
            assert!(
                rec.damage_rects().is_empty(),
                "negative control: NO clip_to_damage_rects must fire with the \
                 flag OFF — recorder saw clip rects {:?}",
                rec.damage_rects()
            );
        });
    }
}
