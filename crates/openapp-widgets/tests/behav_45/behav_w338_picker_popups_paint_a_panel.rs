//! **w3-38 — a popup that occludes the page paints ONE panel.**
//!
//! Found by openapp-65 while measuring w3-37: with the stock DatePicker's
//! calendar open, NOTHING was painted over the page — no floor, no frame — and
//! the stock ColorWell's popup (swatches, the "No colour" row, the SV plane)
//! floated on the page the same way. Dropdown and Combobox always painted
//! theirs. The same sweep found two more occluding bodies off the one panel
//! path: the Toolbar's overflow drawer (a bare column, no panel) and the
//! Breadcrumb's ellipsis list (a see-through surface fill, a square frame in
//! the control-border ink over a rounded fill, no override).
//!
//! Each leg opens the stock widget BY KEYBOARD (Tab to the trigger, then its
//! open keys) — the Toolbar's overflow chip has no keyboard path, so its leg
//! clicks the chip —
//! light and dark, at 1× and 2×, over a page ground no theme role produces,
//! with the trigger at the window's top-left (so the popup has room on every
//! side and ink outside its rect lands on visible ground), and reads the
//! committed popup rect `R` and the real pixels:
//!
//! - **(a) floor:** a band just inside `R`'s top edge (inside the frame, above
//!   any content) is the panel floor — the theme's `surface` — never the page
//!   ground;
//! - **(b) frame:** the pixel on `R`'s left edge is THE derived rule ink over
//!   that floor;
//! - **(c) containment:** `R` lies inside the viewport, and no popup ink lies
//!   right of or below `R` (every pixel there is still page ground).
//!
//! The Dropdown leg is the PRECONDITION: it has always painted its panel, so
//! it must pass (a)–(c) on the same harness — the arm is not vacuous.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    breadcrumb, button, color_well, column, container, date_picker, dropdown, row, toolbar,
    ButtonVariant, CalendarDate, CollapsePriority, Styled,
};

const WINDOW: Size = Size {
    width: 480.0,
    height: 560.0,
};

/// A page ground no stock theme role produces.
const GROUND: Color = Color::rgb(0x2E, 0x8B, 0x57);

#[derive(Clone, Copy, Debug)]
enum Kind {
    Dropdown,
    DatePicker,
    ColorWell,
    ToolbarOverflow,
    Breadcrumb,
}

impl Kind {
    /// The opener's type name: the widget whose rect the popup anchors to.
    fn opener(self) -> &'static str {
        match self {
            Kind::Dropdown => "Dropdown",
            Kind::DatePicker => "DatePicker",
            Kind::ColorWell => "ColorWell",
            Kind::ToolbarOverflow => "Toolbar",
            Kind::Breadcrumb => "Breadcrumb",
        }
    }

    /// The keys that open it after Tab focuses it; `None` = pointer only.
    fn open_keys(self) -> Option<&'static [Key]> {
        match self {
            Kind::Dropdown | Kind::DatePicker | Kind::ColorWell => Some(&[Key::Space]),
            // The cursor starts on the first chip; the ellipsis is next.
            Kind::Breadcrumb => Some(&[Key::ArrowRight, Key::Space]),
            Kind::ToolbarOverflow => None,
        }
    }
}

fn picker(kind: Kind) -> Box<dyn Widget> {
    match kind {
        Kind::Dropdown => Box::new(
            dropdown(Signal::new(0i32))
                .option(0, "Alpha")
                .option(1, "Bravo")
                .option(2, "Charlie"),
        ),
        Kind::DatePicker => Box::new(date_picker(Signal::new(Some(CalendarDate::from_ymd(
            2026, 4, 1,
        ))))),
        Kind::ColorWell => Box::new(color_well(Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0))))),
        // Seven buttons in a bar too narrow for them: the rest overflow into
        // the drawer.
        Kind::ToolbarOverflow => {
            let mut bar = toolbar()
                .collapse_priority(CollapsePriority::RightToLeft)
                .width(160.0);
            for label in ["A", "B", "C", "D", "E", "F", "G"] {
                bar = bar.child_with_popup_builder(
                    button(label).variant(ButtonVariant::Toolbar),
                    move || Box::new(button(label).variant(ButtonVariant::Toolbar)),
                );
            }
            Box::new(bar)
        }
        Kind::Breadcrumb => Box::new(
            breadcrumb(
                Signal::new(["a", "b", "c", "d"].map(String::from).to_vec()),
                |s: &String| s.clone(),
            )
            .collapse_threshold(2),
        ),
    }
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

/// `top` composited over the opaque `bottom` (sRGB, straight alpha).
fn over(top: Color, bottom: Color) -> [u8; 3] {
    let a = top.a() as f32 / 255.0;
    let mix = |t: u8, b: u8| (t as f32 * a + b as f32 * (1.0 - a)).round() as u8;
    [
        mix(top.r(), bottom.r()),
        mix(top.g(), bottom.g()),
        mix(top.b(), bottom.b()),
    ]
}

fn near(p: [u8; 3], q: [u8; 3], tol: u8) -> bool {
    p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= tol)
}

struct Opened {
    frame: Vec<u8>,
    width: u32,
    height: u32,
    scale: f32,
    rect: Rect,
    /// The opener's committed rect: its focus ring is opener ink, not popup
    /// ink, so the containment scan starts below it.
    trigger: Rect,
}

impl Opened {
    fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let px = ((x * self.scale).floor() as u32).min(self.width - 1);
        let py = ((y * self.scale).floor() as u32).min(self.height - 1);
        let o = (py as usize * self.width as usize + px as usize) * 4;
        [self.frame[o], self.frame[o + 1], self.frame[o + 2]]
    }
}

/// Mount `kind` at the window's top-left over [`GROUND`], open it by
/// keyboard, and read back the frame + the committed popup rect.
fn open(kind: Kind, theme: Theme, scale: f32) -> Opened {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            container()
                .background(Paint::Solid(GROUND))
                .body(column().child(row().child(picker(kind)))),
        )
    });
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    harness.env().set_system_theme(theme.clone());
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let opener = {
        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let id = *runtime
            .find(openapp_platform::query::Query::type_name(kind.opener()))
            .first()
            .expect("the opener is mounted");
        harness
            .widget_bounds(id)
            .expect("the opener has committed bounds")
    };
    match kind.open_keys() {
        Some(keys) => {
            let _ = harness.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 2;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert!(
                harness.focused_widget().is_some(),
                "[w3-38 {kind:?}] precondition: Tab focuses the opener"
            );
            for key in keys {
                let _ = harness.press_key(key.clone());
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
            }
        }
        None => {
            // The overflow chip at the bar's trailing edge.
            let pos = Point::new(
                opener.origin.x + opener.size.width - 16.0,
                opener.origin.y + opener.size.height * 0.5,
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
        }
    }
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "[w3-38 {kind:?}] precondition: the popup opens"
    );
    let id = runtime
        .popup_stack_topmost_id()
        .expect("a popup is mounted")
        .widget_id();
    let rect = harness
        .widget_bounds(id)
        .expect("the popup has committed bounds");
    let trigger = opener;
    let (width, height) = harness.physical_size();
    let frame = harness.framebuffer_rgba();
    let png = openapp_platform::headless::dump_dir("framedumps/w3_38").join(format!(
        "{kind:?}_{}_{}x.png",
        if theme.is_dark() { "dark" } else { "light" },
        scale
    ));
    let _ = std::fs::create_dir_all(png.parent().expect("dump dir"));
    openapp_widgets_testkit::dump(
        &mut harness,
        &format!(
            "framedumps/w3_38/{kind:?}_{}_{}x",
            if theme.is_dark() { "dark" } else { "light" },
            scale
        ),
    )
    .expect("scenario dump");
    Opened {
        frame,
        width,
        height,
        scale,
        rect,
        trigger,
    }
}

/// Stock panels have a1px frame. An inside focus ring starts at the stock
/// offset; the open gap between them still exposes the real opaque floor.
/// This is one shared sampling rule for every panel, never a widget exception.
fn floor_band_offset(theme: &Theme) -> f32 {
    let frame_width = 1.0;
    let ring_gap = theme.focus_ring.offset;
    assert!(
        ring_gap.is_finite() && ring_gap > frame_width,
        "fixture needs a nonempty floor band between its stock frame and inside ring"
    );
    (frame_width + ring_gap) * 0.5
}

/// Every finding of (a)–(c) for one leg, as lines (empty = the leg passes).
fn findings(kind: Kind, theme: Theme, scale: f32) -> Vec<String> {
    let label = format!(
        "{kind:?} {} {scale}x",
        if theme.is_dark() { "dark" } else { "light" }
    );
    let o = open(kind, theme.clone(), scale);
    let r = o.rect;
    let (left, top, right, bottom) = (
        r.origin.x,
        r.origin.y,
        r.origin.x + r.size.width,
        r.origin.y + r.size.height,
    );
    let floor = rgb(theme.surface);
    let ground = rgb(GROUND);
    let mut out = Vec::new();

    // The probe samples the full 204px floor between the 1px frame and the
    // token-defined inside ring; the frame/containment probes stay intact.
    let y = top + floor_band_offset(&theme);
    let (mut sampled, mut on_floor, mut on_ground) = (0, 0, 0);
    let mut x = left + 8.0;
    while x < right - 8.0 {
        let p = o.at(x, y);
        sampled += 1;
        on_floor += near(p, floor, 3) as u32;
        on_ground += near(p, ground, 3) as u32;
        x += 1.0;
    }
    if sampled == 0 || on_ground > 0 || on_floor * 100 < sampled * 95 {
        out.push(format!(
            "{label} (a): the band at y={y} inside the popup rect {r:?} must be the panel floor \
             {floor:?}: {on_floor}/{sampled} on the floor, {on_ground} still page ground"
        ));
    }

    // (b) the left edge, mid-height: the rule ink over the floor.
    let edge = o.at(left + 0.5 / o.scale, top + r.size.height * 0.5);
    let want = over(openapp_style::defaults::rule(&theme), theme.surface);
    if !near(edge, want, 12) {
        out.push(format!(
            "{label} (b): the pixel on the popup rect's left edge must be the rule ink over the \
             floor {want:?}, got {edge:?}"
        ));
    }

    // (c) inside the viewport, and nothing painted right of or below the rect.
    if left < -0.5 || top < -0.5 || right > WINDOW.width + 0.5 || bottom > WINDOW.height + 0.5 {
        out.push(format!(
            "{label} (c): the committed popup rect {r:?} leaves the {WINDOW:?} viewport"
        ));
    }
    let (mut stray, mut first) = (0, None);
    let mut probe = |x: f32, y: f32| {
        if !near(o.at(x, y), ground, 3) {
            stray += 1;
            first.get_or_insert((x, y));
        }
    };
    // Right of the rect, over its rows below the trigger's ring band (4 px);
    // then below it, over its columns and everything to their right. 2 px
    // clear the frame's anti-aliasing.
    let ring_floor = o.trigger.origin.y + o.trigger.size.height + 4.0;
    let mut x = right.ceil() + 2.0;
    while x < WINDOW.width {
        let mut y = top.max(ring_floor).max(0.0);
        while y < bottom.min(WINDOW.height) {
            probe(x, y);
            y += 1.0;
        }
        x += 1.0;
    }
    let mut y = bottom.ceil() + 2.0;
    while y < WINDOW.height {
        let mut x = left.max(0.0);
        while x < WINDOW.width {
            probe(x, y);
            x += 1.0;
        }
        y += 1.0;
    }
    if stray > 0 {
        out.push(format!(
            "{label} (c): {stray} popup pixels lie right of or below the committed rect {r:?} \
             (first at {first:?}); a popup paints inside its own rect"
        ));
    }
    out
}

fn legs(kind: Kind) -> Vec<String> {
    let mut out = Vec::new();
    for theme in [Theme::light(), Theme::dark()] {
        for scale in [1.0, 2.0] {
            out.extend(findings(kind, theme.clone(), scale));
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the precondition leg — the stock Dropdown's popup panel (always painted) passes floor / rule frame / containment on the same harness, light + dark, 1x + 2x
#[test]
fn the_dropdown_popup_paints_a_panel_on_this_harness() {
    common::on_main(|| {
        let found = legs(Kind::Dropdown);
        assert!(
            found.is_empty(),
            "[w3-38 precondition] {}",
            found.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the stock DatePicker's calendar popup, opened by keyboard, paints one panel (surface floor under the trigger, rule-ink frame) and stays inside its committed rect, light + dark, 1x + 2x
#[test]
fn the_date_picker_calendar_popup_paints_a_panel() {
    common::on_main(|| {
        let found = legs(Kind::DatePicker);
        assert!(found.is_empty(), "[w3-38 DatePicker]\n{}", found.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the stock ColorWell's picker popup, opened by keyboard, paints one panel (surface floor, rule-ink frame), lies inside the viewport and paints nothing right of or below its committed rect, light + dark, 1x + 2x
#[test]
fn the_color_well_popup_paints_a_panel_inside_its_rect() {
    common::on_main(|| {
        let found = legs(Kind::ColorWell);
        assert!(found.is_empty(), "[w3-38 ColorWell]\n{}", found.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the Toolbar's overflow drawer (a composite column of buttons), opened from its chip, paints one panel (surface floor, rule-ink frame), lies inside the viewport and paints nothing right of or below its committed rect, light + dark, 1x + 2x
#[test]
fn the_toolbar_overflow_drawer_paints_a_panel_inside_its_rect() {
    common::on_main(|| {
        let found = legs(Kind::ToolbarOverflow);
        assert!(
            found.is_empty(),
            "[w3-38 ToolbarOverflow]\n{}",
            found.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=the Breadcrumb's ellipsis list, opened by keyboard, paints the one popup panel (the opaque surface floor, the rule-ink frame on the rounded silhouette), light + dark, 1x + 2x
#[test]
fn the_breadcrumb_ellipsis_list_paints_the_popup_panel() {
    common::on_main(|| {
        let found = legs(Kind::Breadcrumb);
        assert!(found.is_empty(), "[w3-38 Breadcrumb]\n{}", found.join("\n"));
    });
}

#[test]
fn the_floor_band_rejects_a_missing_panel_even_with_a_real_focus_ring() {
    use openapp_paint::{Painter, Stroke};
    common::on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            for scale in [1.0_f32, 2.0] {
                for has_floor in [false, true] {
                    let info = skia_safe::ImageInfo::new_n32_premul(
                        (
                            (WINDOW.width * scale) as i32,
                            (WINDOW.height * scale) as i32,
                        ),
                        None,
                    );
                    let mut surface = skia_safe::surfaces::raster(&info, None, None).unwrap();
                    surface.canvas().clear(skia_safe::Color::from_argb(
                        GROUND.a(),
                        GROUND.r(),
                        GROUND.g(),
                        GROUND.b(),
                    ));
                    let mut painter = openapp_paint::test_support::build_test_painter(surface);
                    painter.scale(scale, scale);
                    let panel = openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                        0.0, 33.0, 220.0, 82.0,
                    );
                    if has_floor {
                        painter.fill_rrect(panel, theme.radius.lg, &Paint::Solid(theme.surface));
                    }
                    let outline = openapp_style::defaults::focus_outline(&theme)
                        .resolve(&theme)
                        .inside();
                    let (ring, radius) = outline.ring_rect(panel, theme.radius.lg);
                    painter.stroke_rrect(
                        ring,
                        radius,
                        &Paint::Solid(outline.color),
                        &Stroke::default().with_width(outline.width),
                    );
                    let mut surface =
                        openapp_paint::test_support::drain_test_painter(painter).unwrap();
                    let width = (WINDOW.width * scale) as u32;
                    let height = (WINDOW.height * scale) as u32;
                    let info = skia_safe::ImageInfo::new(
                        (width as i32, height as i32),
                        skia_safe::ColorType::RGBA8888,
                        skia_safe::AlphaType::Unpremul,
                        None,
                    );
                    let mut frame = vec![0; (width * height * 4) as usize];
                    assert!(surface.read_pixels(&info, &mut frame, width as usize * 4, (0, 0)));
                    let opened = Opened {
                        frame,
                        width,
                        height,
                        scale,
                        rect: Rect::new(0.0, 33.0, 220.0, 82.0),
                        trigger: Rect::default(),
                    };
                    let on_floor = (8..212)
                        .filter(|x| {
                            near(
                                opened.at(*x as f32, 33.0 + floor_band_offset(&theme)),
                                rgb(theme.surface),
                                3,
                            )
                        })
                        .count();
                    assert_eq!(
                        on_floor,
                        if has_floor { 204 } else { 0 },
                        "a ring cannot stand in for an opaque panel floor"
                    );
                }
            }
        }
    });
}
