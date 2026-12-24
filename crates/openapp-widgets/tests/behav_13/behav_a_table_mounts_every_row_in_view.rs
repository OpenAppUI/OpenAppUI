//! A [`table_view`] has a row of cells for every row its body shows.
//!
//! The table builds only the rows in view, from its scroll position, its body
//! height and its row height. An app that keeps the [`ScrollController`] across
//! rebuilds hands the new table a body height that is already known and does not
//! change again, and a smaller font makes the rows shorter in a body of the same
//! height. Both must fill the body at once, without a scroll.

#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{column, table_view, text, ScrollController};

const BODY: f32 = 600.0;

#[derive(Clone)]
struct Numbers {
    columns: Vec<ColumnSpec<u8>>,
    notifier: Notifier<TableChange>,
}

impl Numbers {
    fn new() -> Self {
        Self {
            columns: vec![ColumnSpec::new(0, "Number", ColumnWidth::Fixed(200.0))],
            notifier: Notifier::new(),
        }
    }
}

impl TableModel for Numbers {
    type Item = usize;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        500
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _column: u8) -> Option<usize> {
        (row < 500).then_some(row)
    }
}

impl openapp_model::ModelPublisher for Numbers {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}

/// The window y down to which the table has the text of its cells.
fn filled_to(h: &HeadlessHarness<WidgetApp>) -> f32 {
    h.ax_walk()
        .into_iter()
        .filter(|hit| {
            hit.announced_label
                .as_deref()
                .is_some_and(|name| name.starts_with("Row "))
        })
        .filter_map(|hit| hit.bounds)
        .map(|bounds| bounds.origin.y + bounds.size.height)
        .fold(0.0, f32::max)
}

/// Mount the table with its rebuild key and font size, and settle.
fn mounted(version: &Signal<u32>, font: &Signal<f32>) -> HeadlessHarness<WidgetApp> {
    let scroll = ScrollController::new();
    let app = WidgetApp::new_once({
        let (version, font) = (version.clone(), font.clone());
        move || {
            WidgetApp::root(
                column().fill().child(
                    openapp_widget::dynamic(version, (), move |_, _| {
                        table_view(Numbers::new())
                            .cell_template(|_, _, row: &usize| text(format!("Row {row}")))
                            .scroll(scroll.clone())
                            .font_size(font.clone())
                    })
                    .fill(),
                ),
            )
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 400.0,
        height: BODY,
    })
    .unpainted()
    .install(app);
    for _ in 0..6 {
        let _ = h.tick();
    }
    h
}

#[test]
fn a_rebuilt_table_with_a_kept_scroll_position_is_full() {
    on_main(|| {
        let (version, font) = (Signal::new(0u32), Signal::new(13.0f32));
        let mut h = mounted(&version, &font);
        assert!(
            filled_to(&h) > BODY - 60.0,
            "the control: {}",
            filled_to(&h)
        );
        version.set(1);
        for _ in 0..6 {
            let _ = h.tick();
        }
        assert!(filled_to(&h) > BODY - 60.0, "rebuilt: {}", filled_to(&h));
    });
}

#[test]
fn a_table_with_a_smaller_font_is_full() {
    on_main(|| {
        let (version, font) = (Signal::new(0u32), Signal::new(40.0f32));
        let mut h = mounted(&version, &font);
        assert!(
            filled_to(&h) > BODY - 60.0,
            "the control: {}",
            filled_to(&h)
        );
        font.set(10.0);
        for _ in 0..6 {
            let _ = h.tick();
        }
        assert!(filled_to(&h) > BODY - 60.0, "smaller: {}", filled_to(&h));
    });
}
