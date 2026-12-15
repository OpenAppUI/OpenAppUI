//! **Temporal frame-equality safety-net — IN-PROCESS replacement for the
//! release-binary harness in
//! `seam_temporal_first_frame_matches_steady_state.rs`.**
//!
//! The release-binary harness spawns example binaries and dumps frames; it
//! needs a GUI session and is `#[ignore]`'d (not headless-fixable). This
//! file rebuilds the SAME safety-net **in-process** by driving the
//! production `Runtime::paint` over a PERSISTENT Skia surface for two
//! consecutive frames with NO state change between them (idle), reading
//! back the real pixel buffer each frame, and asserting frame-2 bytes are
//! byte-identical to frame-1.
//!
//! # The invariant under test
//!
//! `runtime.rs:5725-5727` cites frame-N == frame-1 byte equality as the
//! safety net that the gate-OFF (v0.1 default) design preserves: when
//! partial repaint is disabled, `damage_rect` is zeroed (`runtime.rs:5810`)
//! so EVERY widget repaints every frame and an idle frame reproduces the
//! prior frame's pixels exactly. The gate-ON (engaged) design must ALSO
//! reproduce an idle frame byte-for-byte: with nothing dirty, the damage
//! set is empty/cleaned and re-blitting under the clip (or skipping clean
//! regions on a persistent surface) leaves the surface bit-identical.
//!
//! # What mutants this kills
//!
//! - A mutant that skips re-blitting clean regions **on a freshly-cleared
//!   surface** (gate OFF path that wrongly engages the skip) → frame 2
//!   would show the cleared background where frame 1 showed widget pixels
//!   → bytes differ → RED.
//! - A mutant that paints garbage / a different color outside the damage
//!   rect → frame 2 pixels differ from frame 1 → RED.
//! - A mutant that makes the gate-ON engaged path clear the WHOLE canvas
//!   (losing cross-frame persistence) or fail to re-establish identical
//!   pixels → the ON arm's frame-2 != frame-1 → RED.
//!
//! # Both arms (flag OFF and flag ON)
//!
//! - **Arm OFF (default):** env var UNSET. Two idle frames over a
//!   persistent surface MUST be byte-identical (every widget repaints;
//!   `damage_rect` zeroed). This pins the documented v0.1 default.
//! - **Arm ON (engaged):** env var SET. Two idle frames MUST ALSO be
//!   byte-identical. With NOTHING dirty between the frames, the engaged
//!   damage set is empty so the multi-clip is skipped and the surface is
//!   left untouched — the prior frame's pixels persist verbatim.
//!
//! # Env-var hygiene (RULE 4)
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global and `cargo
//! test` runs test fns of one binary as threads. The engaged-arm
//! critical section that sets/unsets the var is guarded by a file-local
//! `static ENV_LOCK: Mutex<()>` held for the whole set→drive→restore
//! window so a parallel test fn in this binary cannot observe the var
//! mid-flight. (Sibling pattern: `partial_repaint_skip_path_seam.rs`
//! runs both arms in ONE fn; here the two arms are separate `#[test]`
//! fns so the explicit lock is required.)
//!
//! # macOS-gated real-Skia readback
//!
//! Like `partial_repaint_skip_path_seam.rs` Arm B, this reads back real
//! Skia pixels via `read_pixels`. v0.1 is macOS; CI is macos-14. The
//! whole file is `#![cfg(target_os = "macos")]`.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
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
// Acquired at the top of the engaged-arm test fn and held across the
// entire set→drive→restore window so a parallel test fn in this binary
// cannot observe `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` mid-flight.
static ENV_LOCK: Mutex<()> = Mutex::new(());

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────
//
// A leaf that paints a solid color across its runtime-assigned bounds.
// The color is signal-driven (read in paint → PaintOnly edge) but we
// DO NOT write it between the two frames in any test here — the frames
// are deliberately idle.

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
/// Px/Px LayoutStyle so the ancestor dirty-cascade stops here.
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

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

// Two disjoint solid leaves — enough non-blank pixels that a "skip
// re-blit on a cleared surface" mutant or a "paint garbage outside
// damage" mutant will produce a visibly different second frame.
const A_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const B_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);

/// Read a full RGBA snapshot from a SkiaPainter surface by draining,
/// reading, and rebuilding the painter over the SAME surface (NOT
/// cleared) so cross-frame persistence holds.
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
/// plus a small context window, for diagnostics.
fn first_diff(a: &[u8], b: &[u8]) -> Option<(usize, [u8; 4], [u8; 4])> {
    debug_assert_eq!(a.len(), b.len());
    for i in 0..a.len() {
        if a[i] != b[i] {
            // Decode the pixel containing byte i.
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

const A_PROBE: (u32, u32) = (40, 90);
const B_PROBE: (u32, u32) = (300, 90);

/// Build the runtime + two disjoint leaves. Returns the runtime ready
/// for layout/paint.
fn build() -> Runtime {
    let leaf_a = ColorLeaf::new(A_COLOR, 80.0, 80.0);
    let leaf_b = ColorLeaf::new(B_COLOR, 80.0, 80.0);
    let rects = vec![
        openapp_geo::space::Rect::new(20.0, 60.0, 80.0, 80.0),
        openapp_geo::space::Rect::new(280.0, 60.0, 80.0, 80.0),
    ];
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let root = Root::new(vec![Box::new(leaf_a), Box::new(leaf_b)], rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    runtime
}

/// Drive `n_frames` idle frames over a freshly-cleared PERSISTENT
/// surface (white background). NO signal write or layout-affecting
/// change happens between frames — each frame re-runs `layout` + `paint`
/// on the same unchanged tree. Returns the per-frame RGBA snapshots.
///
/// The surface is cleared to white ONCE before frame 1, then NOT cleared
/// between frames (cross-frame persistence — the production
/// `RasterSurface` is persistent in the real event loop).
fn drive_idle_frames(n_frames: usize) -> Vec<Vec<u8>> {
    let mut runtime = build();

    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
    let mut painter = openapp_paint::test_support::build_test_painter(surface);

    let mut frames = Vec::with_capacity(n_frames);
    for _ in 0..n_frames {
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (snap, p) = snapshot_and_keep(painter);
        painter = p;
        frames.push(snap);
    }
    drop(painter);
    frames
}

/// Core body shared by both arms: assert frame 1 actually rendered both
/// leaves (so the equality assertion is non-vacuous — a black/blank
/// surface would also be "equal"), then assert every later frame is
/// byte-identical to frame 1.
fn assert_idle_frames_byte_identical(arm: &str) {
    let frames = drive_idle_frames(3);
    assert_eq!(frames.len(), 3, "{arm}: drove 3 frames");

    let f1 = &frames[0];

    // Non-vacuity: frame 1 painted real widget pixels (not a blank
    // surface). If the surface were blank, frame-N == frame-1 would be
    // trivially true and the safety net would be meaningless.
    assert!(
        rgb_within(
            px(f1, A_PROBE.0, A_PROBE.1),
            [A_COLOR.r(), A_COLOR.g(), A_COLOR.b(), 0xFF],
            3
        ),
        "{arm} frame1: leaf A must paint its color (non-vacuity guard); got {:?}",
        px(f1, A_PROBE.0, A_PROBE.1)
    );
    assert!(
        rgb_within(
            px(f1, B_PROBE.0, B_PROBE.1),
            [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF],
            3
        ),
        "{arm} frame1: leaf B must paint its color (non-vacuity guard); got {:?}",
        px(f1, B_PROBE.0, B_PROBE.1)
    );

    // THE invariant: every idle frame is byte-identical to frame 1.
    for (n, fk) in frames.iter().enumerate().skip(1) {
        match first_diff(f1, fk) {
            None => {}
            Some((byte_idx, pa, pb)) => {
                let pixel_idx = byte_idx / 4;
                let x = pixel_idx % (W as usize);
                let y = pixel_idx / (W as usize);
                panic!(
                    "{arm}: TEMPORAL FRAME-EQUALITY VIOLATED — frame {} differs from frame 1 \
                     (idle, no state change). First diff at byte {byte_idx} = pixel ({x},{y}): \
                     frame1={pa:?} frame{}={pb:?}. The frame-N==frame-1 safety net \
                     (runtime.rs:5725-5727) is broken: an idle re-paint did not reproduce the \
                     prior frame's pixels (a skip/garbage-outside-damage mutant, or a lost \
                     cross-frame persistence in the engaged path).",
                    n + 1,
                    n + 1,
                );
            }
        }
    }
}

// ── Arm OFF — the documented v0.1 default (flag UNSET) ─────────────────

/// With `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` UNSET (default), three
/// consecutive idle frames over a persistent surface are byte-identical.
/// `damage_rect` is zeroed so every widget repaints every frame —
/// frame-N reproduces frame-1 exactly.
#[test]
#[allow(unsafe_code)]
fn temporal_frame_equality_idle_frames_byte_identical_flag_off() {
    on_main(|| {
        // Defensive: ensure the var is unset for this arm (process-
        // global; another fn in this binary may have set it). Hold the
        // env lock for the whole drive so the remove/restore is atomic
        // w.r.t. the engaged-arm fn.
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT") };

        let result = std::panic::catch_unwind(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                assert_idle_frames_byte_identical("Arm OFF (default)");
            });
        });

        // Restore the var BEFORE re-raising any panic.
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
        if let Err(p) = result {
            std::panic::resume_unwind(p);
        }
    });
}

// ── Arm ON — the engaged partial-repaint path (flag SET) ───────────────

/// With `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1` SET (engaged path),
/// three consecutive IDLE frames over a persistent surface MUST STILL be
/// byte-identical. With nothing dirty between frames the damage set is
/// empty → the multi-clip is skipped and the persistent surface is left
/// untouched → the prior frame's pixels persist verbatim. A mutant that
/// (e.g.) clears the whole canvas or repaints garbage under the engaged
/// path would break this.
///
/// Env-var critical section is guarded by the file-local `ENV_LOCK`
/// (RULE 4) held across the entire set→drive→restore window.
#[test]
#[allow(unsafe_code)]
fn temporal_frame_equality_idle_frames_byte_identical_flag_on() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT").ok();
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe {
            openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "1")
        };

        let result = std::panic::catch_unwind(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                assert_idle_frames_byte_identical("Arm ON (engaged)");
            });
        });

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
        if let Err(p) = result {
            std::panic::resume_unwind(p);
        }
    });
}
