//! **owner-look — every severity pill has a visible boundary, and the toast's
//! kind strip sits inside its pill.**
//!
//! `docs/build/style-axes/owner-look.md` §2. Some severity FILLS fail 3:1
//! against the ground (light success 2.0, light warning 1.9, dark / graphite
//! info 1.1–1.6); the fills do not move — the pill gets a 1 px border in
//! `defaults::border(theme)` as a part default. Pinned for every severity of
//! the Toast, the NotificationBanner and the Badge in every stock theme: the
//! pill's stroked boundary, composited, clears 3:1 against the background AND
//! the surface.
//!
//! The toast's 4 px kind strip was painted flush on the pill's left edge, in
//! the role's ink, over the rounded corners — white on a white page for the
//! error / info kinds. It must sit INSIDE the pill.
//!
//! Recorded paint (a `MockPainter`) of real widgets under each stock theme.
//!
//! AP#18: dropping a pill's default border re-REDs its rows.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::Signal;

use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{notification_banner, Badge, Severity, Toast, ToastQueue};

#[allow(unused_imports)]
use crate::common;
use common::on_main;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;

const VIEW: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 800.0,
        height: 600.0,
    },
};

fn stock() -> Vec<(&'static str, Theme)> {
    vec![
        ("light", Theme::light()),
        ("dark", Theme::dark()),
        ("devtools_graphite", Theme::devtools_graphite()),
    ]
}

fn over(src: Color, ground: Color) -> Color {
    let a = f32::from(src.a()) / 255.0;
    let ch = |s: u8, g: u8| (f32::from(s) * a + f32::from(g) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(src.r(), ground.r()),
        ch(src.g(), ground.g()),
        ch(src.b(), ground.b()),
    )
}

/// The largest stroked rounded rect — the pill's boundary.
fn boundary(p: &MockPainter) -> Option<(Rect, Color)> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::StrokeRrect { rect, paint, .. } => {
                paint_solid_color(paint).map(|col| (*rect, col))
            }
            _ => None,
        })
        .max_by(|a, b| {
            (a.0.size.width * a.0.size.height).total_cmp(&(b.0.size.width * b.0.size.height))
        })
}

/// Paint a widget directly under `theme` (the app theme a PaintCtx seeds).
fn paint_leaf(theme: &Theme, widget: &dyn Renderable, size: Size) -> MockPainter {
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            ComputedStyle::from_theme(theme),
            1.0,
            id,
            &arena,
        );
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        widget.paint(
            &mut ctx,
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(10.0, 10.0),
                size,
            },
        );
    }
    painter
}

fn paint_toast(theme: &Theme, toast: Toast) -> MockPainter {
    openapp_widget::animation::set_reduce_motion_for_test(true);
    let queue = ToastQueue::new();
    queue.push_at(toast, Instant::now());
    let mut fixture = toast_fixture::ToastFixture::new(
        queue,
        openapp_geo::Rect::new(
            VIEW.origin.x,
            VIEW.origin.y,
            VIEW.size.width,
            VIEW.size.height,
        ),
        theme,
    );
    // The ordinary row owns its animation after the real geometry-only mount.
    // This stable appearance fixture retains its original 400ms rest sample.
    fixture.advance_animation(Duration::from_millis(400));
    let mut painter = MockPainter::new();
    fixture.draw(&mut painter);
    painter
}

fn paint_banner(theme: &Theme, level: Severity) -> MockPainter {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme.clone()));
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        Box::new(
            notification_banner("Severity banner")
                .level(level)
                .visible(Signal::new(true)),
        )
    });
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let _ = rt.advance_animations(Duration::from_millis(600));
    let mut last = MockPainter::new();
    for _ in 0..3 {
        let mut p = MockPainter::new();
        rt.tick(
            &[],
            Size {
                width: 480.0,
                height: 120.0,
            },
            &mut p as &mut dyn Painter,
        );
        if p.calls
            .iter()
            .any(|c| matches!(c, PaintCall::FillRrect { .. }))
        {
            last = p;
        }
    }
    last
}

const SEVERITIES: [Severity; 4] = [
    Severity::Info,
    Severity::Success,
    Severity::Warning,
    Severity::Error,
];

fn toast_of(s: Severity) -> Toast {
    match s {
        Severity::Info => Toast::info("Info"),
        Severity::Success => Toast::success("Saved"),
        Severity::Warning => Toast::warning("Careful"),
        _ => Toast::error("Failed"),
    }
}

fn check(offenders: &mut Vec<String>, what: String, theme: &Theme, p: &MockPainter) {
    let Some((_, c)) = boundary(p) else {
        offenders.push(format!("{what}: the pill has NO stroked boundary"));
        return;
    };
    for (ground_name, ground) in [("background", theme.background), ("surface", theme.surface)] {
        let ratio = (over(c, ground)).contrast_against(ground);
        if ratio < 3.0 {
            offenders.push(format!(
                "{what}: boundary {c:?} on the {ground_name} is {ratio:.2}:1 (< 3)"
            ));
        }
    }
}

#[test]
fn every_severity_pill_boundary_clears_3_to_1_in_every_stock_theme() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (theme_name, theme) in stock() {
            for s in SEVERITIES {
                let toast = paint_toast(&theme, toast_of(s));
                check(
                    &mut offenders,
                    format!("{theme_name} Toast {s:?}"),
                    &theme,
                    &toast,
                );
                let banner = paint_banner(&theme, s);
                check(
                    &mut offenders,
                    format!("{theme_name} NotificationBanner {s:?}"),
                    &theme,
                    &banner,
                );
                let badge = Badge::count(5u32).severity(s);
                let size = badge.intrinsic_size();
                let badge = paint_leaf(&theme, &badge, size);
                check(
                    &mut offenders,
                    format!("{theme_name} Badge {s:?}"),
                    &theme,
                    &badge,
                );
            }
        }
        assert!(
            offenders.is_empty(),
            "owner-look: every severity pill needs a boundary >= 3:1 on the \
             background AND the surface (a `defaults::border` part default):\n  {}",
            offenders.join("\n  ")
        );
    });
}

#[test]
fn the_toast_kind_strip_sits_inside_its_pill() {
    on_main(|| {
        let theme = Theme::light();
        for s in SEVERITIES {
            let p = paint_toast(&theme, toast_of(s));
            let fills: Vec<(Rect, Color)> = p
                .calls
                .iter()
                .filter_map(|c| match c {
                    PaintCall::FillRect { rect, paint }
                    | PaintCall::FillRrect { rect, paint, .. } => {
                        paint_solid_color(paint).map(|col| (*rect, col))
                    }
                    _ => None,
                })
                .collect();
            let pill = fills
                .iter()
                .max_by(|a, b| {
                    (a.0.size.width * a.0.size.height)
                        .total_cmp(&(b.0.size.width * b.0.size.height))
                })
                .map(|(r, _)| *r)
                .expect("the toast paints its pill");
            let strip = fills
                .iter()
                .find(|(r, _)| r.size.width <= 4.01 && r.size.height > 8.0)
                .map(|(r, _)| *r)
                .unwrap_or_else(|| panic!("{s:?}: no kind strip; fills = {fills:?}"));
            let inset = 2.0;
            assert!(
                strip.origin.x >= pill.origin.x + inset
                    && strip.origin.y >= pill.origin.y + inset
                    && strip.origin.y + strip.size.height
                        <= pill.origin.y + pill.size.height - inset,
                "{s:?}: the kind strip {strip:?} must sit INSIDE the pill {pill:?} \
                 (>= {inset} px from its edges) — flush on the edge it paints over \
                 the rounded corners, the role ink on the page"
            );
        }
    });
}
