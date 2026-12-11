//! **`ColumnView` column separators (v0.2)** — one 1px vertical hairline at
//! the right edge of every painted column band, full view height, in THE rule
//! ink (`openapp_style::defaults::rule`, card `w3-03` — a role, never the
//! inherited text ink re-alpha'd).
//!
//! Arms:
//! 1. `..paints_one_hairline_per_painted_column`: with a seeded selection
//!    (2 painted columns) exactly 2 hairline fills are recorded, at
//!    `x = W - 1` and `x = 2W - 1`, each 1px wide and view-height tall, in
//!    the rule ink.
//! 2. `..separators_follow_column_width`: under `.column_width(120)` the
//!    hairlines move to the CUSTOM band edges — paint/width lockstep.
//!
//! AP#18: revert the separator loop in `Renderable::paint` → arm 1 re-REDs
//! (zero hairline fills).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_model::MapTreeModel;
use openapp_paint::{Color, Paint};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::column_view;
use openapp_widgets::column_view::COLUMN_WIDTH;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

const ROOT: u64 = 0;
const APPLES: u64 = 10;
const VIEW_H: f32 = 600.0;

fn miller_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, 11, "Bananas".into()).unwrap();
    t.insert_child(APPLES, 100, "Granny Smith".into()).unwrap();
    t
}

fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 600.0,
            height: VIEW_H,
        },
    }
}

fn separator_color() -> Color {
    openapp_style::defaults::rule(&openapp_style::Theme::light())
}

/// The x-origins of every recorded 1px-wide, view-height hairline fill in the
/// separator color.
fn hairline_xs(mock: &MockPainter) -> Vec<f32> {
    let sep = separator_color();
    mock.rect_fill_calls()
        .filter(|(r, p)| {
            (r.size.width - 1.0).abs() < 0.01
                && (r.size.height - VIEW_H).abs() < 0.01
                && matches!(p, Paint::Solid(c) if *c == sep)
        })
        .map(|(r, _)| r.origin.x)
        .collect()
}

#[test]
fn column_view_paints_one_hairline_per_painted_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sel = Signal::new(openapp_model::Selection::single(APPLES));
            let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display).selection(sel);
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());

            let xs = hairline_xs(&mock);
            assert_eq!(
                xs,
                vec![COLUMN_WIDTH - 1.0, 2.0 * COLUMN_WIDTH - 1.0],
                "with 2 painted columns exactly 2 fg-derived hairlines must \
                 paint, one at each band's right edge — got {xs:?}"
            );
        });
    });
}

/// A LEAF selection appends an EMPTY column — that band draws NO separator
/// (the Sonata "ghost column" framedump finding): selecting the childless
/// "Granny Smith" yields 3 columns but still exactly 2 hairlines.
#[test]
fn column_view_leaf_column_draws_no_separator() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sel = Signal::new(openapp_model::Selection::single(100)); // Granny Smith = leaf
            let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display).selection(sel);
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());

            let xs = hairline_xs(&mock);
            assert_eq!(
                xs,
                vec![COLUMN_WIDTH - 1.0, 2.0 * COLUMN_WIDTH - 1.0],
                "the empty leaf column (column 2) must draw NO separator — a \
                 third hairline delimits a ghost band of pure background. Got \
                 {xs:?}"
            );
        });
    });
}

#[test]
fn column_view_separators_follow_column_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const W: f32 = 120.0;
            let sel = Signal::new(openapp_model::Selection::single(APPLES));
            let cv = column_view(miller_tree(), openapp_widgets::TreeCell::display)
                .selection(sel)
                .column_width(W);
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());

            let xs = hairline_xs(&mock);
            assert_eq!(
                xs,
                vec![W - 1.0, 2.0 * W - 1.0],
                "under .column_width({W}) the hairlines must sit at the CUSTOM \
                 band edges — got {xs:?}"
            );
        });
    });
}

// U4-9: detached ColumnView fixtures now observe its mounted columns.
use common::column_fixture::{paint_columns, MountedColumns};
