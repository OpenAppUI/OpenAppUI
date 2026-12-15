//! **THE SUB-THEME RULE — a sub-theme carries RESET properties; an INHERITED
//! property comes from the cascade, resolved as a NAMED TYPE-SCALE STEP.**
//!
//! **CARD A5 supersedes the RATIO half of this file.** 01e5d3267 (the file's
//! original author) expressed a menu row's smaller ramp as a widget-intrinsic
//! `13/14` RATIO of the cascaded body face. A5 replaces that ratio with a read
//! of a NAMED token step ([`openapp_style::TypeScale::small`]) carried on the
//! cascade ([`openapp_style::ComputedStyle::type_scale`]): the design decision
//! (how big a menu row is) now lives in the THEME's type scale, not in widget
//! code. The two rules do not both stand — a menu surface binds to a token
//! step, it does not carry an intrinsic ratio — so the arms below that used to
//! pin "the row is a ratio of the body" now pin "the row binds to its own
//! step". THE SUB-THEME RULE itself (a slot cannot carry an inherited property)
//! is UNCHANGED and still pinned here; only the mechanism the cascade uses to
//! express the row's smaller ramp changed.
//!
//! A key CONSEQUENCE of binding to a token step: a menu row tracks the
//! cascade's FONT (a raw ancestor `Style { font_size }` overlay, a scaled
//! subtree) and the whole type RAMP scaling — but a themed BODY step ALONE no
//! longer moves it, because the row is the `small` step, an INDEPENDENT token.
//! That is the capability review flaw #1 wanted: an app makes menu rows
//! body-sized by binding `small = body`, and body-sized means body-sized
//! whatever the body face is (the end-to-end proof is in the sibling
//! `behav_a5_menu_type_binds_to_token`).
//!
//! `Style`'s properties split cleanly, and the split settles the precedence
//! question completely:
//!
//! - **RESET** (`background`, `padding`, `border`, `corner_radius`, `shadow`,
//!   `opacity`) never reach a widget through the cascade at all — a child that
//!   says nothing gets the per-widget default, not its parent's value. The
//!   sub-theme slot is therefore the ONLY theme path, nothing competes, and the
//!   precedence is simply *widget property > sub-theme slot*.
//! - **INHERITED** (`color`, `font_size`, `line_height`, …) DO reach the widget
//!   through the cascade — whose ROOT is built from the very same `Theme`
//!   (`ComputedStyle::from_theme`), then refined on the way down by any ancestor
//!   that deliberately restyled its subtree. A sub-theme slot for one of these
//!   is a SECOND, competing path, and the only thing it can do that the cascade
//!   cannot is override that ancestor. Which is exactly what it must not do.
//!
//! GAPS G83 introduced the framework's ONLY absolute type-size sub-theme slot,
//! `Theme::menu.item.font_size`, defaulted to `Some(13.0)` — so the cascade
//! could never win, and a menu row was permanently deaf to a themed body face,
//! a `with_theme` scope, or an ancestor that scaled the subtree.
//! `Style::font_size` is absolute logical pixels with no relative (`em`-like)
//! form, so the slot could not even scale WITH such an ancestor.
//!
//! The fix is not to arbitrate between two paths — it is to remove the
//! competing one. The menu row's smaller ramp is resolved from the cascade's
//! NAMED `small` step (CARD A5; before A5 it was a widget-intrinsic `13/14`
//! ratio of the cascaded body), the same way the palette's search field reads
//! the `title` step.
//!
//! # What this file pins
//!
//! 1. A scaled cascade FONT (a raw ancestor `Style` overlay, a scaled subtree)
//!    and a scaled type RAMP move every menu surface PROPORTIONALLY.
//! 2. The retired slot is inert at EVERY paint site (band-aid immunity: a fix
//!    that de-slots only the `Action` label fails here).
//! 3. The row binds to its OWN named step: its advance keeps the
//!    `small : body` relationship to the band at every cascade, so binding
//!    `small = body` makes the row body-sized (CARD A5) — the relationship, not
//!    a pixel size.
//! 4. A per-instance widget property still outranks the cascade.
//! 5. The RULE's other half is untouched: RESET properties still resolve from
//!    the sub-theme.
//!
//! # Assertion discipline
//!
//! Every arm is a relationship between TWO observations — a doubling, a
//! strict ordering, an equality across a theme change — never an absolute
//! width or an absolute pixel coordinate. Paragraph *heights* appear only
//! inside ratios (`h(2c) / h(c)`), never as pinned values.
//!
//! The one thing this file deliberately does NOT re-derive is *"the default
//! cascade resolves to exactly `13.0` / `14.0` / `16.0`"*. That is an exact
//! `f32` identity of the ratio arithmetic and is pinned at the resolution
//! point itself, in `menu_chrome`'s unit tests
//! (`default_cascade_resolves_the_historic_type_sizes_exactly`), where it can
//! be asserted exactly instead of inferred from shaped geometry. The sibling
//! `behav_menu_family_type_and_chrome_ssot` file pins that EVERY paint site
//! routes through that one resolution point, so the two together carry the
//! byte-identical-default requirement.

#![forbid(unsafe_code)]

use common::{on_main, MockPainter, PaintCall};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform_services::{MenuDef, MenuItem, MenuRole};
use openapp_style::{cascade, Style, Styleable, Theme};
use openapp_widget::{WidgetArena, WidgetId};
use openapp_widgets::{menu_button, Menu};
type FixtureConfig = Rc<dyn Fn(&Theme) -> openapp_widgets_testkit::PaintFixture>;

// ─── Harness ───────────────────────────────────────────────────────────

/// Paint `w` under an explicit resolved app [`Theme`] (`PaintCtx::app_theme`,
/// the channel `Theme::menu` rides) AND an explicit cascaded
/// [`ComputedStyle`] (`PaintCtx::theme`, the channel the tree cascade rides).
fn paint_with(
    w: &dyn openapp_widget::Widget,
    bounds: Rect,
    app: &Theme,
    cascaded: FixtureConfig,
) -> MockPainter {
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = cascaded(app).clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            id,
            &arena,
        );
        openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);
    }
    painter
}

fn paragraph_sizes(mock: &MockPainter) -> Vec<Size> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(*intrinsic_size),
            _ => None,
        })
        .collect()
}

fn solid_fills(mock: &MockPainter) -> Vec<(Rect, Color)> {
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

fn panel_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(40.0, 70.0),
        size: Size {
            width: 320.0,
            height: 520.0,
        },
    }
}

/// One row of every label-bearing variant — the fixture that makes a
/// "de-slotted only the `Action` arm" band-aid fail.
fn all_variants() -> Vec<MenuItem> {
    vec![
        MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_subtheme_rule_inherited_type_is_a_cascade_ratio.rs:166", openapp_signals::Event::new()),
        MenuItem::Separator,
        MenuItem::submenu(MenuDef::new(
            "Recent Documents",
            vec![MenuItem::item("Quarterly Report", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_subtheme_rule_inherited_type_is_a_cascade_ratio.rs:170", openapp_signals::Event::new())],
        )),
        MenuItem::disabled("Reopen Closed Tab"),
        MenuItem::command("g83.unregistered.command"),
        MenuItem::predefined(MenuRole::SelectAll),
    ]
}

/// A cascade whose `font_size` is the theme's body face — built by the real
/// producer, `ComputedStyle::from_theme`, so the arm exercises the path the
/// runtime actually seeds `paint_subtree` with (and that a `with_theme` scope
/// re-roots at), not a poked field.
fn cascade_from_body_face(body: f32) -> FixtureConfig {
    Rc::new(move |app| {
        let mut t = app.clone();
        t.type_scale.body = body;
        openapp_widgets_testkit::PaintFixture::new(&t)
    })
}

/// A cascade an ANCESTOR produced by applying its own overlay — the other real
/// producer (`paint_subtree`'s per-node cascade for a node that declares an
/// inherited `Styled` property, e.g. `.font_size(..)`).
fn cascade_from_ancestor_overlay(font_size: f32) -> FixtureConfig {
    Rc::new(move |app| {
        openapp_widgets_testkit::PaintFixture::new(app).inherited(|style| {
            *style = cascade(
                style,
                &Style::default().with_font_size(openapp_style::FontSize::Px(font_size)),
            );
        })
    })
}

/// A cascade whose whole TYPE RAMP is scaled by `k` (every
/// [`openapp_style::TypeScale`] step, body included) — the CARD A5 channel for
/// "make everything proportionally bigger". Because `small` scales WITH `body`,
/// the row's named step grows in lockstep, so a scaled ramp moves the row (a
/// body step scaled ALONE would not — the row binds to `small`, an independent
/// token).
fn cascade_from_scaled_ramp(k: f32) -> FixtureConfig {
    Rc::new(move |app| {
        let mut t = app.clone();
        t.type_scale.caption *= k;
        t.type_scale.small *= k;
        t.type_scale.body *= k;
        t.type_scale.title *= k;
        t.type_scale.heading *= k;
        openapp_widgets_testkit::PaintFixture::new(&t)
    })
}

/// The default light theme's body face — the fixtures' 1× reference.
fn body_face() -> f32 {
    Theme::light().font_size_body()
}

fn menu_run_sizes(app: &Theme, cascaded: FixtureConfig) -> Vec<Size> {
    let menu = Menu::new(all_variants());
    paragraph_sizes(&paint_with(&menu, panel_bounds(), app, cascaded))
}

// ─── 1. The cascade reaches the row, proportionally ────────────────────

/// **Doubling the cascade doubles every menu run** — through the two channels
/// that legitimately scale a menu row under CARD A5: a raw ancestor `Style`
/// overlay (a scaled subtree) and a scaled type RAMP (small moving with body).
///
/// This is the leg the G83 slot made impossible: with an absolute `Some(13.0)`
/// slot outranking the cascade, both routes left every run bit-for-bit
/// unchanged. (A themed BODY step ALONE is deliberately NOT a route here — A5
/// binds the row to the independent `small` token, so body-only does not move
/// it; that is pinned by `the_row_binds_to_its_named_step_not_the_body_face`.)
///
/// The `2×` is asserted as a RATIO between two measurements of the same run,
/// never as a pixel size. The observable is intrinsic WIDTH — the sum of the
/// run's glyph advances, which is linear in the shaped size. Intrinsic HEIGHT
/// is deliberately NOT used for the ratio: Skia quantizes line metrics to
/// whole pixels (a `16.0`-tall run doubles to `31.0`, not `32.0`), so a height
/// ratio would encode a rounding artefact rather than the invariant. Height is
/// still checked, but only for the direction it can honestly report.
#[test]
fn doubling_the_cascade_doubles_every_menu_run() {
    on_main(|| {
        let app = Theme::light();
        for (route, one_x, two_x) in [
            // CARD A5 — a raw ancestor `Style { font_size }` overlay (a scaled
            // subtree) scales the row: the cascaded font drives `type_step`'s
            // numerator.
            (
                "ancestor Style overlay",
                cascade_from_ancestor_overlay(body_face()),
                cascade_from_ancestor_overlay(body_face() * 2.0),
            ),
            // CARD A5 — scaling the WHOLE type ramp (small moves WITH body)
            // scales the row too. (A body step scaled ALONE would NOT — the row
            // binds to the independent `small` token; that is
            // `the_row_binds_to_its_named_step_not_the_body_face` below and the
            // sibling behav_a5 file.)
            (
                "scaled type ramp",
                cascade_from_scaled_ramp(1.0),
                cascade_from_scaled_ramp(2.0),
            ),
        ] {
            let small = menu_run_sizes(&app, one_x);
            let large = menu_run_sizes(&app, two_x);
            assert!(
                small.len() >= 5,
                "fixture must draw a run per label-bearing variant, saw {}",
                small.len()
            );
            assert_eq!(small.len(), large.len(), "{route}: run count must match");
            for (i, (a, b)) in small.iter().zip(large.iter()).enumerate() {
                let ratio = b.width / a.width;
                assert!(
                    (ratio - 2.0).abs() < 0.01,
                    "{route}: run {i} is not a RATIO of the cascade — doubling \
                     the cascaded size scaled its advance by {ratio}× \
                     ({a:?} -> {b:?})"
                );
                assert!(
                    b.height > a.height,
                    "{route}: run {i} did not grow taller ({a:?} -> {b:?})"
                );
            }
        }
    });
}

/// **The row binds to its OWN named step, not to the body face (CARD A5).** An
/// NSMenu row is the `small` step. The row's advance therefore keeps the
/// `small : body` RELATIONSHIP to the band (which resolves the `body` step) —
/// so at the default ramp (`small < body`) the row is strictly UNDER the band,
/// and binding `small = body` makes the row exactly the band face.
///
/// The teeth cut both ways against a wrong mechanism:
/// - a regression that dropped the step (row == band always) fails the default
///   `<` arm;
/// - the old `13/14`-RATIO-of-the-BODY mechanism — which forced the row to stay
///   `13/14` of the band at EVERY body face — fails the `small = body` arm,
///   because a themed body face would still shrink the row to `13/14` of it
///   instead of leaving it body-sized. That is exactly the capability review
///   flaw #1 wanted and the ratio rule could not give.
///
/// Observed as an ordering / equality between two runs of the SAME label: the
/// menu row's run vs the same label shaped at the band face (the `MenuBar`
/// title path). A relationship, never a pixel size.
#[test]
fn the_row_binds_to_its_named_step_not_the_body_face() {
    on_main(|| {
        const LABEL: &str = "Duplicate Selection";
        let app = Theme::light();

        // The SAME label through the BAND resolver — a menu-bar title — under a
        // given cascade.
        let band_run = |cascaded: FixtureConfig| -> Size {
            let bar = openapp_widgets::MenuBar::new(MenuDef::new(
                "root",
                vec![MenuItem::submenu(MenuDef::new(LABEL, vec![]))],
            ));
            let strip: Rect = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 600.0,
                    height: 28.0,
                },
            };
            let fixture = cascaded(&app);
            let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
            runtime.subscribe_theme(openapp_signals::Signal::new(app.clone()));
            runtime.set_theme(fixture.computed_style().clone());
            let (root, _) = runtime.insert_dyn_scoped(Box::new(bar));
            runtime.set_root(root);
            runtime.layout(strip.size);
            let mut painter = MockPainter::new();
            openapp_widgets_testkit::paint_prepared_fixture(&mut runtime, &mut painter);
            let runs = paragraph_sizes(&painter);
            assert_eq!(runs.len(), 1);
            runs[0]
        };
        let row_run = |cascaded: FixtureConfig| -> Size {
            let row = Menu::new(vec![MenuItem::item(LABEL, None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_subtheme_rule_inherited_type_is_a_cascade_ratio.rs:340", openapp_signals::Event::new())]);
            let runs = paragraph_sizes(&paint_with(&row, panel_bounds(), &app, cascaded));
            assert_eq!(runs.len(), 1);
            runs[0]
        };

        // 1. Default ramp (`small < body`): the row stays strictly under the
        //    band, at every body face — a scaled ramp scales BOTH, preserving
        //    the ordering.
        for k in [1.0_f32, 2.0, 0.5] {
            let c = cascade_from_scaled_ramp(k);
            assert!(
                row_run(c.clone()).width < band_run(c).width,
                "at ramp scale {k} the default menu row (`small`) must stay under \
                 the band (`body`)"
            );
        }

        // 2. Binding `small = body` makes the row EXACTLY the band face — the
        //    capability the widget-intrinsic ratio could not express. Robust to
        //    a themed body: prove it at the default body AND at a doubled one.
        for body in [body_face(), body_face() * 2.0] {
            let mut t = Theme::light();
            t.type_scale.body = body;
            t.type_scale.small = body;
            let c: FixtureConfig = Rc::new(move |_| openapp_widgets_testkit::PaintFixture::new(&t));
            assert_eq!(
                row_run(c.clone()).width,
                band_run(c).width,
                "with small == body (body face {body}) the menu row must render at \
                 the band face — the theme can say menu rows are body-sized"
            );
        }
    });
}

// ─── 2. The retired slot is inert, everywhere ──────────────────────────

/// **`Theme::menu.item.font_size` moves NOTHING, at every paint site.**
///
/// Band-aid immunity: the all-variants fixture draws the row label, the
/// accelerator column, the `✓` gutter, the submenu title, the disabled label
/// and the registry-resolved `Command` diagnostic. A fix that removed the slot
/// from one arm and left it in another leaves at least one run moving and
/// fails here, index for index.
#[test]
fn the_retired_type_slot_is_inert_at_every_paint_site() {
    on_main(|| {
        // CARD B1: there is no theme `menu.item.font_size` slot to hijack — the
        // menu row size is the cascade's named `small` step, a pure function of
        // the CASCADE, independent of the app `Theme`. So the SAME cascade yields
        // the SAME run sizes whatever theme is installed (light vs dark carry the
        // byte-identical type ramp). A regression that reintroduced a theme
        // type-size path would move one of these.
        let cascaded = cascade_from_body_face(body_face());
        let light = menu_run_sizes(&Theme::light(), cascaded.clone());
        let dark = menu_run_sizes(&Theme::dark(), cascaded.clone());
        assert_eq!(
            light, dark,
            "the menu run sizes are a function of the CASCADE, not the theme — \
             a theme type path would move them"
        );
    });
}

// The pure SHAPE half of the rule — that no built-in sub-theme slot in ANY
// widget kind carries an inherited property, and that the ON-companion
// `color` carve-out only applies where the same slot owns the fill — is gated
// in `openapp-style/tests/conf_subtheme_slots_carry_no_type_size.rs`, next to
// the `Theme` it constrains. This file owns the BEHAVIOURAL half.

// ─── 3. The RULE's other half is untouched ─────────────────────────────

/// **RESET properties still resolve from the per-instance PART override.** The
/// rule removes a competing path for INHERITED properties only; the box/chrome
/// half is uncontested and must keep working. CARD B1: the per-instance path is
/// now the B6 `row_style` PART override, not a theme sub-theme mutation.
#[test]
fn reset_properties_still_resolve_from_the_part_override() {
    on_main(|| {
        let cascaded = cascade_from_body_face(body_face());

        // `item.background` — a RESET property, opt-in, `None` by default.
        let stock = Menu::new(vec![MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_subtheme_rule_inherited_type_is_a_cascade_ratio.rs:423", openapp_signals::Event::new())]);
        let stock_fills = solid_fills(&paint_with(
            &stock,
            panel_bounds(),
            &Theme::light(),
            cascaded.clone(),
        ));
        let ink = Color::rgb(0x12, 0x34, 0x56);
        let themed = Menu::new(vec![MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_subtheme_rule_inherited_type_is_a_cascade_ratio.rs:431", openapp_signals::Event::new())])
            .row_style(openapp_widget::InkSurfaceStyle::new().background(Paint::Solid(ink)));
        let themed_fills = solid_fills(&paint_with(
            &themed,
            panel_bounds(),
            &Theme::light(),
            cascaded,
        ));

        assert!(
            !stock_fills.iter().any(|(_, c)| *c == ink),
            "the sentinel must not appear before it is styled in"
        );
        assert!(
            themed_fills.iter().any(|(_, c)| *c == ink),
            "the resting-row PART background override is a RESET property and \
             must reach the paint"
        );
    });
}

// ─── 4. A widget property still outranks the cascade ───────────────────

/// **Level 1 survives.** `Menu` has no per-instance font-size builder, so the
/// menu family's widget-property tier lives on its TRIGGER: `MenuButton`'s own
/// `Style` slot (the GAPS G70 ladder). The cascade — however it was produced —
/// must not reach past it.
#[test]
fn a_widget_property_outranks_the_cascade() {
    on_main(|| {
        let strip = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 320.0,
                height: 28.0,
            },
        };
        let sized = || {
            menu_button(MenuDef::new("Format", vec![]))
                .style(Style::default().with_font_size(openapp_style::FontSize::Px(20.0)))
        };
        let a = sized();
        let b = sized();
        let small = paragraph_sizes(&paint_with(
            &a,
            strip,
            &Theme::light(),
            cascade_from_body_face(body_face()),
        ));
        let large = paragraph_sizes(&paint_with(
            &b,
            strip,
            &Theme::light(),
            cascade_from_body_face(body_face() * 2.0),
        ));
        assert!(!small.is_empty(), "the trigger draws a label");
        assert_eq!(
            small, large,
            "a per-instance widget property is the most specific level — the \
             cascade must not reach past it"
        );
    });
}
