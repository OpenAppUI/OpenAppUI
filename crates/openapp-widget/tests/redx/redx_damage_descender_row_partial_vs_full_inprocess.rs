//! **RED witness — FINDING 2 (damage-quantization wave): a clean row's
//! bottom ink row, sitting at a FRACTIONAL boundary with the widget below,
//! is ERASED by a partial repaint of that lower widget and not redrawn —
//! background is left where the ink belongs.**
//!
//! Discovered by disk-treemap's wander oracle before it was scoped to the
//! map region: the subheader's bottom glyph-descender pixel row (y≈65,
//! 58-72 px) was intermittently erased — the TEXT widget's paint was not
//! re-invoked for the sliver a partial repaint of the widget below cleared.
//!
//! ════════════════════════════════════════════════════════════════════
//! Root cause — IDENTICAL to Finding 1, transposed 90°
//! ════════════════════════════════════════════════════════════════════
//!
//! A clean UPPER row (the "text" row — models a glyph row whose ink reaches
//! its bottom bound) sits directly above a LOWER widget; they share a
//! FRACTIONAL horizontal boundary `yb` (e.g. `64.6`). The device row
//! `floor(yb) = 64` straddles BOTH: the upper row owns `[64, yb)` (its
//! descender ink), the lower widget owns `[yb, 65)`.
//!
//! When ONLY the lower widget is dirtied:
//!   * `clip_to_damage_rects` snaps the lower widget's damage rect OUTWARD
//!     — its TOP edge `yb = 64.6` floors to device row 64 — so the clip and
//!     the `clear_active_clip` under it cover the WHOLE of device row 64,
//!     INCLUDING the `[64, yb)` span the upper row's ink occupies.
//!   * The clear WIPES row 64.
//!   * The lower widget repaints its `[yb, 65)` span. The upper row is NOT
//!     re-invoked: `skip_self` tests the upper row's RAW bounds
//!     (`y1 = yb`) against the RAW damage bbox (`y0 = yb`); `Rect::intersects`'s
//!     STRICT `<` makes the touching edge NOT intersect → the upper row
//!     self-skips → its descender ink in `[64, yb)` stays erased (background).
//!
//! Same mismatch as Finding 1: the clip/clear operate on device-outward-
//! snapped rects, the skip-inclusion test on RAW fractional rects. The one
//! device-outset quantization fix (make the skip-inclusion test use the
//! SAME outward-snapped rects the clip uses) covers BOTH findings.
//!
//! ════════════════════════════════════════════════════════════════════
//! The oracle & the assertion
//! ════════════════════════════════════════════════════════════════════
//!
//! Mirrors `redx_damage_fractional_seam_partial_vs_full_inprocess.rs`
//! (Finding 1) exactly, rotated: the dirtied widget is the LOWER one, and
//! the compared boundary is the horizontal device row 64. Window BG is
//! pinned to a KNOWN opaque solid (via `set_theme`) so the partial clear
//! color equals both surfaces' pre-clear — required for the two abutting
//! anti-aliased edges to leave a MATCHING base at the seam row.
//!
//! ASSERTION: no pixel diverges by more than [`HARD_DELTA`] (= 8). RED at
//! HEAD — row 64 diverges by ~90+/255 because the upper row's dark ink is
//! missing (cleared to BG, upper row skipped) → the seam reads LIGHTER,
//! "background where the ink belongs". GREEN once the device-outset fix
//! re-invokes the upper row over the cleared descender row (≤1/255 residual).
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
/// solid color (read in paint → PaintOnly dirty edge). The upper leaf
/// filling to its bottom bound models a glyph row whose descender ink
/// reaches the row's last device pixel.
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

/// The FRACTIONAL horizontal boundary between the upper "text" row and the
/// lower widget. Its `floor` (64) is the device row that straddles both.
const SEAM_Y: f32 = 64.6;
const SEAM_ROW: usize = 64; // floor(SEAM_Y)
/// Horizontal span both rows cover (so the seam row is a genuine upper|lower
/// boundary at every compared column).
const BAND_X0: f32 = 40.0;
const BAND_W: f32 = 320.0;
/// A channel delta above this counts as a REAL divergence (a whole missing
/// ink contribution). Matches the discovering oracle's `HARD_DELTA`.
const HARD_DELTA: u8 = 8;

// Pinned opaque window background — EQUALS the partial path's clear color.
const BG: Color = Color::rgba(0x80, 0x80, 0x80, 0xFF);
// The upper "text" row's ink — DARK, so its loss reads as LIGHTER (the
// "background where the ink belongs" signature).
const TEXT_INK: Color = Color::rgba(0x10, 0x10, 0x10, 0xFF);
const LOWER_INIT: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // lower before recolor
const LOWER_FINAL: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // lower after recolor (dirties LOWER)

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

/// Build the runtime with the upper "text" row over `[0, SEAM_Y)` and the
/// lower widget over `[SEAM_Y, 200)`, both spanning `[BAND_X0, BAND_X0+BAND_W)`.
/// Returns `(runtime, lower_color_signal)`.
fn build(lower_init: Color) -> (Runtime, Signal<Color>) {
    let upper = ColorLeaf::new(TEXT_INK, BAND_W, SEAM_Y);
    let lower = ColorLeaf::new(lower_init, BAND_W, VIEWPORT.height - SEAM_Y);
    let lower_signal = lower.color.clone();
    let rects = vec![
        openapp_geo::space::Rect::new(BAND_X0, 0.0, BAND_W, SEAM_Y),
        openapp_geo::space::Rect::new(BAND_X0, SEAM_Y, BAND_W, VIEWPORT.height - SEAM_Y),
    ];
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    let theme = openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(BG),
    );
    runtime.set_theme(theme);
    let root = Root::new(vec![Box::new(upper), Box::new(lower)], rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, lower_signal)
}

fn fresh_surface_cleared_to_bg() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(BG.a(), BG.r(), BG.g(), BG.b()));
    openapp_paint::test_support::build_test_painter(surface)
}

/// PARTIAL arm: frame 1 (all-dirty full) paints the upper text row + lower
/// widget; recolor the LOWER widget (dirties ONLY the lower widget); frame 2
/// is the engaged partial repaint. Returns the frame-2 framebuffer.
#[allow(unsafe_code)]
fn drive_partial() -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, lower_signal) = build(LOWER_INIT);
        let mut painter = fresh_surface_cleared_to_bg();

        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (_f1, p) = snapshot_and_keep(painter);
        painter = p;

        // Localized change: recolor ONLY the lower widget.
        lower_signal.set(LOWER_FINAL);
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

/// FULL arm: a single gate-OFF paint of the FINAL state over a fresh
/// BG-cleared surface — a true full repaint reference.
#[allow(unsafe_code)]
fn drive_full() -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, _l) = build(LOWER_FINAL);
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

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=fractional-boundary-row-partial-repaint-erases-clean-text-descender-ink
/// FINDING 2: a partial repaint after dirtying the LOWER widget must be
/// byte-identical (≤ HARD_DELTA) to a full repaint of the same state —
/// INCLUDING the upper text row's fractional descender row.
#[test]
#[allow(unsafe_code)]
fn descender_row_partial_repaint_matches_full_repaint() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();

        let result = std::panic::catch_unwind(|| {
            let p = drive_partial();
            let f = drive_full();
            assert_eq!(p.len(), f.len(), "framebuffer length mismatch");

            let mid_col = (BAND_X0 + BAND_W / 2.0) as usize;
            let upper_interior = 20usize; // well above the seam
            let lower_interior = 120usize; // well below the seam

            // ── Non-vacuity (must PASS at HEAD) ──
            assert!(
                rgb_within(
                    px(&f, mid_col, upper_interior),
                    [TEXT_INK.r(), TEXT_INK.g(), TEXT_INK.b(), 0xFF],
                    3
                ),
                "non-vacuity: FULL upper text row must show its ink; got {:?}",
                px(&f, mid_col, upper_interior)
            );
            assert!(
                rgb_within(px(&p, mid_col, upper_interior), [TEXT_INK.r(), TEXT_INK.g(), TEXT_INK.b(), 0xFF], 3),
                "non-vacuity: PARTIAL upper text row interior must persist its ink from frame 1; got {:?}",
                px(&p, mid_col, upper_interior)
            );
            assert!(
                rgb_within(
                    px(&f, mid_col, lower_interior),
                    [LOWER_FINAL.r(), LOWER_FINAL.g(), LOWER_FINAL.b(), 0xFF],
                    3
                ),
                "non-vacuity: FULL lower widget must show its final color; got {:?}",
                px(&f, mid_col, lower_interior)
            );
            assert!(
                rgb_within(px(&p, mid_col, lower_interior), [LOWER_FINAL.r(), LOWER_FINAL.g(), LOWER_FINAL.b(), 0xFF], 3),
                "non-vacuity: PARTIAL lower widget must show its final color (damage clip covers it); got {:?}",
                px(&p, mid_col, lower_interior)
            );
            // The FULL seam row is a genuine upper|lower blend — it must
            // differ from the lower widget's interior (proving the upper
            // row's ink contributes there, so the fixture builds a shared
            // boundary row).
            let full_seam = px(&f, mid_col, SEAM_ROW);
            let lower_over_bg = px(&f, mid_col, lower_interior);
            assert!(
                !rgb_within(full_seam, lower_over_bg, 6),
                "non-vacuity: FULL seam row {full_seam:?} should be an upper|lower blend distinct \
                 from lower-interior {lower_over_bg:?} — the fixture did not build a shared boundary row"
            );

            // ── THE invariant (RED at HEAD, GREEN after the device-outset fix) ──
            let stride = (W as usize) * 4;
            let mut diff_rows: std::collections::BTreeSet<usize> =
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
                        diff_rows.insert(y);
                        if worst.map(|w| d > w.4).unwrap_or(true) {
                            worst = Some((x, y, pa, pf, d));
                        }
                    }
                }
            }

            if !diff_rows.is_empty() {
                // Right-reason pin: whatever diverges must sit in the seam
                // band {63,64,65} (the device rows adjacent to the fractional
                // boundary at 64.6).
                let band = [SEAM_ROW - 1, SEAM_ROW, SEAM_ROW + 1];
                let stray: Vec<usize> = diff_rows
                    .iter()
                    .copied()
                    .filter(|r| !band.contains(r))
                    .collect();
                assert!(
                    stray.is_empty(),
                    "diffs must be confined to the fractional-seam band {band:?}; stray rows {stray:?}"
                );
                let (x, y, pa, pf, d) = worst.unwrap();
                panic!(
                    "PARTIAL != FULL at the fractional descender row — worst diff at ({x},{y}) \
                     delta {d}: partial={pa:?} full={pf:?}. The device-outward-snapped clip/clear \
                     of the DIRTIED lower widget wiped device row {SEAM_ROW} (which the clean upper \
                     text row co-owns via [64, {SEAM_Y})), but the RAW-bounds `skip_self` inclusion \
                     test skipped the upper row (its raw bounds only TOUCH the raw damage bbox at \
                     y={SEAM_Y}), so its descender ink was erased to background and not redrawn. \
                     Diff rows: {:?}",
                    diff_rows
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
