//! **P3.2.0 AP#15 diagnostic — Symptom E / Class E #22: Sidebar content
//! never enters the arena.**
//!
//! # Closes
//!
//! - **Class E carrier:** Class E #22 (Sidebar<W> register_children is
//!   a documented no-op; inner content is not paint-reachable nor hit-
//!   test-reachable through the arena's normal walk).
//! - **Forensic evidence:** investigator agent `a709a967af6bb4285`
//!   identified the root cause at
//!   `crates/openapp-widgets/src/sidebar.rs:862-869` —
//!   `Sidebar::register_children(&mut self, _arena: &mut WidgetArena)`
//!   is body-less ("v0.1: deliberately a no-op"). Content is painted via
//!   the inline `self.content.paint(ctx, rendered_rect)` call at
//!   `sidebar.rs:687`, but the underlying `Column::paint`
//!   (`crates/openapp-widgets/src/column.rs:212-224`) is a no-op for
//!   non-arena children. Result: only the sidebar grey fill renders;
//!   Filter buttons + Appearance toggle children never paint AND never
//!   hit-test.
//! - **Fix card that un-`#[ignore]`s this test:** **P3.2.1** —
//!   `Sidebar::register_children` migrates the inline `content` box
//!   into the arena via `arena.insert_dyn(content_box)` and stores the
//!   resulting `WidgetId` so `Widget::children` exposes it. The content
//!   widget becomes paint-reachable + hit-test-reachable through the
//!   arena's normal walk. Test flips GREEN automatically.
//!
//! # Test shape (AP#15 — CONTRACT PIN)
//!
//! 1. Build a `Sidebar` wrapping a `Column` containing two `Button`
//!    children.
//! 2. Register the `Sidebar` through a `WidgetArena` via `insert_dyn`.
//!    (`insert_dyn` calls `register_children` recursively pre-insert,
//!    so a correct Sidebar registers its content + the content's two
//!    button children before the sidebar slot is minted.)
//! 3. Walk the registered Sidebar's children via `Widget::children`
//!    (the canonical arena traversal API the runtime's `paint_subtree`
//!    consumes — see `runtime.rs:2929`). For each direct child, walk
//!    its children recursively to enumerate all descendants.
//! 4. Assert: the arena contains at least three widgets reachable from
//!    the Sidebar's `WidgetId` (1 Column + 2 Buttons). Post-P3.2.1 this
//!    is GREEN.
//!
//! # Why this is a Class E ship-defect (NOT just an arena-walk
//! cosmetic issue)
//!
//! `Runtime::paint_subtree` (`runtime.rs:2929`) descends the arena via
//! the canonical `Widget::children(out)` enumeration to paint each
//! reachable widget. Pre-P3.2.1, Sidebar's children list is empty post-
//! registration. The runtime paints the sidebar background (the inline
//! body at `sidebar.rs:670-688`) and stops — the inner `Column`
//! (and its buttons) is invisible. The Phase 3 hot-reload ship-gate
//! `tests/phase3_hot_reload_state_preservation.rs` did not catch this
//! because it asserts only on `theme_signal.peek().primary` (signal
//! value), never on painted pixels in the sidebar region. The Phase 3.2
//! V-22 painted-pixel ship-audit (per `docs/build/phase3.2/INDEX.md`
//! D5 BINDING) introduces the painted-pixel gate that closes this gap
//! structurally.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_signals::SignalScope;

// `WidgetArena::get` returns `Option<&dyn Widget>`; the
// `children(&self, out)` call below dispatches via the trait object's
// vtable, so an explicit `use openapp_widget::Widget` is NOT needed
// (Rust resolves trait methods on `dyn Widget` automatically). See
// `crates/openapp-widget/src/widget.rs:90+` for the trait's inherent
// `children` default + container overrides.
use openapp_widget::WidgetArena;

use openapp_widgets::{button, column, sidebar};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `SignalRuntime` is thread-affine to the OS main thread. Cargo's test
// harness runs each `#[test]` on a worker thread; the worker forwards
// the closure body to a singleton main-thread executor so the signal
// runtime initializes once. See `test-template.md` (referenced from
// `STAFF_GUIDE.md` §10) for the canonical pattern.

use openapp_widgets_testkit::on_main;

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal — mirrors the runtime's
/// `paint_subtree` walk (`runtime.rs:2929`) so the test exercises the
/// production-reachable surface, not a test-only shortcut.
fn collect_descendants(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        out.push(child_id);
        collect_descendants(arena, child_id, out);
    }
}

/// **Symptom E / Class E #22 — Sidebar content arena-reachability
/// contract pin.** Builds a Sidebar wrapping a Column with two Button
/// children, registers the Sidebar through a `WidgetArena`, and asserts
/// the Column + both Buttons are reachable from the Sidebar's id via the
/// canonical `Widget::children` traversal.
///
/// **Pre-P3.2.1 state (today):** `Sidebar::register_children` is a
/// no-op (`sidebar.rs:863-869`). The Sidebar's content (`Column` + two
/// `Button`s) lives inline in `Sidebar.content: W` and never enters
/// the arena. `Widget::children(out)` on the registered Sidebar returns
/// an empty list → `collect_descendants` returns an empty `Vec` → the
/// assertion below fails RED with a diagnostic message reporting the
/// empty arena reach.
///
/// **Post-P3.2.1 state:** `Sidebar::register_children` calls
/// `arena.insert_dyn(content_box)` and stores the resulting `WidgetId`
/// on `self.content_id`. `Sidebar::children(&self, out)` pushes that id.
/// `WidgetArena::insert_dyn` recursively registers the Column (which in
/// turn registers its two Buttons via the P1.5.5 child-migration step).
/// The descendants set has length >= 3 (1 Column + 2 Buttons).
///
/// **Why `#[ignore]`:** AP#15 diagnostic-test-first discipline: this
/// test ships ON DISK before the P3.2.1 maker dispatches so its fix
/// has a concrete mechanical acceptance gate. Un-ignored by P3.2.1
/// per `docs/build/phase3.2/INDEX.md` D4 BINDING.
#[test]
fn seam_p3_2_sidebar_content_arena_reachable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Build the inner content: a `Column` with two `Button`
            // children. The buttons are leaf widgets; the column is a
            // structural container whose `register_children` does
            // migrate its inline buffer into the arena (per P1.5.5).
            // The Sidebar wraps that column.
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let sb = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                let inner = column()
                    .child({
                        let __w = button("Filter A");
                        __w.clicked().listen(|_| {});
                        __w
                    })
                    .child({
                        let __w = button("Filter B");
                        __w.clicked().listen(|_| {});
                        __w
                    });
                sidebar(inner)
            });

            // Register the Sidebar through the canonical insertion
            // path. `insert_dyn` calls `register_children` on the
            // boxed widget BEFORE allocating its slot, so a correct
            // Sidebar implementation would migrate its content into
            // the arena here.
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (sidebar_id, _handle) = arena.insert_dyn(Box::new(sb));

            // Walk the arena from the Sidebar's id via the canonical
            // `Widget::children` traversal (mirrors the runtime's
            // `paint_subtree` walk).
            let mut descendants: Vec<WidgetId> = Vec::new();
            collect_descendants(&arena, sidebar_id, &mut descendants);

            // Contract pin: the Sidebar's arena reach contains at
            // least the Column + the two Button children = 3 widgets.
            // Pre-P3.2.1 this is 0 (the no-op `register_children`
            // leaves an empty children list); post-P3.2.1 this is 3.
            assert!(
                descendants.len() >= 3,
                "Class E #22: Sidebar content is not arena-reachable. \
                 Expected at least 3 descendants (1 Column + 2 Buttons) reachable \
                 from sidebar_id via Widget::children traversal, but found {}. \
                 Investigator agent a709a967af6bb4285 root-cause: \
                 sidebar.rs:863-869 Sidebar::register_children is a no-op. \
                 P3.2.1 (per docs/build/phase3.2/INDEX.md D1 BINDING) migrates \
                 self.content into the arena and stores its WidgetId on \
                 self.content_id; Widget::children(out) then pushes that id, \
                 making the Column + its registered Button children paint- \
                 reachable + hit-test-reachable through the arena's normal walk.",
                descendants.len()
            );
        });
    });
}
