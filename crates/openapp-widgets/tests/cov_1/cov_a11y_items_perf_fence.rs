//! **container-item-nodes (a11y-airtight) — the ITEM PERF FENCE: the synthetic
//! item build is O(visible window), NOT O(model.len()).**
//!
//! The whole point of the virtualized collections is that a 1,000,000-row model
//! costs ~30 rows per frame. The synthetic-item AX path must honour the same
//! bound: `Widget::accessibility_items` builds a transient row widget ONLY for
//! the materialized window, and ONLY when the widget's AX node is emitted (its
//! container was named + it is AX-dirty). A selection flip on a huge model must
//! not walk every row.
//!
//! Band-aid-immune: an `item_template` that increments a shared counter on each
//! invocation is the DIRECT observable. Card `w6-05b2-ii` (ruling 3): the rows
//! are MOUNTED and name their items, so a selection-flip republish builds NO
//! row at all; the published items stay O(window) — counted in the published
//! tree. AP#18: replacing `for i in first_visible..last_visible` with
//! `for i in 0..total` in `VirtualList::accessibility_item_collection`
//! publishes 5,000 items → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widgets::Accessible as _;

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{Selection, VecModel};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{list_view, text};

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// A generous ceiling: the ~10-row window built across the paint pass + the AX
/// publish pass of a couple of frames — nowhere near the 5,000-row model. An
/// O(model.len()) AX walk would blow far past this.
const BUILD_CEILING: usize = 200;

const MODEL_ROWS: usize = 5_000;

fn rows(n: usize) -> VecModel<String> {
    VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>())
}

fn frame(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

#[test]
fn selection_flip_builds_only_the_window_not_the_whole_model() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9301).unwrap()));
            let builds: Rc<Cell<usize>> = Rc::new(Cell::new(0));
            let builds_for_tpl = Rc::clone(&builds);
            let sel = Signal::new(Selection::default());
            let lv = list_view(rows(MODEL_ROWS), move |s: &String, _| {
                builds_for_tpl.set(builds_for_tpl.get() + 1);
                text(s.clone())
            })
            .selection(sel.clone(), |s: &String| s.clone())
            .accessibility_label("Huge");
            let root = rt.insert_dyn_scoped(Box::new(lv)).0;
            rt.set_root(root);

            // Warm up: paint + activation publish (builds the window a few times).
            frame(&mut rt);
            let _ = rt.publish_full_ax_tree().into_accesskit();

            // Measure ONLY the selection-flip republish: paint pass + AX republish.
            builds.set(0);
            sel.update(|s| s.click("row 3".to_string()));
            frame(&mut rt);
            let flip_builds = builds.get();
            let tree = rt.publish_full_ax_tree().into_accesskit();
            let items: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::ListBoxOption)
                .collect();

            assert_eq!(
                flip_builds, 0,
                "a selection flip builds NO row: the rows are mounted and their \
                 content names their items (w6-05b2-ii) — built {flip_builds}"
            );
            assert!(
                items.iter().any(|(_, n)| n.is_selected() == Some(true)),
                "the flip's republish ran: the selected row's item reports selected"
            );
            assert!(
                !items.is_empty() && items.len() <= BUILD_CEILING,
                "a single-row selection flip over a {MODEL_ROWS}-row model published \
                 {} items — the synthetic-item AX path must be O(visible window), NOT \
                 O(model.len()). A count near {MODEL_ROWS} means accessibility_items \
                 walked the whole model.",
                items.len()
            );
        });
    });
}
