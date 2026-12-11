//! U4-7 b — committed layout and runtime paint geometry must agree.
//!
//! Rebuild the same Row/Column in the app build session, record the actual
//! mounted frame, and compare distinctly colored child fills against committed
//! child bounds from the independent layout probe. Fixed sizes, percentages,
//! clamps, CSZ-1 and default fill remain covered after retiring the second walk.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_widget::Sizable;
use openapp_widgets::Styled;
use openapp_widgets::{column, container, row, Column, Container, Dimension, Row};

#[allow(unused_imports)]
use crate::common;
use common::{lay_out_column, lay_out_row, on_main, MockPainter, PaintCall};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 80.0,
};

/// Distinct per-child fills, in declaration order.
const COLORS: [Color; 3] = [
    Color::from_rgba_u32(0xFF_A0_10_10),
    Color::from_rgba_u32(0xFF_10_A0_10),
    Color::from_rgba_u32(0xFF_10_10_A0),
];

fn c(i: usize) -> Container {
    container().background(Paint::Solid(COLORS[i]))
}

fn fill_rect_for(mock: &MockPainter, color: Color) -> Option<Rect> {
    mock.calls.iter().find_map(|call| match call {
        PaintCall::FillRrect { rect, paint, .. } | PaintCall::FillRect { rect, paint } => {
            match paint {
                Paint::Solid(pc) if *pc == color => Some(*rect),
                _ => None,
            }
        }
        _ => None,
    })
}

fn approx_rect(a: Rect, b: Rect) -> bool {
    let eps = 0.6;
    (a.origin.x - b.origin.x).abs() <= eps
        && (a.origin.y - b.origin.y).abs() <= eps
        && (a.size.width - b.size.width).abs() <= eps
        && (a.size.height - b.size.height).abs() <= eps
}

fn viewport_c() -> BoxConstraints {
    BoxConstraints {
        min: Size::default(),
        max: VIEWPORT,
    }
}

/// Assert the `n` declared children of a `Row` solve to IDENTICAL rects through
/// the arena reconciler and the mounted paint path.
fn assert_row_parity(name: &str, n: usize, build: impl Fn() -> Row) {
    let arena = lay_out_row(&build, viewport_c());
    let mut harness = common::mount(VIEWPORT, build);
    let mut mock = MockPainter::new();
    common::paint_frame_into(&mut harness, &mut mock);
    assert_children_parity(name, n, &arena.rects, &mock);
}

/// `Column` analogue of [`assert_row_parity`].
fn assert_column_parity(name: &str, n: usize, build: impl Fn() -> Column) {
    let arena = lay_out_column(&build, viewport_c());
    let mut harness = common::mount(VIEWPORT, build);
    let mut mock = MockPainter::new();
    common::paint_frame_into(&mut harness, &mut mock);
    assert_children_parity(name, n, &arena.rects, &mock);
}

fn assert_children_parity(name: &str, n: usize, arena_rects: &[Rect], mock: &MockPainter) {
    assert_eq!(
        arena_rects.len(),
        n,
        "{name}: arena returned {} child rects, expected {n}",
        arena_rects.len()
    );
    for i in 0..n {
        let arena = arena_rects[i];
        let painted = fill_rect_for(mock, COLORS[i])
            .unwrap_or_else(|| panic!("{name}: mounted child {i} painted no fill"));
        assert!(
            approx_rect(arena, painted),
            "{name}: child {i} layout and paint geometry diverged.\n  committed = {arena:?}\n  painted = {painted:?}",
        );
    }
}

/// Fixed size + fill-family-default grow: `container().width(26).height(26)`
/// (CSZ-1 pins) beside a `.fill()` gutter.
#[test]
fn parity_fixed_plus_fill() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_row_parity("fixed+fill", 2, || {
            row()
                .gap(0.0)
                .child(c(0).width(26.0).height(26.0))
                .child(c(1).fill())
        });
    });
}

/// CSZ-1: a declared main-axis width wins over `.fill()`, and a `.fill()` sibling
/// absorbs the slack — both paths must agree on the split.
#[test]
fn parity_csz1_width_plus_fill() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_row_parity("csz1+fill", 2, || {
            row()
                .gap(0.0)
                .child(c(0).width(30.0).height(20.0).fill())
                .child(c(1).fill())
        });
    });
}

/// `Percent` width beside a fill sibling.
#[test]
fn parity_percent_width() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_row_parity("percent+fill", 2, || {
            row()
                .gap(0.0)
                .child(c(0).width(Dimension::Percent(0.25)).height(20.0))
                .child(c(1).fill())
        });
    });
}

/// max-clamp + grow sibling: a `width(120).max_width(40)` child caps at 40 while
/// the fill sibling absorbs the rest.
#[test]
fn parity_max_clamp_plus_fill() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_row_parity("maxclamp+fill", 2, || {
            row()
                .gap(0.0)
                .child(c(0).width(120.0).max_width(40.0).height(20.0))
                .child(c(1).fill())
        });
    });
}

/// The fill-family DEFAULT: an UNSIZED `container()` grows to fill (family
/// `flex_grow: 1`) exactly as the arena stamps it — the case that proves the
/// ephemeral path consults `taffy_style_contribution`, not just `layout_style`.
#[test]
fn parity_unsized_fill_family_default() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_row_parity("unsized-fill-family", 2, || {
            row()
                .gap(0.0)
                .child(c(0).width(26.0).height(26.0))
                .child(c(1))
        });
    });
}

/// Column main-axis: `height(40)` (CSZ-1 pins) above a `.fill()` that absorbs the
/// remaining height; both cross-fill the width.
#[test]
fn parity_column_height_plus_fill() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_column_parity("column-height+fill", 2, || {
            column()
                .gap(0.0)
                .child(c(0).height(40.0))
                .child(c(1).fill())
        });
    });
}

/// A three-child row: fixed + fill + fixed, to pin the middle-child slack split.
#[test]
fn parity_three_children_fixed_fill_fixed() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        assert_row_parity("fixed-fill-fixed", 3, || {
            row()
                .gap(0.0)
                .child(c(0).width(24.0).height(24.0))
                .child(c(1).fill())
                .child(c(2).width(48.0).height(24.0))
        });
    });
}
