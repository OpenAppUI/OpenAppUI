//! **GAPS G83 — menu-family TYPE + CHROME SSOT.**
//!
//! Three surfaces (`Menu`, `MenuBar`, `CommandPalette`) shaped every text run
//! at a LITERAL font size threaded through 13 separate paint sites, and `Menu`
//! read the landed-but-dead [`openapp_style::MenuTheme`] zero times. This file
//! pins the contracts the SSOT owes:
//!
//! 1. **One resolution point per surface.** Every text run a menu row draws —
//!    label, accelerator, checkmark, submenu title, disabled label, the
//!    registry-resolved `Command` title — resolves its type size through ONE
//!    decision, so themeing the size moves ALL of them or the witness fails.
//! 2. **The CASCADE is the type source.** Every row's size tracks the cascaded
//!    `ComputedStyle::font_size`, refined by the menu's own `13/14` ratio.
//!    RE-PINNED: this file originally read "`Theme::menu.item.font_size` wins;
//!    a NULLED slot falls through to the cascade" — the inverted rule, whose
//!    built-in `Some(13.0)` default meant the cascade could never win at all.
//!    That slot is retired (THE SUB-THEME RULE on `Theme`: a sub-theme carries
//!    RESET properties, an INHERITED one comes from the cascade). The arms
//!    below that used to move the type size by moving the SLOT now move it by
//!    moving the CASCADE — the "one resolution point" contract they exist for
//!    is unchanged; only the knob that drives it is the correct one. The
//!    ladder itself is pinned in the sibling
//!    [`behav_subtheme_rule_inherited_type_is_a_cascade_ratio`] file.
//! 3. **`MenuTheme` is live.** The resting row fill, the highlight wash, the
//!    row foreground and the separator rule are theme ROLES, not literals.
//! 4. **The panel has chrome.** Drop shadow, corner radius, and a content
//!    inset that layout, paint AND hit-testing agree on.
//!
//! The panel-SLOT arms (`Theme::menu.panel` themeability) live in the sibling
//! [`behav_menu_panel_chrome_is_themeable`] file, which cannot compile until
//! the field exists.
//!
//! # Assertion discipline
//!
//! Growth/role assertions, never absolute geometry: a run's recorded
//! `Paragraph::intrinsic_size` is compared against the SAME run shaped under a
//! different theme (or a different cascade), and fills are compared against
//! the theme value that produced them. RE-PINNED: the one absolute pin used to
//! be the relocated slot value (`menu.item.font_size == Some(13.0)`); with the
//! slot retired, the pin is the RELATIONSHIP the ratio rests on —
//! `MENU_ROW_FONT_SIZE < DEFAULT_FONT_SIZE_BODY`, and the cascade root's face
//! IS `DEFAULT_FONT_SIZE_BODY`, which is what makes `14 × 13 / 14` exactly
//! `13.0` by construction rather than by two literals agreeing.

#![forbid(unsafe_code)]

#[path = "../style_support/glyph_capture.rs"]
mod glyph_capture;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};
use glyph_capture::GlyphCapture;

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{Key, Modifiers, Shortcut, WindowId};
use openapp_platform_services::{MenuDef, MenuItem, MenuRole};
use openapp_signals::SignalScope;
use openapp_style::Styleable as _;
use openapp_style::{defaults, ComputedStyle, Theme};
use openapp_widget::Styled as _;
use openapp_widget::{
    HairlineStyle, InkSurfaceStyle, PaintCtx, Popup, Renderable, Runtime, Widget, WidgetArena,
    WidgetId,
};
use openapp_widgets::{Menu, MenuBar};

// ─── Harness ───────────────────────────────────────────────────────────

/// Paint `w` into a `MockPainter` under an EXPLICIT resolved app `Theme`
/// (`PaintCtx::app_theme`, the channel `Theme::menu` rides) AND an explicit
/// cascaded `ComputedStyle` (`PaintCtx::theme`, the channel a `with_theme`
/// scope rides). The two channels are the two arms of the resolution ladder
/// under test, so both are caller-supplied.
fn paint_with(
    w: &dyn Widget,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    app: &Theme,
    inherited: impl FnOnce(&mut ComputedStyle),
) -> GlyphCapture {
    let mut painter = GlyphCapture::new();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(app)
            .inherited(inherited)
            .clone()
            .scale_factor(1.0)
            .context(&mut painter as &mut dyn Painter, id, &arena);
        openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);
    }
    painter
}

/// Every recorded paragraph's intrinsic size, in draw order.
fn paragraph_sizes(mock: &MockPainter) -> Vec<Size> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(*intrinsic_size),
            _ => None,
        })
        .collect()
}

/// Every recorded solid-fill `(rect, color)` pair — `fill_rect` and
/// `fill_rrect` alike, so a chrome change from square to rounded does not
/// make a colour witness blind.
fn solid_fills(
    mock: &MockPainter,
) -> Vec<(
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    Color,
)> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect {
                rect,
                paint: Paint::Solid(c),
            } => Some((*rect, *c)),
            PaintCall::FillRrect {
                rect,
                paint: Paint::Solid(c),
                ..
            } => Some((*rect, *c)),
            _ => None,
        })
        .collect()
}

/// A menu holding ONE row of every label-bearing variant plus a separator —
/// the fixture that makes a "fixed only the Action arm" band-aid fail.
fn all_variants() -> Vec<MenuItem> {
    vec![
        MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:130", openapp_signals::Event::new()),
        MenuItem::Separator,
        MenuItem::submenu(MenuDef::new(
            "Recent Documents",
            vec![MenuItem::item("Quarterly Report", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:134", openapp_signals::Event::new())],
        )),
        MenuItem::disabled("Reopen Closed Tab"),
        MenuItem::command("g83.unregistered.command"),
        MenuItem::predefined(MenuRole::SelectAll),
    ]
}

/// Bounds tall enough for the whole fixture at any plausible row pitch.
fn panel_bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(40.0, 70.0),
        size: Size {
            width: 240.0,
            height: 400.0,
        },
    }
}

/// A cascade whose `font_size` is `size` — the knob that moves menu type.
///
/// RE-PINNED: the sibling `theme_with_item_font` helper (which forced
/// `menu.item.font_size`) is gone with the slot it drove.
fn cascade_with_font(size: f32) -> impl FnOnce(&mut ComputedStyle) {
    move |cs| cs.font_size = size
}

// ─── A. Type SSOT ──────────────────────────────────────────────────────

/// **EVERY row's text run resolves through ONE type decision.**
///
/// Paint the all-variants fixture twice — the only difference being the
/// cascaded `ComputedStyle::font_size` — and require every recorded run, index
/// for index, to have grown. (RE-PINNED: the knob used to be
/// `Theme::menu.item.font_size`; that slot is retired.)
///
/// A band-aid that resolves the `Action` label alone — or forgets the
/// accelerator column, the `✓` gutter, the submenu title, the disabled label,
/// or the `Command` diagnostic label — leaves at least one run unchanged and
/// fails here.
#[test]
fn every_menu_row_text_run_follows_the_resolved_item_type_size() {
    on_main(|| {
        let menu = Menu::new(all_variants());
        let small = paint_with(
            &menu,
            panel_bounds(),
            &Theme::light(),
            cascade_with_font(14.0),
        );
        let large = paint_with(
            &menu,
            panel_bounds(),
            &Theme::light(),
            cascade_with_font(28.0),
        );
        let s = paragraph_sizes(&small);
        let l = paragraph_sizes(&large);
        assert!(
            s.len() >= 5,
            "fixture must draw at least one run per label-bearing variant, saw {}",
            s.len()
        );
        assert_eq!(
            s.len(),
            l.len(),
            "themeing the type size must not add or drop runs"
        );
        for (i, (a, b)) in s.iter().zip(l.iter()).enumerate() {
            assert!(
                b.width > a.width && b.height > a.height,
                "run {i} did not follow the themed type size: {a:?} -> {b:?} \
                 (a literal font size survives at this paint site)"
            );
        }
    });
}

/// The check follows the resolved type step as a nonempty stroked tick.
/// The historical test name and strict 14→28 growth contract remain intact.
#[test]
fn the_checkmark_glyph_follows_the_resolved_item_type_size() {
    on_main(|| {
        let on = openapp_signals::Signal::new(true);
        let checked = MenuItem::item("Show Ruler", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:218", openapp_signals::Event::new()).checked(on);
        let menu = Menu::new(vec![checked]);

        let small_mock = paint_with(
            &menu,
            panel_bounds(),
            &Theme::light(),
            cascade_with_font(14.0),
        );
        let large_mock = paint_with(
            &menu,
            panel_bounds(),
            &Theme::light(),
            cascade_with_font(28.0),
        );

        let s = paragraph_sizes(&small_mock);
        let l = paragraph_sizes(&large_mock);
        assert_eq!(s.len(), 1, "label paragraph only — tick is artwork");
        assert_eq!(l.len(), 1, "label paragraph only — tick is artwork");
        // The check is a stroked tick; its actual path must keep the same
        // type scaling.
        let tick = |mock: &GlyphCapture| {
            assert!(mock.images.is_empty());
            let paths: Vec<_> = mock
                .calls
                .iter()
                .filter_map(|op| match op {
                    PaintCall::StrokePath { path, .. } => path.bounds(),
                    _ => None,
                })
                .collect();
            assert_eq!(paths.len(), 1, "one real tick path");
            paths[0]
        };
        let sb = tick(&small_mock);
        let lb = tick(&large_mock);
        assert!(lb.size.width > sb.size.width && lb.size.height > sb.size.height);
        assert!((lb.size.width - 2.0 * sb.size.width).abs() < 0.001);
        assert!((lb.size.height - 2.0 * sb.size.height).abs() < 0.001);
    });
}

/// **The accelerator column's MEASURE shares the drawn run's type size.**
///
/// The trailing column is positioned from a measured advance; a measure taken
/// at a stale literal while the draw uses the themed size leaves the run
/// visibly un-flushed from the trailing inset. Pins the relationship, not an x.
#[test]
fn accelerator_run_and_its_right_alignment_share_the_resolved_type_size() {
    on_main(|| {
        let sc = Shortcut::new(
            Modifiers::NONE.with_cmd(true).with_shift(true),
            Key::Character("S".into()),
        );
        let menu = Menu::new(vec![MenuItem::item("Save As", Some(sc), "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:270", openapp_signals::Event::new())]);
        let b = panel_bounds();
        let big = paint_with(&menu, b, &Theme::light(), cascade_with_font(28.0));
        let runs: Vec<(
            openapp_geo::space::Point<openapp_geo::space::Committed>,
            Size,
        )> = big
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((*origin, *intrinsic_size)),
                _ => None,
            })
            .collect();
        assert_eq!(runs.len(), 2, "label + accelerator");
        let drawn_end = runs[1].0.x + runs[1].1.width;
        let right_edge = b.origin.x + b.size.width;
        assert!(
            drawn_end <= right_edge && right_edge - drawn_end < 24.0,
            "accelerator run ends at {drawn_end} but the panel's right edge is \
             {right_edge}: the measure that positions the trailing column does \
             not share the drawn run's resolved type size"
        );
    });
}

/// **The cascade reaches the row.**
#[test]
fn menu_rows_track_the_cascaded_type_size() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:300", openapp_signals::Event::new())]);
        let t = Theme::light();
        let small = paint_with(&menu, panel_bounds(), &t, cascade_with_font(12.0));
        let large = paint_with(&menu, panel_bounds(), &t, cascade_with_font(24.0));
        let s = paragraph_sizes(&small);
        let l = paragraph_sizes(&large);
        assert_eq!(s.len(), 1);
        assert_eq!(l.len(), 1);
        assert!(
            l[0].width > s[0].width,
            "the cascaded ComputedStyle::font_size must reach the row: \
             {:?} -> {:?}",
            s[0],
            l[0]
        );
    });
}

/// **The theme slot does NOT outrank the cascade** — RE-PINNED, inverted.
///
/// This arm used to be `the_item_slot_outranks_the_cascade`, and it asserted
/// the opposite: that a pinned `Theme::menu.item.font_size` made two different
/// cascades produce identical runs. That was the defect stated as a contract —
/// an app-wide absolute reaching past whatever an ancestor deliberately did to
/// its own subtree, on a property (`font_size`) that has no relative form and
/// so could not even scale WITH it. The slot is retired; the assertion is
/// inverted in place rather than deleted, so the question this location asks
/// still gets answered here — with the right answer.
#[test]
fn the_item_slot_does_not_outrank_the_cascade() {
    on_main(|| {
        // CARD B1: there is no theme `menu.item.font_size` slot to pin — the row
        // font size is the cascade's named `small` step, so it tracks the cascade
        // by construction. The default menu row therefore grows with the cascade.
        let menu = Menu::new(vec![MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:334", openapp_signals::Event::new())]);
        let a = paint_with(
            &menu,
            panel_bounds(),
            &Theme::light(),
            cascade_with_font(12.0),
        );
        let b = paint_with(
            &menu,
            panel_bounds(),
            &Theme::light(),
            cascade_with_font(30.0),
        );
        let (a, b) = (paragraph_sizes(&a), paragraph_sizes(&b));
        assert_eq!(a.len(), 1);
        assert!(
            b[0].width > a[0].width,
            "a `menu.item.font_size` slot must NOT freeze the row against the \
             cascade: {:?} -> {:?}",
            a[0],
            b[0]
        );
    });
}

/// **The historic constant, and where it lives now** — RE-PINNED.
///
/// This arm used to assert `Theme::light().menu.item.font_size == Some(13.0)`
/// ("the relocated literal"). The literal is no longer relocated ONTO the
/// theme; it is the NUMERATOR of the menu row's cascade ratio. So the pin
/// moves to the two facts that actually make the default app pixel-unchanged:
/// no built-in theme carries a type slot, and the ratio's denominator IS the
/// cascade's own default face — which is what makes `14 × 13 / 14` land on
/// exactly `13.0`. (The exact-`f32` resolution is pinned at the resolution
/// point itself, in `menu_chrome`'s unit tests.)
#[test]
fn the_historic_menu_row_size_is_the_ratio_numerator_not_a_theme_slot() {
    assert_eq!(
        defaults::menu_row(&Theme::light(), false).font_size,
        None,
        "an INHERITED property must not live in a default menu-row pack"
    );
    assert_eq!(defaults::menu_row(&Theme::dark(), false).font_size, None);
    assert_eq!(
        ComputedStyle::root_default().font_size,
        openapp_style::DEFAULT_FONT_SIZE_BODY,
        "the ratio's DENOMINATOR must be the cascade's own default face, or \
         `default cascade -> exactly 13.0` is a coincidence of two literals"
    );
    assert_eq!(
        Theme::light().font_size_body(),
        openapp_style::DEFAULT_FONT_SIZE_BODY
    );
    // Read through runtime bindings: comparing the two consts directly is a
    // compile-time-constant assertion (clippy `assertions_on_constants`), and
    // the point here is the RELATIONSHIP, which must be re-checked whenever
    // either constant moves.
    let ramp = openapp_style::MENU_ROW_FONT_SIZE;
    let body = openapp_style::DEFAULT_FONT_SIZE_BODY;
    assert!(ramp < body, "the menu ramp is one step UNDER the body face");
}

// ─── B. MenuTheme is live ──────────────────────────────────────────────

/// **The highlight wash is a theme role.** Not `fg @ alpha 32`.
#[test]
fn the_highlighted_row_wash_comes_from_the_theme_slot() {
    on_main(|| {
        const WASH: Color = Color::rgba(0xFF, 0x00, 0xFF, 0x80);
        // CARD B1: per-instance recolor is a B6 PART override on the widget, not a
        // theme sub-theme mutation.
        let menu = Menu::new(vec![
            MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:406", openapp_signals::Event::new()),
            MenuItem::item("two", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:407", openapp_signals::Event::new()),
        ])
        // styleable-adoption family 4 RE-POINT: the highlighted row is the
        // menu's `selected` slot.
        .selected_style(openapp_style::Style::default().with_background(Paint::Solid(WASH)));
        menu.set_highlighted_for_test(Some(1));
        let mock = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        assert!(
            solid_fills(&mock).iter().any(|(_, c)| *c == WASH),
            "no fill carried the highlighted-row PART background override; the \
             highlight is still derived from the cascade foreground"
        );
    });
}

/// **The separator rule is a theme role.**
#[test]
fn the_separator_rule_comes_from_the_theme_slot() {
    on_main(|| {
        const RULE: Color = Color::rgba(0x00, 0xC8, 0x64, 0xFF);
        let menu = Menu::new(vec![
            MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:436", openapp_signals::Event::new()),
            MenuItem::Separator,
            MenuItem::item("two", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:438", openapp_signals::Event::new()),
        ])
        .separator_style(HairlineStyle::new().color(RULE));
        let mock = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        assert!(
            solid_fills(&mock).iter().any(|(_, c)| *c == RULE),
            "no fill carried the separator PART color override"
        );
    });
}

/// **A themed resting fill actually paints — and the shipped default does
/// NOT.** The second half is the appearance-preservation pin: today's rows
/// draw no resting fill (the panel surface shows through).
#[test]
fn the_resting_row_fill_is_the_theme_item_background_and_defaults_to_none() {
    on_main(|| {
        const REST: Color = Color::rgba(0x12, 0x34, 0x56, 0xFF);
        let menu = Menu::new(vec![
            MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:462", openapp_signals::Event::new()),
            MenuItem::item("two", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:463", openapp_signals::Event::new()),
        ])
        .row_style(InkSurfaceStyle::new().background(Paint::Solid(REST)));
        let themed = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        assert_eq!(
            solid_fills(&themed)
                .iter()
                .filter(|(_, c)| *c == REST)
                .count(),
            2,
            "each row must fill from the resting-row PART background override"
        );
        assert!(
            defaults::menu_row(&Theme::light(), false)
                .background
                .is_none()
                && defaults::menu_row(&Theme::dark(), false)
                    .background
                    .is_none(),
            "the shipped default pack must leave resting rows transparent over the \
             panel surface (today's rendering)"
        );
    });
}

/// **The row foreground is the theme's, over the cascade.**
///
/// Observed through the submenu chevron: its real raster must equal the
/// canonical asset tinted with the declared row ink, including alpha.
#[test]
fn the_row_foreground_comes_from_the_theme_item_color() {
    on_main(|| {
        const INK: Color = Color::rgba(0x00, 0x7A, 0xFF, 0xFF);
        let menu = Menu::new(vec![MenuItem::submenu(MenuDef::new(
            "More",
            vec![MenuItem::item("Deeper", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:503", openapp_signals::Event::new())],
        ))])
        .row_style(InkSurfaceStyle::new().color(INK));
        let mock = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        assert_eq!(mock.images.len(), 1, "one submenu chevron image");
        mock.images[0].assert_canonical(
            openapp_icons::OpenIcon::ChevronRight,
            Theme::light().type_scale.small * 1.25,
            1.0,
            INK,
        );
    });
}

// ─── C. Panel chrome ───────────────────────────────────────────────────

/// **The panel casts a drop shadow — tighter than the dialog's.**
#[test]
fn the_panel_casts_a_drop_shadow_tighter_than_the_dialog_card() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:524", openapp_signals::Event::new())]);
        let mock = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        let shadows: Vec<_> = mock
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawShadow { shadow } => Some(*shadow),
                _ => None,
            })
            .collect();
        assert_eq!(shadows.len(), 1, "exactly one panel drop shadow");
        assert!(
            shadows[0].color.a() != 0 && shadows[0].blur > 0.0,
            "the default menu shadow must be visible + blurred: {:?}",
            shadows[0]
        );
        let dialog = defaults::dialog_surface(&Theme::light())
            .shadow
            .expect("dialog carries a default shadow");
        assert!(
            shadows[0].blur < dialog.blur && shadows[0].offset.y < dialog.offset.y,
            "a menu appears and dismisses constantly — its shadow must be tighter \
             and shorter-offset than the dialog card's {dialog:?}, got {:?}",
            shadows[0]
        );
    });
}

/// **The shadow is the THEME's, and can be turned off.**
///
/// The band-aid this kills: a fix that hard-codes `palette::MENU_PANEL_SHADOW`
/// at the paint site passes the "casts a shadow" arm above and fails here.
#[test]
fn the_panel_shadow_is_themeable_and_suppressible() {
    on_main(|| {
        let off_menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:564", openapp_signals::Event::new())])
            // RE-POINT (family 4): the panel is the menu's base slot.
            .shadow(openapp_paint::Shadow::NONE);
        let mock = paint_with(&off_menu, panel_bounds(), &Theme::light(), |_| {});
        assert!(
            !mock
                .calls
                .iter()
                .any(|c| matches!(c, PaintCall::DrawShadow { .. })),
            "a zero-alpha panel PART shadow override must skip the shadow entirely"
        );

        let custom = openapp_paint::Shadow::new(
            openapp_geo::space::Point::new(3.0, 7.0),
            33.0,
            Color::rgba(0x00, 0x00, 0xFF, 0x90),
        )
        .with_spread(1.0);
        let loud_menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:587", openapp_signals::Event::new())])
            .shadow(custom);
        let mock = paint_with(&loud_menu, panel_bounds(), &Theme::light(), |_| {});
        let seen: Vec<_> = mock
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawShadow { shadow } => Some(*shadow),
                _ => None,
            })
            .collect();
        assert_eq!(seen, vec![custom], "the panel must cast the THEMED shadow");
    });
}

/// **The panel's surface, radius and border are the THEME's.**
#[test]
fn the_panel_surface_radius_and_border_are_themeable() {
    on_main(|| {
        const SURFACE: Color = Color::rgba(0x20, 0x30, 0x40, 0xFF);
        const EDGE: Color = Color::rgba(0xFF, 0xA5, 0x00, 0xFF);
        let b = panel_bounds();
        // RE-POINT (family 4): the panel is the menu's base slot.
        let menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:615", openapp_signals::Event::new())])
            .background(Paint::Solid(SURFACE))
            .corner_radius(17.0)
            .border(openapp_style::Border::new(3.0, openapp_style::BorderStyle::Solid, EDGE));
        let mock = paint_with(&menu, b, &Theme::light(), |_| {});
        assert!(
            mock.calls.iter().any(|c| matches!(
                c,
                PaintCall::FillRrect { rect, radius, paint: Paint::Solid(col) }
                    if *rect == b && *radius == 17.0 && *col == SURFACE
            )),
            "the panel surface must take `menu.panel.background` + `.corner_radius`"
        );
        assert!(
            mock.calls.iter().any(|c| matches!(
                c,
                PaintCall::StrokeRrect { rect, radius, paint: Paint::Solid(col) }
                    if *rect == openapp_geo::ContentInsets::new(openapp_geo::Insets::uniform(1.5)).content_rect(b) && *radius == 15.5 && *col == EDGE
            )),
            "the panel border must take `menu.panel.border` at the same radius"
        );

        // A zero-width border suppresses the stroke entirely.
        let none_menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:642", openapp_signals::Event::new())])
            .border(openapp_style::Border::NONE);
        let mock = paint_with(&none_menu, b, &Theme::light(), |_| {});
        assert!(
            !mock
                .calls
                .iter()
                .any(|c| matches!(c, PaintCall::StrokeRrect { .. })),
            "`Border::NONE` must suppress the panel hairline"
        );
    });
}

/// **An absent `panel.background` keeps the opaque-surface legibility floor.**
///
/// The `seam_menu_panel_opaque_under_default_theme` ship-gate lives on this:
/// under the `.no_theme()` / unseeded `root_default` cascade the panel must NOT
/// fill with `Paint::TRANSPARENT`. Re-pinned here because the fill moved from
/// `fill_rect` into the resolver.
#[test]
fn an_unthemed_panel_still_fills_opaque() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:669", openapp_signals::Event::new())]);
        let b = panel_bounds();
        let mock = paint_with(&menu, b, &Theme::light(), |_| {});
        let surface = mock
            .calls
            .iter()
            .find_map(|c| match c {
                PaintCall::FillRrect {
                    rect,
                    paint: Paint::Solid(col),
                    ..
                } if *rect == b => Some(*col),
                _ => None,
            })
            .expect("the panel fills its bounds");
        assert_eq!(
            surface.a(),
            0xFF,
            "an occluding menu panel must never render see-through under the \
             transparent `root_default` cascade"
        );
    });
}

/// **The highlighted row's ink and wash radius are the theme's.**
#[test]
fn the_highlight_slot_governs_ink_and_radius() {
    on_main(|| {
        const LIT_INK: Color = Color::rgba(0xFF, 0xFF, 0x00, 0xFF);
        const WASH: Color = Color::rgba(0x80, 0x00, 0x80, 0xFF);
        let menu = Menu::new(vec![MenuItem::submenu(MenuDef::new(
            "More",
            vec![MenuItem::item("Deeper", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:701", openapp_signals::Event::new())],
        ))])
        .row_style(InkSurfaceStyle::new().color(Color::rgba(0x11, 0x11, 0x11, 0xFF)))
        // RE-POINT (family 4): the highlighted row is the `selected` slot.
        .selected_style(openapp_style::Style::default()
            .with_color(LIT_INK)
            .with_background(Paint::Solid(WASH))
            .with_corner_radius(9.0));
        menu.set_highlighted_for_test(Some(0));
        let mock = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        assert!(
            mock.calls.iter().any(|c| matches!(
                c,
                PaintCall::FillRrect { radius, paint: Paint::Solid(col), .. }
                    if *radius == 9.0 && *col == WASH
            )),
            "the highlight wash must honour `item_highlighted.corner_radius`"
        );
        assert_eq!(mock.images.len(), 1, "one submenu chevron image");
        mock.images[0].assert_canonical(
            openapp_icons::OpenIcon::ChevronRight,
            Theme::light().type_scale.small * 1.25,
            1.0,
            LIT_INK,
        );
    });
}

/// **The default theme's highlight is SQUARE and its wash unchanged.**
///
/// The appearance-preservation half of the slot above: the pre-G83 body drew a
/// square `fill_rect` wash, so the shipped default must keep drawing one.
#[test]
fn the_default_highlight_stays_a_square_fill() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:739", openapp_signals::Event::new())]);
        menu.set_highlighted_for_test(Some(0));
        let mock = paint_with(&menu, panel_bounds(), &Theme::light(), |_| {});
        // Card `w6-05b1` RE-POINT (not a weakening): the highlight paints
        // through the one item paint door, which records a `fill_rrect` at the
        // row's radius — SQUARE is radius 0 (the same pixels as the
        // `fill_rect` the menu drew itself).
        let rounded_rows = mock
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRrect { rect, radius, .. } if *rect != panel_bounds() && *radius != 0.0))
            .count();
        assert_eq!(
            rounded_rows, 0,
            "the shipped default must draw the highlight as a SQUARE fill \
             (a rounded row wash is a visual change this card does not sanction)"
        );
        assert!(
            mock.calls.iter().any(|c| matches!(c, PaintCall::FillRrect { rect, radius, .. } if *rect != panel_bounds() && *radius == 0.0)),
            "precondition: the highlighted row is painted"
        );
        assert!(
            defaults::menu_row(&Theme::light(), true)
                .corner_radius
                .is_none()
                && defaults::menu_row(&Theme::dark(), true)
                    .corner_radius
                    .is_none(),
        );
    });
}

/// **The panel's ink leaves its border box, and the damage set knows it.**
#[test]
fn the_panel_declares_its_shadow_overflow() {
    let menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:779", openapp_signals::Event::new())]);
    assert!(
        Widget::paint_overflow(&menu) != openapp_geo::Insets::ZERO,
        "a shadow-casting panel that declares zero paint overflow leaves a stale \
         halo ghost under partial repaint"
    );
}

/// **The panel surface is rounded, and its border follows the same radius.**
#[test]
fn the_panel_surface_and_border_share_the_corner_radius() {
    on_main(|| {
        let menu = Menu::new(vec![MenuItem::item("one", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:791", openapp_signals::Event::new())]);
        let b = panel_bounds();
        let mock = paint_with(&menu, b, &Theme::light(), |_| {});
        let fill_radius = mock
            .calls
            .iter()
            .find_map(|c| match c {
                PaintCall::FillRrect { rect, radius, .. } if *rect == b => Some(*radius),
                _ => None,
            })
            .expect("the panel surface must fill as a ROUNDED rect covering its bounds");
        assert!(fill_radius > 0.0, "panel corner radius must be positive");
        let stroke_radius = mock
            .calls
            .iter()
            .find_map(|c| match c {
                PaintCall::StrokeRrect { rect, radius, .. }
                    if *rect
                        == openapp_geo::ContentInsets::new(openapp_geo::Insets::uniform(0.5))
                            .content_rect(b) =>
                {
                    Some(*radius)
                }
                _ => None,
            })
            .expect("the panel border must stroke as a ROUNDED rect covering its bounds");
        assert_eq!(
            stroke_radius + 0.5,
            fill_radius,
            "a square border around a rounded fill is the visible seam this pins"
        );
    });
}

/// **The panel reserves symmetric vertical breathing room, and layout, the
/// public row anchor and paint all agree on it.**
///
/// Invariant, not a pixel: the laid-out panel is taller than its rows by a
/// positive amount, and the first row's band starts exactly half that excess
/// below the panel top (symmetric top/bottom inset).
#[test]
fn the_panel_insets_its_rows_symmetrically() {
    on_main(|| {
        let menu_build = || {
            Menu::new(vec![
            MenuItem::item("first", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:829", openapp_signals::Event::new()),
            MenuItem::item("second", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:830", openapp_signals::Event::new()),
        ])
        };
        let mut menu = menu_build();
        let laid = common::solved_size(
            BoxConstraints {
                min: Size {
                    width: 0.0,
                    height: 0.0,
                },
                max: Size {
                    width: 400.0,
                    height: 800.0,
                },
            },
            menu_build,
        );
        // The rows' own total is the pitch the row anchors report, summed.
        let b = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(40.0, 70.0),
            size: Size {
                width: 240.0,
                height: laid.height,
            },
        };
        // b46801d00 moved the panel bounds onto the runtime-published
        // `layout_bounds` signal; `row_anchor_rect` returns None for an unbound
        // menu by design (menu_widget.rs:978). Bind geometry the sanctioned way
        // before painting. Row anchors are explicitly Local to that owner;
        // compare the inset against its local [0, height] allocation.
        let _bounds_source = crate::common::prepare_widget_geometry(&mut menu, b);
        let _ = paint_with(&menu, b, &Theme::light(), |_| {});
        let r0 = menu.row_anchor_rect(0).expect("painted menu has an anchor");
        let r1 = menu.row_anchor_rect(1).expect("painted menu has an anchor");
        let rows_total = r0.size.height + r1.size.height;
        let excess = laid.height - rows_total;
        assert!(
            excess > 0.0,
            "the panel must reserve a content inset above + below its rows \
             (laid-out height {} vs rows {rows_total})",
            laid.height
        );
        assert_eq!(
            r0.origin.y,
            excess / 2.0,
            "row 0 must start at the TOP half of the reserved inset"
        );
        assert_eq!(
            b.size.height - (r1.origin.y + r1.size.height),
            excess / 2.0,
            "the last row must end the BOTTOM half of the reserved inset above \
             the panel's bottom edge"
        );
    });
}

/// **Hit-testing agrees with the inset.** A pointer inside the panel's top
/// inset band is over NO row — through the real runtime, not a private helper.
#[test]
fn a_pointer_in_the_top_inset_band_is_over_no_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(83001).unwrap()));
            let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
            rt.set_root(root);
            let popup: Popup = Popup::new(Menu::new(vec![
                MenuItem::item("Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:895", openapp_signals::Event::new()),
                MenuItem::item("Bravo", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_family_type_and_chrome_ssot.rs:896", openapp_signals::Event::new()),
            ]))
            .dismiss_on_outside_click(true);
            let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
            {
                let mut painter = MockPainter::new();
                rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
            }
            let menu_id = {
                let popup_id = rt
                    .popup_stack_topmost_id()
                    .expect("a topmost popup is mounted")
                    .widget_id();
                let arena_ref = rt.arena();
                let popup = arena_ref.get(popup_id).expect("topmost popup in arena");
                let mut kids: Vec<WidgetId> = Vec::new();
                Widget::children(popup, &mut kids);
                *kids.first().expect("drained content child")
            };
            let read = |rt: &Runtime| -> Option<usize> {
                let arena_ref = rt.arena();
                let m = arena_ref.get(menu_id).expect("menu in arena");
                (m as &dyn std::any::Any)
                    .downcast_ref::<Menu>()
                    .expect("popup content is a Menu")
                    .cursor_signal()
                    .peek()
            };
            // The popup resolves to origin (0,0), so window-local y is
            // menu-local y. Row 0's band starts at the reserved top inset.
            let inset_top = {
                let arena_ref = rt.arena();
                let m = arena_ref.get(menu_id).expect("menu in arena");
                let m = (m as &dyn std::any::Any)
                    .downcast_ref::<Menu>()
                    .expect("popup content is a Menu");
                m.row_anchor_rect(0).expect("painted").origin.y
            };
            assert!(
                inset_top > 0.0,
                "row 0 must sit below a positive top inset, got {inset_top}"
            );
            let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new (
                     60.0,
                     inset_top / 2.0,
                ),
                modifiers: Modifiers::default(),
            }.build());
            assert_eq!(
                read(&rt),
                None,
                "a pointer inside the panel's top inset band must be over NO row \
                 — paint and hit-test disagree about where row 0 begins"
            );
            let _ = rt.dispatch_event(&openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new (
                     60.0,
                     inset_top + 2.0,
                ),
                modifiers: Modifiers::default(),
            }.build());
            assert_eq!(
                read(&rt),
                Some(0),
                "just below the inset the pointer IS over row 0"
            );
        });
    });
}

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

struct InertRoot;
impl Renderable for InertRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for InertRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(VIEWPORT))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

// ─── D. The sibling surfaces ───────────────────────────────────────────

/// **The menu bar's titles consult the theme.** Pre-fix `menu_bar.rs` shaped
/// every top-level title at a literal `14.0` and read no type value at all.
#[test]
fn menu_bar_titles_shape_at_the_cascaded_type_size() {
    on_main(|| {
        use openapp_platform::App;
        // A mounted MenuBar owns title children. Drive their real cascade and
        // paint through the receiving App instead of painting only the parent.
        let paint_bar = |font_size| {
            openapp_platform_services::menu::registry::clear_menu_bar(WindowId::MAIN);
            let mut app = openapp_widget::WidgetApp::new(move || {
                openapp_widget::WidgetApp::root(
                    openapp_widgets::container()
                        .font_size(font_size)
                        .body(MenuBar::new(MenuDef::new(
                            "root",
                            vec![
                                MenuItem::submenu(MenuDef::new("File", vec![])),
                                MenuItem::submenu(MenuDef::new("Edit", vec![])),
                            ],
                        ))),
                )
            })
            .theme(openapp_signals::Signal::new(Theme::light()));
            let mut painter = GlyphCapture::new();
            app.draw(
                WindowId::MAIN,
                &mut painter,
                Size {
                    width: 600.0,
                    height: 28.0,
                },
            );
            painter
        };
        let small = paint_bar(14.0_f32);
        let large = paint_bar(28.0_f32);
        let s = paragraph_sizes(&small);
        let l = paragraph_sizes(&large);
        assert_eq!(s.len(), 2, "one run per top-level title");
        assert_eq!(s.len(), l.len());
        for (i, (a, b)) in s.iter().zip(l.iter()).enumerate() {
            assert!(
                b.width > a.width && b.height > a.height,
                "menu-bar title {i} ignores the cascaded type size: {a:?} -> {b:?}"
            );
        }
    });
}

/// **The command palette's search input AND result rows consult the theme —
/// and the caret rule stays welded to the input's resolved size.**
///
/// Pre-fix the palette threaded `16.0` through the query draw AND the caret
/// measure AND the caret rule height as three independent literals, plus a
/// fourth `14.0` for the rows.
#[test]
fn command_palette_runs_shape_at_the_cascaded_type_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = openapp_signals::Signal::new(true);
            let items = openapp_signals::Signal::new(vec![
                "Toggle Sidebar".to_string(),
                "Reveal in Finder".to_string(),
            ]);
            let palette = openapp_widgets::command_palette(visible)
                .items(items)
                .placeholder("Search commands");
            let body = palette.body();
            let b = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(10.0, 20.0),
                size: Size {
                    width: 420.0,
                    height: 300.0,
                },
            };
            let small = paragraph_sizes(&paint_with(
                body,
                b,
                &Theme::light(),
                cascade_with_font(14.0),
            ));
            let large = paragraph_sizes(&paint_with(
                body,
                b,
                &Theme::light(),
                cascade_with_font(28.0),
            ));
            assert!(
                small.len() >= 3,
                "placeholder + two result rows, saw {}",
                small.len()
            );
            assert_eq!(small.len(), large.len());
            for (i, (a, c)) in small.iter().zip(large.iter()).enumerate() {
                assert!(
                    c.width > a.width && c.height > a.height,
                    "palette run {i} keeps a literal type size: {a:?} -> {c:?}"
                );
            }
        });
    });
}
