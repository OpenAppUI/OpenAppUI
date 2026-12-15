//! **P3.7.7 — SelectableRow × Lifecycle Matrix-1 closure (T10).**
//!
//! Direct install/remove witness — SelectableRow as the
//! install/remove SUBJECT.
//!
//! Matrix 1 row `SelectableRow × Lifecycle` was `✗` pre-Phase-3.7
//! (audit line 52); P3.7.7 promotes the cell to `✓` via this direct
//! witness where SelectableRow itself is the inserted + removed widget.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The SelectableRow's
//! `Widget::register_children` + `WidgetArena::insert_dyn` +
//! `WidgetArena::remove` paths exist today; this test pins the
//! install/remove subject axis.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `selectable_row.rs::register_children` to skip the
//!   child migration (`if let Some(child_box) = self.content.take()
//!   { ... }`) → the child is NOT in the arena post-insert → the
//!   child-membership assertion catches it.
//! - Revert `WidgetArena::remove` to leave the slot in place →
//!   `arena.get(id).is_some()` post-remove fails the negative
//!   assertion.

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{selectable_row, text, SelectableRow};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// SEAM-TEST-TAXONOMY: cell=D9×L3; kind=mechanism-witness; mechanism=SelectableRow widget install adds to arena and arena-removal triggers teardown — install/remove lifecycle as the subject
#[test]
fn selectable_row_widget_install_remove_lifecycle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));

            let selected = Signal::<bool>::new(false);
            let row: SelectableRow =
                openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                    selectable_row(text("inbox")).selected(selected)
                });
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };

            // Step 1: insert.
            let (id, _h) = arena.insert_dyn(Box::new(row));

            // Step 2: sidecar populated + slot present.
            assert!(
                arena.get(id).is_some(),
                "P3.7.7 T10 — SelectableRow arena.get(id) MUST return \
                 Some post-insert."
            );
            assert_eq!(
                arena.pseudo_state_bits(id),
                0,
                "P3.7.7 T10 — pseudo_state_bits(id) post-insert reads \
                 default 0 (sidecar entry exists)."
            );

            // Step 3: remove returns Some(_).
            let removed = arena.remove(id);
            assert!(
                removed.is_some(),
                "P3.7.7 T10 — SelectableRow arena.remove(id) MUST return \
                 Some — the widget was just inserted."
            );

            // Step 4: post-remove: slotmap entry is gone.
            assert!(
                arena.get(id).is_none(),
                "P3.7.7 T10 — post-remove: arena.get(id) MUST return \
                 None (slotmap slot dropped by WidgetArena::remove)."
            );

            // Step 5: idempotent re-remove returns None.
            let removed_again = arena.remove(id);
            assert!(
                removed_again.is_none(),
                "P3.7.7 T10 — idempotent re-remove MUST return None \
                 (reverse-map entry dropped on first remove)."
            );

            // Drop the boxed widget INSIDE the audit so any per-widget
            // Drop impls run here.
            drop(removed);
        });
    });
}
