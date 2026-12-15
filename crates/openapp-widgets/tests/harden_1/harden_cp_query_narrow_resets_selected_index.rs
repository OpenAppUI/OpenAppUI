//! **Regression pin — a NARROWING query keeps `selected_index` valid
//! (2026-07-21).**
//!
//! Council fix-correctness BLOCK from the `command_palette` IME rework
//! (Card CP-command-palette-embed-textfield). Embedding a real focused
//! `TextField` turned the mounted `PaletteBody` clone from an arena LEAF
//! into an arena CONTAINER, so the clone's `Renderable::layout` — which
//! ran on every `query` write and clamped `selected_index` via
//! `recompute_filtered` — NO LONGER RUNS. Its paint-side replacement
//! (`recompute_filtered_cells`) deliberately omits the clamp, and the
//! template body's leaf-`layout` clamp only fires on an explicit layout
//! pass. So after the user navigates down and then types to narrow the
//! results BELOW the highlighted row, `selected_index` is left stale-high
//! until a layout pass or an arrow key rescues it:
//!
//!   * paint highlights NO row (`visual_idx == sel` never matches), and
//!   * Enter is a DEAD no-op (`select_visual` → `filtered.get(sel)` is
//!     `None`).
//!
//! The fix resets `selected_index` REACTIVELY on every `query` change
//! (a `root_effect` subscribing to `query`), independent of layout / nav
//! / paint — the standard command-palette UX (typing re-filters and
//! re-highlights the top result).
//!
//! **Band-aid immunity.** `test_a` drives the exact repro through a real
//! `Runtime` and asserts `selected_index` is valid *immediately after the
//! narrowing `query` write + flush* — WITHOUT an intervening layout pass,
//! nav key, or paint. A clamp that lives on `layout` / nav / paint does
//! NOT fire here, so only a reactive `query`-subscribed reset greens it.
//! `test_b` reproduces the paint-narrows-`filtered`-without-clamp state on
//! the template body (a stand-in for the container clone's paint) and
//! proves Enter selects the top result instead of dead-no-op'ing.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widget::{Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{column, CommandPalette};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 600.0,
        height: 400.0,
    },
};

#[derive(Clone, Debug)]
struct Cmd {
    name: String,
}
impl Cmd {
    fn vec(names: &[&str]) -> Vec<Cmd> {
        names
            .iter()
            .map(|n| Cmd {
                name: n.to_string(),
            })
            .collect()
    }
}
impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

// The candidate pool + the two queries are chosen so the second query
// strictly narrows BELOW the navigated row:
//   query "al"   → subsequence a,l → {Alpha, Alpine, Almond}  (3 rows)
//   query "alph" → subsequence a,l,p,h → {Alpha}              (1 row)
// After ArrowDown×2 the selection sits on row 2 (Almond); "alph" leaves
// exactly one row, so the pre-fix stale index 2 is out of range.
const ITEMS: &[&str] = &["Alpha", "Alpine", "Almond", "Beta"];
const WIDE_QUERY: &str = "al";
const NARROW_QUERY: &str = "alph";

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=regression-witness; mechanism=CommandPalette reactive selected_index reset — a narrowing `query` write keeps `selected_index` inside the freshly-filtered range WITHOUT a layout/nav/paint clamp (only the `root_effect` on `query` greens it); pre-fix the container-clone lost its leaf-`layout` clamp so the index was stale-high (dead highlight + dead Enter).
#[test]
fn test_a_narrowing_query_reactively_keeps_selected_index_valid() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(ITEMS));
        let visible = Signal::new(false);
        let chosen: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let chosen_cb = chosen.clone();

        let palette = CommandPalette::new(visible.clone()).items(items);
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *chosen_cb.borrow_mut() = Some(c.name.clone()));
        let set_query = palette.query_writer_for_test();
        let selected = palette.cursor_signal();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let root = runtime.scope_run(|| column().child(palette));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);

        // Open → the layout reconcile mounts the body.
        visible.set(true);
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        assert_eq!(runtime.popup_stack_depth(), 1, "palette mounted");

        // Wide query → 3 results; a layout pass syncs the filtered set.
        set_query(WIDE_QUERY.to_string());
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        SignalRuntime::flush();

        // Navigate down to row 2 (Almond) via the real keyboard path.
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            Some(2),
            "precondition: ArrowDown×2 put the highlight on row 2"
        );

        // Narrow to a single result. NO layout / nav / paint after this —
        // the ONLY thing that can rescue `selected_index` is a reactive
        // reset subscribed to `query`.
        set_query(NARROW_QUERY.to_string());
        SignalRuntime::flush();

        // (a) The stale-high index must have been reset into the new
        //     navigable range. "alph" leaves exactly one row, so the only
        //     valid index is 0.
        assert_eq!(
            selected.peek(),
            Some(0),
            "[a] a narrowing `query` write must reactively reset the \
             stale-high `selected_index` into the new result range \
             (navigable_len == 1 ⇒ index 0). Pre-fix it stays at 2 — \
             out of range — because the container clone lost its \
             leaf-`layout` clamp and nothing else fired."
        );

        // (b) Enter must select the top (only) result — not a dead no-op.
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        assert_eq!(
            chosen.borrow().as_deref(),
            Some("Alpha"),
            "[b] Enter after a narrowing query must select the top result"
        );
        assert!(!visible.peek(), "[b] a real selection closes the palette");
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=regression-witness; mechanism=CommandPalette Enter-after-narrow not a dead no-op — reproduce the container-clone paint state (recompute_filtered_cells narrows `filtered` WITHOUT clamping `selected_index`) on the template body, then dispatch_select; pre-fix `filtered.get(stale_sel)` is None (dead), post-fix the reactive reset makes it select the top row.
#[test]
fn test_b_enter_after_narrow_is_not_a_dead_no_op() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(ITEMS));
        let visible = Signal::new(true);
        let chosen: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let chosen_cb = chosen.clone();

        let palette = CommandPalette::new(visible.clone()).items(items);
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *chosen_cb.borrow_mut() = Some(c.name.clone()));

        // Establish the pre-narrow state: wide query + a high selection,
        // mirroring "the user typed, saw 3 rows, and arrowed down to row 2".
        palette.set_query_for_test(WIDE_QUERY.to_string());
        SignalRuntime::flush();
        palette.set_selected_index_for_test(Some(2));
        SignalRuntime::flush();

        // Narrow the query. On HEAD nothing resets `selected_index`; the
        // reactive `root_effect` (the fix) resets it to 0 here.
        palette.set_query_for_test(NARROW_QUERY.to_string());
        SignalRuntime::flush();

        // Reproduce the container clone's paint: `PaletteBody::paint` runs
        // `recompute_filtered_cells` (narrowing `filtered` to the single
        // "alph" match) WITHOUT clamping `selected_index`. Painting the
        // template LEAF exercises the exact same code path.
        let widget_id = WidgetId::from_raw(NonZeroU64::new(8888).unwrap());
        let _tracking = SignalRuntime::push_widget_tracking(widget_id, FieldTag::PaintOnly);
        let theme = openapp_style::Theme::light();
        let arena = WidgetArena::new();
        let mut painter = MockPainter::new();
        {
            let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
                &mut painter as &mut dyn Painter,
                &theme,
                1.0,
                widget_id,
                &arena,
            );
            palette.body().paint(&mut ctx, BOUNDS);
        }
        drop(_tracking);

        // NB: do NOT call `filtered_for_test()` here — it routes through
        // `recompute_filtered`, whose leaf-`layout` clamp WOULD rescue the
        // stale index and mask the very bug under test. The template paint
        // above already narrowed `filtered` to the single "alph" match via
        // the clamp-free `recompute_filtered_cells` path.

        // Enter/click funnel: on HEAD `filtered.get(2)` is None ⇒ the
        // callback never fires (dead no-op); after the fix the reset index
        // 0 selects the top row.
        palette.body().__p4_11_dispatch_select_for_test();
        SignalRuntime::flush();
        assert_eq!(
            chosen.borrow().as_deref(),
            Some("Alpha"),
            "Enter after a narrowing query must fire on_select with the top \
             result — pre-fix the stale-high index made `filtered.get(sel)` \
             None and the selection a dead no-op"
        );
        assert!(
            !visible.peek(),
            "a real selection closes the palette (visible → false)"
        );
    });
}
