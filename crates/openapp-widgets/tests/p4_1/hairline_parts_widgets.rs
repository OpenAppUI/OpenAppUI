//! **hairline-parts — every hairline consumer honors the shared `HairlineStyle`
//! part, reactively, and its stock ink follows the theme ROLE.**
//!
//! Drives REAL mounts (a `Runtime` with a theme signal, real layout, real
//! paint into a recording `MockPainter`) of the four rule consumers:
//!
//! * `Divider::rule_style` — a `Signal` on each of `color` / `thickness` /
//!   `inset` reaches the pixels on the next frame; `thickness` also RELAYOUTS
//!   (the sibling below the divider moves); the stock ink is
//!   `defaults::rule(theme)` and follows `on_background` when ONLY that role
//!   moves.
//! * `SplitView::divider_style` / `Splitter::divider_style` — the gutter exists
//!   iff the part is given (a color-only part paints a 1 px gutter — no
//!   "styled but invisible" state); a reactive `thickness` re-carves the
//!   regions; `inset` trims the ink along the seam; the stock ink follows
//!   `on_background`.
//! * the menu separator — its stock ink is the same derived rule color and
//!   follows `on_background`.
//!
//! AP#18: reverting any consumer to its pre-card private field (a static
//! `thickness`, the `DIVIDER_DEFAULT` constant, the retired `DividerStyle`
//! `width == 0` default) REDs the matching arm.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_platform_services::MenuItem;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Dimension, Theme};
use openapp_widget::{HairlineStyle, Runtime, Sizable as _, Styled as _, Widget};
use openapp_widgets::{
    column, container, divider, divider_vertical, row, splitter, Container, Menu, Splitter,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const RED: Color = Color::rgba(0xE0, 0x10, 0x10, 0xFF);
const GREEN: Color = Color::rgba(0x10, 0xC0, 0x20, 0xFF);
const BLUE: Color = Color::rgba(0x10, 0x20, 0xE0, 0xFF);
const TEAL: Color = Color::rgba(0x10, 0xA0, 0xA0, 0xFF);

/// A theme with ONLY `on_background` moved off the stock light value.
fn light_with_on_background(c: Color) -> Theme {
    let mut t = Theme::light();
    t.on_background = c;
    t
}

/// A real mount: `Runtime` + a theme signal the test can move.
struct Mounted {
    rt: Runtime,
    theme: Signal<Theme>,
}

impl Mounted {
    /// Mount `build()` as the window root under `theme`; also returns the
    /// first (full) frame's recorded calls.
    fn new(win: u64, theme: Theme, build: impl FnOnce() -> Box<dyn Widget>) -> (Self, MockPainter) {
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
        let theme = Signal::new(theme);
        rt.subscribe_theme(theme.clone());
        let root = rt.scope_run(build);
        let (id, _h) = rt.insert_dyn_scoped(root);
        rt.set_root(id);
        let mut m = Self { rt, theme };
        let first = m.frame();
        (m, first)
    }

    /// Flush pending signal writes and run frames until the runtime settles;
    /// the calls of the LAST frame that painted a fill (the full first frame
    /// after a mount, the damage repaint after a signal write / role move — a
    /// settled frame records only the overlay-phase marker).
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

/// Every solid fill (`FillRect`, or a `FillRrect` — a `Container` background)
/// as `(rect, color)`.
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

fn sole(p: &MockPainter, color: Color, what: &str) -> Rect {
    let rects = fills_of(p, color);
    assert_eq!(
        rects.len(),
        1,
        "{what}: expected exactly one fill in {color:?}; all fills = {:?}",
        fills(p)
    );
    rects[0]
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn swatch(color: Color, h: f32) -> Container {
    container()
        .background(Paint::Solid(color))
        .width(Dimension::Px(120.0))
        .height(Dimension::Px(h))
}

// ─── Divider ────────────────────────────────────────────────────────────────

/// A horizontal divider stacked above a BLUE swatch: the swatch's y is the
/// divider's laid-out height.
fn divider_over_swatch(style: HairlineStyle) -> Box<dyn Widget> {
    Box::new(
        column()
            .child(divider().rule_style(style))
            .child(swatch(BLUE, 20.0)),
    )
}

#[test]
fn divider_stock_ink_is_the_rule_role_and_follows_on_background_alone() {
    on_main(|| {
        let base = Theme::light();
        let moved = light_with_on_background(Color::rgb(0x12, 0x6E, 0x9C));
        let (mut m, first) = Mounted::new(0x4A_01, base.clone(), || {
            Box::new(column().child(divider()).child(swatch(BLUE, 20.0)))
        });
        let before = first;
        let expected = openapp_style::defaults::rule(&base);
        assert!(
            !fills_of(&before, expected).is_empty(),
            "the stock divider must paint defaults::rule(theme) = {expected:?}; fills = {:?}",
            fills(&before)
        );
        m.theme.set(moved.clone());
        let after = m.frame();
        let moved_ink = openapp_style::defaults::rule(&moved);
        assert_ne!(expected, moved_ink);
        assert!(
            !fills_of(&after, moved_ink).is_empty() && fills_of(&after, expected).is_empty(),
            "moving ONLY on_background must move the divider ink to {moved_ink:?}; fills = {:?}",
            fills(&after)
        );
    });
}

/// A `with_theme` subtree whose `on_background` differs from the window's:
/// the divider inside paints the SCOPE's derived rule ink, not the window's.
#[test]
fn divider_stock_ink_follows_a_with_theme_scope() {
    on_main(|| {
        let scoped_fg = Color::rgb(0x8C, 0x1E, 0x5A);
        let spec = openapp_style::ThemeSpec::light().with_on_background(scoped_fg);
        let scoped = spec.clone().resolve();
        let (_m, first) = Mounted::new(0x4A_06, Theme::light(), move || {
            Box::new(openapp_widgets::with_theme(
                spec,
                column().child(divider()).child(swatch(BLUE, 20.0)),
            ))
        });
        let want = openapp_style::defaults::rule(&scoped);
        let window = openapp_style::defaults::rule(&Theme::light());
        assert_ne!(want, window);
        assert!(
            !fills_of(&first, want).is_empty() && fills_of(&first, window).is_empty(),
            "the divider inside a with_theme scope must paint the scope's rule ink \
             {want:?}, not the window's {window:?}; fills = {:?}",
            fills(&first)
        );
    });
}

#[test]
fn divider_rule_color_signal_repaints() {
    on_main(|| {
        let color = Signal::new(RED);
        let c = color.clone();
        let (mut m, first) = Mounted::new(0x4A_02, Theme::light(), move || {
            divider_over_swatch(HairlineStyle::new().color(c))
        });
        let _ = sole(&first, RED, "rule color before");
        color.set(GREEN);
        let after = m.frame();
        let _ = sole(&after, GREEN, "rule color after set");
        assert!(fills_of(&after, RED).is_empty(), "stale RED rule after set");
    });
}

#[test]
fn divider_rule_thickness_signal_relayouts_and_repaints() {
    on_main(|| {
        let thickness = Signal::new(1.0f32);
        let t = thickness.clone();
        let (mut m, first) = Mounted::new(0x4A_03, Theme::light(), move || {
            divider_over_swatch(HairlineStyle::new().color(RED).thickness(t))
        });
        let before = first;
        let rule = sole(&before, RED, "rule before");
        let swatch_y = sole(&before, BLUE, "swatch before").origin.y;
        assert!(close(rule.size.height, 1.0), "rule height {:?}", rule);
        thickness.set(6.0);
        let after = m.frame();
        let rule = sole(&after, RED, "rule after");
        let swatch_after = sole(&after, BLUE, "swatch after").origin.y;
        assert!(
            close(rule.size.height, 6.0),
            "a thickness signal must repaint the rule 6 px thick; got {rule:?}"
        );
        assert!(
            close(swatch_after - swatch_y, 5.0),
            "a thickness signal must RELAYOUT: the swatch below moves down by the \
             5 px the divider grew (before y={swatch_y}, after y={swatch_after})"
        );
    });
}

#[test]
fn divider_rule_inset_signal_repaints_a_symmetric_trim() {
    on_main(|| {
        let inset = Signal::new(0.0f32);
        let i = inset.clone();
        let (mut m, first) = Mounted::new(0x4A_04, Theme::light(), move || {
            divider_over_swatch(HairlineStyle::new().color(RED).inset(i))
        });
        let full = sole(&first, RED, "rule before");
        inset.set(30.0);
        let trimmed = sole(&m.frame(), RED, "rule after");
        assert!(
            close(trimmed.origin.x - full.origin.x, 30.0)
                && close(trimmed.size.width, full.size.width - 60.0),
            "an inset signal must trim 30 px from BOTH ends of the run; \
             full {full:?} → trimmed {trimmed:?}"
        );
        assert!(
            close(trimmed.size.height, full.size.height) && close(trimmed.origin.y, full.origin.y),
            "the inset must never touch the cross axis; full {full:?} → trimmed {trimmed:?}"
        );
    });
}

/// A vertical divider in a row, stretched to the row's height (the row fills
/// the 300 px view): the inset trims the TOP and BOTTOM of its run (the
/// SplitButton shape), and the rule keeps its 1 px thickness across.
#[test]
fn vertical_divider_inset_trims_its_vertical_run() {
    on_main(|| {
        let (_m, first) = Mounted::new(0x4A_05, Theme::light(), || {
            Box::new(
                row()
                    .child(swatch(BLUE, 80.0))
                    .child(
                        divider_vertical().rule_style(HairlineStyle::new().color(RED).inset(10.0)),
                    )
                    .child(swatch(GREEN, 80.0)),
            )
        });
        let p = first;
        let rule = sole(&p, RED, "vertical rule");
        let left = sole(&p, BLUE, "left swatch");
        assert!(close(rule.size.width, 1.0), "{rule:?}");
        assert!(
            close(rule.origin.x, left.origin.x + left.size.width),
            "the rule sits between the swatches; rule {rule:?}, left {left:?}"
        );
        assert!(
            close(rule.origin.y, 10.0) && close(rule.size.height, VIEW.height - 20.0),
            "the vertical rule is trimmed 10 px at the top and bottom of its \
             300 px run; rule {rule:?}"
        );
    });
}

// ─── SplitView / Splitter gutters ───────────────────────────────────────────

fn split(style: Option<HairlineStyle>) -> Box<dyn Widget> {
    let s = Splitter::new_boxed(vec![
        (container().background(Paint::Solid(GREEN))).into_boxed_widget(),
        (container().background(Paint::Solid(BLUE))).into_boxed_widget(),
    ])
    .sizes(Signal::new(vec![0.5, 1.0 - (0.5)]));
    Box::new(match style {
        Some(style) => s.divider_style(style),
        None => s,
    })
}

#[test]
fn split_view_gutter_exists_iff_a_divider_part_is_given() {
    on_main(|| {
        // No part: no gutter, the regions abut.
        let (_m, first) = Mounted::new(0x4A_10, Theme::light(), || split(None));
        let p = first;
        let lead = sole(&p, GREEN, "leading (no part)");
        let trail = sole(&p, BLUE, "trailing (no part)");
        assert!(
            close(lead.origin.x + lead.size.width, trail.origin.x),
            "without divider_style the regions must abut; {lead:?} | {trail:?}"
        );
        let rule = openapp_style::defaults::rule(&Theme::light());
        assert!(
            fills_of(&p, rule).is_empty(),
            "no gutter ink without a part"
        );

        // A color-only part: a 1 px gutter in that color — never "styled but
        // invisible".
        let (_m, first) = Mounted::new(0x4A_11, Theme::light(), || {
            split(Some(HairlineStyle::new().color(RED)))
        });
        let p = first;
        let lead = sole(&p, GREEN, "leading");
        let gutter = sole(&p, RED, "gutter");
        let trail = sole(&p, BLUE, "trailing");
        assert!(
            close(gutter.size.width, 1.0),
            "default gutter is 1 px; {gutter:?}"
        );
        assert!(
            close(gutter.size.height, VIEW.height),
            "full seam; {gutter:?}"
        );
        assert!(
            close(gutter.origin.x, lead.origin.x + lead.size.width)
                && close(trail.origin.x, gutter.origin.x + 1.0),
            "leading | 1 px gutter | trailing; {lead:?} {gutter:?} {trail:?}"
        );
    });
}

#[test]
fn split_view_gutter_stock_ink_follows_on_background() {
    on_main(|| {
        let base = Theme::light();
        let moved = light_with_on_background(Color::rgb(0x6A, 0x1E, 0x8C));
        let (mut m, first) =
            Mounted::new(0x4A_12, base.clone(), || split(Some(HairlineStyle::new())));
        let before = first;
        let _ = sole(
            &before,
            openapp_style::defaults::handle(&base),
            "stock gutter ink",
        );
        m.theme.set(moved.clone());
        let after = m.frame();
        let _ = sole(
            &after,
            openapp_style::defaults::handle(&moved),
            "gutter ink after the role moved",
        );
    });
}

#[test]
fn split_view_gutter_thickness_signal_recarves_the_regions() {
    on_main(|| {
        let thickness = Signal::new(2.0f32);
        let t = thickness.clone();
        let (mut m, first) = Mounted::new(0x4A_13, Theme::light(), move || {
            split(Some(HairlineStyle::new().color(RED).thickness(t)))
        });
        let before = first;
        assert!(close(sole(&before, RED, "gutter").size.width, 2.0));
        thickness.set(8.0);
        let after = m.frame();
        let gutter = sole(&after, RED, "gutter after");
        let trail = sole(&after, BLUE, "trailing after");
        assert!(
            close(gutter.size.width, 8.0),
            "gutter repainted 8 px; {gutter:?}"
        );
        assert!(
            close(trail.origin.x, gutter.origin.x + 8.0),
            "the trailing region must be re-carved after the 8 px gutter \
             (a relayout, not only a repaint); gutter {gutter:?}, trailing {trail:?}"
        );
    });
}

#[test]
fn split_view_gutter_inset_trims_the_ink_along_the_seam() {
    on_main(|| {
        let (_m, first) = Mounted::new(0x4A_14, Theme::light(), || {
            split(Some(
                HairlineStyle::new().color(RED).thickness(4.0).inset(10.0),
            ))
        });
        let p = first;
        let gutter = sole(&p, RED, "gutter");
        let trail = sole(&p, BLUE, "trailing");
        assert!(
            close(gutter.origin.y, 10.0) && close(gutter.size.height, VIEW.height - 20.0),
            "the seam is vertical: inset trims its top and bottom; {gutter:?}"
        );
        assert!(
            close(gutter.size.width, 4.0) && close(trail.origin.x, gutter.origin.x + 4.0),
            "the carved band keeps the full thickness; {gutter:?} {trail:?}"
        );
    });
}

#[test]
fn splitter_gutters_honor_the_part() {
    on_main(|| {
        let (_m, first) = Mounted::new(0x4A_20, Theme::light(), || {
            Box::new(
                splitter(vec![
                    container().background(Paint::Solid(GREEN)),
                    container().background(Paint::Solid(BLUE)),
                    container().background(Paint::Solid(TEAL)),
                ])
                .divider_style(HairlineStyle::new().color(RED).thickness(3.0).inset(5.0)),
            )
        });
        let p = first;
        let gutters = fills_of(&p, RED);
        assert_eq!(gutters.len(), 2, "N−1 = 2 gutters; fills = {:?}", fills(&p));
        for g in &gutters {
            assert!(
                close(g.size.width, 3.0)
                    && close(g.origin.y, 5.0)
                    && close(g.size.height, VIEW.height - 10.0),
                "each gutter is 3 px wide, trimmed 5 px at both ends of its seam; {g:?}"
            );
        }
        // No part: no gutters at all.
        let (_m, first) = Mounted::new(0x4A_21, Theme::light(), || {
            Box::new(splitter(vec![
                container().background(Paint::Solid(GREEN)),
                container().background(Paint::Solid(BLUE)),
            ]))
        });
        let p = first;
        let lead = sole(&p, GREEN, "leading");
        let trail = sole(&p, BLUE, "trailing");
        assert!(
            close(lead.origin.x + lead.size.width, trail.origin.x),
            "abutting without a part"
        );
    });
}

/// The Splitter's live connected-tree subscription site is
/// `taffy_style_contribution` (its `layout` is not invoked): a thickness
/// signal must re-carve the panes there, not only repaint the gutter ink.
#[test]
fn splitter_gutter_thickness_signal_recarves_the_panes() {
    on_main(|| {
        let thickness = Signal::new(2.0f32);
        let t = thickness.clone();
        let (mut m, first) = Mounted::new(0x4A_22, Theme::light(), move || {
            Box::new(
                splitter(vec![
                    container().background(Paint::Solid(GREEN)),
                    container().background(Paint::Solid(BLUE)),
                ])
                .divider_style(HairlineStyle::new().color(RED).thickness(t)),
            )
        });
        assert!(close(sole(&first, RED, "gutter").size.width, 2.0));
        thickness.set(10.0);
        let after = m.frame();
        let gutter = sole(&after, RED, "gutter after");
        let trail = sole(&after, BLUE, "trailing after");
        assert!(
            close(gutter.size.width, 10.0),
            "gutter repainted 10 px; {gutter:?}"
        );
        assert!(
            close(trail.origin.x, gutter.origin.x + 10.0),
            "the trailing pane must be re-carved after the 10 px gutter; \
             gutter {gutter:?}, trailing {trail:?}"
        );
    });
}

// ─── Menu separator ─────────────────────────────────────────────────────────

#[test]
fn menu_separator_stock_ink_follows_on_background() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let menu = || -> Box<dyn Widget> {
            Box::new(Menu::new(vec![
                MenuItem::item(
                    "One",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.p4_1.hairline_parts_widgets.rs:487",
                    openapp_signals::Event::new(),
                ),
                MenuItem::separator(),
                MenuItem::item(
                    "Two",
                    None,
                    "u48.fixture.crates.openapp-widgets.tests.p4_1.hairline_parts_widgets.rs:489",
                    openapp_signals::Event::new(),
                ),
            ]))
        };
        let base = Theme::light();
        let moved = light_with_on_background(Color::rgb(0x2E, 0x7D, 0x32));
        let (mut m, first) = Mounted::new(0x4A_30, base.clone(), menu);
        let before = first;
        let stock = openapp_style::defaults::rule(&base);
        assert!(
            !fills_of(&before, stock).is_empty(),
            "the menu separator paints defaults::rule(theme); fills = {:?}",
            fills(&before)
        );
        m.theme.set(moved.clone());
        let after = m.frame();
        assert!(
            !fills_of(&after, openapp_style::defaults::rule(&moved)).is_empty(),
            "moving ONLY on_background moves the separator ink; fills = {:?}",
            fills(&after)
        );
    });
}

/// The kind is the argument of every rule part builder (the structural half of
/// the card: no bespoke bag or informal builder can come back without failing
/// to compile here).
#[test]
fn every_rule_part_builder_takes_the_hairline_kind() {
    fn only_hairline(s: HairlineStyle) -> HairlineStyle {
        s
    }
    on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            let _ = divider().rule_style(only_hairline(HairlineStyle::new()));
            let _ = Splitter::new_boxed(vec![
                (container()).into_boxed_widget(),
                (container()).into_boxed_widget(),
            ])
            .divider_style(only_hairline(HairlineStyle::new()));
            let _ = splitter(vec![container(), container()])
                .divider_style(only_hairline(HairlineStyle::new()));
            let _ = openapp_widgets::rich_doc_area()
                .block_outline_style(only_hairline(HairlineStyle::new()));
        });
    });
}
