//! **hairline kind — an EMPTY rule paints nothing.**
//!
//! `HairlineStyle` documents a `thickness` of 0 as "no rule", and an `inset`
//! of half the run or more collapses the rule to zero length. The consumers
//! that pixel-snap their rule (`PaintCtx::snap_fill_rect`) fed that empty
//! rect to the snap, whose one-device-pixel floor (a pinned property of
//! `snap_fill_extent`) turned it back into a 1 px line or a 1 px dot.
//!
//! Real mounts (a `Runtime`, real layout, real paint into a recording
//! `MockPainter`) of every snapping consumer — `Divider`, the `Menu`
//! separator, the `Toolbar` group separator and edge rule — with an empty
//! part in a unique color: nothing of that color may be painted.
//!
//! AP#18: dropping a consumer's empty-rule guard re-REDs its row.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::MenuItem;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{HairlineStyle, Runtime, Widget};
use openapp_widgets::{button, column, divider, toolbar, ButtonVariant, Menu};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

const VIEW: Size = Size {
    width: 400.0,
    height: 200.0,
};
/// The empty part's color: nothing of it may reach the pixels.
const MARK: Color = Color::rgba(0xE0, 0x10, 0x10, 0xFF);

/// A named widget constructor.
type WidgetCtor = fn() -> Box<dyn Widget>;

/// Every fill of `MARK` across the frames of a mount.
fn marked(build: fn() -> Box<dyn Widget>) -> Vec<Rect> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(build);
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let mut out = Vec::new();
    for _ in 0..3 {
        SignalRuntime::flush();
        let mut p = MockPainter::new();
        rt.tick(&[], VIEW, &mut p as &mut dyn Painter);
        out.extend(p.calls.iter().filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
                (paint_solid_color(paint) == Some(MARK)).then_some(*rect)
            }
            _ => None,
        }));
    }
    out
}

fn zero_thickness() -> HairlineStyle {
    HairlineStyle::new().color(MARK).thickness(0.0)
}

/// An inset far beyond half of any run here: the rule is fully trimmed.
fn fully_trimmed() -> HairlineStyle {
    HairlineStyle::new().color(MARK).inset(10_000.0)
}

fn menu(part: HairlineStyle) -> Box<dyn Widget> {
    Box::new(
        Menu::new(vec![
            MenuItem::item(
                "One",
                None,
                "u48.fixture.crates.openapp-widgets.tests.p4_1.hairline_empty_rule.rs:78",
                openapp_signals::Event::new(),
            ),
            MenuItem::separator(),
            MenuItem::item(
                "Two",
                None,
                "u48.fixture.crates.openapp-widgets.tests.p4_1.hairline_empty_rule.rs:80",
                openapp_signals::Event::new(),
            ),
        ])
        .separator_style(part),
    )
}

fn grouped() -> openapp_widgets::Toolbar {
    toolbar()
        .child(button("Left").variant(ButtonVariant::Toolbar))
        .separator()
        .child(button("Right").variant(ButtonVariant::Toolbar))
}

#[test]
fn an_empty_rule_paints_nothing_in_any_snapping_consumer() {
    on_main(|| {
        let cases: [(&str, WidgetCtor); 8] = [
            ("Divider, thickness 0", || {
                Box::new(column().child(divider().rule_style(zero_thickness())))
            }),
            ("Divider, fully trimmed", || {
                Box::new(column().child(divider().rule_style(fully_trimmed())))
            }),
            ("Menu separator, thickness 0", || menu(zero_thickness())),
            ("Menu separator, fully trimmed", || menu(fully_trimmed())),
            ("Toolbar group separator, thickness 0", || {
                Box::new(grouped().separator_style(zero_thickness()))
            }),
            ("Toolbar group separator, fully trimmed", || {
                Box::new(grouped().separator_style(fully_trimmed()))
            }),
            ("Toolbar edge rule, thickness 0", || {
                Box::new(grouped().edge_rule_style(zero_thickness()))
            }),
            ("Toolbar edge rule, fully trimmed", || {
                Box::new(grouped().edge_rule_style(fully_trimmed()))
            }),
        ];
        let offenders: Vec<String> = cases
            .iter()
            .filter_map(|(name, build)| {
                let painted = marked(*build);
                (!painted.is_empty()).then(|| format!("{name}: painted {painted:?}"))
            })
            .collect();
        assert!(
            offenders.is_empty(),
            "an empty rule (thickness 0, or trimmed to zero length) must paint \
             nothing — the pixel snap's one-device-pixel floor must not resurrect \
             it:\n  {}",
            offenders.join("\n  ")
        );
    });
}
