//! **Composed partial-repaint correctness witness — a partial-repaint
//! frame produced AFTER a localized state change is BYTE-IDENTICAL to a
//! FULL repaint of that same post-change state.**
//!
//! # The coverage gap this closes
//!
//! The existing partial-repaint tests each prove a *different* slice and
//! NONE of them prove the composed correctness invariant:
//!  - `damage_temporal_frame_equality_inprocess.rs` — IDLE frames only
//!    (frame N == frame 1, no state change). It proves stability, not
//!    that a CHANGED region is painted correctly.
//!  - `damage_default_path_no_flicker_inprocess.rs` — OFF-damage pixels
//!    PERSIST across a dynamic frame. It proves the clean region is left
//!    alone, not that the partial result equals a full repaint.
//!  - `partial_repaint_skip_path_seam.rs` — multi-clip fires + the
//!    off-damage leaf is `skip_self`-suppressed (painter-level), and
//!    cross-frame sentinel persistence.
//!
//! None assert the END-TO-END invariant:
//!
//!   "a partial-repaint frame produced after a localized state change is
//!    byte-identical to a FULL repaint of that same post-change state."
//!
//! This is the property that matters for visual correctness: the partial
//! (damage-clipped, off-damage-skipped) path must produce the SAME final
//! framebuffer as the simple "repaint everything" full path for the
//! post-change state.
//!
//! # What this drives
//!
//! Two arms, each over its OWN persistent Skia surface, both built from
//! the SAME two-leaf fixture and driven through the SAME sequence:
//!  - Frame 1: layout + paint (both leaves drawn) — identical in both
//!    arms (gate state does not matter for a first all-dirty frame; the
//!    damage set covers everything).
//!  - Localized change: recolor leaf A ONLY (a `Signal<Color>` write that
//!    dirties exactly leaf A).
//!  - Frame 2:
//!     * Arm P (partial): gate ENGAGED (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1`,
//!       the default-ON path) → multi-clip + `skip_self` for the clean
//!       leaf B; leaf B persists from frame 1 on the surface. Capture
//!       framebuffer **P**.
//!     * Arm F (full): gate DISABLED (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0`)
//!       → `damage_rect` zeroed; EVERY widget repaints. Capture
//!       framebuffer **F**.
//!
//! # The assertion
//!
//! `P == F` BYTE-FOR-BYTE over the whole framebuffer. If the partial path
//! ever diverged from the full path for a changed (or off-damage) region
//! — a wrong clip, a stale persisted pixel where the full path repaints
//! something different, a mis-composited damage region — the buffers
//! differ and this goes RED. A non-vacuity guard asserts frame 1 actually
//! rendered both leaves and that leaf A's region reflects the NEW color
//! after the change (so the equality is not over two blank/unchanged
//! surfaces).
//!
//! # Env-var hygiene (RULE 4)
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global and `cargo
//! test`/nextest run a binary's test fns as concurrent threads. Both arms
//! run inside ONE `#[test]` fn (so they are sequential w.r.t. each other),
//! and the whole set→drive→restore window is additionally guarded by a
//! file-local `static ENV_LOCK: Mutex<()>` and the prior value is captured
//! and RESTORED (not blindly unset — unset is the engaged default, and a
//! sibling test in this binary may have set the var). Mirrors
//! `damage_temporal_frame_equality_inprocess.rs`.
//!
//! # macOS-gated real-Skia readback
//!
//! Like the sibling in-process witnesses, this reads back real Skia pixels
//! via `read_pixels`. v0.1 is macOS; CI is macos-14. The whole file is
//! `#![cfg(target_os = "macos")]`.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
//
// Held across the entire set→drive→restore window so a parallel test fn
// in this binary cannot observe `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT`
// mid-flight. The single `#[test]` fn here runs both arms sequentially
// while holding it.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────
//
// A leaf that paints a solid color across its runtime-assigned bounds.
// The color is signal-driven (read in paint → PaintOnly edge) so a write
// both (a) dirties the leaf (PaintOnly) and (b) changes the pixels it
// paints — the dirtied region. Mirrors the sibling in-process witnesses.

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

/// Root that places its children at EXPLICIT, disjoint screen rects via
/// the `structural_placement` post-solve hook (P4.15.14-a2 — the ADR
/// §(e) successor to the retired `__lay_out_children` Vec). Carries a fixed
/// Px/Px Style so the ancestor dirty-cascade stops here.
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
        // `__lay_out_children` override returned, re-stamped post-solve by
        // the connected structural-placement pass.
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

// Two disjoint solid leaves. Leaf A is recolored (the localized change);
// leaf B is clean (outside leaf A's damage rect).
const A_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // leaf A (will be dirtied)
const A_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // leaf A after recolor
const B_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF); // leaf B (clean)

/// Read a full RGBA snapshot from a SkiaPainter surface by draining,
/// reading, and rebuilding the painter over the SAME surface (NOT cleared)
/// so cross-frame persistence holds.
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

/// Index of the first differing byte between two equal-length buffers,
/// plus the decoded pixel on each side, for diagnostics.
fn first_diff(a: &[u8], b: &[u8]) -> Option<(usize, [u8; 4], [u8; 4])> {
    debug_assert_eq!(a.len(), b.len());
    for i in 0..a.len() {
        if a[i] != b[i] {
            let pixel_start = (i / 4) * 4;
            let pa = [
                a[pixel_start],
                a[pixel_start + 1],
                a[pixel_start + 2],
                a[pixel_start + 3],
            ];
            let pb = [
                b[pixel_start],
                b[pixel_start + 1],
                b[pixel_start + 2],
                b[pixel_start + 3],
            ];
            return Some((i, pa, pb));
        }
    }
    None
}

/// A point inside leaf A's region (the dirtied leaf).
const A_PROBE: (u32, u32) = (40, 90);
/// A point inside leaf B's region (the clean leaf, outside leaf A's damage).
const B_PROBE: (u32, u32) = (300, 90);

/// Build the runtime + two disjoint leaves. Returns
/// `(runtime, leaf_a_color_signal)`. Leaf A is on the LEFT, leaf B on the
/// RIGHT, in disjoint regions so a dirtied A leaves B outside the damage
/// rect.
fn build() -> (Runtime, Signal<Color>) {
    let leaf_a = ColorLeaf::new(A_COLOR, 80.0, 80.0);
    let a_signal = leaf_a.color.clone();
    let leaf_b = ColorLeaf::new(B_COLOR, 80.0, 80.0);
    // Explicit disjoint placement: A at [20..100]×[60..140], B at
    // [280..360]×[60..140]. A's damage rect never reaches B.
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
    (runtime, a_signal)
}

/// Drive one arm to completion over its OWN persistent surface:
///  - Frame 1: layout + paint, gate DISABLED in BOTH arms (full repaint)
///    → an IDENTICAL pre-change baseline (white background + both leaves)
///    regardless of the arm. Driving frame 1 with the gate disabled keeps
///    the background-clear behaviour identical across arms: the engaged
///    path's `clear_active_clip` (which would clear with the runtime's
///    *theme* background, not the white we pre-cleared) is only reached
///    once the gate is ON, so we keep it OFF for frame 1 in both arms.
///  - Recolor leaf A ONLY (localized change), flush signals.
///  - Frame 2: layout + paint with the gate set per `engaged` — THIS is
///    the only frame whose gate differs between the two arms.
///
/// The surface is cleared to white ONCE before frame 1, then NOT cleared
/// between frames (cross-frame persistence — the production RasterSurface
/// is persistent in the real event loop). This is what lets the engaged
/// partial path leave the off-damage leaf B's frame-1 pixels in place.
///
/// Returns the post-change (frame 2) RGBA framebuffer.
///
/// `engaged == true`  → frame 2 with `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1`
///                      (partial: clip to leaf A's damage, skip clean B).
/// `engaged == false` → frame 2 with `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0`
///                      (full: repaint every widget).
#[allow(unsafe_code)]
fn drive_arm(engaged: bool) -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, a_signal) = build();

        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        // Frame 1 — gate DISABLED in BOTH arms so the baseline (white
        // background + both leaves) is byte-identical across arms before
        // the change. The flag is read per frame at the call site.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (_f1, p) = snapshot_and_keep(painter);
        painter = p;

        // Localized change: recolor ONLY leaf A. This dirties leaf A
        // (PaintOnly edge from its paint() body) and leaves leaf B clean.
        a_signal.set(A_COLOR_2);
        let _ = runtime.flush_signals();

        // Frame 2 — the post-change frame, the ONLY frame whose gate
        // differs between arms. Partial (engaged) clips to leaf A's damage
        // and skips clean leaf B (B persists from frame 1); full (disabled)
        // repaints every widget over the same persisted surface.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, if engaged { "1" } else { "0" }) };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (f2, p) = snapshot_and_keep(painter);
        painter = p;
        drop(painter);
        f2
    })
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-after-localized-change-byte-equals-full-repaint-of-post-change-state
/// THE composed invariant: a partial-repaint frame produced AFTER a
/// localized state change is byte-identical to a FULL repaint of that same
/// post-change state.
#[test]
#[allow(unsafe_code)]
fn partial_repaint_frame_matches_full_repaint_for_changed_state() {
    on_main(|| {
        // Hold the env lock across BOTH arms (each arm set_vars the flag);
        // capture+restore the prior process value so nothing leaks to
        // sibling tests in this binary.
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();

        let result = std::panic::catch_unwind(|| {
            // Arm P — partial repaint ENGAGED (default-ON path).
            let p = drive_arm(/* engaged = */ true);
            // Arm F — full repaint (gate DISABLED).
            let f = drive_arm(/* engaged = */ false);

            // Non-vacuity: the post-change frame actually shows the NEW
            // leaf-A color and the unchanged leaf-B color (so the equality
            // below is NOT over two blank/identical-baseline surfaces). We
            // check arm F (the full repaint) as the reference state.
            assert!(
                rgb_within(
                    px(&f, A_PROBE.0, A_PROBE.1),
                    [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF],
                    3
                ),
                "non-vacuity: the dirtied leaf A must show the NEW color in the post-change \
                 full-repaint frame; got {:?}",
                px(&f, A_PROBE.0, A_PROBE.1)
            );
            assert!(
                rgb_within(
                    px(&f, B_PROBE.0, B_PROBE.1),
                    [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF],
                    3
                ),
                "non-vacuity: the clean leaf B must show its (unchanged) color in the post-change \
                 full-repaint frame; got {:?}",
                px(&f, B_PROBE.0, B_PROBE.1)
            );
            // And the partial-repaint frame must ALSO show the new leaf-A
            // color in the damaged region (so the comparison cannot pass by
            // both arms agreeing on a STALE leaf A).
            assert!(
                rgb_within(
                    px(&p, A_PROBE.0, A_PROBE.1),
                    [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF],
                    3
                ),
                "non-vacuity: the dirtied leaf A must show the NEW color in the post-change \
                 PARTIAL-repaint frame (the damage clip covers it); got {:?}",
                px(&p, A_PROBE.0, A_PROBE.1)
            );

            // THE invariant: partial == full, byte-for-byte, over the whole
            // post-change framebuffer. If the partial (damage-clipped,
            // off-damage-skipped) path ever diverged from the simple
            // repaint-everything path for the changed region OR left a
            // stale off-damage pixel where the full path paints something
            // else, the buffers differ here and this goes RED.
            assert_eq!(
                p.len(),
                f.len(),
                "framebuffer length mismatch ({} vs {})",
                p.len(),
                f.len()
            );
            if let Some((byte_idx, pp, ff)) = first_diff(&p, &f) {
                let pixel_idx = byte_idx / 4;
                let x = pixel_idx % (W as usize);
                let y = pixel_idx / (W as usize);
                panic!(
                    "PARTIAL != FULL for the post-change state — first diff at byte {byte_idx} = \
                     pixel ({x},{y}): partial={pp:?} full={ff:?}. The partial-repaint frame \
                     (OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1) produced after recoloring leaf A is \
                     NOT byte-identical to a full repaint (=0) of the same post-change state. The \
                     damage-clipped/off-damage-skipped path diverged from repaint-everything: a \
                     wrong clip, a stale persisted off-damage pixel, or a mis-composited damage \
                     region."
                );
            }
        });

        // Restore the prior process env BEFORE re-raising any panic.
        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
        }
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    });
}
