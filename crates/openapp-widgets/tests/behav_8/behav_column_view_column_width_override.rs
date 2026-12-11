//! **`ColumnView::column_width` (v0.2)** — the per-instance override of the
//! [`COLUMN_WIDTH`] Finder baseline the v0.1 rustdoc promised. One width for
//! every column, read by paint, the selection band, AND the `Widget::handle`
//! hit-test, so the three cannot drift.
//!
//! Arms (band-aid-immune — real `MockPainter` op-stream + a real `UiEvent`
//! through the production `Widget::handle`):
//!
//! 1. **Paint** (`..paints_columns_at_custom_band`): with `.column_width(120)`
//!    and a seeded selection, column 1's labels land in the CUSTOM x-band
//!    `[120, 240)` (empty under the default's `[200, 400)` reading), and the
//!    selection band fill is 120 wide.
//! 2. **Hit-test lockstep** (`..hit_test_divides_by_custom_width`): a click at
//!    `x = 130` lands in column 1 under the custom width (path grows to 2);
//!    under the default width the same click would land in column 0 and leave
//!    the path at 1 — so a paint-only override (hit-test still dividing by the
//!    const) re-REDs this arm.
//! 3. **Hardening** (`..rejects_degenerate_widths`): NaN / zero / negative
//!    widths are rejected (paint identical to the default), and a sliver width
//!    clamps up to [`COLUMN_DISCLOSURE_WIDTH`].
//!
//! AP#18: revert the hit-test's `self.column_width` divisor back to the
//! `COLUMN_WIDTH` const → arm 2 re-REDs; revert `paint_column`'s band origin →
//! arm 1 re-REDs.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_model::MapTreeModel;
use openapp_platform::{Modifiers, MouseButton, UiEvent as PlatformUiEvent};
// Synthetic events here enter recipient Widget::handle directly.
type UiEvent<S = openapp_geo::space::Committed> = PlatformUiEvent<S>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::EventResult;
use openapp_widgets::column_view;
use openapp_widgets::column_view::{COLUMN_DISCLOSURE_WIDTH, COLUMN_WIDTH};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

const CUSTOM_W: f32 = 120.0;

const ROOT: u64 = 0;
const APPLES: u64 = 10;

fn miller_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, 11, "Bananas".into()).unwrap();
    t.insert_child(APPLES, 100, "Granny Smith".into()).unwrap();
    t.insert_child(APPLES, 101, "Fuji".into()).unwrap();
    t
}

fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 600.0,
            height: 600.0,
        },
    }
}

fn paragraphs_in_band(mock: &MockPainter, lo: f32, hi: f32) -> usize {
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|o| o.x >= lo && o.x < hi)
        .count()
}

fn dispatch(
    cv: &MountedColumns<MapTreeModel<u64, String>>,
    signals: &SignalScope,
    event: UiEvent,
) -> EventResult {
    let _ = signals;
    cv.dispatch(&event)
}

/// Arm 1 — paint bands + the selection-band fill width follow the override.
#[test]
fn column_width_paints_columns_at_custom_band() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sel = Signal::new(openapp_model::Selection::single(APPLES));
            let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display)
                .selection(sel)
                .column_width(CUSTOM_W);
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());

            // Column 1 (Apples' children, 2 labels) lands in the CUSTOM band.
            let custom_band = paragraphs_in_band(&mock, CUSTOM_W, 2.0 * CUSTOM_W);
            assert_eq!(
                custom_band,
                2,
                "with .column_width({CUSTOM_W}), column 1's two child labels \
                 must paint in [{CUSTOM_W}, {}) — a paint path still multiplying \
                 by the COLUMN_WIDTH const leaves this band empty",
                2.0 * CUSTOM_W
            );
            // ... and NOT at the default's column-1 origin.
            let default_band = paragraphs_in_band(&mock, COLUMN_WIDTH, 2.0 * COLUMN_WIDTH);
            assert_eq!(
                default_band,
                0,
                "no label may still paint in the DEFAULT column-1 band \
                 [{COLUMN_WIDTH}, {})",
                2.0 * COLUMN_WIDTH
            );

            // The selected row's band fill (column 0, "Apples") is CUSTOM_W wide.
            let band = mock
                .rect_fill_calls()
                .find(|(r, _)| (r.size.width - CUSTOM_W).abs() < 0.01)
                .map(|(r, _)| r);
            assert!(
                band.is_some(),
                "the selection band fill must be {CUSTOM_W} wide (found no such \
                 fill — the band still fills the COLUMN_WIDTH const)"
            );
        });
    });
}

/// Arm 2 — the `Widget::handle` hit-test divides by the SAME override.
#[test]
fn column_width_hit_test_divides_by_custom_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sel = Signal::new(openapp_model::Selection::single(APPLES));
            let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display)
                .selection(sel.clone())
                .column_width(CUSTOM_W);
            // Bind the same committed bounds that the pointer path consumes.
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());

            // x=130: column 1 under CUSTOM_W (130/120 = 1), column 0 under the
            // default (130/200 = 0). Row 0 of column 1 = "Granny Smith".
            let result = dispatch(
                &cv,
                &scope,
                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(130.0, 10.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(result, EventResult::Handled, "the click must select");
            // Card `w5-24`: the selection is the clicked node (Granny Smith,
            // 100 — a column-1 row); the path to it has length 2.
            assert_eq!(
                sel.get().first().copied(),
                Some(100),
                "a click at x=130 must resolve to COLUMN 1 under \
                 .column_width({CUSTOM_W}) and select \"Granny Smith\" (path \
                 len 2). Len 1 means the hit-test still divides by the \
                 COLUMN_WIDTH const and re-selected in column 0."
            );
        });
    });
}

/// Arm 3 — degenerate widths are rejected; slivers clamp to the disclosure box.
#[test]
fn column_width_rejects_degenerate_widths() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            for bad in [f32::NAN, f32::INFINITY, 0.0, -25.0] {
                let sel = Signal::new(openapp_model::Selection::single(APPLES));
                let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display)
                    .selection(sel)
                    .column_width(bad);
                let cv = MountedColumns::new(cv);
                let mock = paint_columns(&cv, bounds());
                let default_band = paragraphs_in_band(&mock, COLUMN_WIDTH, 2.0 * COLUMN_WIDTH);
                assert_eq!(
                    default_band, 2,
                    "a degenerate width ({bad}) must be REJECTED — column 1 \
                     keeps painting in the default band"
                );
            }

            // A sliver clamps UP to the disclosure affordance, never below.
            let sel = Signal::new(openapp_model::Selection::single(APPLES));
            let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display)
                .selection(sel)
                .column_width(1.0);
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            let clamped_band = paragraphs_in_band(
                &mock,
                COLUMN_DISCLOSURE_WIDTH,
                2.0 * COLUMN_DISCLOSURE_WIDTH,
            );
            assert_eq!(
                clamped_band, 2,
                "a 1px width must clamp to COLUMN_DISCLOSURE_WIDTH \
                 ({COLUMN_DISCLOSURE_WIDTH}) — column 1 paints at that band"
            );
        });
    });
}

// U4-9: detached ColumnView fixtures now observe its mounted columns.
use common::column_fixture::{paint_columns, MountedColumns};
