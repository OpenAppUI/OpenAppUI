//! **owner-look — the range controls are accent-coloured.**
//!
//! `docs/build/style-axes/owner-look.md` §3 (owner ruling). The ProgressBar
//! fill and the RangeSlider fill + thumbs default to the `primary` role, as
//! the Slider's already do — never the inherited text ink. Part overrides
//! still win (`progress_parts_behavior`).
//!
//! Real mounts (a `Runtime` with a theme signal, real layout, real paint into
//! a recording `MockPainter`; thumbs through its `circles` side-channel). The
//! window's `primary` moves AND the declaring host carries an unrelated
//! `.color(..)`; then a `with_theme` scope moves `primary` for the subtree.
//!
//! AP#18: a control reverting to the cascaded foreground re-REDs its row.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{Runtime, Styled as _, Widget};
use openapp_widgets::{column, container, progress_bar, range_slider, slider, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

const VIEW: Size = Size {
    width: 320.0,
    height: 80.0,
};
const HOST_INK: Color = Color::rgb(0x10, 0x20, 0xE0);
const ROLE_PRIMARY: Color = Color::rgb(0x00, 0x7A, 0x6E);
const SCOPE_PRIMARY: Color = Color::rgb(0x8A, 0x2B, 0xB0);

fn rgb(c: Color) -> u32 {
    (u32::from(c.r()) << 16) | (u32::from(c.g()) << 8) | u32::from(c.b())
}

/// Every solid fill (rects, rounded rects and circles) of the mount's frames.
fn painted(theme: Theme, build: fn() -> Box<dyn Widget>) -> (Vec<Color>, Vec<Color>) {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme));
    let root = rt.scope_run(build);
    let (id, _h) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let (mut boxes, mut discs) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        SignalRuntime::flush();
        let mut p = MockPainter::new();
        rt.tick(&[], VIEW, &mut p as &mut dyn Painter);
        boxes.extend(p.calls.iter().filter_map(|c| match c {
            PaintCall::FillRect { paint, .. } | PaintCall::FillRrect { paint, .. } => {
                paint_solid_color(paint)
            }
            _ => None,
        }));
        discs.extend(p.circles.iter().filter_map(|c| paint_solid_color(&c.paint)));
        // Range primary discs use the shared rounded-rectangle surface. This
        // fixture's 16px thumbs are distinct from its 4px track capsules.
        discs.extend(p.calls.iter().filter_map(|call| match call {
            PaintCall::FillRrect {
                rect,
                radius,
                paint,
            } if rect.size
                == (Size {
                    width: 16.0,
                    height: 16.0,
                })
                && *radius == 8.0 =>
            {
                paint_solid_color(paint)
            }
            _ => None,
        }));
    }
    (boxes, discs)
}

struct Case {
    name: &'static str,
    host: fn() -> Box<dyn Widget>,
    scoped: fn() -> Box<dyn Widget>,
    /// Whether the control paints thumbs (discs) that must also be `primary`.
    thumbs: bool,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "ProgressBar fill",
            host: || {
                Box::new(
                    container()
                        .color(HOST_INK)
                        .body(progress_bar(Signal::new(0.5))),
                )
            },
            scoped: || {
                Box::new(with_theme(
                    ThemeSpec::light().with_primary(SCOPE_PRIMARY),
                    column().child(progress_bar(Signal::new(0.5))),
                ))
            },
            thumbs: false,
        },
        Case {
            name: "RangeSlider fill + thumbs",
            host: || {
                Box::new(
                    container()
                        .color(HOST_INK)
                        .body(range_slider(Signal::new((0.2, 0.7)))),
                )
            },
            scoped: || {
                Box::new(with_theme(
                    ThemeSpec::light().with_primary(SCOPE_PRIMARY),
                    column().child(range_slider(Signal::new((0.2, 0.7)))),
                ))
            },
            thumbs: true,
        },
        Case {
            name: "Slider fill + thumb (the reference)",
            host: || Box::new(container().color(HOST_INK).body(slider(Signal::new(0.5)))),
            scoped: || {
                Box::new(with_theme(
                    ThemeSpec::light().with_primary(SCOPE_PRIMARY),
                    column().child(slider(Signal::new(0.5))),
                ))
            },
            thumbs: true,
        },
    ]
}

fn verdict(
    offenders: &mut Vec<String>,
    name: &str,
    want: Color,
    boxes: &[Color],
    discs: &[Color],
    thumbs: bool,
) {
    if !boxes.iter().any(|c| rgb(*c) == rgb(want)) {
        offenders.push(format!(
            "{name}: no fill in `primary` #{:06X}; fills = {:06X?}",
            rgb(want),
            boxes.iter().map(|c| rgb(*c)).collect::<Vec<_>>()
        ));
    }
    if thumbs && !discs.iter().any(|c| rgb(*c) == rgb(want)) {
        offenders.push(format!(
            "{name}: no thumb in `primary` #{:06X}; thumbs = {:06X?}",
            rgb(want),
            discs.iter().map(|c| rgb(*c)).collect::<Vec<_>>()
        ));
    }
    if boxes.iter().chain(discs).any(|c| rgb(*c) == rgb(HOST_INK)) {
        offenders.push(format!(
            "{name}: paints the host's inherited ink #{:06X}",
            rgb(HOST_INK)
        ));
    }
}

#[test]
fn range_controls_default_to_the_primary_role() {
    on_main(|| {
        let mut theme = Theme::light();
        theme.primary = ROLE_PRIMARY;
        let mut offenders = Vec::new();
        for case in cases() {
            let (boxes, discs) = painted(theme.clone(), case.host);
            verdict(
                &mut offenders,
                case.name,
                ROLE_PRIMARY,
                &boxes,
                &discs,
                case.thumbs,
            );
        }
        assert!(
            offenders.is_empty(),
            "owner-look: range controls are accent-coloured:\n  {}",
            offenders.join("\n  ")
        );
    });
}

#[test]
fn range_controls_follow_a_with_theme_primary() {
    on_main(|| {
        let mut offenders = Vec::new();
        for case in cases() {
            let (boxes, discs) = painted(Theme::light(), case.scoped);
            let mut o = Vec::new();
            verdict(
                &mut o,
                case.name,
                SCOPE_PRIMARY,
                &boxes,
                &discs,
                case.thumbs,
            );
            offenders.extend(o.into_iter().filter(|m| !m.contains("inherited ink")));
        }
        assert!(
            offenders.is_empty(),
            "owner-look: range controls follow a with_theme scope's primary:\n  {}",
            offenders.join("\n  ")
        );
    });
}
