//! ════════════════════════════════════════════════════════════════════════
//! BEHAVIORAL — Phase 6.1 §D-B1 (p61-04) the `loadable(..)` 5-arm `reloading` arm
//! ════════════════════════════════════════════════════════════════════════
//!
//! The execution-time behavioral witness card p61-04 obligates beyond the
//! source-presence guard (`spec_red_p61_b1_swr_api.rs ::
//! p61_b1_loadable_render_sugar_reloading_arm_present`): the genuine downstream
//! observable that a `Loadable::Reloading(v)` state renders its OWN distinct
//! subtree built from the PRIOR good value `&v` — `ready(data)` plus a veil the
//! app composes (stale-while-revalidate) — NOT the `idle` fallthrough that
//! would make the old content vanish.
//!
//! ## What this pins (band-aid-immune — real state, not a return/trace proxy)
//!
//! Drive the REAL public 5-arm
//! `loadable(state, idle, loading, reloading, ready, failed)` sugar with
//! `state = Signal::new(Loadable::<u32, String>::Reloading(7))`. The `reloading`
//! closure does TWO observable things:
//!   (A) pushes the received prior value `*v` into a spy `Rc<RefCell<Vec<u32>>>`
//!       (so the harness reads back that the `reloading` arm RAN, and with the
//!       PRIOR payload `7` — the value carried into the SWR state); and
//!   (B) builds a DISTINCT widget TYPE that paints a distinct opaque solid
//!       (`RELOADING_COLOR`), so a `ColorRecorder` painter reads back WHICH arm
//!       the sugar actually built.
//! The `idle` arm builds a DIFFERENT sentinel (`IDLE_COLOR`) so a
//! fallthrough-to-idle is directly detectable in the painted fills.
//!
//! After a ≥2-frame settle pump, the test asserts ALL of:
//!   (1) the spy `Vec` contains `7` — the `reloading` closure RAN and received
//!       the PRIOR good value (the band-aid-immune real-state observable);
//!   (2) the painted fills contain `RELOADING_COLOR` (the `reloading` subtree was
//!       built + painted) AND NOT `IDLE_COLOR` (it did NOT fall through to idle).
//!
//! (1)+(2) together forbid both a "fell through to idle" mutant (the spy stays
//! empty + only IDLE_COLOR paints) and a "rendered the arm but never threaded the
//! prior value" mutant (the spy would be empty even if RELOADING_COLOR painted —
//! caught by (1)).
//!
//! ## Negative control (Idle really renders idle)
//!
//! A second `loadable` node seeded `Loadable::Idle` paints `IDLE_COLOR` and never
//! pushes to its spy — proving the `IDLE_COLOR`/`RELOADING_COLOR` discriminator is
//! real (the `Reloading` arm's distinct fill is not an artifact of the harness).
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//! Delete the `Loadable::Reloading(v) if phase == 4 => reloading(&v)` arm from the
//! build closure in `crates/openapp-widget/src/reactive.rs` so `Reloading` falls
//! through to `_ => idle()`: the spy `Vec` stays EMPTY (the prior value was never
//! handed to a render arm) AND the painted fills show `IDLE_COLOR` not
//! `RELOADING_COLOR` → assertions (1) and (2) re-RED. Removing the
//! `reloading: impl Fn(&T)` parameter entirely makes this file fail to compile
//! (the 6-arg call no longer type-checks) — also a re-RED for the right reason.
//!
//! ## env hygiene + thread-affinity
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global, read per frame, and
//! DEFAULTS ON. We pin it OFF ("0") under a file-local `static Mutex` over the
//! set→paint→unset critical section (mirrors `seam_p5_2_loadable_four_state_behav`)
//! so test fns never observe each other's env mutation mid-frame. Every body
//! funnels through ONE singleton worker thread for `openapp-signals` main-thread
//! affinity (the known `task_7cb0d392` cross-thread flake otherwise).

#![deny(unsafe_code)]

// ── Shared singleton worker + env lock (mirrors seam_p5_2_loadable_four_state_behav) ─

use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

fn partial_repaint_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

// ── Shared fixture imports ───────────────────────────────────────────────────

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::{Color, Paint, Stroke};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Dimension};
use openapp_widget::{
    loadable, Dynamic, LayoutStyle, Loadable, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ══════════════════════════════════════════════════════════════════════
// Geometry + arm→type→color mapping. Payloads: T = u32 (prior good value),
// E = String (the error). Each arm we care about is a DISTINCT widget TYPE
// painting a DISTINCT opaque solid — so "fills changed" == "the loadable
// sugar built that arm's subtree", and the `idle`/`reloading` discriminator
// is real.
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
const RELOADING_COLOR: Color = Color::rgba(0x80, 0x30, 0xC0, 0xFF);
const THEME_BG: Color = Color::rgba(0xF5, 0xF5, 0xF7, 0xFF);

/// The prior good value carried in `Reloading(PRIOR_VALUE)`.
const PRIOR_VALUE: u32 = 7;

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
state_leaf!(ReloadingLeaf, RELOADING_COLOR, "ReloadingLeaf");

// ══════════════════════════════════════════════════════════════════════
// Root: places the `loadable` Dynamic node at the explicit PANEL_RECT.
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
// Driving harness: mount the REAL 5-arm `loadable(..)` sugar under the Root
// at PANEL_RECT. The `reloading` closure SPIES the prior value it receives
// (real-state observable) AND builds a DISTINCT leaf TYPE (painted observable).
// ══════════════════════════════════════════════════════════════════════

fn build_runtime(
    raw: u64,
    state: Signal<Loadable<u32, String>>,
    reloading_spy: Rc<RefCell<Vec<u32>>>,
) -> (Runtime, WidgetId) {
    // THE PRODUCTION SURFACE UNDER TEST: the public 5-arm sugar (phase6.1
    // §D-B1). The `reloading` arm receives the PRIOR good value `&v` — we record
    // it AND render a distinct leaf so both the value threading and the subtree
    // selection are observable. `idle`/`loading`/`ready`/`failed` build leaves we
    // do not key on here except `idle` (the fallthrough sentinel).
    let node: Dynamic<u8> = loadable(
        state,
        || IdleLeaf,
        || IdleLeaf,
        {
            let spy = reloading_spy.clone();
            move |v: &u32| {
                spy.borrow_mut().push(*v);
                ReloadingLeaf
            }
        },
        |_v: &u32| ReloadingLeaf,
        |_e: &String| IdleLeaf,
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
    fn clip_to_damage_rects(&mut self, _rects: &[Rect]) {}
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
fn loadable_reloading_arm_renders_prior_value_not_idle_fallthrough() {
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
                // ── MAIN: a node seeded directly in the SWR `Reloading(7)` state. ──
                let reloading_spy: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
                let state = Signal::new(Loadable::<u32, String>::Reloading(PRIOR_VALUE));
                let (mut runtime, _node_id) = build_runtime(1, state, reloading_spy.clone());

                // Settle the build (≥2 frames so the swap commits + paints).
                let fills = pump_capture(&mut runtime, 2);

                // (1) Real-state observable: the `reloading` closure RAN and
                //     received the PRIOR good value `7` (not the idle fallthrough,
                //     which would never hand a value to a render arm).
                let captured = reloading_spy.borrow().clone();
                assert!(
                    captured.contains(&PRIOR_VALUE),
                    "(1) the `reloading` arm must run for `Reloading(7)` and receive the \
                     PRIOR good value {PRIOR_VALUE}; spy captured {captured:?}. (A \
                     fallthrough-to-idle mutant — dropping the \
                     `Loadable::Reloading(v) if phase == 4` build arm — leaves this \
                     EMPTY: the prior value is never handed to a render arm.)"
                );

                // (2) Painted observable: the `reloading` subtree (RELOADING_COLOR)
                //     was built + painted, and the panel did NOT fall through to the
                //     `idle` sentinel (IDLE_COLOR).
                assert!(
                    fills_contain(&fills, RELOADING_COLOR),
                    "(2) the `Reloading(7)` state must mint the `reloading` subtree \
                     (RELOADING_COLOR {RELOADING_COLOR:?}); fills={fills:?}. (A \
                     fallthrough-to-idle mutant paints IDLE_COLOR here instead.)"
                );
                assert!(
                    !fills_contain(&fills, IDLE_COLOR),
                    "(2) the `Reloading(7)` state must NOT fall through to the `idle` \
                     sentinel (IDLE_COLOR {IDLE_COLOR:?}); fills={fills:?}. (Old content \
                     vanishing = the OPPOSITE of stale-while-revalidate.)"
                );

                // ── NEGATIVE CONTROL: a node seeded `Idle` paints IDLE_COLOR and
                //    never pushes to its spy — proving the IDLE/RELOADING fill
                //    discriminator is real (the Reloading arm's distinct fill is not
                //    a harness artifact). ──────────────────────────────────────────
                let idle_spy: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
                let idle_state = Signal::new(Loadable::<u32, String>::Idle);
                let (mut idle_rt, _idle_node) = build_runtime(2, idle_state, idle_spy.clone());
                let idle_fills = pump_capture(&mut idle_rt, 2);
                assert!(
                    fills_contain(&idle_fills, IDLE_COLOR),
                    "control: an `Idle` state must paint the `idle` sentinel \
                     (IDLE_COLOR); fills={idle_fills:?}"
                );
                assert!(
                    !fills_contain(&idle_fills, RELOADING_COLOR),
                    "control: an `Idle` state must NOT paint RELOADING_COLOR (the \
                     discriminator would be meaningless otherwise); fills={idle_fills:?}"
                );
                assert!(
                    idle_spy.borrow().is_empty(),
                    "control: the `reloading` closure must NOT run for an `Idle` state; \
                     spy={:?}",
                    idle_spy.borrow()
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
