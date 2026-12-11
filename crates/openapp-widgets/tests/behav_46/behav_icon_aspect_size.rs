//! ===========================================================================
//! **An icon's size is ONE engine-derived box with the glyph's aspect ratio.**
//! ===========================================================================
//!
//! Card `icon-aspect-size`. The icon widget had two size APIs — its own
//! `.size(w, h)` and the `Sizable` `.width(..)` / `.height(..)` every widget
//! shares — and neither derived the missing axis: `.width(96)` on a 2:1 glyph
//! laid out a 96-wide box at the INTRINSIC height, so the paint-time fit shrank
//! the glyph to half the declared width. Now `Sizable` is the one API, the
//! icon's `layout_style()` carries its intrinsic aspect ratio to the layout
//! engine (`LayoutStyle::aspect_ratio` → taffy), and the engine derives the
//! missing axis — for a width, a height, a percent of the parent, and a parent
//! narrower than the glyph (which the glyph never overflows). Paint fits the
//! solved box.
//!
//! Observed through the real pipeline (`WidgetApp` → `HeadlessHarness`): the
//! icon's committed layout box, and the painted glyph's ink box (the fixture
//! is a full-bleed 2:1 rectangle in a sentinel ink, so its ink box IS the
//! glyph's draw box). Parents align their children to the start so no
//! cross-axis stretch hides the engine's answer.
//!
//! RED before the card: width-only / height-only / percent resolve the missing
//! axis to the intrinsic extent (box 96×24 for `.width(96)`; ink 48×24), and a
//! parent narrower than the glyph is overflowed (row) or given a box taller
//! than the glyph (column).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size};
use openapp_layout::AlignItems;
use openapp_paint::{Color, Icon as IconResource};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Dimension, Theme};
use openapp_widget::{Runtime, Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{column, container, icon, row};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 200.0,
};

/// Sentinel ink the glyph inherits from its parent.
const X: Color = Color::rgb(0x12, 0xB4, 0x5A);

/// A monochrome 48×24 (2:1) glyph that fills its whole box.
const GLYPH_2_1: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24" viewBox="0 0 48 24">
  <rect x="0" y="0" width="48" height="24" fill="currentColor"/>
</svg>"##;

/// A named widget constructor.
type WidgetCtor = fn() -> Box<dyn Widget>;

fn glyph() -> IconResource {
    IconResource::template(GLYPH_2_1).expect("parse 2:1 glyph fixture")
}

fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(container().color(X).body(build())))
        .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Depth-first: the first live widget whose `type_name()` is `type_name`.
fn bounds_of(h: &HeadlessHarness<WidgetApp>, type_name: &str) -> Rect {
    let id = {
        let rt: &Runtime = h.app().runtime(WindowId::MAIN).expect("main runtime");
        let arena = rt.arena();
        let mut stack = vec![rt.root().expect("runtime has a root")];
        let mut found = None;
        while let Some(id) = stack.pop() {
            if let Some(w) = arena.get(id) {
                if w.type_name() == type_name {
                    found = Some(id);
                    break;
                }
                let mut ch = Vec::new();
                w.children(&mut ch);
                stack.extend(ch);
            }
        }
        found.unwrap_or_else(|| panic!("no `{type_name}` in the live arena"))
    };
    h.widget_bounds(id).expect("committed bounds")
}

/// The painted glyph's ink box in LOGICAL px (fully-covered sentinel pixels).
fn ink_box(h: &mut HeadlessHarness<WidgetApp>) -> Rect {
    let (pw, _) = h.physical_size();
    let sf = pw as f32 / WIN.width;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for (i, p) in h.framebuffer_rgba().chunks_exact(4).enumerate() {
        if p[0].abs_diff(X.r()) <= 2 && p[1].abs_diff(X.g()) <= 2 && p[2].abs_diff(X.b()) <= 2 {
            let (x, y) = (i as u32 % pw, i as u32 / pw);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    assert!(x0 <= x1, "the glyph painted no sentinel ink at all");
    Rect {
        origin: openapp_geo::Point::new(x0 as f32 / sf, y0 as f32 / sf),
        size: Size {
            width: (x1 - x0 + 1) as f32 / sf,
            height: (y1 - y0 + 1) as f32 / sf,
        },
    }
}

/// Logical-px tolerance: one edge pixel of anti-aliasing per side.
const TOL: f32 = 1.0;

fn assert_size(what: &str, got: Size, want: Size) {
    assert!(
        (got.width - want.width).abs() <= TOL && (got.height - want.height).abs() <= TOL,
        "{what}: expected {}×{}, got {}×{}",
        want.width,
        want.height,
        got.width,
        got.height
    );
}

fn size(width: f32, height: f32) -> Size {
    Size { width, height }
}

/// `.width(96)` on a 2:1 glyph: the engine derives a 48 height.
#[test]
fn width_only_derives_the_height() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(
                column()
                    .align(AlignItems::Start)
                    .child(icon(glyph()).width(96.0)),
            )
        });
        assert_size(
            "width-only box",
            bounds_of(&h, "Icon").size,
            size(96.0, 48.0),
        );
        assert_size("width-only glyph", ink_box(&mut h).size, size(96.0, 48.0));
    });
}

/// `.height(48)` on a 2:1 glyph: the engine derives a 96 width.
#[test]
fn height_only_derives_the_width() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(
                row()
                    .align(AlignItems::Start)
                    .child(icon(glyph()).height(48.0)),
            )
        });
        assert_size(
            "height-only box",
            bounds_of(&h, "Icon").size,
            size(96.0, 48.0),
        );
        assert_size("height-only glyph", ink_box(&mut h).size, size(96.0, 48.0));
    });
}

/// Both axes declared: the declared box wins, the glyph fits it (centred,
/// undistorted).
#[test]
fn both_axes_declared_the_box_wins_and_the_glyph_fits() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(
                row()
                    .align(AlignItems::Start)
                    .child(icon(glyph()).width(96.0).height(96.0)),
            )
        });
        let b = bounds_of(&h, "Icon");
        assert_size("both-axes box", b.size, size(96.0, 96.0));
        let ink = ink_box(&mut h);
        assert_size("both-axes glyph", ink.size, size(96.0, 48.0));
        let centre = |r: Rect| r.origin.y + r.size.height * 0.5;
        assert!(
            (centre(ink) - centre(b)).abs() <= TOL,
            "the fitted glyph is centred in its box: ink {ink:?}, box {b:?}"
        );
    });
}

/// A percent width resolves against the parent, then derives the height.
#[test]
fn percent_width_derives_the_height() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(
                column()
                    .align(AlignItems::Start)
                    .width(200.0)
                    .child(icon(glyph()).width(Dimension::Percent(0.5))),
            )
        });
        assert_size(
            "percent-width box",
            bounds_of(&h, "Icon").size,
            size(100.0, 50.0),
        );
        assert_size(
            "percent-width glyph",
            ink_box(&mut h).size,
            size(100.0, 50.0),
        );
    });
}

/// A percent height resolves against the parent, then derives the width.
#[test]
fn percent_height_derives_the_width() {
    on_main(|| {
        let mut h = mount(|| {
            Box::new(
                row()
                    .align(AlignItems::Start)
                    .height(120.0)
                    .child(icon(glyph()).height(Dimension::Percent(0.5))),
            )
        });
        assert_size(
            "percent-height box",
            bounds_of(&h, "Icon").size,
            size(120.0, 60.0),
        );
        assert_size(
            "percent-height glyph",
            ink_box(&mut h).size,
            size(120.0, 60.0),
        );
    });
}

/// A parent narrower than the glyph: the icon takes the parent's width and the
/// height its ratio gives — on a row's main axis and a column's cross axis. It
/// never overflows, and its box is the glyph's box (no dead band).
#[test]
fn a_constrained_parent_is_never_overflowed() {
    on_main(|| {
        let arms: [(&str, WidgetCtor); 2] = [
            ("Row", || {
                Box::new(
                    row()
                        .align(AlignItems::Start)
                        .width(24.0)
                        .child(icon(glyph())),
                )
            }),
            ("Column", || {
                Box::new(
                    column()
                        .align(AlignItems::Start)
                        .width(24.0)
                        .child(icon(glyph())),
                )
            }),
        ];
        for (parent, build) in arms {
            let mut h = mount(build);
            let p = bounds_of(&h, parent);
            let b = bounds_of(&h, "Icon");
            assert!(
                b.origin.x + b.size.width <= p.origin.x + p.size.width + TOL,
                "in a 24-wide {parent} the 48-wide glyph's box overflows: box {b:?}, parent {p:?}"
            );
            assert_size(
                &format!("box in a 24-wide {parent}"),
                b.size,
                size(24.0, 12.0),
            );
            assert_size(
                &format!("glyph in a 24-wide {parent}"),
                ink_box(&mut h).size,
                size(24.0, 12.0),
            );
        }
    });
}

/// No size at all: the intrinsic size, box and glyph.
#[test]
fn unsized_takes_the_intrinsic_size() {
    on_main(|| {
        let mut h = mount(|| Box::new(row().align(AlignItems::Start).child(icon(glyph()))));
        assert_size("unsized box", bounds_of(&h, "Icon").size, size(48.0, 24.0));
        assert_size("unsized glyph", ink_box(&mut h).size, size(48.0, 24.0));
    });
}
