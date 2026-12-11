//! **CARD D / ZOMBIE-WIDGET (animation registry resource-lifetime) — the
//! per-frame `advance_animations` tick must NOT `signal.set(...)` against a
//! torn-down row's already-disposed reactive scope.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG THIS GATES (deferred-removal ZOMBIE crash family, resource-lifetime)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A widget that mints an `Animated<T>` DIRECTLY inside a `dynamic`/`for_each`
//! view closure binds that `Animated`'s wrapped `Signal<T>` (minted with a plain
//! `Signal::new` in `animated()`) to the TRANSIENT per-item reactive scope. Its
//! tickable is registered in the WINDOW runtime's animation registry (pushed via
//! `with_animation_scope` around every build/rebuild), NOT the per-item scope.
//!
//! On a key flip the `dynamic`/`for_each` node DISPOSES that per-item scope
//! synchronously this tick (`reactive.rs` step 5) — freeing the `Animated`'s
//! signal cell — but the old widget (and the `Animated` it owns) survives one
//! more frame in the arena (deferred removal — `remove_widget_now` runs at the
//! TOP of the NEXT frame). During that zombie frame the `Animated`'s tickable is
//! STILL in the registry AND the tween is mid-flight (`elapsed < duration`, so it
//! is NOT the settled early-return), and `Weak::upgrade` still succeeds (the
//! `Animated` is not dropped yet). The very next `about_to_wait`
//! `advance_animations` tick reaches `signal.set(current)` (animation.rs) on the
//! now-disposed scope:
//!
//! ```text
//! openapp-signals: Signal::set touched a signal whose owning reactive scope
//!   was already torn down …
//! ```
//!
//! `reorderable_column` sidesteps this by hoisting its anim `Signal` into a
//! widget-lifetime `anim_scope` (the sanctioned discipline) — but the PRIMITIVE
//! should be safe by construction.
//!
//! THE FIX (Card D): make the animation tick self-heal — DETECT a disposed-scope
//! target (a `pub(crate)`/framework-internal `Signal::is_alive()`, reusing the
//! `guard_signal_alive` membership machinery) and DROP/skip the animation entry
//! instead of panicking. Never a public non-panicking setter (that would silence
//! the `dropped_signal_panic` diagnostic that catches genuine app misuse).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS BATTERY ASSERTS (band-aid-immune: crash-or-not + POSITIVE guards)
//!
//! A single `dynamic`-keyed transient `AnimRow` (mints its `Animated<f32>` in the
//! per-item scope) sits beside a PERMANENT (app-scope) `AnimRow` whose animation
//! is LIVE for the whole test. We:
//!
//!  1. mount + arm both tweens (each `animate_to(1.0)` at construction);
//!  2. drive one visible `App::draw` to dispose the old per-item scope and queue
//!     the zombie WITHOUT a harness `about_to_wait` animation tick;
//!  3. pump exactly ONE `advance_animations(400ms)` directly (no
//!     frame → no drop-queue drain) — at HEAD this panics inside the tick on the
//!     disposed-scope `signal.set`. Post-fix: no panic.
//!
//! Then the positive post-conditions, none satisfiable by a trivial skip:
//!   (a) NO PANIC (crash-or-not);
//!   (b) **V2 SEMANTIC CHANGE (signals-v2):** the zombie entry is NOT removed
//!       by the tick — its target cell is HANDLE-OWNED by the AnimatedInner
//!       and therefore alive through the zombie window (the v1 "dead target →
//!       remove" branch is unreachable by design); the registry length stays
//!       FLAT across the pump;
//!   (c) the PERMANENT (live) animation still ADVANCED off `0.0` — a fix that
//!       no-ops `advance_animations` wholesale, or nukes the registry, FAILS this;
//!   (d) the freshly-built transient `AnimRow` is mounted + live (the swap
//!       completed / the frame progressed);
//!   (e) after a real frame's deferred-removal drain the zombie widget's Drop
//!       unregisters its animation — the anti-"left ticking forever" guard at
//!       the V2 reclaim point.
//!
//! No single trivial change greens all four: doing nothing panics (a); skipping
//! without removing fails (b); disabling live ticking fails (c).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay: reverting ONLY the production self-heal restores the
//!  free-firing tick → this test re-panics inside `advance_animations` for the
//!  disposed-scope `Signal::set`. Do NOT delete / `#[ignore]` / weaken any arm.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{App, WindowId};
use openapp_signals::Signal;
use openapp_widget::{animated, dynamic, Easing, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::column;

// ── Single-worker main-thread routing (openapp-signals ThreadId contract) ──

use openapp_widgets_testkit::on_main;

// ── A leaf widget that OWNS an `Animated<f32>`, minted + armed in its ctor ──
//
// When built inside a `dynamic` view closure the `animated()` call binds its
// wrapped `Signal<f32>` to the transient per-item scope; the tickable registers
// in the window runtime's animation registry. The `Animated` is held BY THIS
// WIDGET, so on a key flip it survives (as a zombie) until the deferred arena
// removal — the exact lifetime that trips the bug.

const LEAF: Size = Size {
    width: 20.0,
    height: 20.0,
};

// A 2s tween: mount ticks carry ~0 wall-clock delta, so it stays mid-flight
// (`elapsed ≈ 0 < 2s`) all the way to the explicit pump — never the settled
// early-return.
const TWEEN: Duration = Duration::from_secs(2);

struct AnimRow {
    // Held so the `Animated` (and its registry entry) lives exactly as long as
    // this widget — deferred-removal keeps it alive one frame post-teardown.
    _anim: openapp_widget::Animated<f32>,
}

impl AnimRow {
    /// Mint + arm an `Animated<f32>` in the CURRENT scope. When called from a
    /// `dynamic` view closure that is the transient per-item scope; from the app
    /// body it is the never-disposed app scope. Optionally stashes the wrapped
    /// value-signal so a live instance can be read from outside.
    fn new(stash: Option<&Rc<RefCell<Option<openapp_signals::ReadSignal<f32>>>>>) -> Self {
        let anim = animated(0.0f32, TWEEN, Easing::EaseOut);
        anim.animate_to(1.0);
        if let Some(cell) = stash {
            *cell.borrow_mut() = Some(anim.value_signal());
        }
        Self { _anim: anim }
    }
}

impl Renderable for AnimRow {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for AnimRow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "AnimRow"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(LEAF))
    }
}

#[test]
fn torn_down_row_animation_tick_does_not_panic_dead_entry_removed_live_advances() {
    on_main(|| {
        openapp_widget::build_arena::paint_build(|| {
            // A shared slot the PERMANENT (app-scope) row's value-signal lands in.
            let perm_sig: Rc<RefCell<Option<openapp_signals::ReadSignal<f32>>>> =
                Rc::new(RefCell::new(None));
            let perm_sig_body = Rc::clone(&perm_sig);

            let key = Signal::new(0i32);
            let key_for_body = key.clone();
            let app = WidgetApp::new(move || {
                let perm_slot = Rc::clone(&perm_sig_body);
                WidgetApp::root(
                    column()
                        // PERMANENT, app-scope animation — LIVE for the whole test.
                        .child(AnimRow::new(Some(&perm_slot)))
                        // TRANSIENT, per-item-scope animation — its `Signal` cell
                        // is disposed on the key flip; the `Animated` zombies on.
                        .child(dynamic(
                            key_for_body.clone(),
                            (),
                            |_k: &i32, _| -> Box<dyn Widget> { Box::new(AnimRow::new(None)) },
                        )),
                )
            });

            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = DEFAULT_SIZE;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            // Precondition: the permanent tween is mid-flight near 0 (NOT snapped
            // by a reduce-motion default — that would make the whole family inert).
            let perm = perm_sig
                .borrow()
                .clone()
                .expect("permanent AnimRow must have stashed its value-signal");
            let perm_before = perm.peek();
            assert!(
                perm_before < 0.05,
                "[precondition] the permanent 2s tween should sit near 0 right \
                 after mount (fast ~0-delta ticks). Saw {perm_before} — a value \
                 near 1.0 means `animate_to` SNAPPED (reduce-motion on), which \
                 would defeat this witness."
            );

            // Drive exactly one visible production draw without the harness's
            // about_to_wait phase. Hidden windows correctly skip drawing now;
            // occlusion therefore cannot be used to isolate animation timing.
            // This rebuild disposes the old item scope and queues its widget
            // for next-frame removal, while leaving animation advancement to
            // the explicit pump below.
            key.set(1);
            harness.app_mut().draw(
                WindowId::MAIN,
                &mut openapp_paint::test_support::MockPainter::new(),
                DEFAULT_SIZE,
            );

            // Zombie still registered: perm + zombie#0 + new#1 = 3.
            let count_before = harness
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .animation_registry_len_for_test();
            assert_eq!(
                count_before, 3,
                "[precondition] after the key flip the OLD transient animation must \
                 still be registered alongside the permanent + the freshly-built \
                 transient (3 total) — that is the zombie window the tick must \
                 tolerate. Saw {count_before}."
            );

            // Pump EXACTLY ONE `advance_animations` directly (no
            // frame ⇒ no drop-queue drain). v1: the zombie's mid-flight tween
            // reaching `signal.set(...)` on the disposed scope panicked, and the
            // fix made the tick detect the DEAD target and remove the entry.
            // V2 SEMANTIC CHANGE (signals-v2): the AnimatedInner owns its
            // signal handle, so the target cell is ALIVE during the zombie
            // window — the tick's write lands harmlessly in the still-owned
            // cell (nothing reads it; the widget is already off the tree) and
            // the "dead target" removal branch is unreachable BY DESIGN.
            harness
                .app_mut()
                .advance_animations(Duration::from_millis(400));

            // (b) V2 SEMANTIC CHANGE (signals-v2): the zombie entry is NOT
            //     removed by this tick — its target cell is alive (the
            //     AnimatedInner's owning handle keeps it), so the tick treats
            //     it as a live animation and the count stays flat. Reclaim now
            //     rides the zombie WIDGET's deferred Drop (asserted in (e)
            //     below), not a dead-target detection inside the tick.
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let count_after = rt.animation_registry_len_for_test();
            assert_eq!(
                count_after, count_before,
                "[alive-window] under signals-v2 the torn-down subtree's \
                 animation target cell is handle-owned and ALIVE through the \
                 zombie window, so the tick must neither panic nor remove the \
                 entry (registry len stays {count_before}). Saw {count_after}."
            );

            // (c) The PERMANENT (live) animation still advanced off 0 — proves the
            //     fix did not disable live ticking.
            let perm_after = perm.peek();
            assert!(
                perm_after > 0.05,
                "[live] the permanent (app-scope) animation must still ADVANCE past \
                 the 400ms pump (was {perm_before}, expected well off 0). Saw \
                 {perm_after} — a fix that no-ops advance_animations or nukes the \
                 registry would leave it stuck."
            );

            // (d) The freshly-built transient AnimRow is mounted + live.
            let root = rt.root().expect("root mounted");
            let transient = rt
                .find(openapp_platform::query::Query::type_name("AnimRow").in_subtree(root))
                .first()
                .copied();
            assert!(
                transient.is_some(),
                "[swap] the new arm's transient AnimRow must be mounted after the \
                 key flip (the frame progressed / the swap completed)."
            );

            // (e) V2 (signals-v2) — eventual cleanup: a real frame drains the
            //     deferred drop queue, the zombie widget Box drops, and its
            //     animation entry leaves the registry (back to permanent +
            //     fresh transient = count_before - 1). This preserves the
            //     original arm's anti-leak spirit ("not left ticking forever")
            //     at the V2 reclaim point.
            {
                let __w606_frame_count: u64 = 2;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let count_drained = harness
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .animation_registry_len_for_test();
            assert_eq!(
                count_drained,
                count_before - 1,
                "[drain] after the deferred-removal drain the zombie widget's \
                 Drop must unregister its animation (registry len \
                 {count_before} → {}). Saw {count_drained}.",
                count_before - 1
            );
        });
    });
}
