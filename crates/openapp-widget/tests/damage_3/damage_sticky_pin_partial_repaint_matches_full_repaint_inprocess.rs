//! **STICKY-ON-SCROLL (v1) damage-lockstep witness — a dirty PINNED sticky
//! widget must repaint correctly under partial repaint: the partial-repaint
//! framebuffer is BYTE-IDENTICAL to a FULL repaint of the same post-change
//! state.**
//!
//! # The coverage this pins
//!
//! `paint_subtree`'s sticky mechanism paints a pinned widget's ink at
//! `rect − off + pin_y` — but the partial-repaint damage pipeline maps a
//! dirty widget's contributed rect through
//! `Runtime::map_content_rect_to_window`, which (pre-fix) folds ONLY the
//! `−off` scroll translate. Without a sticky arm the damage clip lands at
//! the UNPINNED band (`rect − off`, clipped to the viewport) while the ink
//! lands `pin_y` lower — so recoloring a pinned sticky widget under engaged
//! partial repaint leaves the pinned band's tail STALE (the clip covers only
//! the overlap of the unpinned and pinned bands). The coarse paint-side skip
//! filter (`accumulated_scroll_offset_for` at the `skip_self` intersect) has
//! the same blind spot: a pinned widget's offset-free bounds compare at the
//! wrong window band and can mis-skip.
//!
//! Extends the proven dual-render inprocess pattern of
//! `damage_scroll_offset_partial_repaint_matches_full_repaint_inprocess.rs`
//! (persistent surface, one-shot `needs_full_clear` consumed on frame 1,
//! ENV-flag hygiene under a file-local lock, singleton main-thread worker).
//!
//! # Geometry (window 400×200 — the behav sticky file's tree, scrolled deeper)
//!
//! Root(0,0) → viewport rel(20,20) 160×80, `off.y = 100` → content 160×200 →
//!   S (sticky ColorLeaf) rel(0,40) 160×30 → pin_y = 100−40 = 60 →
//!     pinned ink screen y 20..50
//!   B (plain leaf)       rel(0,70) 160×130 → ink 20..100 (under S).
//!
//! The dirty change recolors ONLY S. `off.y = 100` makes BOTH pin-blind
//! damage arms independently load-bearing (verified by neuter-runs during
//! development):
//!   - the pin-blind MAP contributes S's band as (60..90) − 100 = −40..−10,
//!     fully ABOVE the viewport → clipped to a zero-area rect → S's pinned
//!     band gets no damage at all;
//!   - the pin-blind SKIP FILTER compares that same off-window band against
//!     the (correctly pin-mapped) damage bbox 20..50 → disjoint → S
//!     self-skips and never repaints even though its damage was clipped in.
//! Either failure leaves the pinned band at frame 1's OLD color and the
//! byte-compare against the full reference diverges.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StickyEdge, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

// ── Fixtures (the proven structural-placement stubs, + sticky flag) ───

/// A leaf that paints a solid signal-driven color; sticky by flag.
struct ColorLeaf {
    color: Signal<Color>,
    size: Size,
    sticky: bool,
}
impl ColorLeaf {
    fn new(color: Color, w: f32, h: f32, sticky: bool) -> Self {
        Self {
            color: Signal::new(color),
            size: Size {
                width: w,
                height: h,
            },
            sticky,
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
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().sticky({
            let input_sticky = self.sticky;
            openapp_widget::MappingValue::computed(move |_bounds| {
                input_sticky.then_some(StickyEdge::Top)
            })
        })
    }
}

/// Structural container placing children at explicit PARENT-RELATIVE rects;
/// `scroll: Some(off)` makes it a scroll viewport (content committed
/// offset-free, painted under `translate(−off)`).
struct Placer {
    sizing: LayoutStyle,
    scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
    child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Placer {
    fn new(
        w: f32,
        h: f32,
        scroll: Option<openapp_geo::space::Point<openapp_geo::space::Content>>,
        children: Vec<(
            openapp_geo::space::Rect<openapp_geo::space::Local>,
            Box<dyn Widget>,
        )>,
    ) -> Self {
        let (child_rects, inline) = children.into_iter().unzip();
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(w))
                .with_height(Dimension::Px(h)),
            scroll,
            child_rects,
            inline,
            ids: Vec::new(),
        }
    }
}
impl Renderable for Placer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Placer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Placer"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(offset) = self.scroll {
            declare_scroll::<Self>(mount, offset);
        }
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

// ── Geometry + colors ─────────────────────────────────────────────────

const WINDOW: Size = Size {
    width: 400.0,
    height: 200.0,
};
const W: i32 = 400;
const H: i32 = 200;

fn rel(x: f32, y: f32, w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

const S_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const S_COLOR_2: Color = Color::rgba(0xE0, 0xC0, 0x10, 0xFF);
const B_COLOR: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

// Probe inside the PINNED band's TAIL (screen y 30..50) — the band a
// pin-blind damage pipeline leaves stale (see the module doc).
const PIN_TAIL_PROBE: (u32, u32) = (100, 45);
// Probe below the pinned band — B scrolling normally (screen y 50..100).
const BELOW_PROBE: (u32, u32) = (100, 55);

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
            let s = (i / 4) * 4;
            return Some((
                i,
                [a[s], a[s + 1], a[s + 2], a[s + 3]],
                [b[s], b[s + 1], b[s + 2], b[s + 3]],
            ));
        }
    }
    None
}

/// Build the sticky tree with S's INITIAL color; returns the runtime + S's
/// color signal.
fn build(s_color0: Color) -> (Runtime, Signal<Color>) {
    let s = ColorLeaf::new(s_color0, 160.0, 30.0, true);
    let s_signal = s.color.clone();
    let b = ColorLeaf::new(B_COLOR, 160.0, 130.0, false);
    let content = Placer::new(
        160.0,
        200.0,
        None,
        vec![
            (rel(0.0, 40.0, 160.0, 30.0), Box::new(s) as Box<dyn Widget>),
            (rel(0.0, 70.0, 160.0, 130.0), Box::new(b)),
        ],
    );
    let viewport = Placer::new(
        160.0,
        80.0,
        // 100 (not 60): deep enough that S's UNPINNED band (−40..−10) is
        // fully off-viewport — making both the damage-map fold AND the
        // coarse skip filter's pin fold independently load-bearing.
        Some(openapp_geo::space::Point::new(0.0, 100.0)),
        vec![(
            rel(0.0, 0.0, 160.0, 200.0),
            Box::new(content) as Box<dyn Widget>,
        )],
    );
    let root = Placer::new(
        WINDOW.width,
        WINDOW.height,
        None,
        vec![(
            rel(20.0, 20.0, 160.0, 80.0),
            Box::new(viewport) as Box<dyn Widget>,
        )],
    );
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, s_signal)
}

/// Read back a full RGBA snapshot from the painter (consumes it).
fn snapshot_final(painter: openapp_paint::SkiaPainter<'static>) -> Vec<u8> {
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
    rgba
}

/// FULL-repaint reference of the POST-CHANGE state: a fresh runtime whose
/// sticky leaf STARTS at `S_COLOR_2`, one all-dirty engaged frame.
#[allow(unsafe_code)]
fn render_full_reference() -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let (mut runtime, _s_signal) = build(S_COLOR_2);
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        runtime.layout(WINDOW);
        runtime.paint(&mut painter);
        snapshot_final(painter)
    })
}

/// PARTIAL-repaint render of the same post-change state: frame 1 paints the
/// OLD sticky color (engaged — consumes the surface's one-shot
/// `needs_full_clear`), the sticky leaf is recolored, and frame 2 is a
/// partial-repaint frame over the SAME persistent surface (no painter
/// rebuild, so the multi-clip genuinely bites). Returns frame 2.
#[allow(unsafe_code)]
fn render_partial() -> Vec<u8> {
    let scope = SignalScope::new();
    scope.run(|| {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let (mut runtime, s_signal) = build(S_COLOR);
        let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);

        // Frame 1 — engaged, all-dirty → full-repaint set; consumes
        // `needs_full_clear` so frame 2's partial multi-clip bites.
        runtime.layout(WINDOW);
        runtime.paint(&mut painter);

        // Localized change — recolor ONLY the pinned sticky leaf.
        s_signal.set(S_COLOR_2);
        let _ = runtime.flush_signals();

        // Frame 2 — partial repaint over the persistent surface.
        runtime.layout(WINDOW);
        runtime.paint(&mut painter);
        snapshot_final(painter)
    })
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=partial-repaint-damage-folds-sticky-pin-alongside-scroll-offset
/// Recoloring a PINNED sticky widget under engaged partial repaint must
/// produce a framebuffer byte-identical to a full repaint of the same
/// post-change state — the damage map and the coarse skip filter must fold
/// `+pin_y` in alongside the `−off` scroll fold.
#[test]
#[allow(unsafe_code)]
fn damage_partial_matches_full_for_dirty_pinned_sticky() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();
        let result = std::panic::catch_unwind(run_witness);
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

fn run_witness() {
    let p = render_partial();
    let f = render_full_reference();

    // Non-vacuity #1 (the sticky-paint observable): the pinned band's TAIL
    // (screen 30..50 — S over B) shows S's NEW color in the full reference.
    // RED while the paint mechanism is absent (B shows there instead).
    let s2 = [S_COLOR_2.r(), S_COLOR_2.g(), S_COLOR_2.b(), 0xFF];
    let tail_full = px(&f, PIN_TAIL_PROBE.0, PIN_TAIL_PROBE.1);
    assert!(
        rgb_within(tail_full, s2, 3),
        "non-vacuity: the pinned sticky band's tail {PIN_TAIL_PROBE:?} must show S's NEW color \
         in the post-change full-repaint frame (S pinned at screen 20..50, over B); got \
         {tail_full:?} (S_new={s2:?})"
    );
    // Non-vacuity #2: below the pinned band B scrolls normally.
    let b_rgb = [B_COLOR.r(), B_COLOR.g(), B_COLOR.b(), 0xFF];
    let below_full = px(&f, BELOW_PROBE.0, BELOW_PROBE.1);
    assert!(
        rgb_within(below_full, b_rgb, 3),
        "geometry guard: below the pinned band {BELOW_PROBE:?} must show B in the full \
         reference; got {below_full:?} (B={b_rgb:?})"
    );

    // THE invariant: partial == full, byte-for-byte. A pin-blind damage map
    // clips S's repaint to the unpinned overlap band (20..30) and leaves the
    // pinned tail (30..50) at frame 1's OLD color.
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
            "PARTIAL != FULL for a dirty PINNED STICKY widget — first diff at byte {byte_idx} = \
             pixel ({x},{y}): partial={pp:?} full={ff:?}. The partial-repaint damage pipeline \
             ignored the sticky pin: the widget's ink lands at rect − off + pin_y, so \
             map_content_rect_to_window (and the coarse skip filter's accumulated offset) must \
             fold the `+pin_y` of every sticky-pinned node crossed on the ancestor walk."
        );
    }
}

/// w5-14b — declare this fixture a `children` scroll viewport at `offset` (the
/// one door for a child scroll translation): the content extent is the bounds
/// plus the offset, so the runtime's clamp keeps the offset exactly. An
/// arena-only witness (no runtime, so no commit) starts from an unbounded
/// range, which the runtime's first commit replaces with the real extents.
fn declare_scroll<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    offset: openapp_geo::space::Point<openapp_geo::space::Content>,
) {
    let controller = openapp_widget::ScrollController::new();
    controller.set_content_size_for_test(Size {
        width: 1.0e6,
        height: 1.0e6,
    });
    controller.scroll_to(offset);
    mount.scroll_viewport(
        openapp_widget::ScrollViewport::new(
            &controller,
            openapp_widget::ScrollAxes::Both,
            openapp_widget::EdgePolicy::Chain,
        )
        .children()
        .extent(move |_: &W, _ctx, bounds| Size {
            width: bounds.size.width + offset.x,
            height: bounds.size.height + offset.y,
        }),
    );
}
