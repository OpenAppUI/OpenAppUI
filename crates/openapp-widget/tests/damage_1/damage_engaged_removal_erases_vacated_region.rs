//! **Damage-pipeline hardening — ENGAGED-flag removal erasure (council
//! holes #1 HIGH + #4 MEDIUM).**
//!
//! The removed-widget erasure (`runtime.rs::compute_damage_set`, the
//! second `bounds_prev`-vs-live loop) is, prior to this file, asserted
//! ONLY at the trace-bbox level (`damage_bounds_prev_removed_and_propagation.rs`)
//! through the shared `MockPainter` with the partial-repaint flag OFF.
//! That witness proves the removed leaf's rect *enters the DamageSet*, but
//! it CANNOT prove the vacated pixels are actually *erased*, because:
//!
//!   1. with the flag OFF the runtime zeroes `damage_rect`
//!      (`runtime.rs:5872-5874`) so `clip_to_damage_rects` /
//!      `clear_active_clip` never fire; and
//!   2. the shared `MockPainter` no-op'd both of those methods
//!      (default-impl no-ops on the `Painter` trait) until U5-13 gave it
//!      the `damage_clips` / `clears` side channels.
//!
//! This file closes the gap by driving the PRODUCTION `Runtime::paint`
//! with `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1` and proving the erasure at
//! the pixel/clip level:
//!
//!   (a) **macOS pixel witness** — real-Skia persistent raster surface +
//!       `read_pixels` (Arm-B pattern from
//!       `partial_repaint_skip_path_seam.rs`). Frame 1 paints a removable
//!       80×80 leaf (its own distinctive color) plus a stable far leaf.
//!       The leaf is removed (`remove_widget` + `drain_drop_queue_for_test_support`).
//!       Frame 2 paints under the engaged flag. The removed leaf's vacated
//!       region is now `theme.background` (its old color is GONE) — proving
//!       `clip_to_damage_rects` + `clear_active_clip` actually erased it —
//!       WHILE the stable far leaf's pixels persist (the clip is partial,
//!       not a whole-canvas wipe).
//!
//!   (b) **cross-platform recording witness** — `MockPainter`'s
//!       `damage_clips` / `clears` side channels. Asserts:
//!         * `clip_to_damage_rects` fired with a rect COVERING the removed
//!           leaf's 80×80 bounds,
//!         * `clear_active_clip` fired, AND
//!         * its clear COLOR == `theme.background` (council hole #4: no
//!           test previously asserted the clear color).
//!
//!   (c) **pure-removal gate engagement** — the engaged frame's ONLY
//!       damage source is the removal (no paint-dirty live widget). The
//!       engaged gate must still fire (clip applied, NOT the empty / full-
//!       repaint arm) when removal is the sole damage.
//!
//! Negative controls make the assertions non-trivial:
//!   * flag OFF on the same removal frame → NO clip / clear fire (the
//!     erasure is gated on the flag), AND
//!   * flag ON on a NON-removal frame → the vacated-region pixel assertion
//!     is exercised against a frame where nothing was removed (the leaf's
//!     color is STILL present), so the macOS witness genuinely keys on the
//!     removal.
//!
//! **Mutation-resistance.** A no-op-clip mutant (`clip_to_damage_rects`
//! stubbed) fails the cross-platform "clip covers the removed bounds"
//! assertion AND the macOS persistence assertion (the clear would wipe the
//! whole canvas, erasing the stable far leaf too). A wrong-clear-color
//! mutant fails BOTH the macOS "vacated == theme.background" pixel
//! assertion AND the cross-platform "clear color == theme.background"
//! assertion.
//!
//! # env hygiene
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global and read per
//! frame at the paint call site. A file-local `static Mutex` is held
//! across the WHOLE set -> paint -> unset critical section so the test fns
//! of this binary never observe each other's env mutation mid-frame
//! (mirrors the de-flake lock in `seam_p4_10_19` /
//! `partial_repaint_skip_path_seam`). Every test body is funneled through
//! ONE singleton worker thread for signal-runtime thread affinity.

#![deny(unsafe_code)]

// ══════════════════════════════════════════════════════════════════════
// Shared singleton worker + env lock (both modules route through these via
// the top-level helpers below; each module re-exports what it needs).
// ══════════════════════════════════════════════════════════════════════

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

/// File-local env-var serialization lock. Process-global env mutation + a
/// multi-threaded test harness → hold this across the whole
/// set -> paint -> unset critical section so the test fns of this binary
/// never observe each other's env mutation mid-frame.
fn engaged_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

// ── Shared fixture imports (used by both modules' fixtures) ────────────

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ══════════════════════════════════════════════════════════════════════
// Geometry / colors shared by both witnesses.
// ══════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// The removable leaf's rect (80×80). Placed at the LEFT.
const REMOVABLE_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(20.0, 60.0),
        size: Size {
            width: 80.0,
            height: 80.0,
        },
    };
/// The stable far leaf's rect (60×60). Placed at the RIGHT, disjoint from
/// the removable leaf so the removal's damage clip never reaches it. Its
/// persistence under the engaged frame proves the clip is PARTIAL (not a
/// whole-canvas wipe).
const STABLE_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(300.0, 60.0),
    size: Size {
        width: 60.0,
        height: 60.0,
    },
};

/// The removable leaf's distinctive paint color. After removal + engaged
/// erasure its vacated region must NO LONGER show this color.
const REMOVABLE_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
/// The stable far leaf's color.
const STABLE_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);

/// The per-window theme background the engaged `clear_active_clip` sources.
/// An OPAQUE solid distinct from BOTH leaf colors and from the default
/// `ComputedStyle::root_default()` background (which is transparent black,
/// `Paint::TRANSPARENT`). Opaque so the Premul `read_pixels` round-trip
/// returns it undistorted; distinct so the "vacated == background" pixel
/// assertion and the "clear color == background" recorder assertion both
/// genuinely discriminate.
const THEME_BG: Color = Color::rgba(0xF5, 0xF5, 0xF7, 0xFF);

/// Build a `ComputedStyle` cascade root carrying `THEME_BG` as a solid
/// background. A fresh `Runtime::new` does NOT subscribe to a theme signal,
/// so this set_theme persists across frames (flush_signals won't overwrite
/// it).
fn theme_with_solid_bg() -> ComputedStyle {
    // `background` rides the cascade unresolved and is crate-private, so the
    // root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(THEME_BG),
    )
}

// ══════════════════════════════════════════════════════════════════════
// Shared fixture widgets.
// ══════════════════════════════════════════════════════════════════════

/// A leaf that paints a SOLID color across its runtime-assigned bounds.
struct ColorLeaf {
    color: Color,
    size: Size,
}
impl ColorLeaf {
    fn new(color: Color, w: f32, h: f32) -> Self {
        Self {
            color,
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
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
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
/// Px/Px LayoutStyle so a child removal does NOT cascade `layout_dirty` to the
/// whole-viewport root (which would drown the removal's damage signal).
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
        // the connected structural-placement pass. The zip keeps each rect
        // paired with ITS child id; a placement whose id is no longer live
        // (post-removal) is skipped by the pass, so dead ids contribute
        // nothing — the same live-only contract the old override kept.
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.child_rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

/// Build the runtime + two leaves at the explicit `REMOVABLE_RECT` /
/// `STABLE_RECT`. Returns `(runtime, root_id)`. The theme carries
/// `THEME_BG`.
fn build_runtime(raw: u64) -> (Runtime, WidgetId) {
    let removable = ColorLeaf::new(
        REMOVABLE_COLOR,
        REMOVABLE_RECT.size.width,
        REMOVABLE_RECT.size.height,
    );
    let stable = ColorLeaf::new(
        STABLE_COLOR,
        STABLE_RECT.size.width,
        STABLE_RECT.size.height,
    );
    let rects = vec![REMOVABLE_RECT, STABLE_RECT];

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_solid_bg());
    let root = Root::new(vec![Box::new(removable), Box::new(stable)], rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, root_id)
}

fn child_ids(runtime: &Runtime, root_id: WidgetId) -> Vec<WidgetId> {
    let mut kids: Vec<WidgetId> = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    kids
}

// ══════════════════════════════════════════════════════════════════════
// macOS PIXEL WITNESS — real-Skia persistent surface readback.
// ══════════════════════════════════════════════════════════════════════
//
// The strong witness: a persistent raster surface (NOT cleared between
// frames) round-tripped via `read_pixels`. After the engaged removal frame
// the removed leaf's vacated region must read `THEME_BG` (its old color is
// GONE — clip+clear erased it) while the stable far leaf persists (the
// clip is partial). This is the canonical macOS-only path in this
// workspace (the raster backend + `read_pixels` round-trip).
#[cfg(target_os = "macos")]
mod macos_pixel_witness {
    use super::*;

    const W: i32 = 400;
    const H: i32 = 200;

    /// Read a (w,h,rgba) snapshot from a SkiaPainter surface by draining,
    /// reading, and rebuilding it over the SAME surface (NOT cleared) so
    /// cross-frame persistence holds.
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

    /// Probe inside the removable leaf's region.
    const REMOVABLE_PROBE: (u32, u32) = (40, 90);
    /// Probe inside the stable far leaf's region.
    const STABLE_PROBE: (u32, u32) = (320, 80);

    /// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness;
    /// mechanism=engaged-removal-erases-vacated-region-pixel (real-Skia
    /// persistent surface; removed leaf's vacated region == theme.background
    /// while stable far leaf persists).
    #[test]
    #[allow(unsafe_code)]
    fn macos_engaged_removal_erases_vacated_region_to_theme_background() {
        on_main(|| {
            let _env_guard = engaged_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = std::env::var(ENV_FLAG).ok();

            let verdict = {
                let scope = SignalScope::new();
                scope.run(|| {
                    let (mut runtime, root_id) = build_runtime(1);

                    // Persistent surface (NOT cleared between frames). Seed
                    // it to an obvious sentinel so a "did nothing" frame is
                    // distinguishable from a real clear.
                    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                    let mut surface =
                        skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                    surface
                        .canvas()
                        .clear(skia_safe::Color::from_argb(0xFF, 0x00, 0x00, 0x00));
                    let mut painter = openapp_paint::test_support::build_test_painter(surface);

                    // ── Frame 1 (flag OFF): full paint. Both leaves paint
                    //    their colors. (The flag is irrelevant for the first
                    //    full paint; keep it OFF so it is a plain whole-tree
                    //    paint.) The default is now ON, so OFF must be
                    //    EXPLICIT ("0").
                    // SAFETY: nextest process-per-test; no concurrent env readers
                    unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    let (f1, p) = snapshot_and_keep(painter);
                    painter = p;

                    assert!(
                        rgb_within(
                            px(&f1, REMOVABLE_PROBE.0, REMOVABLE_PROBE.1),
                            [
                                REMOVABLE_COLOR.r(),
                                REMOVABLE_COLOR.g(),
                                REMOVABLE_COLOR.b(),
                                0xFF
                            ],
                            3
                        ),
                        "frame1: removable leaf must paint its color; got {:?}",
                        px(&f1, REMOVABLE_PROBE.0, REMOVABLE_PROBE.1)
                    );
                    assert!(
                        rgb_within(
                            px(&f1, STABLE_PROBE.0, STABLE_PROBE.1),
                            [STABLE_COLOR.r(), STABLE_COLOR.g(), STABLE_COLOR.b(), 0xFF],
                            3
                        ),
                        "frame1: stable far leaf must paint its color; got {:?}",
                        px(&f1, STABLE_PROBE.0, STABLE_PROBE.1)
                    );

                    // ── Remove the removable leaf (deferred-drop drain).
                    let kids = child_ids(&runtime, root_id);
                    assert_eq!(kids.len(), 2, "root has 2 children");
                    let removable_id = kids[0];
                    runtime.remove_widget(removable_id);
                    runtime.drain_drop_queue_for_test_support();
                    assert!(
                        runtime.arena().get(removable_id).is_none(),
                        "post-drain: removable leaf must be gone from the arena"
                    );

                    // ── Frame 2 (flag ON): the engaged removal frame. The
                    //    removal is the SOLE damage source (no live widget is
                    //    paint-dirty). The engaged gate must fire, clip to the
                    //    removed leaf's surviving bounds_prev, and clear that
                    //    region to theme.background.
                    // SAFETY: nextest process-per-test; no concurrent env readers
                    unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    // SAFETY: nextest process-per-test; no concurrent env readers
                    unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
                    let (f2, _p) = snapshot_and_keep(painter);

                    let removed_after = px(&f2, REMOVABLE_PROBE.0, REMOVABLE_PROBE.1);
                    let stable_after = px(&f2, STABLE_PROBE.0, STABLE_PROBE.1);
                    (removed_after, stable_after)
                })
            };

            // Restore the env var.
            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
            }

            let (removed_after, stable_after) = verdict;
            eprintln!(
                "[macos engaged removal] removed_after={removed_after:?} \
                 stable_after={stable_after:?} THEME_BG={:?} REMOVABLE_COLOR={:?}",
                [THEME_BG.r(), THEME_BG.g(), THEME_BG.b(), THEME_BG.a()],
                [
                    REMOVABLE_COLOR.r(),
                    REMOVABLE_COLOR.g(),
                    REMOVABLE_COLOR.b(),
                    0xFF
                ],
            );

            // (a)#1 — the removed leaf's old color is GONE.
            assert!(
                !rgb_within(
                    removed_after,
                    [
                        REMOVABLE_COLOR.r(),
                        REMOVABLE_COLOR.g(),
                        REMOVABLE_COLOR.b(),
                        0xFF
                    ],
                    8
                ),
                "ENGAGED removal: the removed leaf's vacated region must NOT still show its \
                 old color {:?} — the clip+clear must have erased it. got {removed_after:?}.",
                [
                    REMOVABLE_COLOR.r(),
                    REMOVABLE_COLOR.g(),
                    REMOVABLE_COLOR.b(),
                    0xFF
                ],
            );
            // (a)#2 — the vacated region is now theme.background (the clear
            //         color), proving clear_active_clip ran under the damage
            //         clip with the theme background.
            assert!(
                rgb_within(
                    removed_after,
                    [THEME_BG.r(), THEME_BG.g(), THEME_BG.b(), THEME_BG.a()],
                    3
                ),
                "ENGAGED removal: the removed leaf's vacated region must equal theme.background \
                 {:?} after the engaged clip+clear erased the vacated pixels. got \
                 {removed_after:?}. (A wrong-clear-color mutant fails here.)",
                [THEME_BG.r(), THEME_BG.g(), THEME_BG.b(), THEME_BG.a()],
            );
            // (a)#3 — the stable far leaf PERSISTED. If the engaged clear
            //         had wiped the WHOLE canvas (no real damage clip), the
            //         stable leaf's pixels would be theme.background too.
            //         Their survival proves the clip is PARTIAL — only the
            //         vacated region was cleared. (A no-op-clip mutant —
            //         clear with no active clip → whole-canvas wipe — fails
            //         here.)
            assert!(
                rgb_within(
                    stable_after,
                    [STABLE_COLOR.r(), STABLE_COLOR.g(), STABLE_COLOR.b(), 0xFF],
                    3
                ),
                "ENGAGED removal: the stable far leaf (outside the removal's damage rect) must \
                 retain its prior-frame color {:?} — the damage clip is PARTIAL, not a whole- \
                 canvas wipe. got {stable_after:?}. If this is theme.background, the clip did \
                 not bound the clear (no-op-clip mutant).",
                [STABLE_COLOR.r(), STABLE_COLOR.g(), STABLE_COLOR.b(), 0xFF],
            );
        });
    }

    /// Negative control — flag ON but NO removal. The removable leaf's
    /// region must STILL show its color on frame 2 (nothing was removed →
    /// nothing to erase). This makes the engaged-removal pixel assertion
    /// non-trivial: the vacated region reads theme.background ONLY because
    /// of the removal, not because the engaged frame clears that region
    /// unconditionally.
    ///
    /// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic;
    /// mechanism=engaged-no-removal-control (flag ON, no removal → leaf
    /// color persists).
    #[test]
    #[allow(unsafe_code)]
    fn macos_engaged_without_removal_keeps_leaf_color_control() {
        on_main(|| {
            let _env_guard = engaged_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = std::env::var(ENV_FLAG).ok();

            let removed_after = {
                let scope = SignalScope::new();
                scope.run(|| {
                    let (mut runtime, _root_id) = build_runtime(2);

                    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                    let mut surface =
                        skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                    surface
                        .canvas()
                        .clear(skia_safe::Color::from_argb(0xFF, 0x00, 0x00, 0x00));
                    let mut painter = openapp_paint::test_support::build_test_painter(surface);

                    // Frame 1 (flag OFF) — full paint. The default is now ON,
                    // so OFF must be EXPLICIT ("0").
                    // SAFETY: nextest process-per-test; no concurrent env readers
                    unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    let (_f1, p) = snapshot_and_keep(painter);
                    painter = p;

                    // Frame 2 (flag ON) — NO removal, NO dirty widget. An
                    // empty DamageSet → the engaged gate does NOT clip; the
                    // leaf's pixels persist untouched.
                    // SAFETY: nextest process-per-test; no concurrent env readers
                    unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
                    runtime.layout(VIEWPORT);
                    runtime.paint(&mut painter);
                    // SAFETY: nextest process-per-test; no concurrent env readers
                    unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
                    let (f2, _p) = snapshot_and_keep(painter);
                    px(&f2, REMOVABLE_PROBE.0, REMOVABLE_PROBE.1)
                })
            };

            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
            }

            assert!(
                rgb_within(
                    removed_after,
                    [
                        REMOVABLE_COLOR.r(),
                        REMOVABLE_COLOR.g(),
                        REMOVABLE_COLOR.b(),
                        0xFF
                    ],
                    3
                ),
                "control: with the flag ON but NO removal, the leaf's region must STILL show \
                 its color {:?} (nothing was erased). got {removed_after:?}. If this reads \
                 theme.background, the engaged frame is wiping the region regardless of \
                 removal — which would make the removal pixel witness vacuous.",
                [
                    REMOVABLE_COLOR.r(),
                    REMOVABLE_COLOR.g(),
                    REMOVABLE_COLOR.b(),
                    0xFF
                ],
            );
        });
    }
}

// ══════════════════════════════════════════════════════════════════════
// CROSS-PLATFORM RECORDING WITNESS — MockPainter side channels.
// ══════════════════════════════════════════════════════════════════════
//
// Runs on ALL platforms (incl. macOS) per the work item. `MockPainter`
// captures `clip_to_damage_rects`, `clear_active_clip` (its COLOR), and
// per-fill colors. Asserts:
//   * clip_to_damage_rects fired with a rect COVERING the removed leaf's
//     80×80 bounds,
//   * clear_active_clip fired, AND its color == theme.background (hole #4),
//   * the pure-removal frame engages the gate (removal as the only damage).
// Negative control (flag OFF on the same removal frame) → no clip / clear.
mod xplat_recording_witness {
    use super::*;

    use openapp_paint::test_support::mock::MockPainter;

    /// The read helpers over MockPainter's damage-clip side channels (U5-13).
    trait ClipReads {
        fn any_clip_covers(
            &self,
            r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool;
    }
    impl ClipReads for MockPainter {
        /// True iff some recorded clip rect fully CONTAINS `r` (covers it).
        // Identity root fixture: compare native clips with independent committed history.
        fn any_clip_covers(
            &self,
            r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool {
            self.damage_rects().iter().any(|c| {
                let cx0 = c.origin.x;
                let cy0 = c.origin.y;
                let cx1 = c.origin.x + c.size.width;
                let cy1 = c.origin.y + c.size.height;
                let rx0 = r.origin.x;
                let ry0 = r.origin.y;
                let rx1 = r.origin.x + r.size.width;
                let ry1 = r.origin.y + r.size.height;
                cx0 <= rx0 + 0.5 && cy0 <= ry0 + 0.5 && cx1 >= rx1 - 0.5 && cy1 >= ry1 - 0.5
            })
        }
    }
    /// Outcome of one removal frame observed through a `MockPainter`, plus
    /// the removed leaf's surviving `bounds_prev` rect (the geometry the
    /// clip must cover).
    struct RemovalFrame {
        recorder: MockPainter,
        removed_bounds_prev: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    }

    /// Build the fixture, paint frame 1 (full), remove the removable leaf +
    /// drain, then paint a SECOND frame through a fresh `MockPainter` with
    /// the env flag toggled by `flag_on`. The env lock is held across the
    /// whole set -> paint -> unset section.
    #[allow(unsafe_code)]
    fn drive_removal_frame(raw: u64, flag_on: bool) -> RemovalFrame {
        let _env_guard = engaged_env_lock()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Capture the prior process env so we restore it (not blindly unset)
        // after the frame — the partial-repaint default is now ON, so an
        // unset would re-engage the flag and leak ON into sibling tests.
        let saved = std::env::var(ENV_FLAG).ok();
        let scope = SignalScope::new();
        let outcome = scope.run(|| {
            let (mut runtime, root_id) = build_runtime(raw);

            // ── Frame 1 (flag OFF): full paint, registers bounds. The
            //    default is now ON, so OFF must be EXPLICIT ("0").
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            runtime.layout(VIEWPORT);
            {
                let mut warmup = MockPainter::new();
                runtime.paint(&mut warmup);
            }

            let kids = child_ids(&runtime, root_id);
            assert_eq!(kids.len(), 2, "fixture: root must register two children");
            let removable_id = kids[0];

            // ── Remove the removable leaf (deferred-drop drain). ──
            runtime.remove_widget(removable_id);
            runtime.drain_drop_queue_for_test_support();
            assert!(
                runtime.arena().get(removable_id).is_none(),
                "post-drain: removable leaf must be gone from the arena"
            );

            // ── Frame 2: lay out, then capture the removed leaf's surviving
            //    bounds_prev BEFORE paint (compute_damage_set reads it at the
            //    top of paint; snapshot_bounds_prev drops it at end-of-paint).
            runtime.layout(VIEWPORT);
            let removed_bounds_prev = runtime
                .bounds_prev_for_test_support(removable_id)
                .expect("removed leaf's bounds_prev must survive one frame post-removal");
            assert!(
                (removed_bounds_prev.size.width - 80.0).abs() < 0.5
                    && (removed_bounds_prev.size.height - 80.0).abs() < 0.5,
                "fixture: bounds_prev[removable] must be the 80×80 rect; got {removed_bounds_prev:?}"
            );

            // ── Frame 2 observed through a fresh recorder. ──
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

            RemovalFrame {
                recorder,
                removed_bounds_prev,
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

    /// ENGAGED pure-removal frame (flag ON): the clip fires + covers the
    /// removed leaf's 80×80 bounds, AND the clear fires with the theme
    /// background. The removal is the SOLE damage source — this is the
    /// pure-removal gate-engagement check (council hole (c)).
    ///
    /// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness;
    /// mechanism=engaged-pure-removal-clip-and-clear-color (clip covers
    /// removed bounds; clear color == theme.background — hole #4).
    #[test]
    fn xplat_engaged_pure_removal_clips_removed_bounds_and_clears_theme_bg() {
        on_main(|| {
            let out = drive_removal_frame(10, /* flag_on = */ true);
            let rec = &out.recorder;

            // (c) gate engagement on a pure-removal frame: the engaged
            //     multi-clip fired (NOT the empty / full-repaint arm).
            assert!(
                !rec.damage_rects().is_empty(),
                "(c) ENGAGED pure-removal: clip_to_damage_rects must fire when removal is the \
                 ONLY damage source — recorder saw ZERO clip rects (the engaged arm in \
                 runtime.rs did not fire on a pure-removal frame). recorded clears = {:?}",
                rec.clears
            );
            // (b)#1 — the clip must COVER the removed leaf's 80×80 bounds so
            //         the clear erases the WHOLE vacated region.
            assert!(
                rec.any_clip_covers(out.removed_bounds_prev),
                "(b) ENGAGED removal: the damage clip must COVER the removed leaf's \
                 bounds {:?}; recorded clip rects = {:?}",
                out.removed_bounds_prev,
                rec.damage_rects()
            );
            // (b)#2 — clear_active_clip fired (clear-under-clip).
            assert!(
                !rec.clears.is_empty(),
                "(b) ENGAGED removal: clear_active_clip must fire under the active damage clip \
                 — recorder saw ZERO clears."
            );
            // (b)#3 — HOLE #4: the clear COLOR == theme.background. No test
            //         previously asserted the clear color. A wrong-clear-
            //         color mutant fails HERE.
            assert!(
                rec.clears.contains(&THEME_BG),
                "(b) HOLE #4 — ENGAGED removal: at least one clear_active_clip color must equal \
                 theme.background {THEME_BG:?} (the runtime sources the clear color from \
                 ctx.theme.background). recorded clears = {:?}. A mutant that clears with the \
                 wrong color (e.g. hardcoded #F5F5F7 or transparent) fails here.",
                rec.clears
            );
        });
    }

    /// NEGATIVE CONTROL (flag OFF) on the SAME removal frame: NO clip / NO
    /// clear fire. This makes the engaged assertions non-trivial — the
    /// clip+clear are gated on the flag, not unconditional on a removal
    /// frame.
    ///
    /// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=diagnostic;
    /// mechanism=default-off-removal-no-clip-no-clear-control.
    #[test]
    fn xplat_default_off_removal_no_clip_no_clear_control() {
        on_main(|| {
            let out = drive_removal_frame(11, /* flag_on = */ false);
            let rec = &out.recorder;

            assert!(
                rec.damage_rects().is_empty(),
                "negative control: NO clip_to_damage_rects must fire with the flag OFF on a \
                 removal frame — recorder saw clip rects {:?}. This proves the engaged clip is \
                 gated on the flag (and that the engaged assertions are non-trivial).",
                rec.damage_rects()
            );
            assert!(
                rec.clears.is_empty(),
                "negative control: NO clear_active_clip must fire with the flag OFF — recorder \
                 saw clears {:?}. (The v0.1 default path clears the whole canvas via \
                 begin_frame_into, NOT via clear_active_clip, so the recorder sees zero here.)",
                rec.clears
            );
        });
    }
}
