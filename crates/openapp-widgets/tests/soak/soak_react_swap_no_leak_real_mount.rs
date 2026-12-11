//! ARM 5 — **SOAK on the PRODUCTION mount path**: 100 swaps must not leak arena
//! slots and must not stack the node-owned trigger effect (re-arm is idempotent).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PROVES (band-aid-immune; real arena/effect counts, not widget-count)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Mount a `dynamic` through the REAL production path (`WidgetApp::new` →
//! `insert_dyn` → `set_root` — same as arm 1, NO manual `finalize`), then drive
//! 100 swaps via `signal.set` + real `tick()` and assert at steady state:
//!
//!   GATE 1 (no arena-slot leak): `arena.len()` returns EXACTLY to the warm-up
//!     baseline. Each swap mints a fresh child + tears the old one down (deferred);
//!     a leak (the old child never freed) grows `arena.len()` by ~1/swap.
//!
//!   GATE 2 (the trigger does not stack): `SignalRuntime::effect_count()` stays
//!     BOUNDED to the warm-up baseline. The trigger is installed ONCE at
//!     `insert_dyn` (the fix); the per-frame swap path does NOT re-install it (the
//!     swap runs `rebuild`, not `finalize`). If the install path stacked effects
//!     per swap, `effect_count` would grow ~1/swap (= baseline + N). The
//!     `Animated`-style fade-track leak (arm-irrelevant here — Dynamic has no
//!     fade) means a non-fade Dynamic swap should leave `effect_count` FLAT.
//!
//! Both gates read REAL runtime counts (arena slotmap cardinality + the
//! per-kind Effect computation-cell count), not a widget-count-only proxy — a
//! band-aid that re-mints widgets while leaking slots/effects fails them.
//!
//! AP#18: reverting the install (D4) re-REDs arm 1 (the swap never happens) — and
//! this soak's GATE 1 baseline non-vacuity check ensures swaps actually occur.
//! A regression that re-installs the trigger every frame (dropping `finalize`'s
//! idempotent drop-then-install) would re-RED GATE 2.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{dynamic, Dynamic, Runtime, Widget, WidgetApp};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical template). ──────────────────

use openapp_widgets_testkit::on_main;

const SWAPS: i32 = 100;

fn child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    kids.first().copied()
}

#[test]
fn soak_react_swap_no_leak_real_mount() {
    on_main(|| {
        let key = Signal::new(0i32);
        // Build a structurally-distinct child per parity so each swap genuinely
        // mints a fresh subtree (a same-type re-mint still mints a fresh id).
        let root = || {
            WidgetApp::root(dynamic(key.clone(), (), |k: &i32, _| -> Box<dyn Widget> {
                if *k % 2 == 0 {
                    Box::new(container())
                } else {
                    Box::new(text("odd"))
                }
            }))
        };
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // ── WARM-UP: settle the initial mount + run a couple of swaps so the
        //    baseline is steady state (not the cold first build). ─────────────
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let node_id = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.find(openapp_platform::query::Query::of::<Dynamic<i32>>())
                .first()
                .copied()
                .expect("Dynamic mounted")
        };
        let mut k = 0i32;
        for _ in 0..2 {
            k += 1;
            key.set(k);
            {
                let __w606_frame_count: u64 = 4;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }

        // Non-vacuity: a swap actually changes the child id (the soak is
        // meaningful only if swaps occur — guards against a frozen-node
        // tautology that "leaks nothing" by never doing anything).
        let pre_child = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            child_id(rt, node_id).expect("child present")
        };
        k += 1;
        key.set(k);
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let post_child = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            child_id(rt, node_id).expect("child present")
        };
        assert!(
            post_child != pre_child,
            "NON-VACUITY: a swap must change the child id on the production path \
             ({pre_child:?} -> {post_child:?}). If equal, the reactive swap is dead \
             (the trigger was never installed) and this soak proves nothing — fix \
             the install (D4) first (arm 1 is the gate)."
        );

        // ── BASELINE (steady state) ─────────────────────────────────────────
        let baseline_arena = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.arena().len()
        };
        let baseline_effects = SignalRuntime::effect_count();
        assert!(
            baseline_arena >= 2,
            "baseline must hold the Dynamic node + its current child (arena={baseline_arena})"
        );

        // ── SOAK: N swaps via signal.set + real tick(). ─────────────────────
        for _ in 0..SWAPS {
            k += 1;
            key.set(k);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }
        // Final quiesce so the last swap's deferred teardown lands.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let after_arena = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            rt.arena().len()
        };
        let after_effects = SignalRuntime::effect_count();

        eprintln!(
            "REPORT soak_react_swap_no_leak_real_mount: N={SWAPS} swaps. \
             arena {baseline_arena} -> {after_arena} (Δ={}), \
             effects {baseline_effects} -> {after_effects} (Δ={}).",
            after_arena.saturating_sub(baseline_arena),
            after_effects.saturating_sub(baseline_effects),
        );

        // GATE 1 — no arena-slot leak. The at-most-one in-flight outgoing child
        // is drained by the final quiesce, so the steady state equals baseline.
        const ARENA_SLACK: usize = 1;
        assert!(
            after_arena <= baseline_arena + ARENA_SLACK,
            "GATE 1 (arena-slot leak): after {SWAPS} swaps arena.len must return to \
             the warm-up baseline (+{ARENA_SLACK}), but grew {baseline_arena} -> \
             {after_arena}. Each Dynamic swap mints a fresh child and must tear the \
             old one down (deferred remove). A per-swap +1 means the old child's \
             slot is never freed."
        );

        // GATE 2 — the trigger does not stack. The install runs ONCE at
        // `insert_dyn`; the swap path runs `rebuild`, not `finalize`. A bounded,
        // N-INDEPENDENT slack (the child build closures may mint at-most-one
        // in-flight effect); the growth a stacking-install bug produces is +N.
        const EFFECT_SLACK: usize = 1;
        assert!(
            after_effects <= baseline_effects + EFFECT_SLACK,
            "GATE 2 (trigger stacking): after {SWAPS} swaps the live Effect-cell \
             count must stay BOUNDED to the warm-up baseline (+{EFFECT_SLACK}), but \
             grew {baseline_effects} -> {after_effects} (Δ={}). The node-owned \
             trigger is a single `root_effect` installed ONCE at `insert_dyn`; the \
             per-frame swap runs `rebuild`, NOT a re-install. A Δ ≈ +{SWAPS} means \
             the install is firing every swap and stacking effects (the idempotent \
             drop-then-install in `finalize` was bypassed, or install runs in the \
             rebuild path).",
            after_effects.saturating_sub(baseline_effects),
        );
    });
}
