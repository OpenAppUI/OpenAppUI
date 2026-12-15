// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! PROVE-IT — BUG #11 [P3]: the P4.15.15 nothing-dirty layout-skip gate
//! (`runtime.rs:8174` `solve_skipped`) omits the `menu_bar_present` term,
//! so a mid-session menu-bar toggle followed by a same-viewport no-dirty
//! repaint re-publishes STALE un-shifted root bounds.
//!
//! ── The defect ───────────────────────────────────────────────────────
//! `Runtime::layout` shifts the window-root origin/constraints by a 28pt
//! strip whenever `openapp_platform_services::menu::registry::get_menu_bar`
//! returns `Some` for this window (runtime.rs:8089-8115). But the skip
//! gate is:
//!
//!     solve_skipped = n_dirty_subtrees == 0
//!                  && self.prev_layout_viewport == Some(viewport)
//!                  && !prev_bounds.is_empty();
//!
//! It has NO menu-bar term. The menu registry is a bare `thread_local!`
//! HashMap (`menu.rs:564-592`): `register_menu_bar` / `clear_menu_bar`
//! mutate it with NO arena dirty bit and NO `Signal::set`. So after a
//! toggle, the very next same-viewport repaint sees `n_dirty_subtrees == 0`
//! AND the same viewport AND a populated `prev_bounds` → the gate fires
//! SKIP, re-publishing last pass's bounds verbatim and NEVER applying the
//! newly-engaged (or newly-removed) 28pt `root_origin` shift. `self.bounds`
//! — the hit-test source read by `dispatch_event` — is then off by 28px.
//!
//! ── What each test asserts (Style-A RED witness: assert the CORRECT
//!    post-fix behavior) ─────────────────────────────────────────────────
//!  * `toggle_on_engages_shift_on_next_repaint`: lay out at viewport V with
//!    NO menu bar (root at y=0), then `register_menu_bar` mid-session, then
//!    a same-viewport repaint. ASSERT the root rect now sits at y≈28 with
//!    height V.h−28.
//!  * `toggle_off_removes_shift_on_next_repaint`: lay out at V WITH a menu
//!    bar (root at y≈28), then `clear_menu_bar`, then a same-viewport
//!    repaint. ASSERT the root rect snaps back to y≈0 / full height.
//!
//! ── Predicted origin/main outcome (RED) ──────────────────────────────
//! On buggy origin/main BOTH asserts FAIL: the second `layout(V)` takes the
//! skip path (no dirty bit from the registry mutation, same viewport,
//! populated prior bounds) and re-publishes the PRE-toggle geometry. The
//! toggle-on root stays at y=0 / full height (expected y≈28); the toggle-off
//! root stays at y≈28 (expected y≈0). The failure message prints the stale
//! rect — that IS the evidence.
//!
//! ── Why this is NOT a tautology ──────────────────────────────────────
//! It does not call the gate or `root_origin` directly. It drives the
//! GENUINE app frame cadence: arena mount → `set_root` → `tick(V)` → a real
//! `menu::registry` toggle (the exact registry the runtime reads at
//! runtime.rs:8091, and the same call `set_menu_bar(Drawn)` makes)
//! → a second `tick(V)`. The FIRST pass proves the shift mechanism works
//! (control: with a menu bar present from the start the root sits at y≈28),
//! so a green second pass can only come from the gate honoring the toggle —
//! not from the assert being trivially satisfiable. A correct gate (one that
//! adds the menu-bar term, or that the toggle marks dirty) re-solves and the
//! asserts pass; the buggy skip-gate freezes the geometry and they fail.
//!
//! ── Why `tick`, not bare `layout` (CRITICAL — the skip gate ONLY fires
//!    on the real frame path) ───────────────────────────────────────────
//! The P4.15.15 skip gate's first term is `n_dirty_subtrees == 0`. The
//! per-widget `layout_dirty` bits are cleared by `clear_all_dirty_bits()` at
//! the END of `Runtime::paint` (runtime.rs:9505) — NOT inside `Runtime::layout`.
//! So back-to-back `layout(V)` calls leave the root STILL layout-dirty from
//! the mount, `n_dirty_subtrees == 1`, the gate can never fire, and the second
//! `layout` always re-solves (masking the bug). The genuine production frame
//! is `tick(events, V, painter)` = layout → paint → clear-dirty. Only a
//! SECOND `tick` at the same viewport (root now clean, prev_bounds populated)
//! reaches the skip gate the way it fires in the real app. This witness drives
//! that exact cadence, so the assertion exercises the real defect.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_platform_services::menu::registry as menu_registry;
use openapp_platform_services::menu::MenuDef;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ── Singleton worker — `Runtime` is thread-affine and the menu registry
//    is `thread_local!`, so all runtime + registry work must run on ONE
//    pinned worker thread (the harness idiom copied verbatim from
//    `tests/guard_p415_overlay_window_tree_exclusion.rs`). ─────────────────

use openapp_test_worker::on_main;

// ── Fixture ──────────────────────────────────────────────────────────────

const VIEWPORT_W: f32 = 400.0;
const VIEWPORT_H: f32 = 400.0;
/// The menu-bar strip (the band type × the density) at the root cascade.
fn menu_strip_h() -> f32 {
    openapp_widget::menu_bar_strip_height(&openapp_style::ComputedStyle::root_default())
}

fn viewport() -> Size {
    Size {
        width: VIEWPORT_W,
        height: VIEWPORT_H,
    }
}

/// Fixed-size intrinsic leaf (mirrors the `GuardLeaf` idiom from the
/// overlay-exclusion guard): a first-class `IntrinsicLeaf` so the connected
/// solve sizes it deterministically. It fills the constraints so the root
/// rect height tracks the menu-bar-shrunk viewport, making the 28px shift
/// observable on the root's committed bounds.
struct FillLeaf;

impl Renderable for FillLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FillLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: VIEWPORT_W,
            height: VIEWPORT_H,
        }))
    }
}

use openapp_paint::test_support::mock::MockPainter;
/// Mount a single `FillLeaf` as the window root and return the runtime +
/// root id. Does NOT tick yet (the caller controls the menu-bar state
/// across each `tick` pass).
fn mount(window_raw: u64) -> (Runtime, WindowId, WidgetId) {
    let window = WindowId::from_raw(NonZeroU64::new(window_raw).expect("non-zero window id"));
    let mut runtime = Runtime::new(window);
    let (root, _h) = runtime.arena_mut().insert_dyn(Box::new(FillLeaf));
    runtime.set_root(root);
    (runtime, window, root)
}

fn root_rect(
    runtime: &Runtime,
    root: WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    runtime
        .bounds_for_test_support()
        .get(root)
        .expect("root has committed bounds after a layout pass")
}

// ── Test 1 — toggle the menu bar ON mid-session ──────────────────────────

#[test]
fn toggle_on_engages_shift_on_next_repaint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Fresh registry state for this window before we begin.
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owner");
                registry
                    .reset_selected(&["openapp_platform_services::menu::registry"])
                    .expect("reset after teardown")
            };

            let (mut runtime, window, root) = mount(0xB110_0001);
            let mut painter = MockPainter::default();

            // Pass 1 — NO menu bar. Root must lay out at the top-left
            // (y=0, full height). This is the SOLVE pass (first-ever:
            // prev_layout_viewport == None so the skip gate cannot fire).
            // `tick` runs layout→paint→clear_all_dirty_bits so the root's
            // mount dirty bit is cleared before pass 2 — the precondition
            // the skip gate's `n_dirty_subtrees == 0` term needs.
            runtime.tick(&[], viewport(), &mut painter);
            let before = root_rect(&runtime, root);
            assert!(
                before.origin.y.abs() < 0.01 && (before.size.height - VIEWPORT_H).abs() < 0.01,
                "fixture sanity: with no menu bar the root sits at y=0 with full \
                 height {VIEWPORT_H}, got {before:?}",
            );

            // Toggle the menu bar ON mid-session. This is the GENUINE
            // production write: the per-window registry the runtime reads
            // at runtime.rs:8091 (and the exact call `set_menu_bar`
            // performs under `MenuPolicy::Drawn`). It marks NO
            // arena widget dirty and fires NO `Signal::set`.
            menu_registry::register_menu_bar(window, MenuDef::new("App", vec![]));
            assert!(
                menu_registry::get_menu_bar(window).is_some(),
                "trigger non-vacuity: the menu bar is now registered for this window",
            );

            // Pass 2 — SAME viewport, NO dirty bit. On buggy origin/main
            // the P4.15.15 nothing-dirty skip gate fires and re-publishes
            // the pre-toggle (un-shifted) bounds.
            runtime.tick(&[], viewport(), &mut painter);
            let after = root_rect(&runtime, root);

            // CORRECT post-fix behavior: the 28pt strip shift engaged.
            assert!(
                (after.origin.y - menu_strip_h()).abs() < 0.01,
                "BUG #11 — after toggling the menu bar ON, the next same-\
                 viewport repaint must shift the root origin to y={menu_strip_h} \
                 (the menu-bar strip). On buggy origin/main the nothing-dirty \
                 skip gate (runtime.rs:8174, missing the menu_bar term) re-\
                 published the stale pre-toggle bounds and the root stayed at \
                 y={got}. The hit-test source (self.bounds) is then off by \
                 {menu_strip_h}px. Got {after:?}",
                got = after.origin.y,
                menu_strip_h = menu_strip_h(),
            );
            assert!(
                (after.size.height - (VIEWPORT_H - menu_strip_h())).abs() < 0.01,
                "BUG #11 — after toggling the menu bar ON, the root height must \
                 shrink to {h} (viewport minus the strip). On buggy origin/main \
                 the skip gate froze it at the pre-toggle {VIEWPORT_H}. Got \
                 {after:?}",
                h = VIEWPORT_H - menu_strip_h(),
            );

            drop(runtime);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owner");
                registry
                    .reset_selected(&["openapp_platform_services::menu::registry"])
                    .expect("reset after teardown")
            };
        });
    });
}

// ── Test 2 — toggle the menu bar OFF mid-session ─────────────────────────

#[test]
fn toggle_off_removes_shift_on_next_repaint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owner");
                registry
                    .reset_selected(&["openapp_platform_services::menu::registry"])
                    .expect("reset after teardown")
            };

            let window_raw = 0xB110_0002;
            let window =
                WindowId::from_raw(NonZeroU64::new(window_raw).expect("non-zero window id"));

            // Menu bar present BEFORE the first layout so the shift engages
            // on the solve pass.
            menu_registry::register_menu_bar(window, MenuDef::new("App", vec![]));

            let mut runtime = Runtime::new(window);
            let (root, _h) = runtime.arena_mut().insert_dyn(Box::new(FillLeaf));
            runtime.set_root(root);
            let mut painter = MockPainter::default();

            // Pass 1 — menu bar present → root shifted to y≈28 (SOLVE pass).
            // `tick` clears the mount dirty bit so pass 2 reaches the skip gate.
            runtime.tick(&[], viewport(), &mut painter);
            let before = root_rect(&runtime, root);
            assert!(
                (before.origin.y - menu_strip_h()).abs() < 0.01,
                "fixture sanity: with a menu bar the root sits at y={menu_strip_h}, \
                 got {before:?}",
                menu_strip_h = menu_strip_h(),
            );

            // Toggle the menu bar OFF mid-session — again a bare registry
            // mutation with no dirty bit / no Signal::set.
            menu_registry::clear_menu_bar(window);
            assert!(
                menu_registry::get_menu_bar(window).is_none(),
                "trigger non-vacuity: the menu bar is now cleared for this window",
            );

            // Pass 2 — SAME viewport, NO dirty bit → buggy skip path.
            runtime.tick(&[], viewport(), &mut painter);
            let after = root_rect(&runtime, root);

            // CORRECT post-fix behavior: the shift is removed.
            assert!(
                after.origin.y.abs() < 0.01,
                "BUG #11 — after clearing the menu bar, the next same-viewport \
                 repaint must move the root origin back to y=0. On buggy \
                 origin/main the nothing-dirty skip gate (runtime.rs:8174) re-\
                 published the stale shifted bounds and the root stayed at \
                 y={got}. Got {after:?}",
                got = after.origin.y,
            );
            assert!(
                (after.size.height - VIEWPORT_H).abs() < 0.01,
                "BUG #11 — after clearing the menu bar, the root height must \
                 grow back to the full viewport {VIEWPORT_H}. On buggy \
                 origin/main the skip gate froze it at the shrunk {h}. Got \
                 {after:?}",
                h = VIEWPORT_H - menu_strip_h(),
            );

            drop(runtime);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owner");
                registry
                    .reset_selected(&["openapp_platform_services::menu::registry"])
                    .expect("reset after teardown")
            };
        });
    });
}
