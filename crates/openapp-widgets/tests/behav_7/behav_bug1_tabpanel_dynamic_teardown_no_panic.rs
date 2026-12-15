//! **BUG-1 REGRESSION GUARD (Signals-V2) — a `tab_panel` built inside a
//! `dynamic` view closure must survive the closure's teardown:
//! the deferred-removal ZOMBIE frame's `children()`/`structural_placement()`/
//! `accessibility()`/`paint()` walk reads TabPanel's OWN internal signals
//! (`closed`/`detached`, minted in the now-disposed child scope) and must NOT
//! panic.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE V1 BUG THIS PINS (support-desk crash, 2026-07-27)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! On the OLD (V1) `main`, navigating away from any view containing a
//! `tab_panel` crashed the instant the parent view closure rebuilt:
//!
//! ```text
//! openapp-signals: Signal::peek touched a signal whose owning reactive scope
//!   was already torn down …            (graph.rs zombie-scope panic)
//! ```
//!
//! ROOT CAUSE (V1): `TabPanel::new` mints two internal `Signal`s — `closed` and
//! `detached` — with a plain `Signal::new` AT CONSTRUCTION. Built inside a
//! `dynamic` view closure, those cells were OWNED BY the transient
//! per-closure reactive scope. The consumer minted ZERO signals in the subtree
//! (the selection `Signal` is app-scoped), so the crash was TabPanel's OWN
//! internal-signal read. On a key flip the `dynamic` node DISPOSED that child
//! scope synchronously that tick, but the old `TabPanel` survived one more
//! frame in the arena (deferred removal). During that zombie frame the runtime's
//! paint / children / structural_placement / a11y walk read `closed`/`detached`
//! — cells the V1 scope-sweep had just reclaimed — and hit the dropped-scope
//! panic.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHY V2 RESOLVES IT (the mechanism this guard PINS)
//! ─────────────────────────────────────────────────────────────────────────────
//!
//! Signals V2 changed cell OWNERSHIP: a `Signal<T>` is a NON-`Copy` owning `Rc`
//! handle, and a cell is reclaimed EXCLUSIVELY by last-handle-drop via the
//! graveyard — a reactive SCOPE no longer sweeps any cell. The V2 constructor
//! records this verbatim:
//!
//!   `crates/openapp-signals/src/signal.rs` `new_in_scope`:
//!     "**V2:** the cell is NOT registered in `scope.signals` — no scope sweeps
//!      cells anymore; reclaim is exclusively last-handle-drop via the graveyard.
//!      `scope` is retained on the handle as provenance."
//!
//!   `crates/openapp-signals/src/scope.rs` `SignalScope::drop`:
//!     "`scope_signals` … is read from `ScopeCell::signals`, which NOTHING
//!      populates in V2 (cells are owned by their `SignalToken`, not by a
//!      scope …)". `ScopeCell::signals` is DEAD IN V2.
//!
//! So disposing the transient per-closure scope reclaims NO cell. The zombie
//! `TabPanel` STRUCT still owns its `closed`/`detached`/`selected` handles, so
//! those cells stay alive for exactly as long as the zombie does — and the
//! deferred-removal walk reads LIVE cells. The V1 panic is structurally gone.
//!
//! This file PINS that so it can never silently regress: if the V1 scope-sweep
//! ownership were ever reintroduced, disposing the closure scope would reclaim
//! `closed`/`detached` and the zombie walk below would re-panic.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY ASSERTS (band-aid-immune: reaches the EXACT read sites)
//!
//! Each arm mounts a real `TabPanel` under a real `dynamic` through the
//! production `HeadlessHarness` runtime, flips the outer view `Signal` (the
//! `dynamic` disposes the panel's child scope THIS tick), then — with the panel
//! a live zombie still arena-resident (deferred removal runs at the TOP of the
//! NEXT frame) — reaches into the arena, downcasts the REAL zombie whose scope
//! the REAL reactive machinery just disposed, and WALKS it: `children()`
//! (reads `selected.peek()` + `detached.peek()`), `structural_placement()`
//! (`selected.get()` + `detached.get()` + `closed.get()`), `accessibility()`
//! (`selected.get()`), `accessibility_items()`, and `paint()` (`selected.get()`
//! + `closed.get()` + `detached.get()`). The walk is NOT a no-op: it asserts the
//! reads REACHED and produced live output (children yields ≥1 body id, paint
//! records ≥1 draw op — the side-effect proof the walk got PAST the internal
//! signal reads), then pumps the runtime to drain the zombie and asserts the
//! swap completed (the panel is gone from the live tree).
//!
//! The `detachable(true)` and `closable(true)` arms cover the two modes whose
//! extra wiring reads `detached`/`closed` on the same zombie path (the
//! detachable arm pre-detaches a tab so `detached` carries REAL state read
//! during the zombie walk).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  V2 STATUS: GREEN regression guard. NO production change accompanies it —
//!  Signals V2 already resolved the V1 panic via the cell-ownership redesign
//!  cited above. (Per the card STEP-1 GREEN branch: land the witness as a guard,
//!  make no `tab_panel.rs` change.)

//! w6 lifetime update: live drawing is proved before teardown; children,
//! structural and AX reads remain total afterward. A retired panel's direct
//! paint now MUST refuse its revoked geometry, with the specific unprepared
//! message. The runtime's real deferred drain/swap remains panic-free.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{dynamic, Renderable, Sizable, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{column, container, tab_panel, text, TabPanel};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Recording painter — counts every draw op (proves paint reached its reads) ─

struct CountRecorder {
    draws: usize,
}
impl CountRecorder {
    fn new() -> Self {
        Self { draws: 0 }
    }
}
impl openapp_paint::PainterSealForTest for CountRecorder {}
impl Painter for CountRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
        self.draws += 1;
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.draws += 1;
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
        self.draws += 1;
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
        self.draws += 1;
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {
        self.draws += 1;
    }
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {
        self.draws += 1;
    }
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
        self.draws += 1;
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.draws += 1;
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.draws += 1;
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {
        self.draws += 1;
    }
}

const WINDOW: Size = Size {
    width: 400.0,
    height: 320.0,
};
const WARMUP: u64 = 8;
const PAINT_BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 300.0,
            height: 200.0,
        },
    };

/// The shared repro: mount a `tab_panel` (shaped by `configure`) inside a
/// `dynamic`, optionally run `pre_flip` against the LIVE panel, flip the
/// outer view `Signal` so the `dynamic` disposes the panel's child scope, then
/// WALK the resulting zombie (the exact V1 panic sites) and assert it is
/// read-totality + revoked paint authority + the swap completes.
fn assert_teardown_walk_is_panic_free(
    configure: impl Fn(TabPanel<u32>) -> TabPanel<u32> + Send + 'static,
    pre_flip: impl Fn(&TabPanel<u32>) + Send + 'static,
    expect_children_min: usize,
) {
    on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        // The selection Signal is APP-scoped (minted OUTSIDE the dynamic
        // closure — the faithful repro where the consumer mints no signals in
        // the subtree). TabPanel's OWN `closed`/`detached` are minted by
        // `TabPanel::new` INSIDE the closure → the transient child scope.
        let sel = Signal::new(0u32);
        let view = Signal::new(0u8);

        let sel_build = sel.clone();
        let view_build = view.clone();
        let app = WidgetApp::new_once(move || {
            let sel_dyn = sel_build.clone();
            WidgetApp::root(dynamic(
                view_build.clone(),
                (),
                move |v: &u8, _| -> Box<dyn Widget> {
                    if *v == 0 {
                        let panel = configure(
                            tab_panel(sel_dyn.clone())
                                .tab(
                                    0u32,
                                    "General",
                                    container()
                                        .body(text("general body"))
                                        .width(120.0)
                                        .height(80.0),
                                )
                                .tab(
                                    1u32,
                                    "Advanced",
                                    container()
                                        .body(text("advanced body"))
                                        .width(120.0)
                                        .height(80.0),
                                ),
                        );
                        Box::new(column().child(panel))
                    } else {
                        // A DIFFERENT view — no tab_panel. Rebuilding into this
                        // disposes the tab_panel's child scope.
                        Box::new(column().child(text("other view")))
                    }
                },
            ))
        });

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = WARMUP;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Locate the mounted TabPanel and drive a non-default selection (tab 1)
        // so the zombie walk resolves a real active body. Then run the arm's
        // `pre_flip` hook against the LIVE panel (e.g. pre-detach a tab so the
        // closure-scoped `detached` signal carries real state).
        let tp_id = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let id = {
                (rt).find(openapp_platform::query::Query::type_name("TabPanel"))
                    .first()
                    .copied()
            }
            .expect("a TabPanel must be mounted under view 0");
            let arena = rt.arena();
            let tp = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<TabPanel<u32>>()
                .expect("downcast TabPanel<u32>");
            tp.select_for_test(1);
            pre_flip(tp);
            id
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // Positive drawing control uses the real live owner, never an unrelated
        // detached PaintCtx. Retirement below must revoke this capability.
        let mut live_paint = CountRecorder::new();
        let live_runtime = harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        // The preceding ticks already served their damage. Request an actual
        // live-owner repaint before testing drawing authority.
        assert!(live_runtime.mark_root_paint_dirty_window_scoped());
        live_runtime.paint(&mut live_paint);
        assert!(
            live_paint.draws >= 1,
            "the live panel/tree must actually draw before retirement"
        );

        // ── Flip the outer view: the `dynamic` disposes the panel's child
        //    scope THIS tick; the old TabPanel becomes a zombie still resident
        //    in the arena (removal is deferred to the TOP of the NEXT frame). ──
        view.set(1);
        harness.tick();

        // ── The ZOMBIE WALK (the exact V1 panic sites), against the REAL
        //    panel whose scope the REAL reactive machinery just disposed. ──
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            // Prove we are genuinely in the ZOMBIE frame — the panel has been
            // swapped OUT of the live tree (the dynamic rebuilt into view 1, so
            // its old child scope is disposed) yet is STILL arena-resident
            // (deferred removal). Without this, a walk of a still-live panel
            // would be trivially green and would NOT exercise the disposed-scope
            // read the V1 panic fired on.
            assert!(
                {
                    (rt).find(openapp_platform::query::Query::type_name("TabPanel"))
                        .first()
                        .copied()
                }
                .is_none(),
                "precondition: one tick after the flip the TabPanel must already be OFF the \
                 live tree (its child scope disposed) — else this is not the zombie frame"
            );
            let arena = rt.arena();
            let w = arena.get(tp_id).expect(
                "the torn-down TabPanel must still be arena-resident one tick after the \
                 dynamic swap (deferred removal runs at the top of the NEXT frame) — this \
                 is the zombie frame the V1 panic fired in",
            );
            let tp = (w as &dyn std::any::Any)
                .downcast_ref::<TabPanel<u32>>()
                .expect("the zombie is still a TabPanel<u32>");

            // children(): reads `selected.peek()` + `detached.peek()` (a
            // closure-scoped signal in V1). Must not panic AND must yield the
            // live active body id(s).
            let mut kids = Vec::new();
            tp.children(&mut kids);
            assert!(
                kids.len() >= expect_children_min,
                "zombie children() must resolve ≥{expect_children_min} live body id(s) \
                 (proves selected.peek()/detached.peek() reached live cells), got {}",
                kids.len()
            );

            // structural_placement(): reads selected.get() + detached.get() +
            // closed.get(). Must not panic.
            let _ = tp.structural_placement(
                openapp_geo::LayoutDirection::Ltr,
                &openapp_style::ComputedStyle::root_default(),
                WINDOW,
                &[],
            );

            // a11y walk: accessibility() reads selected.get(); items reads the
            // selection index. Must not panic AND must publish nodes.
            assert!(
                tp.accessibility().is_some(),
                "zombie accessibility() must still publish its TabList node"
            );
            assert!(
                tp.accessibility_items().is_some(),
                "zombie accessibility_items() must still publish its per-tab item nodes"
            );

            // The unpublished w6 geometry contract retires the old cached-
            // zombie-paint promise. Owned signals remain readable above, but
            // retired geometry must not be resurrected for an unrelated context.
            // Catch only the explicit unprepared refusal, not an old signal-
            // lifetime panic; discard this fresh context immediately afterward.
            let paint_arena = WidgetArena::new();
            let mut rec = CountRecorder::new();
            let theme = openapp_style::Theme::light();
            let wid = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            let mut pctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut rec as &mut dyn Painter,
                &theme,
                1.0,
                wid,
                &paint_arena,
            );
            let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                tp.paint(&mut pctx, PAINT_BOUNDS)
            }));
            let payload =
                refused.expect_err("retired direct paint must refuse without a live owner");
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("");
            assert!(
                message.contains(openapp_widget::UNPREPARED_GEOMETRY_MSG),
                "expected retired geometry refusal, not a disposed-signal panic: {message}"
            );
        }

        // ── Drain the zombie and confirm the swap completed cleanly (the
        //    runtime's OWN removal walk also passes over the zombie here — a
        //    second, runtime-driven exercise of the teardown path). ──
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        assert!(
            {
                (rt).find(openapp_platform::query::Query::type_name("TabPanel"))
                    .first()
                    .copied()
            }
            .is_none(),
            "after the swap + drain, the TabPanel must be gone from the live tree \
             (the dynamic now shows view 1)"
        );
        assert!(
            {
                (rt).find(openapp_platform::query::Query::type_name("Text"))
                    .first()
                    .copied()
            }
            .is_some(),
            "after the swap, view 1's text must be mounted (the swap completed)"
        );
    });
}

#[test]
fn plain_tab_panel_teardown_zombie_walk_is_panic_free() {
    // Active body = tab 1 → children() yields exactly the 1 active body id.
    assert_teardown_walk_is_panic_free(|tp| tp, |_tp| {}, 1);
}

#[test]
fn detachable_tab_panel_teardown_zombie_walk_is_panic_free() {
    // Pre-detach tab 0 so the closure-scoped `detached` signal carries REAL
    // state ([0]) read during the zombie walk. Selection is on tab 1, so the
    // detach does not auto-move it. children() then yields the active body
    // (tab 1) + the floating detached body (tab 0) → ≥1 (≥2 in practice).
    assert_teardown_walk_is_panic_free(
        |tp| {
            // Owner ruling #1: an ARMED (minted, unobserved) `detached()` event
            // rides through the teardown exactly as the old no-op closure did.
            let tp = tp.detachable(true);
            drop(tp.detached());
            tp
        },
        |tp| tp.detach_for_test(0),
        1,
    );
}

#[test]
fn closable_tab_panel_teardown_zombie_walk_is_panic_free() {
    // `closable(true)` wires the close affordance whose paint + hit-test read
    // the closure-scoped `closed` signal; the zombie walk exercises those reads.
    assert_teardown_walk_is_panic_free(
        |tp| {
            let tp = tp.closable(true);
            drop(tp.closed());
            tp
        },
        |_tp| {},
        1,
    );
}
