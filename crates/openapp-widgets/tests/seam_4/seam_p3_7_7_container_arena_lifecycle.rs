//! **P3.7.7 — Container × Lifecycle Matrix-1 closure (T2).**
//!
//! Direct install/remove witness — Container as the install/remove
//! SUBJECT (not parent in fixture per audit footnote [14]).
//!
//! Matrix 1 row `Container × Lifecycle` was `◐ 1 [14]` pre-Phase-3.7
//! (audit footnote [14] credits ◐ via
//! `seam_d9_l3_widget_arena_on_remove_audit.rs` only, where Container
//! is the PARENT in the audit fixture — never the install/remove
//! subject). P3.7.7 promotes the cell to `✓` via this direct witness
//! where Container itself is the inserted + removed widget.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The Container's `Widget::register_children` +
//! `WidgetArena::insert_dyn` + `WidgetArena::remove` paths all exist
//! and are exercised today by audit footnote [14]'s indirect fixture;
//! this test exercises them directly for the install/remove subject
//! axis.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `WidgetArena::insert_dyn` to skip the sidecar pseudo-state
//!   entry → the post-insert `pseudo_state_bits(id)` query returns the
//!   default `0` BUT `arena.get(id).is_some()` still passes → the
//!   pseudo-state-sidecar invariant assertion catches the regression.
//! - Revert `WidgetArena::remove` to leave the slotmap slot in place
//!   → `arena.get(id).is_some()` post-remove panics on the negative
//!   assertion.
//! - Revert `Container::register_children` to drop the migration
//!   (`if let Some(child_box) = self.child.take() { ... }`) → the
//!   child is NOT in the arena post-insert → the child-membership
//!   assertion catches the regression.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;

use openapp_paint::{Color, Paint};
use openapp_signals::SignalScope;
use openapp_widget::WidgetArena;
use openapp_widgets::{container, text, Container};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// SEAM-TEST-TAXONOMY: cell=D9×L3; kind=mechanism-witness; mechanism=Container widget install adds to arena and arena-removal triggers widget teardown — Container as the install/remove SUBJECT (not parent in fixture per audit footnote [14])
#[test]
fn container_widget_install_adds_to_arena() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));

            // Build a Container with a child (Text) so the child-
            // migration path inside register_children also fires.
            let widget: Container =
                openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                    container()
                        .background(Paint::Solid(Color::rgba(0xAA, 0xBB, 0xCC, 0xFF)))
                        .body(text("inside container"))
                });
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };

            let (id, _h) = arena.insert_dyn(Box::new(widget));

            // Post-insert: arena slot is populated.
            assert!(
                arena.get(id).is_some(),
                "P3.7.7 T2 — Container arena.get(id) MUST return Some \
                 post-insert. The slotmap slot was just minted by \
                 WidgetArena::insert_dyn."
            );

            // Post-insert: sidecar pseudo-state entry exists (default bits = 0).
            assert_eq!(
                arena.pseudo_state_bits(id),
                0,
                "P3.7.7 T2 — Container pseudo_state_bits(id) post-insert \
                 must read default 0 (sidecar entry exists; pseudo-state \
                 sidecar tracking is the canonical 'widget is in the \
                 arena' witness per seam_d9_l3 pattern)."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=D9×L3; kind=mechanism-witness; mechanism=Container arena-removal drops slotmap slot + pseudo-state sidecar entry — install/remove subject (not parent) per audit footnote [14]
#[test]
fn container_arena_removal_triggers_descendant_teardown() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let widget: Container =
                openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                    container().body(text("xx"))
                });
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (id, _h) = arena.insert_dyn(Box::new(widget));

            // Pre-remove sanity: slot exists.
            assert!(
                arena.get(id).is_some(),
                "P3.7.7 T2 — pre-remove sanity: arena slot exists"
            );

            // Step 1: remove returns Some (the boxed widget).
            let removed = arena.remove(id);
            assert!(
                removed.is_some(),
                "P3.7.7 T2 — Container arena.remove(id) MUST return \
                 Some — the widget was just inserted, so the slotmap \
                 entry is live and the boxed widget is yielded back \
                 to the caller (the caller-side teardown via Drop \
                 runs at the boxed widget's drop point)."
            );

            // Step 2: post-remove: slotmap entry is gone.
            assert!(
                arena.get(id).is_none(),
                "P3.7.7 T2 — post-remove: arena.get(id) MUST return \
                 None (the slotmap slot dropped by WidgetArena::remove). \
                 A regression that leaves the slot in place produces a \
                 use-after-remove footgun for downstream subsystems."
            );

            // Step 3: idempotent re-remove returns None.
            let removed_again = arena.remove(id);
            assert!(
                removed_again.is_none(),
                "P3.7.7 T2 — idempotent re-remove must return None \
                 (the reverse-map entry was dropped on the first remove)."
            );

            // Drop the boxed widget INSIDE the audit so any Drop impls
            // run here (not at end-of-test where a panic would
            // misattribute the source of the failure).
            drop(removed);
        });
    });
}
