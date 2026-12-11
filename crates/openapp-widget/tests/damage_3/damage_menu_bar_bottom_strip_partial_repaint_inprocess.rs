//! **Menu-bar bottom-strip partial-repaint witness (G7 adjudication) — a
//! dirty widget in the BOTTOM strip of a `with_menu_bar` window must
//! repaint correctly under partial repaint: the partial-repaint
//! framebuffer is BYTE-IDENTICAL to a FULL repaint of the same
//! post-change state.**
//!
//! # The suspected bug this adjudicates
//!
//! With a menu bar registered, `Runtime::layout` shifts the user tree's
//! `root_origin.y` to 28 and shrinks the root constraints by 28
//! (`runtime.rs` P4.8-fix1 branch). The damage path then takes
//! `viewport = self.bounds.get(root)` — the SHIFTED root bounds, size
//! `(w, h-28)` — and feeds only its SIZE into `DamageSet::new`. The
//! claim under test: some seam between the shifted layout frame and the
//! window-coord damage clip drops the bottom 28px of the WINDOW
//! (y ∈ [h-28, h]) from the damage clip, so a status bar parked in the
//! bottom strip silently never repaints under the engaged partial path
//! (layout correct, ink never comes).
//!
//! # The fixture
//!
//! Window 400×200; menu strip [0, 28]; user root solves at 400×172
//! anchored at (0, 28). Leaf A — the "status bar" probe — is placed
//! parent-local at (0, 152, 400, 20), i.e. WINDOW rect [180, 200]: the
//! bottom 20px strip of the window, entirely inside the suspected
//! dropped band. Leaf B is a clean leaf higher up. Recolor A only;
//! drive the same partial-vs-full two-arm sequence as
//! `partial_repaint_changed_state_matches_full_repaint_inprocess.rs`.
//!
//! # The assertion
//!
//! Non-vacuity: the post-change PARTIAL frame must show leaf A's NEW
//! color at the bottom-strip probe (this is the direct G7 red — if the
//! damage clip misses the bottom strip, the probe stays stale). Then
//! the composed invariant: partial == full, byte-for-byte.
//!
//! # Env-var hygiene (RULE 4) + macOS-gated real-Skia readback
//!
//! Mirrors the sibling witnesses: file-local `ENV_LOCK`, capture +
//! restore `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT`, singleton worker
//! thread for signal affinity, `#![cfg(target_os = "macos")]`. The
//! menu-bar registry is `thread_local!`, so registration happens on the
//! SAME worker thread that drives layout/paint, and is cleared before
//! the test returns so nothing leaks to a sibling test in this binary.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_platform_services::menu::{registry, MenuDef};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures (mirrors partial_repaint_changed_state_matches_full_repaint) ──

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

/// Root that places its children at EXPLICIT parent-local rects via the
/// post-solve `structural_placement` hook. Fixed Px/Px LayoutStyle sized to the
/// menu-bar-shrunk user viewport so the ancestor dirty-cascade stops here.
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
                .with_height(Dimension::Px(VIEWPORT.height - MENU_STRIP)),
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
/// The runtime's hardcoded in-canvas menu-bar strip height (P4.8-fix1).
const MENU_STRIP: f32 = 28.0;

// Leaf A — the "status bar" probe, dirtied. Parent-local (0, 152, 400, 20)
// under the shifted root (origin y=28, height 172) → WINDOW rect
// [180, 200]: the bottom 20px strip of the window.
const A_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const A_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);
// Leaf B — clean, higher up (parent-local (20, 20, 80, 80) → window
// [48, 128]).
const B_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);

/// WINDOW-coord probe inside leaf A's bottom-strip region.
const A_PROBE: (u32, u32) = (200, 190);
/// WINDOW-coord probe inside leaf B's region.
const B_PROBE: (u32, u32) = (60, 88);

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

fn build() -> (Runtime, Signal<Color>) {
    let leaf_a = ColorLeaf::new(A_COLOR, 400.0, 20.0);
    let a_signal = leaf_a.color.clone();
    let leaf_b = ColorLeaf::new(B_COLOR, 80.0, 80.0);
    // Parent-local rects under the shifted root: A spans the root's
    // BOTTOM 20px (window [180, 200] — the strip the G7 claim says the
    // damage clip drops); B sits higher up, disjoint from A's damage.
    let rects = vec![
        openapp_geo::space::Rect::new(0.0, VIEWPORT.height - MENU_STRIP - 20.0, 400.0, 20.0),
        openapp_geo::space::Rect::new(20.0, 20.0, 80.0, 80.0),
    ];
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let root = Root::new(vec![Box::new(leaf_a), Box::new(leaf_b)], rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, a_signal)
}

/// Drive one arm to completion over its OWN persistent surface, with the
/// in-canvas menu bar REGISTERED for the runtime's window (this thread's
/// registry — the same thread that drives layout/paint). Same two-frame
/// sequence as the sibling witness; frame 2's gate differs per `engaged`.
#[allow(unsafe_code)]
fn drive_arm(engaged: bool) -> Vec<u8> {
    let window_id = WindowId::from_raw(NonZeroU64::new(1).unwrap());
    registry::register_menu_bar(window_id, MenuDef::new("File", Vec::new()));
    let scope = SignalScope::new();
    let out = scope.run(|| {
        let (mut runtime, a_signal) = build();

        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(0xFF, 0xFF, 0xFF, 0xFF));
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        // Frame 1 — gate DISABLED in both arms (identical baseline).
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (f1, p) = snapshot_and_keep(painter);
        painter = p;

        // Fixture-geometry guard: frame 1 must actually place leaf A in
        // the WINDOW's bottom strip (menu-bar shift applied) — otherwise
        // the whole witness is testing the wrong band.
        assert!(
            rgb_within(
                px(&f1, A_PROBE.0, A_PROBE.1),
                [A_COLOR.r(), A_COLOR.g(), A_COLOR.b(), 0xFF],
                3
            ),
            "fixture guard: leaf A (status bar) must render in the window's bottom strip on \
             frame 1 with the menu bar registered; got {:?} at {:?}",
            px(&f1, A_PROBE.0, A_PROBE.1),
            A_PROBE
        );

        // Localized change: recolor ONLY leaf A.
        a_signal.set(A_COLOR_2);
        let _ = runtime.flush_signals();

        // Frame 2 — gate per arm.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, if engaged { "1" } else { "0" }) };
        runtime.layout(VIEWPORT);
        runtime.paint(&mut painter);
        let (f2, p) = snapshot_and_keep(painter);
        drop(p);
        f2
    });
    registry::clear_menu_bar(window_id);
    out
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=menu-bar-shifted-bottom-strip-damage-clip-covers-dirty-widget
/// G7 adjudication: with a menu bar registered (root shifted down 28px), a
/// dirty widget in the window's bottom strip must repaint under the engaged
/// partial path, and the partial frame must byte-equal a full repaint.
#[test]
#[allow(unsafe_code)]
fn menu_bar_bottom_strip_dirty_widget_repaints_under_partial() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();

        let result = std::panic::catch_unwind(|| {
            let p = drive_arm(/* engaged = */ true);
            let f = drive_arm(/* engaged = */ false);

            // Reference non-vacuity: the full repaint shows the new A and
            // the unchanged B.
            assert!(
                rgb_within(
                    px(&f, A_PROBE.0, A_PROBE.1),
                    [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF],
                    3
                ),
                "non-vacuity: full repaint must show leaf A's NEW color in the bottom strip; \
                 got {:?}",
                px(&f, A_PROBE.0, A_PROBE.1)
            );
            assert!(
                rgb_within(
                    px(&f, B_PROBE.0, B_PROBE.1),
                    [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF],
                    3
                ),
                "non-vacuity: full repaint must show clean leaf B's color; got {:?}",
                px(&f, B_PROBE.0, B_PROBE.1)
            );
            // THE G7 red: under the engaged partial path the bottom-strip
            // probe must show the NEW color. If the damage clip drops the
            // window's bottom strip, this probe stays stale (A_COLOR).
            assert!(
                rgb_within(
                    px(&p, A_PROBE.0, A_PROBE.1),
                    [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF],
                    3
                ),
                "G7: the dirtied bottom-strip status bar did NOT repaint under the engaged \
                 partial path with a menu bar registered — probe {:?} shows {:?} (stale = \
                 {:?}, expected new = {:?}). The damage clip dropped the window's bottom strip.",
                A_PROBE,
                px(&p, A_PROBE.0, A_PROBE.1),
                [A_COLOR.r(), A_COLOR.g(), A_COLOR.b(), 0xFF],
                [A_COLOR_2.r(), A_COLOR_2.g(), A_COLOR_2.b(), 0xFF]
            );

            // Composed invariant: partial == full, byte-for-byte.
            assert_eq!(p.len(), f.len(), "framebuffer length mismatch");
            if let Some((byte_idx, pp, ff)) = first_diff(&p, &f) {
                let pixel_idx = byte_idx / 4;
                let x = pixel_idx % (W as usize);
                let y = pixel_idx / (W as usize);
                panic!(
                    "PARTIAL != FULL for the post-change state under a registered menu bar — \
                     first diff at byte {byte_idx} = pixel ({x},{y}): partial={pp:?} \
                     full={ff:?}."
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
