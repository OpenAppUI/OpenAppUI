//! phase5.3 p5-3-10 — **B14 pure-removal-no-leak** — a `for_each` removal with NO
//! additions ERASES the removed row's pixels + RE-KEYS bounds + returns the
//! lifecycle columns to baseline (PLAN §2.3 step 6 / §9 R6).
//!
//! ## Why a BEHAVIORAL witness (and why the PIXEL arm)
//!
//! The pure-removal case is exactly the one the `solve_skipped` nothing-dirty skip
//! gate (runtime.rs ~:5774) silently SWALLOWS without the mandatory step-6
//! force-layout-dirty: removing a key mints NO `new_dirty` child, so nothing flips
//! `n_dirty_subtrees`, and the gate re-publishes last pass's bounds unchanged — the
//! removed row's pixels are never erased and its bounds never re-keyed. A
//! return-value / trace / `remove_widget`-was-called proxy CANNOT distinguish a
//! correct removal from one the gate swallowed. Only a REAL painted-pixel read (the
//! removed row's rectangle is back to BACKGROUND) + a REAL committed-bounds read
//! (the row below moved UP into the vacated space) prove the force-layout actually
//! defeated the gate.
//!
//! ## The observable (band-aid-immune by construction)
//!
//! Remove the MIDDLE key B from `[A,B,C]` (NO additions); after ≥2 settle frames +
//! a drop-queue drain:
//!   1. **PIXELS ERASED** — the rectangle row B occupied no longer paints B's
//!      distinctive solid; on the macOS arm it reads the THEME BACKGROUND (B's
//!      color is gone), on the cross-platform arm B's fill color is absent from the
//!      captured fills.
//!   2. **BOUNDS RE-KEYED** — row C's committed `Runtime` bounds moved UP (its `y`
//!      decreased into B's vacated slot), proving layout re-ran; B's WidgetId is
//!      gone from BOTH the arena AND bounds.
//!   3. **COUNTS TO BASELINE** — the SA32 column set (arena / shadow /
//!      signal / derived / effect / Q40) returns to the
//!      post-removal baseline (the two surviving rows + the node).
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//! Reverting the step-6 force-layout-dirty in `ForEach::rebuild` makes the
//! `solve_skipped` gate swallow the pure removal: B's pixels STAY on screen and
//! C's bounds stay stale → B14 re-RED. (Verified by the maker's controlled mutant.)
//!
//! ## env hygiene (the four-state-pixel idiom)
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global, read per frame, and
//! DEFAULTS ON. We pin it OFF ("0") under a file-local `static Mutex` over the
//! whole set→paint→unset critical section so the test fns of this binary never
//! observe each other's env mutation mid-frame; every body funnels through ONE
//! singleton worker thread for signal-runtime affinity + ≥2-frame pumps.
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md (B14).
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. RED until p5-3-09's `ForEach<K>` keyed diff + step-6 force-layout
//! land; GREEN after.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    for_each, ForEach, LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer + env lock ─────────────────────────────

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

fn partial_repaint_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

// ── Geometry + colors ─────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 120.0,
    height: 120.0,
};

/// The list node occupies the whole viewport; its three 40px rows stack
/// top-to-bottom (A at y=0, B at y=40, C at y=80).
const LIST_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

const ROW_H: f32 = 40.0;

/// A distinct OPAQUE solid per key, all distinct from the theme background.
fn color_for(key: char) -> Color {
    match key {
        'A' => Color::rgba(0x20, 0x40, 0xE0, 0xFF),
        'B' => Color::rgba(0xE0, 0xA0, 0x10, 0xFF),
        'C' => Color::rgba(0x10, 0xC0, 0x30, 0xFF),
        _ => Color::rgba(0x80, 0x80, 0x80, 0xFF),
    }
}

const THEME_BG: Color = Color::rgba(0xF5, 0xF5, 0xF7, 0xFF);

fn theme_with_solid_bg() -> ComputedStyle {
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(THEME_BG),
    )
}

// ── A fixed-height solid-fill row leaf, colored by its key ───────────────────

struct RowLeaf {
    color: Color,
}
impl Renderable for RowLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for RowLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: ROW_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RowLeaf"
    }
}

// ── Root: places the `ForEach` node at LIST_RECT ──────────────────────────────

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
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, LIST_RECT))
                .collect(),
        ))
    }
}

// ── Shared harness ────────────────────────────────────────────────────────────

/// Snapshot of the SA32 lifecycle columns at one instant. The node registers no
/// per-row interceptor (unlike the throwaway `RebuildProbe`), so the interception
/// column is the node baseline and excluded here; every other column is a real
/// per-row resource that MUST return to the post-removal baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    arena: usize,
    shadow: usize,
    signal: usize,
    derived: usize,
    effect: usize,
    q40: usize,
}

fn sample(rt: &Runtime, node_id: WidgetId) -> Columns {
    Columns {
        arena: rt.arena().len(),
        shadow: rt.shadow_total_node_count_for_test(),
        signal: SignalRuntime::signal_count(),
        derived: SignalRuntime::derived_count(),
        effect: SignalRuntime::effect_count(),
        q40: SignalRuntime::widget_subscription_count(node_id),
    }
}

fn build_runtime(raw: u64, items: Signal<Vec<char>>) -> (Runtime, WidgetId) {
    let node: ForEach<char> = for_each(
        move || items.get(),
        |k: &char| *k,
        |k: &char| RowLeaf {
            color: color_for(*k),
        },
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_solid_bg());
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<ForEach<char>>()
            .expect("node is ForEach<char>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

fn row_ids(rt: &Runtime, node_id: WidgetId) -> Vec<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn ::std::any::Any)
        .downcast_ref::<ForEach<char>>()
        .expect("node is ForEach<char>");
    let mut out = Vec::new();
    node.children(&mut out);
    out
}

// ══════════════════════════════════════════════════════════════════════
// macOS PIXEL ARM — real-Skia persistent surface readback.
// ══════════════════════════════════════════════════════════════════════
#[cfg(target_os = "macos")]
mod macos_pixel_arm {
    use super::*;

    const W: i32 = 120;
    const H: i32 = 120;

    /// A probe inside the MIDDLE slot (y in [40,80)) — held by B before the
    /// removal, by C after (C slid up).
    const MIDDLE_PROBE: (u32, u32) = (60, 60);
    /// A probe inside the TOP row A's slot (y in [0,40)).
    const A_PROBE: (u32, u32) = (60, 20);
    /// A probe inside the BOTTOM slot (y in [80,120)) — held by C before the
    /// removal, VACATED (background) after (only two rows remain).
    const BOTTOM_PROBE: (u32, u32) = (60, 100);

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

    /// Clear the persistent test surface to the THEME background BEFORE each tick.
    /// In production, `begin_frame_into` does this unconditionally when partial
    /// repaint is OFF (the v0.1 default path — runtime.rs ~:6373); the test owns
    /// the surface here, so it replicates that per-frame clear. WITHOUT it, the
    /// persistent surface retains stale pixels from earlier frames (the vacated
    /// bottom slot would keep its old color) — which would mask, not test, the
    /// erase. This is faithful: the runtime's layout/paint pass is what stops
    /// re-painting the vacated region; the background-clear is the production
    /// frame setup it rides on.
    fn clear_surface_to_bg(
        painter: openapp_paint::SkiaPainter<'static>,
    ) -> openapp_paint::SkiaPainter<'static> {
        let mut surface =
            openapp_paint::test_support::drain_test_painter(painter).expect("drain painter");
        surface.canvas().clear(skia_safe::Color::from_argb(
            THEME_BG.a(),
            THEME_BG.r(),
            THEME_BG.g(),
            THEME_BG.b(),
        ));
        openapp_paint::test_support::build_test_painter(surface)
    }

    fn pump_and_snapshot(
        rt: &mut Runtime,
        painter: &mut Option<openapp_paint::SkiaPainter<'static>>,
        n: usize,
    ) -> Vec<u8> {
        let mut frame = Vec::new();
        for _ in 0..n {
            let p = clear_surface_to_bg(painter.take().expect("painter present"));
            let mut p = p;
            rt.tick(&[], VIEWPORT, &mut p);
            let (f, p2) = snapshot_and_keep(p);
            *painter = Some(p2);
            frame = f;
        }
        frame
    }

    #[test]
    #[allow(unsafe_code)]
    fn macos_pure_removal_erases_vacated_pixels_and_rekeys_bounds() {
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
                    let items = Signal::new(vec!['A', 'B', 'C']);
                    let (mut runtime, node_id) = build_runtime(1, items.clone());

                    let info = skia_safe::ImageInfo::new_n32_premul((W, H), None);
                    let mut surface =
                        skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
                    surface
                        .canvas()
                        .clear(skia_safe::Color::from_argb(0xFF, 0x00, 0x00, 0x00));
                    let mut painter =
                        Some(openapp_paint::test_support::build_test_painter(surface));

                    // Settle the initial [A,B,C] build. B paints the middle slot,
                    // C paints the bottom slot.
                    let f0 = pump_and_snapshot(&mut runtime, &mut painter, 2);
                    let b_c = color_for('B');
                    let c_c = color_for('C');
                    assert!(
                        rgb_within(
                            px(&f0, MIDDLE_PROBE.0, MIDDLE_PROBE.1),
                            [b_c.r(), b_c.g(), b_c.b(), 0xFF],
                            6
                        ),
                        "B14 setup: row B must paint the MIDDLE slot before removal; got {:?}",
                        px(&f0, MIDDLE_PROBE.0, MIDDLE_PROBE.1)
                    );
                    assert!(
                        rgb_within(
                            px(&f0, BOTTOM_PROBE.0, BOTTOM_PROBE.1),
                            [c_c.r(), c_c.g(), c_c.b(), 0xFF],
                            6
                        ),
                        "B14 setup: row C must paint the BOTTOM slot before removal; got {:?}",
                        px(&f0, BOTTOM_PROBE.0, BOTTOM_PROBE.1)
                    );

                    // Capture B's id + C's pre-removal top before the pure removal.
                    let ids0 = row_ids(&runtime, node_id);
                    assert_eq!(ids0.len(), 3, "A,B,C resident");
                    let (a_id, b_id, c_id) = (ids0[0], ids0[1], ids0[2]);
                    let c_y0 = runtime
                        .bounds_for_test_support()
                        .get(c_id)
                        .expect("C bounds before")
                        .origin
                        .y;

                    // PURE REMOVAL: remove the MIDDLE key B, NO additions.
                    items.set(vec!['A', 'C']);
                    let _ = pump_and_snapshot(&mut runtime, &mut painter, 2);
                    runtime.drain_drop_queue_for_test_support();
                    let frame = pump_and_snapshot(&mut runtime, &mut painter, 2);

                    // (1) B's color is GONE everywhere — the vacated pixels are
                    //     erased. C slid UP into the middle slot, and the BOTTOM slot
                    //     C used to occupy is now BACKGROUND. Both reads prove the
                    //     force-layout defeated the solve_skipped gate (a swallowed
                    //     layout would leave B in the middle + C at the bottom).
                    assert!(
                        rgb_within(
                            px(&frame, MIDDLE_PROBE.0, MIDDLE_PROBE.1),
                            [c_c.r(), c_c.g(), c_c.b(), 0xFF],
                            6
                        ),
                        "B14 (1): after removing the MIDDLE row B, C must slide UP into \
                         the middle slot (C's color {:?}); got {:?}. (A swallowed layout \
                         leaves B's color here → RED.)",
                        [c_c.r(), c_c.g(), c_c.b(), 0xFF],
                        px(&frame, MIDDLE_PROBE.0, MIDDLE_PROBE.1)
                    );
                    assert!(
                        rgb_within(
                            px(&frame, BOTTOM_PROBE.0, BOTTOM_PROBE.1),
                            [THEME_BG.r(), THEME_BG.g(), THEME_BG.b(), 0xFF],
                            6
                        ),
                        "B14 (1): the BOTTOM slot (vacated when only two rows remain) \
                         must be ERASED to the background {:?}; got {:?}. (A swallowed \
                         layout leaves C painting here → RED.)",
                        [THEME_BG.r(), THEME_BG.g(), THEME_BG.b(), 0xFF],
                        px(&frame, BOTTOM_PROBE.0, BOTTOM_PROBE.1)
                    );

                    // (2) BOUNDS RE-KEYED: C moved UP into B's vacated slot. C is now
                    //     the SECOND row, so its top y dropped by one row height.
                    let c_y1 = runtime
                        .bounds_for_test_support()
                        .get(c_id)
                        .expect("C bounds after")
                        .origin
                        .y;
                    assert!(
                        c_y1 < c_y0,
                        "B14 (2): row C must have moved UP into B's vacated space \
                         (c_y {c_y0} -> {c_y1}); stale bounds (gate swallowed layout) \
                         keep C at its old y"
                    );
                    // The surviving TOP row A still paints A's color.
                    let a_c = color_for('A');
                    assert!(
                        rgb_within(
                            px(&frame, A_PROBE.0, A_PROBE.1),
                            [a_c.r(), a_c.g(), a_c.b(), 0xFF],
                            6
                        ),
                        "B14: the surviving TOP row A must still paint A's color; got {:?}",
                        px(&frame, A_PROBE.0, A_PROBE.1)
                    );
                    // B's WidgetId is GONE from BOTH arena and bounds.
                    assert!(
                        runtime.arena().get(b_id).is_none(),
                        "B14: removed B's WidgetId {b_id:?} must be GONE from the arena"
                    );
                    assert!(
                        runtime.bounds_for_test_support().get(b_id).is_none(),
                        "B14: removed B's WidgetId {b_id:?} must be GONE from bounds"
                    );
                    assert!(
                        !row_ids(&runtime, node_id).contains(&b_id),
                        "B14: B gone from children()"
                    );
                    // Sanity: A survived.
                    assert!(runtime.arena().get(a_id).is_some(), "B14: A survived");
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
// CROSS-PLATFORM ARM — ColorRecorder Painter (runs everywhere) + the
// count-to-baseline assertion (the no-leak half of B14).
// ══════════════════════════════════════════════════════════════════════
mod xplat_arm {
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
        fn clip_to_damage_rects(&mut self, _rects: &[openapp_geo::Rect]) {}
    }

    fn pump_capture(rt: &mut Runtime, n: usize) -> Vec<Color> {
        let mut last = Vec::new();
        for _ in 0..n {
            let mut rec = ColorRecorder::new();
            rt.tick(&[], VIEWPORT, &mut rec);
            last = rec.fills;
        }
        last
    }

    #[test]
    #[allow(unsafe_code)]
    fn xplat_pure_removal_erases_vacated_fill_rekeys_bounds_and_counts_to_baseline() {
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
                    let items = Signal::new(vec!['A', 'B', 'C']);
                    let (mut runtime, node_id) = build_runtime(2, items.clone());

                    // Settle the initial [A,B,C] build; B's color is painted.
                    let f0 = pump_capture(&mut runtime, 2);
                    assert!(
                        f0.contains(&color_for('B')),
                        "B14 setup: B's color must be filled before removal; fills={f0:?}"
                    );

                    let ids0 = row_ids(&runtime, node_id);
                    assert_eq!(ids0.len(), 3, "A,B,C resident");
                    let (a_id, b_id, c_id) = (ids0[0], ids0[1], ids0[2]);
                    let c_y0 = runtime
                        .bounds_for_test_support()
                        .get(c_id)
                        .expect("C bounds before")
                        .origin
                        .y;

                    // The POST-REMOVAL baseline = two rows (A,C) + node. Capture it
                    // by building a fresh reference: remove B, settle, snapshot.
                    items.set(vec!['A', 'C']);
                    let _ = pump_capture(&mut runtime, 2);
                    runtime.drain_drop_queue_for_test_support();
                    let fills = pump_capture(&mut runtime, 2);

                    // (1) B's fill color is ABSENT (erased — no ghost double-paint).
                    assert!(
                        !fills.contains(&color_for('B')),
                        "B14 (1): after removing B (no additions), B's fill color {:?} \
                         must be ABSENT from the painted fills; fills={fills:?}. (The \
                         skip gate swallowing layout would leave B's fill present.)",
                        color_for('B')
                    );
                    // A and C still paint.
                    assert!(
                        fills.contains(&color_for('A')) && fills.contains(&color_for('C')),
                        "B14: surviving rows A + C must still paint; fills={fills:?}"
                    );

                    // (2) BOUNDS RE-KEYED: C moved UP into B's vacated slot.
                    let c_y1 = runtime
                        .bounds_for_test_support()
                        .get(c_id)
                        .expect("C bounds after")
                        .origin
                        .y;
                    assert!(
                        c_y1 < c_y0,
                        "B14 (2): C must move up into B's vacated space (c_y {c_y0} -> {c_y1})"
                    );
                    // B gone from arena + bounds; A,C present.
                    assert!(
                        runtime.arena().get(b_id).is_none(),
                        "B14: B gone from arena"
                    );
                    assert!(
                        runtime.bounds_for_test_support().get(b_id).is_none(),
                        "B14: B gone from bounds"
                    );
                    assert!(runtime.arena().get(a_id).is_some(), "B14: A survived");
                    assert!(runtime.arena().get(c_id).is_some(), "B14: C survived");

                    // (3) COUNTS TO BASELINE: drive a CHURN of pure removals + re-adds
                    //     and confirm the lifecycle columns return to the [A,C]
                    //     post-removal baseline (a per-removal leak would diverge).
                    let post_removal_baseline = sample(&runtime, node_id);
                    for _ in 0..20 {
                        // Add B back (mints a fresh row).
                        items.set(vec!['A', 'B', 'C']);
                        let _ = pump_capture(&mut runtime, 2);
                        runtime.drain_drop_queue_for_test_support();
                        let _ = pump_capture(&mut runtime, 2);
                        // Pure-remove B again (no additions).
                        items.set(vec!['A', 'C']);
                        let _ = pump_capture(&mut runtime, 2);
                        runtime.drain_drop_queue_for_test_support();
                        let _ = pump_capture(&mut runtime, 2);
                    }
                    runtime.drain_drop_queue_for_test_support();
                    let _ = pump_capture(&mut runtime, 3);
                    let after = sample(&runtime, node_id);
                    assert_eq!(
                        after, post_removal_baseline,
                        "B14 (3): after 20 pure-removal/re-add churns the lifecycle \
                         columns must return to the [A,C] baseline. \
                         baseline={post_removal_baseline:?} after={after:?}. A per-removal \
                         leak (a torn-down row's scope/effect retained, or its arena/Taffy \
                         slot never freed) diverges here."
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
