//! **`MenuButton` icon-trigger behavioral witnesses — `MenuButton::icon`
//! (leading glyph + label) and `MenuButton::icon_only` (glyph, no label).**
//!
//! The gap this closes: `MenuButton`'s trigger painted ONLY a text label, so
//! an icon-first toolbar (CoWriter-on-OpenApp's "List" control — an icon +
//! dropdown arrow beside icon-only Bold/Italic/Underline toggles) had to fall
//! back to a text "List" trigger that read inconsistently. `MenuButton::icon`
//! / `MenuButton::icon_only` render an [`openapp_paint::Icon`] on the trigger,
//! mirroring [`ToggleButton::icon`].
//!
//! Each test drives the REAL production paint / layout / accessibility path and
//! asserts band-aid-immune downstream observables:
//!
//! 1. **Icon paints (real Skia pixels):** a `.icon(red_glyph)` trigger, painted
//!    through the genuine `Renderable::paint` into a real Skia surface, records
//!    RED-tinted pixels within the trigger bounds; a label-only trigger records
//!    NONE (the icon arm is fully short-circuited when the icon is `None`).
//! 2. **Leading placement (mock `DrawParagraph` origin):** the label's painted
//!    origin shifts RIGHT by `icon_box + gap` when the leading icon is present
//!    vs absent — the glyph occupies the leading slot, the label follows.
//! 3. **Icon-only draws NO label:** an `.icon_only(glyph)` trigger records a RED
//!    glyph (pixels) but ZERO `DrawParagraph` calls — the text label is fully
//!    suppressed.
//! 4. **AT name still resolves:** `accessibility()` names an icon-only trigger
//!    from the `MenuDef` label by default, from an in-house glyph's semantic
//!    name when the label is empty, and from an explicit `.accessibility_label`
//!    override when set — so an icon-only trigger is never an unnamed control.
//!
//! # AP#18 revert-replay
//!
//! - Revert the `draw_content` icon arm (drop the `draw_image` call) → test 1/3
//!   record no RED pixels.
//! - Revert the label right-shift (`label_x = content_x + icon_box + gap`) →
//!   test 2 re-REDs (the label no longer moves for the icon).
//! - Revert the `hide_label` label-suppression in `draw_content` → test 3 re-REDs
//!   (a `DrawParagraph` reappears for the empty/hidden label).
//! - Revert the `icon.semantic_name()` fold in `accessibility()` → test 4's
//!   empty-label case re-REDs.
//!
//! Run (single named target only):
//! ```text
//! export CARGO_TARGET_DIR=/tmp/menubtn-icon-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_menu_button_icon_trigger
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Color, Icon as IconResource};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::Widget;
use openapp_widgets::Accessible as _;
use openapp_widgets::{menu_button, MenuButton};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

/// A single solid filled rect over a 100×100 viewBox — a known block shape so
/// the icon's painted bbox is a solid RED region once `.tint(RED)` masks the
/// authored fill (unambiguous against the light trigger surface + dark label).
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 80;

/// A fresh RED-tinted icon RESOURCE, optionally carrying an in-house glyph's
/// baked-in semantic name (the `owned_icon` path threads this from
/// `OpenIcon::accessible_name`; here we set it directly so the test needs no
/// `openapp-icons` dependency).
fn red_icon(semantic_name: Option<&str>) -> IconResource {
    let icon = IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00));
    match semantic_name {
        Some(n) => icon.with_semantic_name(n),
        None => icon,
    }
}

/// A minimal File-menu-shaped def (one enabled action) with the given trigger
/// label — the trigger's default accessible name / label source.
fn def(label: &str) -> MenuDef {
    MenuDef::new(label, vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_button_icon_trigger.rs:87", openapp_signals::Event::new())])
}

/// Solve the trigger's REAL `Renderable::layout` (incl. the icon intrinsic-width
/// reservation) against a loose constraint, anchored at a fixed offset. Uses the
/// production size, not a hand-picked rect, so the "within bounds" assertions
/// test the shipped geometry.
fn resolve_bounds(
    w: impl FnOnce() -> MenuButton,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let size = openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: SURFACE_W as f32,
            height: SURFACE_H as f32,
        },
    })
    .size(w);
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(12.0, 12.0),
        size,
    }
}

/// Paint `w` through its REAL production `Renderable::paint` into a fresh
/// transparent Skia surface at scale 1.0, returning the drained surface.
fn render(
    w: &MenuButton,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> skia_safe::Surface {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use openapp_paint::{Paint, Painter};
    use openapp_widget::WidgetArena;

    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    // Clear transparent so any non-zero alpha is exactly a pixel the widget
    // painted — an unambiguous readback.
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(0, 0, 0, 0));

    let mut painter = build_test_painter(surface);
    // Touch the painter once so its trace counters initialise before the widget
    // paint body runs (mirrors behav_p62's harness).
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 0.0,
                height: 0.0,
            },
        },
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );

    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(&mut painter, &theme, 1.0, widget_id, &arena);

    openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);

    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Canonical platform-independent RGBA8888/Unpremul readback of the whole
/// surface (`[R,G,B,A]` per pixel regardless of the native kN32 byte order).
fn read_surface(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let info = skia_safe::ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Unpremul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut buf = vec![0u8; (SURFACE_H as usize) * row_bytes];
    let ok = surface.read_pixels(&info, &mut buf, row_bytes, (0, 0));
    assert!(ok, "whole-surface read_pixels failed");
    buf
}

/// Horizontal bounding box `(min_x, max_x)` of every pixel matching `pred`, or
/// `None` when no pixel matches.
fn x_extent(buf: &[u8], pred: impl Fn(u8, u8, u8, u8) -> bool) -> Option<(i32, i32)> {
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut min_x = i32::MAX;
    let mut max_x = -1;
    for y in 0..SURFACE_H {
        for x in 0..SURFACE_W {
            let i = (y as usize) * row_bytes + (x as usize) * 4;
            let (r, g, b, a) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
            if pred(r, g, b, a) {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
    }
    (max_x >= 0).then_some((min_x, max_x))
}

/// RED-dominant opaque pixel = the tinted icon glyph.
fn is_icon_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

/// The last recorded `DrawParagraph` origin.x (the trigger's label origin), or
/// `None` if the trigger drew no label paragraph.
fn label_origin_x(
    mb: &MenuButton,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Option<f32> {
    let mock = paint_into_mock(mb, bounds);
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { origin, .. } => Some(origin.x),
            _ => None,
        })
        .next_back()
}

// ─── (1) Icon paints (real Skia pixels) + additive-only ───────────────────────

#[test]
fn icon_trigger_paints_glyph_within_bounds_and_label_only_paints_none() {
    on_main(|| {
        let with_icon_build = || menu_button(def("File")).icon(red_icon(None));
        let with_icon = with_icon_build();
        let bounds = resolve_bounds(with_icon_build);
        let mut surf = render(&with_icon, bounds);
        let buf = read_surface(&mut surf);

        let (icon_min, icon_max) = x_extent(&buf, is_icon_red).expect(
            "MenuButton::icon — the tinted leading glyph must paint RED pixels through the \
             production paint body (revert the `draw_content` icon arm and this records none).",
        );
        let left = bounds.origin.x as i32;
        let right = (bounds.origin.x + bounds.size.width).ceil() as i32;
        assert!(
            icon_min >= left - 1 && icon_max <= right + 1,
            "MenuButton::icon — glyph x-extent ({icon_min}..{icon_max}) must fall within the \
             trigger bounds ({left}..{right}); the intrinsic width must reserve the glyph box."
        );

        // Additive-only: a label-only trigger records NO red pixels.
        let plain_build = || menu_button(def("File"));
        let plain = plain_build();
        let pb = resolve_bounds(plain_build);
        let mut surf_plain = render(&plain, pb);
        let buf_plain = read_surface(&mut surf_plain);
        assert!(
            x_extent(&buf_plain, is_icon_red).is_none(),
            "a label-only MenuButton must record NO icon pixels — the icon arm is fully \
             short-circuited when `icon` is `None`."
        );
    });
}

// ─── (2) Leading placement — the label shifts right for the glyph ─────────────

#[test]
fn icon_shifts_label_right_leading() {
    on_main(|| {
        // Same fixed bounds for both so the label origins are directly
        // comparable (the icon reserves leading space, the label follows).
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 160.0,
                height: 28.0,
            },
        };
        let with_icon = menu_button(def("File")).icon(red_icon(None));
        let plain = menu_button(def("File"));

        let x_with = label_origin_x(&with_icon, bounds)
            .expect("the with-icon trigger must still draw its label paragraph");
        let x_plain = label_origin_x(&plain, bounds)
            .expect("the label-only trigger must draw its label paragraph");

        assert!(
            x_with > x_plain + 4.0,
            "MenuButton::icon — the label origin must shift RIGHT by `icon_box + gap` when the \
             leading glyph is present (with-icon x={x_with}, label-only x={x_plain}); reverting \
             the `label_x` shift leaves the label at the unshifted origin."
        );
    });
}

// ─── (3) Icon-only paints the glyph but NO label ──────────────────────────────

#[test]
fn icon_only_paints_glyph_and_suppresses_label() {
    on_main(|| {
        let icon_only_build = || menu_button(def("List")).icon_only(red_icon(Some("List")));
        let icon_only = icon_only_build();

        // Pixels: the glyph paints.
        let bounds = resolve_bounds(icon_only_build);
        let mut surf = render(&icon_only, bounds);
        let buf = read_surface(&mut surf);
        assert!(
            x_extent(&buf, is_icon_red).is_some(),
            "MenuButton::icon_only — the glyph must still paint RED pixels."
        );

        // Mock: ZERO DrawParagraph calls — the text label is fully suppressed.
        let mock = paint_into_mock(&icon_only, bounds);
        let paragraphs = mock
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
            .count();
        assert_eq!(
            paragraphs, 0,
            "MenuButton::icon_only — an icon-only trigger must draw NO label paragraph \
             (got {paragraphs}); reverting the `hide_label` suppression re-adds a DrawParagraph."
        );
    });
}

// ─── (4) The accessible name still resolves for an icon-only trigger ──────────

#[test]
fn icon_only_accessible_name_resolves() {
    on_main(|| {
        let name_of = |mb: &MenuButton| -> Option<String> {
            mb.accessibility()
                .expect("MenuButton publishes an AT node")
                .name
        };

        // (a) Default: the MenuDef label names the icon-only trigger ("List").
        let from_label = menu_button(def("List")).icon_only(red_icon(Some("list-bullet")));
        assert_eq!(
            name_of(&from_label).as_deref(),
            Some("List"),
            "an icon-only trigger with a non-empty MenuDef label must announce that label."
        );

        // (b) Empty MenuDef label → the in-house glyph's semantic name names it.
        let from_glyph = menu_button(def("")).icon_only(red_icon(Some("Bulleted list")));
        assert_eq!(
            name_of(&from_glyph).as_deref(),
            Some("Bulleted list"),
            "an icon-only trigger over an EMPTY label must fall back to the glyph's baked-in \
             semantic name (revert the `icon.semantic_name()` fold and this re-REDs)."
        );

        // (c) Explicit `.accessibility_label(..)` always wins — on the PUBLISHED
        // node (w5-160: a declared name is folded in by the runtime).
        let overridden = crate::common::published_root_node(|| {
            menu_button(def("List"))
                .icon_only(red_icon(Some("list-bullet")))
                .accessibility_label("Insert list")
        })
        .expect("MenuButton publishes an AT node");
        assert_eq!(
            overridden.name.as_deref(),
            Some("Insert list"),
            "an explicit `.accessibility_label(..)` must override both the label and the glyph name."
        );
    });
}
