//! **rule-stragglers (bug) — a Toolbar `.separator()` paints a rule inside
//! the bounds it reserves.**
//!
//! `Toolbar::separator()` inserts a placeholder child whose `paint` is a
//! no-op, documented as "the parent Toolbar paints the hairline at this
//! child's bounds". The Toolbar's paint body never read the separator kind,
//! so every group separator reserved its width and drew NOTHING.
//!
//! Real mount (a `Runtime`, real layout, real paint into a recording
//! `MockPainter`): the placeholder is the one laid-out rect that sits wholly
//! between the two buttons' labels; exactly one vertical 1 px fill in the
//! stock rule ink (`defaults::rule(theme)`) must lie inside it.
//!
//! AP#18: dropping the separator arm from `Toolbar::paint` re-REDs this.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{button, toolbar, ButtonVariant};

#[allow(unused_imports)]
use crate::common;
use common::PaintCall;

const VIEW: Size = Size {
    width: 400.0,
    height: 120.0,
};

/// Mount `build()` as the window root under `theme`; return the runtime and
/// the calls of the first full frame.
fn mount(theme: Theme, build: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, MockPainter) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    rt.subscribe_theme(Signal::new(theme));
    let root = rt.scope_run(build);
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let mut last = MockPainter::new();
    for _ in 0..3 {
        SignalRuntime::flush();
        let mut p = MockPainter::new();
        rt.tick(&[], VIEW, &mut p as &mut dyn Painter);
        if p.calls
            .iter()
            .any(|c| matches!(c, PaintCall::FillRect { .. }))
        {
            last = p;
        }
    }
    (rt, last)
}

fn fills(p: &MockPainter) -> Vec<(Rect, Color)> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
                paint_solid_color(paint).map(|col| (*rect, col))
            }
            _ => None,
        })
        .collect()
}

/// `(left, right)` x-extent of every drawn paragraph, in paint order.
fn label_spans(p: &MockPainter) -> Vec<(f32, f32)> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } => Some((origin.x, origin.x + intrinsic_size.width)),
            _ => None,
        })
        .collect()
}

fn inside(inner: Rect, outer: Rect) -> bool {
    const EPS: f32 = 0.01;
    inner.origin.x >= outer.origin.x - EPS
        && inner.origin.y >= outer.origin.y - EPS
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + EPS
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + EPS
}

#[test]
fn toolbar_separator_paints_a_rule_inside_its_reserved_bounds() {
    let theme = Theme::light();
    let rule = openapp_style::defaults::rule(&theme);
    let (rt, frame) = mount(theme, || {
        Box::new(
            toolbar()
                .child(button("Left").variant(ButtonVariant::Toolbar))
                .separator()
                .child(button("Right").variant(ButtonVariant::Toolbar)),
        )
    });

    let labels = label_spans(&frame);
    assert_eq!(
        labels.len(),
        2,
        "two button labels expected; got {labels:?}"
    );
    let (gap_left, gap_right) = (labels[0].1, labels[1].0);
    assert!(gap_left < gap_right, "labels overlap: {labels:?}");

    // The separator placeholder: the laid-out rect that sits wholly between
    // the two labels (the buttons' own rects contain their labels).
    let slots: Vec<Rect> = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .map(|(_, r)| r)
        .filter(|r| {
            r.size.width > 0.0 && r.origin.x >= gap_left && r.origin.x + r.size.width <= gap_right
        })
        .collect();
    assert_eq!(
        slots.len(),
        1,
        "exactly one laid-out rect (the separator placeholder) between the \
         labels expected; got {slots:?}"
    );
    let slot = slots[0];

    let rules: Vec<Rect> = fills(&frame)
        .into_iter()
        .filter(|(r, c)| *c == rule && inside(*r, slot) && r.size.height > r.size.width)
        .map(|(r, _)| r)
        .collect();
    assert_eq!(
        rules.len(),
        1,
        "the `.separator()` placeholder at {slot:?} must hold exactly one \
         vertical fill in the stock rule ink {rule:?}; fills = {:?}",
        fills(&frame)
    );
    assert!(
        rules[0].size.height > 0.0 && (rules[0].size.width - 1.0).abs() < 0.01,
        "the group separator is a 1 px vertical rule; got {:?}",
        rules[0]
    );
}
