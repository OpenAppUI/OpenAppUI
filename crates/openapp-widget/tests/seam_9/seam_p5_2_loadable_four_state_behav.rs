//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL seam — Phase 5.2 (B / p5-2-3) `loadable(..)` multi-state TYPE swap
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the EXECUTION-TIME behavioral seam Card B (`p5-2-3`) obligates beyond
//! the two source-presence guards (`seam_p5_2_loadable_four_state.rs` +
//! `spec_red_p5_2_loadable_resource_api.rs`): the genuine downstream observable
//! that driving a `Signal<Loadable<T, E>>` through `Idle → Loading → Ready →
//! Reloading → Ready → Failed` re-expresses the rendered subtree TYPE on each
//! flip. It is the multi-state generalisation of the shipped
//! `phase1_dynamic_four_state_pixel.rs`, but drives the REAL public
//! `loadable(state, idle, loading, reloading, ready, failed)` sugar (NOT a local
//! enum + `dynamic`), so it pins the production reduction `loadable` →
//! `dynamic` keyed on the discriminant.
//!
//! **phase6.1 §D-B1 update:** `Loadable` grew a fifth `Reloading(T)` variant and
//! `loadable(..)` grew the matching `reloading: impl Fn(&T)` render arm (p61-04).
//! The drive sequence now flips through the `Reloading` discriminant too, so this
//! seam exercises the FIVE-arm sugar end-to-end (the contract GREW, not weakened).
//!
//! ## What this pins (band-aid-immune — the DUAL atomicity proof, per flip)
//!
//! Per discriminant flip, after a ≥2-frame settle pump + drop-queue drain, BOTH:
//!   (1) **NEW pixels** — the panel region's captured fills contain the NEW arm's
//!       distinctive solid AND NOT the OLD arm's solid (the four arms are four
//!       DISTINCT widget TYPES, each a distinct opaque fill — so "fills changed"
//!       == "the subtree TYPE the sugar built swapped", not "the same widget
//!       repainted").
//!   (2) **OLD-widget ABSENCE** — the PREVIOUS arm's child WidgetId is GONE from
//!       BOTH `arena().get(old).is_none()` AND
//!       `bounds_for_test_support().get(old).is_none()` (the corruption-free
//!       bounds accessor — Phase-4.13 lesson, NOT `bounds_snapshot_for_test`).
//!
//! The DUAL assertion is the atomicity proof: (1) forbids a no-op swap (fills
//! never advance to the new arm); (2) forbids a ghost (old id lingers after the
//! swap). Together they prove the sugar genuinely tears down the old arm and
//! builds the new one on each `Loadable` discriminant flip.
//!
//! ## Negative control — keys on the DISCRIMINANT, not the payload (PLAN §1.1)
//!
//! A `Ready(v) → Ready(v')` re-write (same discriminant, DIFFERENT payload) must
//! KEEP the Ready child id STABLE (no rebuild). This is the load-bearing proof
//! that `loadable` keys on the four-way discriminant, NOT the payload `T` — a
//! "key on the payload" mutant would rebuild the `ready` subtree here and FAIL
//! the id-stability assertion.
//!
//! ## AP#18 revert-replay
//!
//! Revert the `loadable` sugar's reduction to `dynamic` (or the `Loadable` enum) →
//! the test cannot even build / the swap never happens → this seam re-REDs. The
//! behavioral observable is the painted subtree + the arena id lifecycle, NOT a
//! return-value/trace proxy.
//!
//! ## env hygiene + thread-affinity
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global, read per frame, and
//! DEFAULTS ON. We pin it OFF ("0") under a file-local `static Mutex` over each
//! set→paint→unset critical section (mirrors `phase1_dynamic_four_state_pixel.rs`)
//! so test fns never observe each other's env mutation mid-frame. Every body
//! funnels through ONE singleton worker thread for `openapp-signals` main-thread
//! affinity (the known `task_7cb0d392` cross-thread flake otherwise).

#![deny(unsafe_code)]

// ── Shared singleton worker + env lock (mirrors phase1_dynamic_four_state_pixel) ─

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

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    loadable, Dynamic, LayoutStyle, Loadable, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ══════════════════════════════════════════════════════════════════════
// Geometry + arm→type→color mapping. The payload types: T = u32 (the Ready
// value), E = u32 (the Failed error). The four arms map to four DISTINCT
// widget TYPES, each a distinct opaque solid — so "fills changed" == "the
// loadable sugar swapped the subtree TYPE".
// ══════════════════════════════════════════════════════════════════════

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

const IDLE_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const LOADING_COLOR: Color = Color::rgba(0xE0, 0xA0, 0x10, 0xFF);
const RELOADING_COLOR: Color = Color::rgba(0x80, 0x30, 0xC0, 0xFF);
const READY_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF);
const FAILED_COLOR: Color = Color::rgba(0xD0, 0x20, 0x20, 0xFF);
const THEME_BG: Color = Color::rgba(0xF5, 0xF5, 0xF7, 0xFF);

fn theme_with_solid_bg() -> ComputedStyle {
    // `background` rides the cascade UNRESOLVED and is crate-private, so
    // the root is seeded through a `Style` overlay — the door an app uses.
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default().with_background(THEME_BG),
    )
}

// ══════════════════════════════════════════════════════════════════════
// State leaves: a DISTINCT widget TYPE per arm, each a solid-color fill.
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
state_leaf!(ReloadingLeaf, RELOADING_COLOR, "ReloadingLeaf");
state_leaf!(ReadyLeaf, READY_COLOR, "ReadyLeaf");
state_leaf!(FailedLeaf, FAILED_COLOR, "FailedLeaf");

// ══════════════════════════════════════════════════════════════════════
// Root: places the `loadable` Dynamic node at the explicit PANEL_RECT (the
// same structural-placement scaffold phase1_dynamic_four_state_pixel uses).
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
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, PANEL_RECT))
                .collect(),
        ))
    }
}

// ══════════════════════════════════════════════════════════════════════
// Driving harness: mount the REAL `loadable(state, idle, loading, reloading,
// ready, failed)` sugar under the Root at PANEL_RECT, returning (runtime,
// node_id). The five branch closures each build a DISTINCT leaf TYPE.
// ══════════════════════════════════════════════════════════════════════

fn build_runtime(raw: u64, state: Signal<Loadable<u32, u32>>) -> (Runtime, WidgetId) {
    // THE PRODUCTION SURFACE UNDER TEST: the public 5-arm sugar reducing to
    // `dynamic` keyed on the Loadable discriminant. Each arm is a distinct
    // widget TYPE so a flip's painted fill identifies which arm the sugar built.
    let node: Dynamic<u8> = loadable(
        state,
        || IdleLeaf,
        || LoadingLeaf,
        |_v: &u32| ReloadingLeaf,
        |_v: &u32| ReadyLeaf,
        |_e: &u32| FailedLeaf,
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    runtime.set_theme(theme_with_solid_bg());
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // The `loadable` Dynamic is the Root's single child.
    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    // Install the trigger (the production app does this after mounting).
    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<Dynamic<u8>>()
            .expect("node is Dynamic<u8> (loadable reduces to a discriminant key)");
        node.finalize(queue);
    }
    (runtime, node_id)
}

/// The `loadable` Dynamic node's current child id (the `ReactiveBranch` host id).
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<u8>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

// ══════════════════════════════════════════════════════════════════════
// CROSS-PLATFORM RECORDING ARM — ColorRecorder Painter (runs everywhere).
// ══════════════════════════════════════════════════════════════════════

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
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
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
    fn clip_to_damage_rects(
        &mut self,
        _rects: &[openapp_geo::space::Rect<openapp_geo::space::Window>],
    ) {
    }
}

/// Pump `n` frames through a FRESH recorder each time; return the LAST frame's
/// captured fills.
fn pump_capture(rt: &mut Runtime, n: usize) -> Vec<Color> {
    let mut last = Vec::new();
    for _ in 0..n {
        let mut rec = ColorRecorder::new();
        rt.tick(&[], VIEWPORT, &mut rec);
        last = rec.fills;
    }
    last
}

fn fills_contain(fills: &[Color], color: Color) -> bool {
    fills.contains(&color)
}

#[test]
#[allow(unsafe_code)]
fn loadable_four_state_type_swaps_and_old_id_gone() {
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
                let state = Signal::new(Loadable::<u32, u32>::Idle);
                let (mut runtime, node_id) = build_runtime(1, state.clone());

                // Settle the initial (Idle) build.
                let f0 = pump_capture(&mut runtime, 2);
                assert!(
                    fills_contain(&f0, IDLE_COLOR),
                    "setup: the initial Idle arm must fill IDLE_COLOR; fills={f0:?}"
                );

                // Flip through Idle→Loading→Ready→Reloading→Ready→Failed, asserting
                // the DUAL observable per flip. Each set targets a DISTINCT
                // discriminant — including the phase6.1 `Reloading(T)` arm (the
                // five-way generalisation; DECISIONS.md §D-B1).
                let sequence = [
                    (Loadable::<u32, u32>::Loading, LOADING_COLOR, IDLE_COLOR),
                    (Loadable::<u32, u32>::Ready(7), READY_COLOR, LOADING_COLOR),
                    (
                        Loadable::<u32, u32>::Reloading(7),
                        RELOADING_COLOR,
                        READY_COLOR,
                    ),
                    (Loadable::<u32, u32>::Ready(9), READY_COLOR, RELOADING_COLOR),
                    (Loadable::<u32, u32>::Failed(13), FAILED_COLOR, READY_COLOR),
                ];
                let mut prev_color = IDLE_COLOR;
                for (next, new_c, old_c) in sequence {
                    // Capture the OLD child id BEFORE the flip.
                    let old_id = dynamic_child_id(&runtime, node_id)
                        .expect("old child resident before flip");

                    state.set(next);
                    let _ = pump_capture(&mut runtime, 2);
                    runtime.drain_drop_queue_for_test_support();
                    let fills = pump_capture(&mut runtime, 2);

                    // (1) NEW pixels: the NEW arm's color is filled, and the OLD
                    //     arm's color is NOT (no ghost double-paint).
                    assert!(
                        fills_contain(&fills, new_c),
                        "(1) {prev_color:?}→{new_c:?}: the NEW arm's color must be filled \
                         after the loadable flip; fills={fills:?}. (A no-op-swap mutant \
                         never advances the fill.)"
                    );
                    assert!(
                        !fills_contain(&fills, old_c),
                        "(1) {prev_color:?}→{new_c:?}: the OLD arm's color {old_c:?} must NOT \
                         still be filled (no ghost double-paint); fills={fills:?}"
                    );

                    // (2) OLD-widget ABSENCE: the previous child id is gone from
                    //     BOTH arena AND bounds.
                    assert!(
                        runtime.arena().get(old_id).is_none(),
                        "(2) {prev_color:?}→{new_c:?}: the PREVIOUS child id {old_id:?} must be \
                         GONE from the arena after settle (a 'never tear down old' mutant fails \
                         here)."
                    );
                    assert!(
                        runtime.bounds_for_test_support().get(old_id).is_none(),
                        "(2) {prev_color:?}→{new_c:?}: the PREVIOUS child id {old_id:?} must be \
                         GONE from bounds after settle (no ghost geometry)."
                    );

                    prev_color = new_c;
                }

                // ── Negative control: a SAME-DISCRIMINANT, DIFFERENT-PAYLOAD
                //    re-write (Failed(13)→Failed(99)) must KEEP the Failed child
                //    id STABLE — the load-bearing proof `loadable` keys on the
                //    DISCRIMINANT, not the payload (PLAN §1.1). A "key on the
                //    payload" mutant rebuilds here and fails this assertion. ─────
                let child_before_equal =
                    dynamic_child_id(&runtime, node_id).expect("child resident");
                state.set(Loadable::<u32, u32>::Failed(99));
                let fills = pump_capture(&mut runtime, 2);
                assert!(
                    fills_contain(&fills, FAILED_COLOR),
                    "control: a same-discriminant re-write must KEEP the Failed fill; \
                     fills={fills:?}"
                );
                assert_eq!(
                    dynamic_child_id(&runtime, node_id),
                    Some(child_before_equal),
                    "control: a same-discriminant (Failed→Failed) re-write must leave the \
                     child id STABLE — `loadable` keys on the four-way discriminant, NOT the \
                     payload (PLAN §1.1)."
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
