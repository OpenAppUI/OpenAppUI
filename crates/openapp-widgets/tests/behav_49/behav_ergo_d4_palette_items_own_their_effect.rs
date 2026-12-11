//! The keyed palette projection is ONE owning value: it reads like the rows
//! signal, keeps its refresh effect alive while held, and ends it on drop —
//! there is no separate handle to forget.

use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widgets::{action_palette_items_keyed, ActionPaletteItems};

#[test]
fn the_rows_value_owns_its_refresh_effect() {
    openapp_test_worker::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            SignalRuntime::flush();
            let before = SignalRuntime::effect_count();
            let items: ActionPaletteItems = action_palette_items_keyed(Signal::new(true));
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::effect_count(),
                before + 1,
                "holding the value keeps exactly its one refresh effect"
            );
            let _rows: Vec<_> = items.peek();
            drop(items);
            SignalRuntime::flush();
            assert_eq!(
                SignalRuntime::effect_count(),
                before,
                "dropping the value ends its refresh effect"
            );
        });
    });
}
