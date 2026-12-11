//! phase5.3 p5-3-07 — **B6: FOUR-STATE PIXEL** — a `Signal<LoadState>` flips
//! Idle→Loading→Ready→Failed and the PUBLIC [`openapp_widget::dynamic`]
//! node swaps the rendered subtree TYPE on each flip.
//!
//! ## What this pins (band-aid-immune — the DUAL atomicity proof)
//!
//! Per flip, after a ≥2-frame settle pump + drop-queue drain, BOTH:
//!
//!   (1) **NEW pixels** — the dominant color of the `Dynamic` node's painted
//!       region equals the NEW state's distinctive solid (read off `read_pixels`
//!       on the macOS pixel arm / the `ColorRecorder`'s captured fill colors on
//!       the cross-platform arm). The four states map to four DISTINCT widget
//!       TYPES, each painting a distinct opaque solid — so "the pixels changed"
//!       means "the subtree TYPE swapped", not "the same widget repainted".
//!   (2) **OLD-widget ABSENCE** — the PREVIOUS state's child WidgetId is GONE
//!       from BOTH `arena().get(old).is_none()` AND
//!       `bounds_for_test_support().get(old).is_none()` (the corruption-free
//!       bounds accessor — Phase-4.13 lesson: NOT `bounds_snapshot_for_test`).
//!
//! The DUAL assertion is the atomicity proof: (1) alone is satisfied by a
//! no-op-swap mutant that never changes pixels? no — (1) catches that; (2)
//! catches a ghost / double-paint mutant that paints the new subtree but never
//! tears the old one down (the old id would still be resident). Together they
//! forbid both a no-op swap (pixels never advance) and a ghost (old id lingers).
//!
//! ## Negative control (makes it non-trivial)
//!
//! An EQUAL-key re-write between two flips leaves the dominant color AND the
//! child id unchanged (the node-local change-guard — overlaps B7, kept here as a
//! guard arm so a no-op-swap mutant cannot satisfy B6 by never swapping at all).
//!
//! ## Mutation-resistance
//!
//!   - A "never tear down old" mutant (drop the deferred `remove_widget` in
//!     `Dynamic::rebuild`) fails assertion (2): the old id stays resident in
//!     arena + bounds after settle.
//!   - A "never paint new" / "no-op swap" mutant (drop the atomic `child_ids`
//!     flip) fails assertion (1): the dominant color never advances to the new
//!     state's color.
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//!   - Revert the Step-5 teardown's deferred `remove_widget` (p5-3-04 drain /
//!     p5-3-06 rebuild) → old ids persist → (2) re-RED.
//!   - Revert the ATOMIC FLIP / paint pass-through (p5-3-06) → the new color
//!     never appears → (1) re-RED.
//!
//! ## env hygiene
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global, read per frame at
//! the paint call site, and DEFAULTS ON. Both arms read full-frame fills, so we
//! pin it OFF ("0") across each frame and hold a file-local `static Mutex` over
//! the whole set→paint→unset critical section (mirrors
//! `damage_engaged_removal_erases_vacated_region.rs`) so the test fns of this
//! binary never observe each other's env mutation mid-frame. Every body funnels
//! through ONE singleton worker thread for signal-runtime affinity.

#![deny(unsafe_code)]

// ── Shared singleton worker + env lock ───────────────────────────────────────

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

fn partial_repaint_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

// ── Shared fixture imports ───────────────────────────────────────────────────

use std::num::NonZeroU64;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    dynamic, Dynamic, LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ══════════════════════════════════════════════════════════════════════
// Geometry / state→type→color mapping.
// ══════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// The rect the `Dynamic` node (and thus its current child) occupies — placed
/// disjoint from the edges so the probe lands squarely inside.
const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

/// The four async-panel load states. `PartialEq + Clone` (the `dynamic` bound).
/// Each maps to a DISTINCT widget TYPE painting a DISTINCT opaque solid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LoadState {
    Idle,
    Loading,
    Ready,
    Failed,
}

const IDLE_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const LOADING_COLOR: Color = Color::rgba(0xE0, 0xA0, 0x10, 0xFF);
const READY_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);
const FAILED_COLOR: Color = Color::rgba(0xD0, 0x20, 0x20, 0xFF);

/// The theme background — OPAQUE + distinct from all four state colors so the
/// "dominant color == NEW state color" read is unambiguous.
const THEME_BG: Color = Color::rgba(0xF5, 0xF5, 0xF7, 0xFF);

fn color_for(state: LoadState) -> Color {
    match state {
        LoadState::Idle => IDLE_COLOR,
        LoadState::Loading => LOADING_COLOR,
        LoadState::Ready => READY_COLOR,
        LoadState::Failed => FAILED_COLOR,
    }
}

fn theme_with_solid_bg() -> ComputedStyle {
    // `background` rides the cascade unresolved and is crate-private, so the
    // root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(THEME_BG),
    )
}

// ══════════════════════════════════════════════════════════════════════
// State leaves: a DISTINCT widget TYPE per state, each a solid-color fill.
// The TYPE difference is what makes "pixels changed" == "subtree type swapped".
// ══════════════════════════════════════════════════════════════════════

macro_rules! state_leaf {
    ($name:ident, $color:expr, $tn:literal) => {
        struct $name;
        impl Renderable for $name {
            fn paint(
                &self,
                ctx: &mut PaintCtx<'_>,
                bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                ctx.painter.fill_rect(bounds, &Paint::Solid($color));
            }
        }
        impl Widget for $name {
            fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
                Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }

            fn type_name(&self) -> &'static str {
                $tn
            }
        }
    };
}

state_leaf!(IdleLeaf, IDLE_COLOR, "IdleLeaf");
state_leaf!(LoadingLeaf, LOADING_COLOR, "LoadingLeaf");
state_leaf!(ReadyLeaf, READY_COLOR, "ReadyLeaf");
state_leaf!(FailedLeaf, FAILED_COLOR, "FailedLeaf");

/// The `build` closure: a DISTINCT widget TYPE per state, boxed to `dyn Widget`
/// so the four arms unify. The arena erases the concrete type; the painted
/// color is the observable.
fn build_state(state: &LoadState) -> Box<dyn Widget> {
    match state {
        LoadState::Idle => Box::new(IdleLeaf),
        LoadState::Loading => Box::new(LoadingLeaf),
        LoadState::Ready => Box::new(ReadyLeaf),
        LoadState::Failed => Box::new(FailedLeaf),
    }
}

/// A tiny widget wrapper so `dynamic`'s `build: Fn(&K) -> W` can return a
/// single `W` that is itself a `Box<dyn Widget>` host. `BoxedHost` forwards
/// layout/paint to the inner boxed leaf via the arena (it has one child).
struct BoxedHost {
    inner: std::cell::RefCell<Option<Box<dyn Widget>>>,
    child: std::cell::RefCell<Vec<WidgetId>>,
}
impl BoxedHost {
    fn new(inner: Box<dyn Widget>) -> Self {
        Self {
            inner: std::cell::RefCell::new(Some(inner)),
            child: std::cell::RefCell::new(Vec::new()),
        }
    }
}
impl Renderable for BoxedHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BoxedHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoxedHost"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(inner) = self.inner.borrow_mut().take() {
            let (id, _h) = arena.insert_dyn(inner);
            self.child.borrow_mut().push(id);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

// ══════════════════════════════════════════════════════════════════════
// Root: places the `Dynamic` node at the explicit PANEL_RECT (the same
// structural-placement scaffold the damage witness uses).
// ══════════════════════════════════════════════════════════════════════

struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![child],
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
        // Place the single `Dynamic` child at PANEL_RECT (live ids only).
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, PANEL_RECT))
                .collect(),
        ))
    }
}

// ══════════════════════════════════════════════════════════════════════
// Shared driving harness: mount a `Dynamic` keyed on a `Signal<LoadState>`
// under the Root at PANEL_RECT, returning (runtime, dynamic_node_id).
// ══════════════════════════════════════════════════════════════════════

fn build_runtime(raw: u64, state: Signal<LoadState>) -> (Runtime, WidgetId) {
    let node: Dynamic<LoadState> =
        dynamic(state, (), |s: &LoadState, _| BoxedHost::new(build_state(s)));

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_solid_bg());
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // The `Dynamic` is the Root's single child.
    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    // Install the trigger (the production app does this after mounting).
    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<Dynamic<LoadState>>()
            .expect("node is Dynamic<LoadState>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

/// The `Dynamic` node's current child id (the `BoxedHost` host id).
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<LoadState>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

// ══════════════════════════════════════════════════════════════════════
// macOS PIXEL ARM — real-Skia persistent surface readback.
// ══════════════════════════════════════════════════════════════════════
#[cfg(target_os = "macos")]
mod macos_pixel_arm {
    use super::*;

    const W: i32 = 200;
    const H: i32 = 200;

    /// A probe squarely inside PANEL_RECT.
    const PANEL_PROBE: (u32, u32) = (90, 90);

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

    fn pump_and_snapshot(
        rt: &mut Runtime,
        painter: &mut Option<openapp_paint::SkiaPainter<'static>>,
        n: usize,
    ) -> Vec<u8> {
        let mut frame = Vec::new();
        for _ in 0..n {
            let mut p = painter.take().expect("painter present");
            rt.tick(&[], VIEWPORT, &mut p);
            let (f, p2) = snapshot_and_keep(p);
            *painter = Some(p2);
            frame = f;
        }
        frame
    }

    #[test]
    #[allow(unsafe_code)]
    fn macos_four_state_pixel_type_swaps_and_old_id_gone() {
        on_main(|| {
            let _env_guard = partial_repaint_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = std::env::var(ENV_FLAG).ok();
            // Pin partial-repaint OFF so each frame is a full repaint and the
            // dominant-color read is robust.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let state = Signal::new(LoadState::Idle);
                    let (mut runtime, node_id) = build_runtime(1, state.clone());

                    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                    let mut surface =
                        skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                    surface
                        .canvas()
                        .clear(skia_safe::Color::from_argb(0xFF, 0x00, 0x00, 0x00));
                    let mut painter =
                        Some(openapp_paint::test_support::build_test_painter(surface));

                    // Settle the initial (Idle) build.
                    let f0 = pump_and_snapshot(&mut runtime, &mut painter, 2);
                    assert!(
                        rgb_within(
                            px(&f0, PANEL_PROBE.0, PANEL_PROBE.1),
                            [IDLE_COLOR.r(), IDLE_COLOR.g(), IDLE_COLOR.b(), 0xFF],
                            6
                        ),
                        "B6 setup: the initial Idle panel must paint IDLE_COLOR; got {:?}",
                        px(&f0, PANEL_PROBE.0, PANEL_PROBE.1)
                    );

                    // Flip through Idle→Loading→Ready→Failed, asserting the DUAL
                    // observable per flip.
                    let sequence = [LoadState::Loading, LoadState::Ready, LoadState::Failed];
                    let mut prev_state = LoadState::Idle;
                    for next in sequence {
                        // Capture the OLD child id BEFORE the flip.
                        let old_id = dynamic_child_id(&runtime, node_id)
                            .expect("old child resident before flip");

                        (runtime.arena().get(node_id).unwrap() as &dyn ::std::any::Any)
                            .downcast_ref::<Dynamic<LoadState>>()
                            .unwrap();
                        state.set(next);
                        let frame = pump_and_snapshot(&mut runtime, &mut painter, 2);
                        runtime.drain_drop_queue_for_test_support();
                        let frame = {
                            // One more frame so the deferred removal's vacated
                            // bounds settle before the absence read.
                            let _ = frame;
                            pump_and_snapshot(&mut runtime, &mut painter, 2)
                        };

                        // (1) NEW pixels: the panel region now shows the NEW
                        //     state's color (TYPE swapped).
                        let new_c = color_for(next);
                        assert!(
                            rgb_within(
                                px(&frame, PANEL_PROBE.0, PANEL_PROBE.1),
                                [new_c.r(), new_c.g(), new_c.b(), 0xFF],
                                6
                            ),
                            "B6 (1) {prev_state:?}→{next:?}: the panel region must paint the \
                             NEW state's color {:?}; got {:?}. (A no-op-swap mutant fails \
                             here — the color never advances.)",
                            [new_c.r(), new_c.g(), new_c.b(), 0xFF],
                            px(&frame, PANEL_PROBE.0, PANEL_PROBE.1)
                        );

                        // (2) OLD-widget ABSENCE: the previous child id is gone
                        //     from BOTH arena AND bounds.
                        assert!(
                            runtime.arena().get(old_id).is_none(),
                            "B6 (2) {prev_state:?}→{next:?}: the PREVIOUS child id {old_id:?} \
                             must be GONE from the arena after settle (a 'never tear down \
                             old' mutant fails here)."
                        );
                        assert!(
                            runtime.bounds_for_test_support().get(old_id).is_none(),
                            "B6 (2) {prev_state:?}→{next:?}: the PREVIOUS child id {old_id:?} \
                             must be GONE from bounds after settle (no ghost geometry)."
                        );

                        prev_state = next;
                    }

                    // ── Negative control: an EQUAL-key re-write (Failed→Failed)
                    //    leaves the color AND child id unchanged. ────────────────
                    let child_before_equal =
                        dynamic_child_id(&runtime, node_id).expect("child resident");
                    state.set(LoadState::Failed);
                    let frame = pump_and_snapshot(&mut runtime, &mut painter, 2);
                    assert!(
                        rgb_within(
                            px(&frame, PANEL_PROBE.0, PANEL_PROBE.1),
                            [FAILED_COLOR.r(), FAILED_COLOR.g(), FAILED_COLOR.b(), 0xFF],
                            6
                        ),
                        "B6 control: an equal-key re-write must KEEP the Failed color; got {:?}",
                        px(&frame, PANEL_PROBE.0, PANEL_PROBE.1)
                    );
                    assert_eq!(
                        dynamic_child_id(&runtime, node_id),
                        Some(child_before_equal),
                        "B6 control: an equal-key re-write must leave the child id STABLE"
                    );
                });
            }));

            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
            }
            if let Err(p) = result {
                std::panic::resume_unwind(p);
            }
        });
    }
}

// ══════════════════════════════════════════════════════════════════════
// CROSS-PLATFORM RECORDING ARM — ColorRecorder Painter (runs everywhere).
// ══════════════════════════════════════════════════════════════════════
//
// The shared `MockPainter` no-ops `fill_rect`, so it cannot witness which color
// the swapped-in leaf paints. A local `ColorRecorder` captures every solid fill
// color — the dominant fill of the panel region is the NEW state's color.
mod xplat_recording_arm {
    use super::*;
    use openapp_paint::{Image, Painter, Paragraph, Path, Shadow};

    struct ColorRecorder {
        fills: Vec<Color>,
    }
    impl ColorRecorder {
        fn new() -> Self {
            Self { fills: Vec::new() }
        }
    }
    impl openapp_paint::PainterSealForTest for ColorRecorder {}
    impl Painter for ColorRecorder {
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn translate(&mut self, _: f32, _: f32) {}
        fn scale(&mut self, _: f32, _: f32) {}
        fn rotate(&mut self, _: f32) {}
        fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
        fn clip_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
        ) {
        }
        fn fill_rect(
            &mut self,
            _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            paint: &Paint,
        ) {
            if let Paint::Solid(c) = paint {
                self.fills.push(*c);
            }
        }
        fn fill_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
        ) {
        }
        fn stroke_rect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: &Paint,
            _: &Stroke,
        ) {
        }
        fn stroke_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
            _: &Stroke,
        ) {
        }
        fn fill_path(&mut self, _: &Path, _: &Paint) {}
        fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
        fn fill_circle(
            &mut self,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
            _: f32,
            _: &Paint,
        ) {
        }
        fn draw_paragraph(
            &mut self,
            _: &dyn Paragraph,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        ) {
        }
        fn draw_image(
            &mut self,
            _: &Image,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
        fn push_layer(&mut self, _: f32) {}
        fn pop_layer(&mut self) {}
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
        fn clear_active_clip(&mut self, _color: Color) {}
        fn clip_to_damage_rects(&mut self, _rects: &[Rect]) {}
    }

    /// Pump `n` frames through a FRESH recorder each time; return the LAST
    /// frame's captured fills.
    fn pump_capture(rt: &mut Runtime, n: usize) -> Vec<Color> {
        let mut last = Vec::new();
        for _ in 0..n {
            let mut rec = ColorRecorder::new();
            rt.tick(&[], VIEWPORT, &mut rec);
            last = rec.fills;
        }
        last
    }

    /// True iff `color` is among the captured state fills (the state leaves are
    /// the only solid fills besides the theme background, which is distinct).
    fn fills_contain(fills: &[Color], color: Color) -> bool {
        fills.contains(&color)
    }

    #[test]
    #[allow(unsafe_code)]
    fn xplat_four_state_pixel_type_swaps_and_old_id_gone() {
        on_main(|| {
            let _env_guard = partial_repaint_env_lock()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let saved = std::env::var(ENV_FLAG).ok();
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let scope = SignalScope::new();
                scope.run(|| {
                    let state = Signal::new(LoadState::Idle);
                    let (mut runtime, node_id) = build_runtime(2, state.clone());

                    // Settle the initial (Idle) build.
                    let f0 = pump_capture(&mut runtime, 2);
                    assert!(
                        fills_contain(&f0, IDLE_COLOR),
                        "B6 setup: the initial Idle panel must fill IDLE_COLOR; fills={f0:?}"
                    );

                    let sequence = [LoadState::Loading, LoadState::Ready, LoadState::Failed];
                    let mut prev_state = LoadState::Idle;
                    for next in sequence {
                        let old_id = dynamic_child_id(&runtime, node_id)
                            .expect("old child resident before flip");

                        state.set(next);
                        let _ = pump_capture(&mut runtime, 2);
                        runtime.drain_drop_queue_for_test_support();
                        let fills = pump_capture(&mut runtime, 2);

                        // (1) NEW pixels: the NEW state's color is filled, and the
                        //     OLD state's color is NOT (no ghost double-paint).
                        let new_c = color_for(next);
                        let old_c = color_for(prev_state);
                        assert!(
                            fills_contain(&fills, new_c),
                            "B6 (1) {prev_state:?}→{next:?}: the NEW state's color {new_c:?} \
                             must be filled after the swap; fills={fills:?}. (A no-op-swap \
                             mutant never advances the fill.)"
                        );
                        assert!(
                            !fills_contain(&fills, old_c),
                            "B6 (1) {prev_state:?}→{next:?}: the OLD state's color {old_c:?} \
                             must NOT still be filled (no ghost double-paint); fills={fills:?}"
                        );

                        // (2) OLD-widget ABSENCE: the previous child id is gone
                        //     from arena AND bounds.
                        assert!(
                            runtime.arena().get(old_id).is_none(),
                            "B6 (2) {prev_state:?}→{next:?}: the PREVIOUS child id {old_id:?} \
                             must be GONE from the arena after settle (a 'never tear down \
                             old' mutant fails here)."
                        );
                        assert!(
                            runtime.bounds_for_test_support().get(old_id).is_none(),
                            "B6 (2) {prev_state:?}→{next:?}: the PREVIOUS child id {old_id:?} \
                             must be GONE from bounds after settle (no ghost geometry)."
                        );

                        prev_state = next;
                    }

                    // Negative control: equal-key re-write keeps color + id.
                    let child_before_equal =
                        dynamic_child_id(&runtime, node_id).expect("child resident");
                    state.set(LoadState::Failed);
                    let fills = pump_capture(&mut runtime, 2);
                    assert!(
                        fills_contain(&fills, FAILED_COLOR),
                        "B6 control: an equal-key re-write must KEEP the Failed fill; \
                         fills={fills:?}"
                    );
                    assert_eq!(
                        dynamic_child_id(&runtime, node_id),
                        Some(child_before_equal),
                        "B6 control: an equal-key re-write must leave the child id STABLE"
                    );
                });
            }));

            match saved {
                // SAFETY: nextest process-per-test; no concurrent env readers
                Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
                // SAFETY: nextest process-per-test; no concurrent env readers
                None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
            }
            if let Err(p) = result {
                std::panic::resume_unwind(p);
            }
        });
    }
}
