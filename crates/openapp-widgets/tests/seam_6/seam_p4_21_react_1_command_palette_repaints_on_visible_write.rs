//! P4.21 #REACT-1 seam — CommandPalette paint subscribes via `.get()`,
//! not `.peek()`, so external writes to `visible` / `query` /
//! `selected_index` (and the internal `items` signal) mark the painting
//! widget paint-dirty and produce a repaint on the next tick.
//!
//! # Defect (pre-fix)
//!
//! `crates/openapp-widgets/src/command_palette.rs:479, 504, 536, 537`:
//! ```ignore
//! if !self.visible.peek() { return; }
//! // …
//! let q = self.query.peek();
//! // …
//! let items_snapshot = self.items.peek();
//! let sel = self.selected_index.peek();
//! ```
//!
//! No reactive subscription is established. Documented in
//! `docs/build/phase4-cleanup/INVESTIGATION.md:319-333` — the existing
//! `tests/phase4_command_palette_e2e.rs` carries `harness.tick_n(2)`
//! after every signal write as a load-bearing artifact of the bug.
//!
//! # Mechanism witness
//!
//! Construct a `CommandPalette<TestCmd>` with `visible = Signal::new(true)`
//! so the paint body does not short-circuit. Push a `(WidgetId,
//! FieldTag::PaintOnly)` entry on the widget-tracking stack and drive
//! `PaletteBody::paint(...)`. Inspect
//! `signal_widget_subscriber_count(...)` for each of `visible`,
//! `query`, and `selected_index` — after the paint body returns, each
//! must be `>= 1`. Pre-fix all three are `0` (`.peek()` did not
//! register).

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_21_REACT_1_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D5×D9 × L3; kind=mechanism-witness;
//   mechanism=CommandPalette paint scope subscribes to visible + query +
//   selected_index signals via .get() (post-fix); pre-fix .peek() registered
//   zero edges.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::MockPainter;
use openapp_paint::Painter;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::CommandPalette;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

// ── Fixture command type ─────────────────────────────────────────────

#[derive(Clone)]
struct TestCmd {
    label: String,
}

impl std::fmt::Display for TestCmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 600.0,
        height: 400.0,
    },
};

#[test]
fn seam_p4_21_react_1_palette_paint_subscribes_to_visible_query_selected_index() {
    // AP#15 BINDING revert env-marker.
    if std::env::var("OPENAPP_P4_21_REACT_1_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_21_REACT_1_REVERT=1 — diagnostic revert active");
    }

    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items: Signal<Vec<TestCmd>> = Signal::new(vec![
                TestCmd {
                    label: String::from("Add Todo"),
                },
                TestCmd {
                    label: String::from("Clear Completed"),
                },
            ]);
            // Visible=true so PaletteBody::paint does NOT short-circuit
            // at line 479 — we need the rest of the body to run so the
            // query / items / selected_index reads execute.
            let visible: Signal<bool> = Signal::new(true);
            let palette = CommandPalette::new(visible).items(items);

            let visible_handle = palette.visible_signal();
            let query_handle = palette.query_signal();
            let selected_handle = palette.cursor_signal();

            // Push a widget-tracking entry to attribute reads inside
            // `PaletteBody::paint` to a synthetic widget id — exactly
            // the shape `paint_subtree` produces in production.
            let widget_id = WidgetId::from_raw(NonZeroU64::new(8888).unwrap());
            let _tracking_guard =
                SignalRuntime::push_widget_tracking(widget_id, FieldTag::PaintOnly);

            // Drive the paint body with a real PaintCtx. `PaletteBody`
            // is a `Renderable`; we reach it via `palette.body()`.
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
                let body = palette.body();
                body.paint(&mut ctx, BOUNDS);
            }

            drop(_tracking_guard);

            // Load-bearing assertion #1 — `visible` read at line 479
            // subscribed.
            let visible_subs = SignalRuntime::signal_widget_subscriber_count(&visible_handle);
            assert!(
                visible_subs >= 1,
                "P4.21 #REACT-1: after PaletteBody::paint, the `visible` \
                 signal must show at least 1 widget subscriber. Got \
                 {visible_subs}. Pre-fix line 479 uses `.peek()` so the \
                 visibility flip from outside the widget does not mark \
                 paint-dirty. AP#15 BINDING — this test RED-fails on \
                 c800a25 pre-card and turns GREEN after \
                 `command_palette.rs:479` flips `.peek()` → `.get()`."
            );

            // Load-bearing assertion #2 — `query` read at line 504
            // subscribed.
            let query_subs = SignalRuntime::signal_widget_subscriber_count(&query_handle);
            assert!(
                query_subs >= 1,
                "P4.21 #REACT-1: after PaletteBody::paint, the `query` \
                 signal must show at least 1 widget subscriber. Got \
                 {query_subs}. Pre-fix line 504 uses `.peek()`; query \
                 writes do not mark paint-dirty."
            );

            // Load-bearing assertion #3 — `selected_index` read at
            // line 537 subscribed.
            let selected_subs = SignalRuntime::signal_widget_subscriber_count(&selected_handle);
            assert!(
                selected_subs >= 1,
                "P4.21 #REACT-1: after PaletteBody::paint, the \
                 `selected_index` signal must show at least 1 widget \
                 subscriber. Got {selected_subs}. Pre-fix line 537 \
                 uses `.peek()`."
            );

            // Note on `items`: the internal `items` field (line 536) is
            // not externally observable — `CommandPalette::new` clones
            // the caller's initial Vec into an internal
            // `Signal<Vec<Rc<I>>>` and never exposes a handle. The
            // mechanism witness for the items read is structural: if
            // the `let items_snapshot = self.items.get();` flip lands
            // in source, the audit-mechanism-witness pass catches it
            // textually. The three signals asserted above are the
            // externally-observable structural pins for the defect.
        });
    });
}
