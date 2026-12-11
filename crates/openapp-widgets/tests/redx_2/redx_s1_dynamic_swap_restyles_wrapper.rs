//! ════════════════════════════════════════════════════════════════════════════
//!  GREENED by sizing-ssot-02 (2026-08-06) — now a STANDING REGRESSION PIN
//!  (authored as an INTENTIONAL RED; flipped by the real production wiring —
//!  assertions byte-identical to the RED-era file)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! **w5-150** — the mechanism named below (`resolve_pass_through_fill` and the
//! physical-axis grow mapping) is retired: a transparent wrapper now takes its
//! child's whole flex-item style (`FlexItem`, shadow.rs) and the child fills
//! it. The observable this file pins holds under it unchanged.
//!
//! Amendment-2 SWAP-RESTYLE witness for S1 (transparent-wrapper pass-through).
//! A `dynamic(Signal<i32>, ..)` builds a HUG child (`test_box(60x40)`,
//! a leaf) for key 0 and a FILL child (`container()`, a `FillContainer`
//! fill-intent node) for key 1, mounted as the SECOND child of a
//! `row().width(600)` beside a fixed 100px leaf. The observable is the
//! WRAPPER (the `Dynamic` node) width, read off the live arena bounds sidecar
//! across three ticks:
//!
//!   key 0 (hug child)          ⇒ wrapper width ≈ 60   (pre-02 RED: read ≈500)
//!   set key 1 + tick (fill)    ⇒ wrapper width ≈ 500
//!   set key 0 back + tick      ⇒ wrapper width ≈ 60   (pre-02 RED: read ≈500)
//!
//! ── WHY IT WAS RED (pre-02) ────────────────────────────────────────────────
//! `Dynamic::taffy_style_contribution` (crates/openapp-widget/src/reactive.rs)
//! contributed `TaffyStyleContribution::FillContainer` with NO `pass_through`
//! discriminator, and the reconciler's `C::FillContainer` arm UNCONDITIONALLY
//! stamped `flex_grow: 1.0`. So the transparent wrapper absorbed the row's
//! free main extent (≈500px) REGARDLESS of whether its built child hugged
//! (key 0) or filled (key 1). The first assertion — wrapper ≈60 at key 0 —
//! therefore FAILED at the genuine downstream bounds read (wrapper read
//! ≈500), not at compile/setup.
//!
//! ── BAND-AID-IMMUNITY (amendment 2, the round-trip arm) ────────────────────
//! `Dynamic::register_children` mints the child at INSERT time, so styling
//! always sees an arena child — a runtime hug↔fill swap MUST demonstrably
//! restyle the wrapper. The third observation (key 0 AGAIN, after a fill pass)
//! is the load-bearing arm: an implementation that caches the child intent at
//! MINT time (stale across swaps) greens the first two observations but stays
//! RED here. Only a per-reconcile-pass re-resolve (the topo walk re-resolves
//! the child intent each pass; the change-guarded `set_style`,
//! shadow.rs:2812-2815, re-stamps taffy + dirties on the derived-grow flip)
//! satisfies the full round-trip. The sibling leaf is pinned at ≈100 across ALL
//! three observations: a uniform-width collapse cannot fake the 60↔500↔60 swing
//! while holding the sibling at 100.
//!
//! ── HOW IT GREENS (S1 wiring, traced to this observable) ───────────────────
//! (1) DISCRIMINATOR: `pass_through: bool` on
//!     `TaffyStyleContribution::FillContainer` (layout.rs:494), compared by
//!     `impl MemoEq for TaffyStyleContribution` (memo_eq_impls.rs), set `true`
//!     at `Dynamic`/`ReactiveBranch::taffy_style_contribution` (reactive.rs:543,
//!     :3309) and `false` at all 9 openapp-widgets emitters.
//! (2) RESOLVER: `resolve_pass_through_fill(arena, id)` walks the wrapper's
//!     arena child (recursing nested pass-through wrappers), classifies the
//!     terminal child's family base composed with its declared `layout_style()`
//!     → `(fills_width, fills_height)`, threaded through `style_from_contribution`.
//! (3) CONSUMPTION: the `C::FillContainer` arm, when `pass_through`, replaces the
//!     unconditional `flex_grow: 1.0` (shadow.rs:3745) with the physical-axis
//!     mapping (parent Row ⇒ grow = fills_width?1:0). The per-pass reconcile +
//!     change-guarded `set_style` reach THIS observable with no further wiring.
//!
//! ── AP#18 REVERT-REPLAY (executed + recorded at the -02 landing) ───────────
//! Reverting the consumption (or the resolver body, or per-pass placement →
//! mint-time caching) re-REDs this file (wrapper snaps back to ≈500 at key 0,
//! or goes stale on the round trip); re-applying greens it. The 60↔500↔60
//! round-trip is the revert-replay signal.
//!
//! ── DO NOT ─────────────────────────────────────────────────────────────────
//! DO NOT delete, `#[ignore]`, comment out, weaken, or invert this witness. It
//! is the standing amendment-2 swap-restyle pin of sizing-ssot S1.
//!
//! Registry: docs/build/sizing-ssot/INDEX.md

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{dynamic, Dimension, Dynamic, Runtime, Sizable, Widget, WidgetApp};
use openapp_widgets::{container, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy rounds to
/// whole pixels; far smaller than every signal here (the 60-vs-500 wrapper
/// swing, the 100 sibling pin).
const EPS: f32 = 1.5;

/// Read a node's committed bounds rect from the runtime sidecar.
fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no bounds entry for id {}", id.raw().get()))
}

/// A `dynamic` keyed on a `Signal<i32>`: key 0 builds a HUG child
/// (`test_box(60x40)`, an intrinsic leaf) and any other key builds a FILL child
/// (`container()`, a `FillContainer` fill-intent node). The two arms are
/// structurally different so the swap is real, and — post-S1 — the wrapper's
/// resolved main-axis intent flips between them (hug ⇒ grow 0, fill ⇒ grow 1).
fn swap_content(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(test_box(60.0, 40.0)),
            _ => Box::new(container()),
        }
    })
}

/// One observation of `(wrapper_width, leading_sibling_width)` off the live
/// bounds sidecar.
fn observe(harness: &mut HeadlessHarness<WidgetApp>, wrapper_id: WidgetId) -> (f32, f32) {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root_id = rt.root().expect("root mounted");
    let mut boxes = Vec::new();
    {
        boxes.extend(
            (rt).find(openapp_platform::query::Query::type_name("TestBox").in_subtree(root_id)),
        );
    };
    // The FIXED 100px leaf is declared FIRST in the row; the Dynamic's built
    // 60px `test_box` (key 0 only) is declared second. `boxes.first()` is the
    // fixed leaf across BOTH keys (at key 1 the Dynamic builds a `container()`,
    // which is not a `TestBox`, so the fixed leaf remains element 0).
    let sibling_id = *boxes
        .first()
        .expect("leading sibling TestBox (the fixed 100px leaf)");
    (
        bounds_of(rt, wrapper_id).size.width,
        bounds_of(rt, sibling_id).size.width,
    )
}

/// SWAP-RESTYLE round trip (amendment 2). The wrapper hugs when its built child
/// hugs (key 0 ⇒ ≈60), fills when its built child fills (key 1 ⇒ ≈500), and
/// hugs AGAIN on the round trip back (key 0 ⇒ ≈60) — proving the intent is
/// re-resolved per reconcile pass, not cached at mint time. The sibling holds
/// ≈100 throughout (band-aid immunity against a uniform-width collapse).
///
/// Pre-02 this was RED at the FIRST ≈60 assertion: the wrapper was
/// unconditionally ≈500 in both worlds (the arm stamped `flex_grow: 1.0`
/// regardless of child).
#[test]
fn dynamic_wrapper_restyles_on_hug_fill_child_swap() {
    let (obs0, obs1, obs2) = on_main(|| {
        let key = Signal::new(0i32);
        let app = WidgetApp::new({
            let key = key.clone();
            move || {
                WidgetApp::root(
                    // A 600px flex line: fixed 100px leaf + the Dynamic wrapper.
                    // Free main extent beside the 100px leaf is ≈500px.
                    row()
                        .width(Dimension::Px(600.0))
                        .height(Dimension::Px(200.0))
                        .child(test_box(100.0, 40.0))
                        .child(swap_content(key.clone())),
                )
            }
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

        // Resolve the wrapper id ONCE — it is stable across key swaps (the
        // Dynamic node persists; only its child is rebuilt).
        let wrapper_id = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root_id = rt.root().expect("root mounted");
            {
                (rt).find(openapp_platform::query::Query::of::<Dynamic<i32>>().in_subtree(root_id))
                    .first()
                    .copied()
            }
            .expect("Dynamic<i32> node in arena")
        };

        // Observation 0 — key 0, HUG child (test_box 60x40).
        let obs0 = observe(&mut harness, wrapper_id);

        // ── SWAP → key 1, FILL child (container()). ──
        key.set(1);
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let obs1 = observe(&mut harness, wrapper_id);

        // ── SWAP BACK → key 0, HUG child again (the round-trip arm). ──
        key.set(0);
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let obs2 = observe(&mut harness, wrapper_id);

        (obs0, obs1, obs2)
    });

    let (w0, s0) = obs0;
    let (w1, s1) = obs1;
    let (w2, s2) = obs2;

    // ── Sibling pin (band-aid immunity) — held across ALL observations. ──
    for (label, s) in [("key0", s0), ("key1", s1), ("key0-again", s2)] {
        assert!(
            (s - 100.0).abs() <= EPS,
            "band-aid immunity: the fixed leaf must read ≈100px at {label} \
             (a uniform-width collapse cannot fake the wrapper's 60↔500↔60 \
             swing while holding the sibling at 100). got {s}",
        );
    }

    // ── Observation 0 — HUG child ⇒ wrapper hugs to ≈60 (pre-02: ≈500). ──
    assert!(
        (w0 - 60.0).abs() <= EPS,
        "S1 pass-through: a `dynamic` building a HUG child (test_box 60x40) must \
         HUG the wrapper to the child's 60px content width — NOT absorb the row's \
         free ≈500px. got wrapper width = {w0} (pre-02 the unconditional \
         `flex_grow: 1.0` made the transparent wrapper ≈500 regardless of child)",
    );

    // ── Observation 1 — FILL child ⇒ wrapper fills to ≈500. ──
    assert!(
        (w1 - 500.0).abs() <= EPS,
        "S1 pass-through: a `dynamic` building a FILL child (container()) must \
         FILL the wrapper to the free ≈500px. got wrapper width = {w1}",
    );

    // ── Observation 2 — HUG child AGAIN (round trip) ⇒ wrapper ≈60. ──
    assert!(
        (w2 - 60.0).abs() <= EPS,
        "S1 swap-restyle (amendment 2, round-trip arm): swapping the FILL child \
         back to a HUG child must RE-RESOLVE the wrapper to ≈60 — an intent cached \
         at mint time stays ≈500 here. got wrapper width = {w2}",
    );
}
