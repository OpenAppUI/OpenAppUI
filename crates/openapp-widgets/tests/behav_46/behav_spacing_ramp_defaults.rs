//! ===========================================================================
//! **Stock padding comes from the pack; the pack comes from `theme.spacing`.**
//! ===========================================================================
//!
//! Card `padding-defaults`. A control's stock padding and gaps are resolved
//! from its default pack, and the pack derives them from the theme's spacing
//! ramp. An explicit override still wins. Before the card, every stock inset
//! was a private constant, so a theme that changed `spacing` changed nothing.
//!
//! Observed on a mounted `Runtime` (real layout, real cascade) through each
//! probed widget's committed layout box. Parents align their children to the
//! start, so no cross-axis stretch hides the answer. Three arms:
//!
//! * a stock `GroupBox` and a stock `Button` grow under a ramp scaled ×1.5, and
//!   the same widgets with an explicit padding (`Styled::padding` for the
//!   group box, the `Styleable` base slot for the button) keep their box;
//! * a `with_theme` scope carrying the roomier ramp reaches the stock padding
//!   of a widget inside it, and leaves an identical sibling outside it alone;
//! * setting the window theme Signal to the roomier ramp re-lays out a widget
//!   nested in clean ancestors, with no other input — layout-affecting, not a
//!   repaint.
//!
//! RED before the card: every box is identical under both ramps.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Style, Theme, ThemeSpec};
use openapp_widget::{Runtime, Styled, Widget};
use openapp_widgets::{button, column, group_box, row, text, with_theme, Styleable};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn roomier(base: &Theme) -> Theme {
    let mut t = base.clone();
    let s = &mut t.spacing;
    for step in [&mut s.xs, &mut s.sm, &mut s.md, &mut s.lg, &mut s.xl] {
        *step *= 1.5;
    }
    t
}

fn tick(rt: &mut Runtime) {
    let mut p = MockPainter::default();
    rt.tick(&[], VIEW, &mut p);
}

fn mount(theme: Signal<Theme>, build: impl FnOnce() -> Box<dyn Widget>) -> Runtime {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(theme);
    let w = rt.scope_run(build);
    let (root, _) = rt.insert_dyn_scoped(w);
    rt.set_root(root);
    tick(&mut rt);
    tick(&mut rt);
    rt
}

fn short(type_name: &str) -> &str {
    let head = type_name.split('<').next().unwrap_or(type_name);
    head.rsplit("::").next().unwrap_or(head)
}

/// Every committed box of a node whose short type name is `ty`, depth-first in
/// child order.
fn boxes_of(rt: &Runtime, ty: &str) -> Vec<Rect> {
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let mut out = Vec::new();
    let mut stack: Vec<_> = rt.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        if short(w.type_name()) == ty {
            out.extend(bounds.get(id));
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids.into_iter().rev());
    }
    out
}

fn size_of(rt: &Runtime, ty: &str) -> Size {
    let boxes = boxes_of(rt, ty);
    assert_eq!(
        boxes.len(),
        1,
        "exactly one {ty} is mounted, found {boxes:?}"
    );
    boxes[0].size
}

fn solved(theme: &Theme, build: fn() -> Box<dyn Widget>, ty: &str) -> Size {
    let rt = mount(Signal::new(theme.clone()), build);
    size_of(&rt, ty)
}

/// `w` in a start-aligned column + row, so it hugs its content on both axes
/// (a fill widget at the root would take the whole viewport).
fn hugging(w: impl Widget + 'static) -> Box<dyn Widget> {
    Box::new(
        column()
            .align(AlignItems::Start)
            .child(row().align(AlignItems::Start).child(w)),
    )
}

fn stock_group_box() -> Box<dyn Widget> {
    hugging(group_box("Title").body(text("content")))
}

fn padded_group_box() -> Box<dyn Widget> {
    hugging(
        group_box("Title")
            .padding(Insets::uniform(5.0))
            .body(text("content")),
    )
}

fn stock_button() -> Box<dyn Widget> {
    hugging(button("Continue"))
}

fn padded_button() -> Box<dyn Widget> {
    hugging(
        button("Continue").style(Style::default().with_padding(Insets {
            top: 3.0,
            right: 7.0,
            bottom: 3.0,
            left: 7.0,
        })),
    )
}

#[test]
fn stock_padding_follows_the_ramp_and_an_explicit_padding_wins() {
    on_main(|| {
        let base = Theme::light();
        let big = roomier(&base);
        let mut failures = Vec::new();
        for (what, build, ty) in [
            (
                "stock GroupBox",
                stock_group_box as fn() -> Box<dyn Widget>,
                "GroupBox",
            ),
            ("stock Button", stock_button, "Button"),
        ] {
            let (a, b) = (solved(&base, build, ty), solved(&big, build, ty));
            if !(b.width > a.width && b.height > a.height) {
                failures.push(format!(
                    "{what}: box {a:?} under the stock ramp, {b:?} under the ramp ×1.5 — \
                     its stock padding does not come from `theme.spacing`"
                ));
            }
        }
        for (what, build, ty) in [
            (
                "GroupBox .padding(5)",
                padded_group_box as fn() -> Box<dyn Widget>,
                "GroupBox",
            ),
            ("Button .style(Style { padding })", padded_button, "Button"),
        ] {
            let (a, b) = (solved(&base, build, ty), solved(&big, build, ty));
            if a != b {
                failures.push(format!(
                    "{what}: box {a:?} under the stock ramp, {b:?} under the ramp ×1.5 — \
                     the explicit padding must win over the pack"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn a_with_theme_scope_reaches_the_stock_padding_inside_it() {
    on_main(|| {
        let base = Theme::light();
        let spec = ThemeSpec::from(roomier(&base));
        // Each group box hugs in its OWN start-aligned row, so neither takes
        // the other's cross extent.
        let rt = mount(Signal::new(base.clone()), move || {
            Box::new(
                column()
                    .align(AlignItems::Start)
                    .child(
                        row()
                            .align(AlignItems::Start)
                            .child(group_box("Title").body(text("content"))),
                    )
                    .child(
                        row()
                            .align(AlignItems::Start)
                            .child(with_theme(spec, group_box("Title").body(text("content")))),
                    ),
            )
        });
        let boxes = boxes_of(&rt, "GroupBox");
        assert_eq!(boxes.len(), 2, "two group boxes are mounted: {boxes:?}");
        let (outside, inside) = (boxes[0].size, boxes[1].size);
        let stock = solved(&base, stock_group_box, "GroupBox");
        assert_eq!(
            outside, stock,
            "the group box OUTSIDE the scope keeps the window's stock padding"
        );
        assert!(
            inside.width > outside.width && inside.height > outside.height,
            "the group box inside `with_theme(ramp ×1.5)` is {inside:?}, the one outside \
             {outside:?} — the scope's spacing ramp does not reach the stock padding"
        );
    });
}

#[test]
fn setting_the_theme_signal_to_a_roomier_ramp_relays_out() {
    on_main(|| {
        let base = Theme::light();
        let theme = Signal::new(base.clone());
        // The group box sits under two clean ancestors, so only a real
        // invalidation (not a cached re-use of last frame's box) can move it.
        let mut rt = mount(theme.clone(), || {
            hugging(group_box("Title").body(text("content")))
        });
        let before = size_of(&rt, "GroupBox");
        theme.set(roomier(&base));
        tick(&mut rt);
        let after = size_of(&rt, "GroupBox");
        assert!(
            after.width > before.width && after.height > before.height,
            "after `theme.set(ramp ×1.5)` and one frame the group box is {after:?} \
             (was {before:?}) — a spacing change must re-lay out, not only repaint"
        );
    });
}
