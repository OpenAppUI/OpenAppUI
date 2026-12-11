//! P3.3 AC #1 — pseudo-state sidecar entries are added on
//! `insert_dyn` and dropped on `remove_widget`; the sidecar's len()
//! matches the arena's slot count across 100 widget insert/remove
//! churns (no leaks).
//!
//! **Producer:** `WidgetArena::insert_dyn` (allocates a new sidecar
//! entry) + `WidgetArena::remove` (drops it).
//!
//! **Consumer:** `WidgetArena::pseudo_state_sidecar_len()` — the
//! __test-support accessor that returns the sidecar's HashMap size.
//!
//! # Mutation-resistance
//!
//! Reverting the `pseudo_state_bits.insert(id, Cell::new(0))` call in
//! `insert_inner` makes this test fail because the sidecar stays
//! empty after inserts. Reverting the `pseudo_state_bits.remove(&id)`
//! call in `remove` makes this test fail because the sidecar size
//! diverges from the arena's slot count after removes.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

use openapp_test_worker::on_main;

struct PlainWidget;

impl Renderable for PlainWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 1.0,
            height: 1.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn seam_pseudo_state_sidecar_lifecycle_no_leaks() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut arena = WidgetArena::new();

            // Pre-condition: empty sidecar.
            assert_eq!(arena.pseudo_state_sidecar_len(), 0);
            assert_eq!(arena.len(), 0);

            // Insert 100 widgets; sidecar size must equal arena size.
            let mut ids: Vec<WidgetId> = Vec::with_capacity(100);
            for i in 1..=100 {
                let (id, _h) = arena.insert_dyn(Box::new(PlainWidget));
                ids.push(id);
                assert_eq!(
                    arena.pseudo_state_sidecar_len(),
                    i,
                    "P3.3 AC #1 — sidecar must grow by 1 per insert (i={})",
                    i
                );
                assert_eq!(arena.len(), i);
            }

            // Each widget starts with bits=0 (default state).
            for id in &ids {
                assert_eq!(
                    arena.pseudo_state_bits(*id),
                    0,
                    "P3.3 — fresh insert MUST start with bits=0"
                );
            }

            // Remove all 100; sidecar must drain to 0.
            for (n_removed, id) in ids.iter().enumerate() {
                arena.remove(*id);
                let expected = 100 - (n_removed + 1);
                assert_eq!(
                    arena.pseudo_state_sidecar_len(),
                    expected,
                    "P3.3 AC #1 — sidecar must shrink by 1 per remove (after {} removes)",
                    n_removed + 1
                );
                assert_eq!(arena.len(), expected);
            }

            assert_eq!(arena.pseudo_state_sidecar_len(), 0);

            // Post-removal: pseudo_state_bits returns 0 for a removed id.
            for id in &ids {
                assert_eq!(
                    arena.pseudo_state_bits(*id),
                    0,
                    "P3.3 — pseudo_state_bits MUST return 0 for a removed widget id"
                );
            }
        });
    });
}
