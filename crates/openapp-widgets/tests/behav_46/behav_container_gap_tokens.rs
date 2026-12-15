//! ===========================================================================
//! **A container gap is px OR a spacing token; the token follows the ramp.**
//! ===========================================================================
//!
//! Card `padding-defaults` (coordinator ruling on the gap fork): ONE
//! token-capable builder, `.gap(impl Into<Spacing>)`, on `Row` / `Column` /
//! `Grid`. `Spacing: From<f32>` (every px call site unchanged) and
//! `From<SpacingStep>`, plus `SpacingStep::Lg.half()` / `.double()`. A token is
//! resolved against the covering cascade's spacing ramp at layout — the
//! theme's, or a `with_theme` scope's; a px gap stays a px gap. The last call
//! wins.
//!
//! Observed on a mounted `Runtime` through the committed boxes of two fixed
//! 10×10 children: the second child's offset along the main axis is
//! `10 + gap`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::{AlignItems, GridTrack};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, container, grid, row, with_theme, Container, Spacing, SpacingStep};

use crate::common::on_main;

fn roomier(base: &Theme) -> Theme {
    let mut t = base.clone();
    let s = &mut t.spacing;
    for step in [&mut s.xs, &mut s.sm, &mut s.md, &mut s.lg, &mut s.xl] {
        *step *= 1.5;
    }
    t
}

fn cell() -> Container {
    container().width(10.0).height(10.0)
}

fn mount(theme: Theme, build: impl FnOnce() -> Box<dyn Widget>) -> Runtime {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme));
    let w = rt.scope_run(build);
    let (root, _) = rt.insert_dyn_scoped(w);
    rt.set_root(root);
    for _ in 0..2 {
        let mut p = MockPainter::default();
        rt.tick(
            &[],
            openapp_geo::Size {
                width: 400.0,
                height: 300.0,
            },
            &mut p,
        );
    }
    rt
}

/// Committed boxes of every `Container`, depth-first in child order.
fn cells(rt: &Runtime) -> Vec<Rect> {
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let mut out = Vec::new();
    let mut stack: Vec<_> = rt.root().into_iter().collect();
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        if w.type_name().ends_with("Container") {
            out.extend(bounds.get(id));
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids.into_iter().rev());
    }
    out
}

/// The gap between the first two cells along x (horizontal) or y.
fn gap_between(rt: &Runtime, horizontal: bool) -> f32 {
    let c = cells(rt);
    assert!(c.len() >= 2, "two cells are mounted: {c:?}");
    if horizontal {
        c[1].origin.x - (c[0].origin.x + c[0].size.width)
    } else {
        c[1].origin.y - (c[0].origin.y + c[0].size.height)
    }
}

fn row_with(gap: Spacing) -> Box<dyn Widget> {
    Box::new(
        column().align(AlignItems::Start).child(
            row()
                .align(AlignItems::Start)
                .gap(gap)
                .child(cell())
                .child(cell()),
        ),
    )
}

fn column_with(gap: Spacing) -> Box<dyn Widget> {
    Box::new(
        column()
            .align(AlignItems::Start)
            .gap(gap)
            .child(cell())
            .child(cell()),
    )
}

fn grid_with(gap: Spacing) -> Box<dyn Widget> {
    Box::new(
        column().align(AlignItems::Start).child(
            grid()
                .columns(vec![GridTrack::Px(10.0), GridTrack::Px(10.0)])
                .rows(vec![GridTrack::Px(10.0)])
                .gap(gap)
                .child_at(0, 0, cell())
                .child_at(1, 0, cell()),
        ),
    )
}

#[test]
fn a_step_gap_follows_the_ramp_and_a_px_gap_does_not() {
    on_main(|| {
        let base = Theme::light();
        let big = roomier(&base);
        let mut failures = Vec::new();
        type Build = fn(Spacing) -> Box<dyn Widget>;
        for (what, build, horizontal) in [
            ("Row", row_with as Build, true),
            ("Column", column_with as Build, false),
            ("Grid", grid_with as Build, true),
        ] {
            for (gap, stock, roomy) in [
                (Spacing::from(SpacingStep::Md), 8.0, 12.0),
                (SpacingStep::Lg.half(), 6.0, 9.0),
                (SpacingStep::Lg.double(), 24.0, 36.0),
                (Spacing::from(5.0), 5.0, 5.0),
            ] {
                let a = gap_between(&mount(base.clone(), move || build(gap)), horizontal);
                let b = gap_between(&mount(big.clone(), move || build(gap)), horizontal);
                if (a - stock).abs() > 0.01 || (b - roomy).abs() > 0.01 {
                    failures.push(format!(
                        "{what} .gap({gap:?}): {a} at the stock ramp (want {stock}), {b} at the \
                         ramp ×1.5 (want {roomy})"
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn a_with_theme_scope_moves_a_step_gap_inside_it() {
    on_main(|| {
        let base = Theme::light();
        let spec = ThemeSpec::from(roomier(&base));
        let rt = mount(base, move || {
            Box::new(
                column().align(AlignItems::Start).child(with_theme(
                    spec,
                    row()
                        .align(AlignItems::Start)
                        .gap(SpacingStep::Md)
                        .child(cell())
                        .child(cell()),
                )),
            )
        });
        let gap = gap_between(&rt, true);
        assert!(
            (gap - 12.0).abs() < 0.01,
            "`.gap(SpacingStep::Md)` inside `with_theme(ramp ×1.5)` is {gap}, want 12"
        );
    });
}

#[test]
fn the_last_gap_call_wins_and_a_bad_px_gap_is_zero() {
    on_main(|| {
        let base = Theme::light();
        let big = roomier(&base);
        let step_then_px = || -> Box<dyn Widget> {
            Box::new(
                column().align(AlignItems::Start).child(
                    row()
                        .align(AlignItems::Start)
                        .gap(SpacingStep::Xl)
                        .gap(3.0)
                        .child(cell())
                        .child(cell()),
                ),
            )
        };
        let px_then_step = || -> Box<dyn Widget> {
            Box::new(
                column().align(AlignItems::Start).child(
                    row()
                        .align(AlignItems::Start)
                        .gap(3.0)
                        .gap(SpacingStep::Xl)
                        .child(cell())
                        .child(cell()),
                ),
            )
        };
        assert_eq!(gap_between(&mount(big.clone(), step_then_px), true), 3.0);
        assert_eq!(gap_between(&mount(big.clone(), px_then_step), true), 24.0);
        for bad in [f32::NAN, f32::INFINITY, -8.0] {
            assert_eq!(
                Spacing::from(bad).resolve(&big.spacing),
                0.0,
                "Spacing::from({bad})"
            );
            assert_eq!(
                Spacing::Px(bad).resolve(&big.spacing),
                0.0,
                "Spacing::Px({bad})"
            );
        }
    });
}
