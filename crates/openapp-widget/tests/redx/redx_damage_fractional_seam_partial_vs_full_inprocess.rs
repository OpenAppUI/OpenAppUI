//! **RED witness — FINDING 1 (damage-quantization wave): a widget edge at a
//! FRACTIONAL device coordinate leaves a half-covered boundary pixel whose
//! anti-aliased blend a partial repaint FAILS to re-establish.**
//!
//! Discovered by disk-treemap's hover lockstep oracle
//! (`examples/disk-treemap/tests/misc/hover_oracle.rs`): the tree-pane / footer
//! seam at a fractional x leaves exactly one boundary device column whose
//! blend history diverges from a full repaint — "partial LIGHTER than
//! full" (channel delta ~5/255 in the wild).
//!
//! ════════════════════════════════════════════════════════════════════
//! Root cause (this is what the witness pins)
//! ════════════════════════════════════════════════════════════════════
//!
//! Two adjacent widgets A (dirtied) and B (clean) share a FRACTIONAL
//! boundary `xb` (e.g. `200.3`). The device column `floor(xb) = 200`
//! straddles BOTH widgets: A owns the sub-pixel span `[200, xb)`, B owns
//! `[xb, 201)`. A full repaint blends BOTH inks into column 200.
//!
//! Under a partial repaint after A is dirtied:
//!   * `SkiaPainter::clip_to_damage_rects`
//!     (`crates/openapp-paint/src/skia/painter.rs`) snaps A's damage rect
//!     OUTWARD to whole device pixels (min floored, max CEILED): A's right
//!     edge `xb = 200.3` → `ceil(200.3) = 201`, so the clip — and the
//!     `clear_active_clip` that runs under it — cover the WHOLE of device
//!     column 200.
//!   * The clear WIPES column 200 (both A's and B's sub-pixel spans of it).
//!   * A repaints its `[200, xb)` span. B is NOT re-invoked: the
//!     widget-side `skip_self` filter in `paint_subtree`
//!     (`crates/openapp-widget/src/runtime.rs`) tests B's RAW bounds
//!     (`x0 = xb`) against the RAW damage bbox (`x1 = xb`) via
//!     `Rect::intersects`, whose STRICT `<` (`crates/openapp-geo/src/
//!     rect.rs`) makes a touching edge NOT intersect → B self-skips.
//!
//! So the clip/clear operate on DEVICE-OUTWARD-SNAPPED rects, while the
//! skip-inclusion test operates on the RAW fractional rects. A widget that
//! co-owns a boundary device pixel the outward-snapped clear WIPES, but
//! whose raw bounds only TOUCH the raw damage bbox, is skipped and never
//! repaints that pixel — its ink contribution to the shared column is lost.
//!
//! The bug is FRACTIONAL-boundary specific: at an INTEGER boundary the seam
//! lands exactly on a device grid line, no device pixel is shared, and the
//! outward snap is the identity — which is why the `<`-touch skip is
//! CORRECT there (pinned by `damage_skip_self_edge_touch_boundary.rs`) and
//! must stay correct after the fix.
//!
//! ════════════════════════════════════════════════════════════════════
//! The oracle (in-process lockstep, mirrors
//! `partial_repaint_changed_state_matches_full_repaint_inprocess.rs`)
//! ════════════════════════════════════════════════════════════════════
//!
//! Arm PARTIAL: fresh persistent surface pre-cleared to the window BG.
//!   frame 1 paints A(blue)+B(green) (all-dirty full frame); recolor A →
//!   red (dirties ONLY A); frame 2 is the engaged partial repaint.
//! Arm FULL: fresh surface pre-cleared to the SAME BG; ONE gate-OFF paint
//!   of the FINAL state (A=red, B=green) — a true full repaint.
//!
//! The window BG is pinned to a KNOWN opaque solid via `set_theme` so the
//! partial path's `clear_active_clip` color EQUALS both surfaces' pre-clear
//! — the two abutting anti-aliased leaf edges leave `~21%` of the base
//! showing at the seam (sequential alpha-over of two adjacent AA edges is
//! NOT additive), so the bases MUST match or a correct fix would still
//! diverge there. With matched bases, a correct partial repaint (B
//! re-invoked over the cleared column) is BYTE-IDENTICAL to the full repaint.
//!
//! ASSERTION: no pixel diverges by more than [`HARD_DELTA`] (= 8, the SAME
//! contract the discovering hover oracle uses). RED at HEAD — column 200
//! diverges by ~99/255 because B's ink is missing entirely (cleared to BG,
//! B skipped). GREEN once the skip-inclusion test uses the SAME
//! device-outward-snapped rects as the clip, so B (co-owner of the cleared
//! column) is re-invoked; the ONLY residual is a ≤1/255 AA-recompositing
//! rounding at the seam (the irreducible "re-blended only by full repaints"
//! residue the oracle documents), far under the hard threshold.
//!
//! Non-vacuity guards (must PASS at HEAD) prove the fixture is real: the
//! leaves render their colors, and the FULL seam column is a genuine A/B
//! blend (differs from A-over-BG) — so the RED is the boundary invariant,
//! not a blank-surface artifact. On failure the diffs are classified by
//! column and asserted to lie in the seam band `{199,200,201}` — the RED is
//! AT the constructed fractional boundary, not a generic nonzero diff.
//!
//! macOS-gated real-Skia readback (v0.1 is macOS; CI is macos-14).

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

/// The worst-diverging pixel between the partial-repaint and full-repaint
/// buffers: `(x, y, partial_rgba, full_rgba, max_channel_delta)`.
type WorstPixel = (usize, usize, [u8; 4], [u8; 4], u8);

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────
use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A leaf that fills its runtime-assigned bounds with a signal-driven
/// solid color (read in paint → PaintOnly dirty edge).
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

/// Root that places its children at EXPLICIT, possibly-FRACTIONAL screen
/// rects via the post-solve `structural_placement` hook.
struct Root {
    sizing: LayoutStyle,
    child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(
        children: Vec<Box<dyn Widget>>,
        rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    ) -> Self {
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

/// The FRACTIONAL vertical seam between the two horizontally-adjacent
/// leaves. Its `floor` (200) is the boundary device column that straddles
/// both leaves.
const SEAM_X: f32 = 200.3;
const SEAM_COL: usize = 200; // floor(SEAM_X)
/// A channel delta above this counts as a REAL divergence (a whole missing
/// ink contribution). Matches the discovering oracle's `HARD_DELTA`; the
/// post-fix residual is a ≤1/255 AA-recompositing rounding at the seam.
const HARD_DELTA: u8 = 8;
/// Vertical span both leaves cover (so the seam column is a genuine A|B
/// boundary at every compared row).
const BAND_Y0: f32 = 40.0;
const BAND_H: f32 = 120.0;

// Pinned opaque window background — EQUALS the partial path's
// `clear_active_clip` color (via `set_theme`) AND both surfaces' pre-clear.
const BG: Color = Color::rgba(0x80, 0x80, 0x80, 0xFF);
const A_INIT: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // A before recolor
const A_FINAL: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // A after recolor (dirties A)
const B_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF); // B (clean neighbour)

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

fn px(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
    let o = y * (W as usize) * 4 + x * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}
fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

/// Build the runtime with A on the LEFT (`[0, SEAM_X)`) and B on the RIGHT
/// (`[SEAM_X, 400)`), both spanning `[BAND_Y0, BAND_Y0+BAND_H)`. Returns
/// `(runtime, a_color_signal)`. The window BG is pinned so the partial
/// clear color matches the pre-clear.
fn build(a_init: Color) -> (Runtime, Signal<Color>) {
    let leaf_a = ColorLeaf::new(a_init, SEAM_X, BAND_H);
    let a_signal = leaf_a.color.clone();
    let leaf_b = ColorLeaf::new(B_COLOR, VIEWPORT.width - SEAM_X, BAND_H);
    let rects = vec![
        openapp_geo::space::Rect::new(0.0, BAND_Y0, SEAM_X, BAND_H),
        openapp_geo::space::Rect::new(SEAM_X, BAND_Y0, VIEWPORT.width - SEAM_X, BAND_H),
    ];
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    // Pin the window background to a KNOWN opaque solid: clear_color() then
    // returns BG, so the partial path's clear matches both pre-clears.
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    let theme = openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(BG),
    );
    runtime.set_theme(theme);
    let root = Root::new(vec![Box::new(leaf_a), Box::new(leaf_b)], rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, a_signal)
}

fn fresh_surface_cleared_to_bg() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(BG.a(), BG.r(), BG.g(), BG.b()));
    openapp_paint::test_support::build_test_painter(surface)
}

/// PARTIAL arm: frame 1 (all-dirty full) paints A(init)+B; recolor A →
/// final (dirties only A); frame 2 is the engaged partial repaint. Returns
/// the frame-2 framebuffer.
#[allow(unsafe_code)]
fn drive_partial() -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, a_signal) = build(A_INIT);
        let mut painter = fresh_surface_cleared_to_bg();

        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (_f1, p) = snapshot_and_keep(painter);
        painter = p;

        // Localized change: recolor ONLY leaf A.
        a_signal.set(A_FINAL);
        let _ = runtime.flush_signals();

        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (f2, p) = snapshot_and_keep(painter);
        drop(p);
        f2
    })
}

/// FULL arm: a single gate-OFF paint of the FINAL state (A=final, B) over a
/// fresh BG-cleared surface — a true full repaint reference.
#[allow(unsafe_code)]
fn drive_full() -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, _a) = build(A_FINAL);
        let mut painter = fresh_surface_cleared_to_bg();
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (f, p) = snapshot_and_keep(painter);
        drop(p);
        f
    })
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=fractional-boundary-column-partial-repaint-loses-clean-neighbour-ink
/// FINDING 1: a partial repaint after dirtying leaf A must be
/// byte-identical to a full repaint of the same state — INCLUDING the
/// fractional seam column that straddles clean leaf B.
#[test]
#[allow(unsafe_code)]
fn fractional_seam_partial_repaint_matches_full_repaint() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();

        let result = std::panic::catch_unwind(|| {
            let p = drive_partial();
            let f = drive_full();
            assert_eq!(p.len(), f.len(), "framebuffer length mismatch");

            let mid_row = (BAND_Y0 + BAND_H / 2.0) as usize;
            let a_interior = 60usize; // well left of the seam
            let b_interior = 340usize; // well right of the seam

            // ── Non-vacuity (must PASS at HEAD) ──
            assert!(
                rgb_within(
                    px(&f, a_interior, mid_row),
                    [A_FINAL.r(), A_FINAL.g(), A_FINAL.b(), 0xFF],
                    3
                ),
                "non-vacuity: FULL leaf A must show its final color; got {:?}",
                px(&f, a_interior, mid_row)
            );
            assert!(
                rgb_within(px(&p, a_interior, mid_row), [A_FINAL.r(), A_FINAL.g(), A_FINAL.b(), 0xFF], 3),
                "non-vacuity: PARTIAL leaf A must show its final color (damage clip covers it); got {:?}",
                px(&p, a_interior, mid_row)
            );
            assert!(
                rgb_within(
                    px(&f, b_interior, mid_row),
                    [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF],
                    3
                ),
                "non-vacuity: FULL leaf B must show its color; got {:?}",
                px(&f, b_interior, mid_row)
            );
            assert!(
                rgb_within(px(&p, b_interior, mid_row), [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF], 3),
                "non-vacuity: PARTIAL leaf B interior must persist its color from frame 1; got {:?}",
                px(&p, b_interior, mid_row)
            );
            // The FULL seam column is a genuine A|B blend — it must differ
            // from a pure A-over-BG pixel (proving B contributes ink there,
            // so the fixture actually builds a shared boundary column).
            let full_seam = px(&f, SEAM_COL, mid_row);
            let a_over_bg = px(&f, a_interior, mid_row);
            assert!(
                !rgb_within(full_seam, a_over_bg, 6),
                "non-vacuity: FULL seam column {full_seam:?} should be an A|B blend distinct from \
                 A-interior {a_over_bg:?} — the fixture did not build a shared boundary column"
            );

            // ── THE invariant (RED at HEAD, GREEN after the device-outset fix) ──
            // Classify every differing pixel by column; a correct partial
            // repaint diverges NOWHERE.
            let stride = (W as usize) * 4;
            let mut diff_cols: std::collections::BTreeSet<usize> =
                std::collections::BTreeSet::new();
            let mut worst: Option<WorstPixel> = None;
            for y in 0..(H as usize) {
                for x in 0..(W as usize) {
                    let o = y * stride + x * 4;
                    let pa = [p[o], p[o + 1], p[o + 2], p[o + 3]];
                    let pf = [f[o], f[o + 1], f[o + 2], f[o + 3]];
                    let d = pa
                        .iter()
                        .zip(pf.iter())
                        .map(|(u, v)| u.abs_diff(*v))
                        .max()
                        .unwrap_or(0);
                    if d > HARD_DELTA {
                        diff_cols.insert(x);
                        if worst.map(|w| d > w.4).unwrap_or(true) {
                            worst = Some((x, y, pa, pf, d));
                        }
                    }
                }
            }

            if !diff_cols.is_empty() {
                // Right-reason pin: whatever diverges must sit in the seam
                // band {199,200,201} (the device columns adjacent to the
                // fractional seam at 200.3). A diff outside that band would
                // mean the witness caught something other than the boundary.
                let band = [SEAM_COL - 1, SEAM_COL, SEAM_COL + 1];
                let stray: Vec<usize> = diff_cols
                    .iter()
                    .copied()
                    .filter(|c| !band.contains(c))
                    .collect();
                assert!(
                    stray.is_empty(),
                    "diffs must be confined to the fractional-seam band {band:?}; stray columns {stray:?}"
                );
                let (x, y, pa, pf, d) = worst.unwrap();
                panic!(
                    "PARTIAL != FULL at the fractional seam — worst diff at ({x},{y}) delta {d}: \
                     partial={pa:?} full={pf:?}. The device-outward-snapped clip/clear wiped column \
                     {SEAM_COL} (which clean leaf B co-owns via [{SEAM_X}, 201)), but the RAW-bounds \
                     `skip_self` inclusion test skipped B (its raw bounds only TOUCH the raw damage \
                     bbox at x={SEAM_X}), so B's ink was not re-established. Diff columns: {:?}",
                    diff_cols
                );
            }
        });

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
