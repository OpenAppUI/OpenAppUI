//! **rule-stragglers — the Toolbar's two rules are kind-typed HAIRLINE parts,
//! reactively.**
//!
//! `Toolbar::separator_style` (the vertical group separators) and
//! `Toolbar::edge_rule_style` (the bottom edge rule) take the shared
//! `HairlineStyle` kind and paint through its ONE geometry
//! (`HairlineStyle::rule_rect`). Real mounts (a `Runtime` with a theme signal,
//! real layout, real paint into a recording `MockPainter`):
//!
//! * a part `color` wins over the stock `defaults::rule`, and a `Signal` on
//!   it repaints the rule on the next frame;
//! * `thickness` / `inset` reach the geometry (the separator stays inside its
//!   reserved slot; the edge rule grows up from the band's bottom edge);
//! * a separator part set AFTER `.separator()` still reaches that separator
//!   (the placeholders share the Toolbar's part).
//!
//! AP#18: ignoring a part field (the stock value hard-wired) re-REDs its arm.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{HairlineStyle, Runtime, Widget};
use openapp_widgets::{button, toolbar, ButtonVariant, Toolbar};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

const VIEW: Size = Size {
    width: 400.0,
    height: 44.0,
};
const RED: Color = Color::rgba(0xE0, 0x10, 0x10, 0xFF);
const TEAL: Color = Color::rgba(0x10, 0xA0, 0xA0, 0xFF);

struct Mounted {
    rt: Runtime,
}

impl Mounted {
    fn new(build: impl FnOnce() -> Box<dyn Widget>) -> (Self, MockPainter) {
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.subscribe_theme(Signal::new(Theme::light()));
        let root = rt.scope_run(build);
        let (id, _h) = rt.insert_dyn_scoped(root);
        rt.set_root(id);
        let mut m = Self { rt };
        let first = m.frame();
        (m, first)
    }

    /// Flush pending signal writes and run frames until the runtime settles;
    /// the calls of the LAST frame that painted a fill.
    fn frame(&mut self) -> MockPainter {
        let mut last = MockPainter::new();
        for _ in 0..3 {
            SignalRuntime::flush();
            let mut p = MockPainter::new();
            self.rt.tick(&[], VIEW, &mut p as &mut dyn Painter);
            if !fills(&p).is_empty() {
                last = p;
            }
        }
        last
    }
}

fn fills(
    p: &MockPainter,
) -> Vec<(
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    Color,
)> {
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

fn fills_of(p: &MockPainter, color: Color) -> Vec<Rect> {
    fills(p)
        .into_iter()
        .filter(|(_, c)| *c == color)
        .map(|(r, _)| r)
        .collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// The toolbar band fills [`VIEW`]: it declares `VIEW.height` (the stock band
/// is the heading row pitch, 43 px, since card api-tuning-consts retired the
/// 44 px default the view was sized to).
fn grouped() -> Toolbar {
    toolbar()
        .bar_height(VIEW.height)
        .child(button("Left").variant(ButtonVariant::Toolbar))
        .separator()
        .child(button("Right").variant(ButtonVariant::Toolbar))
}

/// A vertical rule: narrower than it is tall.
fn vertical(rects: &[Rect]) -> Vec<Rect> {
    rects
        .iter()
        .copied()
        .filter(|r| r.size.height > r.size.width)
        .collect()
}

/// A horizontal rule: wider than it is tall.
fn horizontal(rects: &[Rect]) -> Vec<Rect> {
    rects
        .iter()
        .copied()
        .filter(|r| r.size.width > r.size.height)
        .collect()
}

#[test]
fn separator_part_color_wins_and_its_signal_repaints() {
    on_main(|| {
        let color = Signal::new(RED);
        let part = HairlineStyle::new().color(color.clone());
        // The part is set AFTER `.separator()`: the placeholder still reads it.
        let (mut m, first) = Mounted::new(move || Box::new(grouped().separator_style(part)));
        let stock = openapp_style::defaults::rule(&Theme::light());
        assert_eq!(
            vertical(&fills_of(&first, RED)).len(),
            1,
            "the separator part's color must paint the group separator; fills = {:?}",
            fills(&first)
        );
        assert!(
            vertical(&fills_of(&first, stock)).is_empty(),
            "a separator part color must REPLACE the stock rule ink"
        );
        color.set(TEAL);
        let next = m.frame();
        assert_eq!(
            vertical(&fills_of(&next, TEAL)).len(),
            1,
            "a Signal on the separator part's color must repaint the separator; \
             fills = {:?}",
            fills(&next)
        );
    });
}

#[test]
fn separator_part_thickness_and_inset_reach_the_rule() {
    on_main(|| {
        let (_m, stock_frame) =
            Mounted::new(|| Box::new(grouped().separator_style(HairlineStyle::new().color(RED))));
        let stock = vertical(&fills_of(&stock_frame, RED));
        assert_eq!(stock.len(), 1, "fills = {:?}", fills(&stock_frame));
        let stock = stock[0];

        let (_m, styled_frame) = Mounted::new(|| {
            Box::new(
                grouped()
                    .separator_style(HairlineStyle::new().color(RED).thickness(3.0).inset(4.0)),
            )
        });
        let styled = vertical(&fills_of(&styled_frame, RED));
        assert_eq!(styled.len(), 1, "fills = {:?}", fills(&styled_frame));
        let styled = styled[0];
        assert!(
            close(styled.size.width, 3.0),
            "the separator part's thickness must set the rule's width; got {styled:?}"
        );
        assert!(
            close(styled.size.height, VIEW.height - 8.0),
            "the separator part's inset trims BOTH ends of the band; got {styled:?}"
        );
        assert!(
            close(
                styled.origin.x + styled.size.width / 2.0,
                stock.origin.x + stock.size.width / 2.0
            ),
            "the thicker separator stays centred in its reserved slot: {stock:?} → {styled:?}"
        );
    });
}

#[test]
fn edge_rule_part_color_wins_and_its_signal_repaints() {
    on_main(|| {
        let color = Signal::new(RED);
        let part = HairlineStyle::new().color(color.clone());
        let (mut m, first) = Mounted::new(move || Box::new(grouped().edge_rule_style(part)));
        let edge = horizontal(&fills_of(&first, RED));
        assert_eq!(edge.len(), 1, "fills = {:?}", fills(&first));
        assert!(
            close(edge[0].origin.y + edge[0].size.height, VIEW.height)
                && close(edge[0].size.width, VIEW.width),
            "the edge rule spans the band's bottom edge; got {:?}",
            edge[0]
        );
        color.set(TEAL);
        let next = m.frame();
        assert_eq!(
            horizontal(&fills_of(&next, TEAL)).len(),
            1,
            "a Signal on the edge rule part's color must repaint it; fills = {:?}",
            fills(&next)
        );
    });
}

#[test]
fn edge_rule_part_thickness_and_inset_reach_the_rule() {
    on_main(|| {
        let (_m, frame) = Mounted::new(|| {
            Box::new(
                grouped()
                    .edge_rule_style(HairlineStyle::new().color(RED).thickness(2.0).inset(10.0)),
            )
        });
        let edge = horizontal(&fills_of(&frame, RED));
        assert_eq!(edge.len(), 1, "fills = {:?}", fills(&frame));
        let edge = edge[0];
        assert!(
            close(edge.size.height, 2.0) && close(edge.origin.y + 2.0, VIEW.height),
            "thickness grows the edge rule UP from the band's bottom edge; got {edge:?}"
        );
        assert!(
            close(edge.origin.x, 10.0) && close(edge.size.width, VIEW.width - 20.0),
            "inset trims both ends of the edge rule; got {edge:?}"
        );
    });
}
