//! **Heat 1 / U5-7 (+ U5-11 part A) — the FindBar's buttons and fields are
//! stock chrome: their fills are the `defaults` packs, every pressable region
//! answers the pointer, a region with nothing to act on dims, and their lines
//! follow the theme's line tokens.**
//!
//! * `replace_buttons_fill_like_stock_buttons` — under a PROBE theme
//!   (`primary` / `secondary` moved to unpaintable colours) the Replace and
//!   Replace-all plates paint the fill a stock Secondary / Primary Button
//!   paints under the same theme. Compared as RESOLVED fills (both read from
//!   recorded paint ops), no pinned value. RED before U5-7: the plates are a
//!   private 17 % ink-over-backdrop mix and the accent deepened 10 % to navy.
//! * `replace_all_answers_the_pointer` — the live bar (⌘F on a document, a
//!   matching query, replace mode): hovering Replace all changes its pixels,
//!   pressing it changes them again; the same for Replace, NavPrev, NavNext
//!   and Close (hover). RED before U5-7: no region has a pointer state.
//! * `regions_without_a_match_dim` — with a query that matches nothing, the
//!   Replace / Replace-all plates sit closer to the bar's backdrop than with a
//!   match (the pack's `disabled` rung). RED before U5-7: no disabled look.
//! * `find_bar_lines_and_the_loading_track_follow_increase_contrast` (U5-11
//!   A) — under increase-contrast the bar's hairline, the fields' resting ring
//!   and the loading Button's on-ground spinner track are not lighter than
//!   with it off.

#![forbid(unsafe_code)]

use crate::findbar_fixture::FindBarFixture;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_text::EditHistory;
use openapp_widget::build_arena::detached_build;
use openapp_widget::{FindBarOverlay as _, FindBarRegion, Widget, WidgetApp};
use openapp_widgets::{button, column, find_bar, text_field, ButtonVariant};
use openapp_widgets_testkit::{paint_prepared_fixture, PaintFixture};

type WPoint = openapp_geo::space::Point<openapp_geo::space::Window>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
const PROBE_PRIMARY: Color = Color::rgb(0xE6, 0x19, 0xC8);
const PROBE_SECONDARY: Color = Color::rgb(0xC8, 0xE6, 0x19);

fn viewport() -> Rect {
    Rect::new(0.0, 0.0, VIEW.width, VIEW.height)
}
fn center(r: Rect) -> WPoint {
    WPoint::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}
fn same_rect(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.5
        && (a.origin.y - b.origin.y).abs() < 0.5
        && (a.size.width - b.size.width).abs() < 0.5
        && (a.size.height - b.size.height).abs() < 0.5
}
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
}

fn probe_theme() -> Theme {
    let mut t = Theme::light();
    t.primary = PROBE_PRIMARY;
    t.secondary = PROBE_SECONDARY;
    t
}

/// The solid FillRrect colours a stock Button of `variant` paints under `theme`.
fn stock_button_fills(theme: &Theme, variant: ButtonVariant) -> Vec<Color> {
    let b = detached_build(|| button("Replace").variant(variant));
    let mut p = MockPainter::new();
    paint_prepared_fixture(
        (
            &b as &dyn Widget,
            Rect::new(0.0, 0.0, 120.0, 28.0),
            &PaintFixture::new(theme),
        ),
        &mut p,
    );
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                paint: Paint::Solid(c),
                ..
            }
            | PaintCall::FillRect {
                paint: Paint::Solid(c),
                ..
            } => Some(*c),
            _ => None,
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=under a probe theme the FindBar's Replace / Replace-all plates paint the resolved fill a stock Secondary / Primary Button paints
#[test]
fn replace_buttons_fill_like_stock_buttons() {
    crate::common::on_main(|| {
        setup();
        let theme = probe_theme();
        let mut bar = FindBarFixture::new(find_bar().build(), viewport());
        bar.toggle_replace_mode();
        let mut p = MockPainter::new();
        bar.paint(&mut p, &theme);
        let mut failures = Vec::new();
        for (region, variant) in [
            (FindBarRegion::ReplaceBtn, ButtonVariant::Secondary),
            (FindBarRegion::ReplaceAllBtn, ButtonVariant::Primary),
        ] {
            let r = bar
                .region_rect_for_test(openapp_geo::LayoutDirection::Ltr, viewport(), region, true)
                .unwrap_or_else(|| panic!("{region:?} resolves in replace mode"));
            let plate: Vec<Color> = p
                .calls
                .iter()
                .filter_map(|c| match c {
                    PaintCall::FillRrect {
                        rect,
                        paint: Paint::Solid(c),
                        ..
                    } if same_rect(*rect, r) => Some(*c),
                    _ => None,
                })
                .collect();
            let stock = stock_button_fills(&theme, variant);
            assert!(
                !stock.is_empty(),
                "precondition: a stock {variant:?} Button paints a solid fill"
            );
            if plate.is_empty() || !plate.iter().all(|c| stock.contains(c)) {
                failures.push(format!("{region:?}: plate fill(s) {plate:?}, a stock {variant:?} Button paints {stock:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-7] the FindBar's replace plates are not the stock button fills:\n{}",
            failures.join("\n")
        );
    });
}

/// A live window: a document field, ⌘F, the query typed, replace mode open,
/// the replacement typed (equal to the query, so Replace all keeps the matches).
fn live_bar(query: &str) -> HeadlessHarness<WidgetApp> {
    // w5-148: a window has no find bar until the app installs the stock one.
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            column().child(
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "alpha beta alpha gamma".to_string(),
                )))
                .build(),
            ),
        )
    })
    .with_find_bar(openapp_widgets::find_bar_surface);
    let mut h = openapp_widgets_testkit::MountSpec::new(VIEW).install(app);
    h.tick_until_idle();
    let doc = h
        .app()
        .runtime(WindowId::MAIN)
        .and_then(|rt| {
            rt.bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| {
                    rt.arena()
                        .get(*id)
                        .is_some_and(|w| w.type_name().starts_with("TextField"))
                })
                .map(|(_, r)| r)
        })
        .expect("the document field is mounted");
    let _ = h.mouse_down(center(doc));
    let _ = h.mouse_up(center(doc));
    // The window's FindBarController (the Cmd+F menu command's target),
    // drained on the next focus event; the chord is the fallback.
    openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN)
        .find_bar()
        .show();
    let _ = h.dispatch_event(&openapp_platform::event::UiEvent::FocusGained);
    h.tick_until_idle();
    if h.app()
        .runtime(WindowId::MAIN)
        .and_then(|rt| rt.find_bar_content_bounds_for_test())
        .is_none()
    {
        let _ = h.chord(Modifiers::CMD, Key::Character("f".to_string()));
        h.tick_until_idle();
    }
    let up = h
        .app()
        .runtime(WindowId::MAIN)
        .and_then(|rt| rt.find_bar_content_bounds_for_test())
        .is_some();
    assert!(up, "precondition: ⌘F surfaces the find bar");
    h.type_str(query);
    h.tick_until_idle();
    let disc = region(&h, FindBarRegion::Disclosure, false);
    let _ = h.mouse_down(center(disc));
    let _ = h.mouse_up(center(disc));
    h.tick_until_idle();
    let field = region(&h, FindBarRegion::ReplaceField, true);
    let _ = h.mouse_down(center(field));
    let _ = h.mouse_up(center(field));
    h.type_str(query);
    let _ = h.mouse_move(WPoint::new(4.0, VIEW.height - 4.0));
    h.tick_until_idle();
    h
}

fn region(h: &HeadlessHarness<WidgetApp>, r: FindBarRegion, replace: bool) -> Rect {
    let w = h
        .app()
        .runtime(WindowId::MAIN)
        .and_then(|rt| rt.find_bar_region_rect_for_test(r, replace))
        .unwrap_or_else(|| panic!("{r:?} resolves on the surfaced bar"));
    // The window rect, read as the framebuffer's (unit scale) committed rect.
    Rect::new(w.origin.x, w.origin.y, w.size.width, w.size.height)
}

fn crop(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> Vec<[u8; 4]> {
    let fb = h.framebuffer_rgba();
    let w = VIEW.width as usize;
    let mut out = Vec::new();
    for y in (r.origin.y.ceil() as usize)..((r.origin.y + r.size.height).floor() as usize) {
        for x in (r.origin.x.ceil() as usize)..((r.origin.x + r.size.width).floor() as usize) {
            let i = (y * w + x) * 4;
            out.push([fb[i], fb[i + 1], fb[i + 2], fb[i + 3]]);
        }
    }
    out
}
fn differing(a: &[[u8; 4]], b: &[[u8; 4]]) -> usize {
    a.iter()
        .zip(b)
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 4))
        .count()
}

// SEAM-TEST-TAXONOMY: cell=INPUT × L8; kind=behavioural; mechanism=on the live bar, hovering then pressing Replace all changes its pixels each time; Replace / NavPrev / NavNext / Close answer a hover
#[test]
fn replace_all_answers_the_pointer() {
    crate::common::on_main(|| {
        setup();
        let mut h = live_bar("alpha");
        let mut failures = Vec::new();
        for (region_id, press) in [
            (FindBarRegion::ReplaceAllBtn, true),
            (FindBarRegion::ReplaceBtn, false),
            (FindBarRegion::NavPrev, false),
            (FindBarRegion::NavNext, false),
            (FindBarRegion::Close, false),
        ] {
            // The bar is in replace mode: every region resolves in its geometry.
            let r = region(&h, region_id, true);
            let _ = h.mouse_move(WPoint::new(4.0, VIEW.height - 4.0));
            h.tick_until_idle();
            let rest = crop(&mut h, r);
            let _ = h.mouse_move(center(r));
            h.tick_until_idle();
            let hover = crop(&mut h, r);
            if differing(&rest, &hover) == 0 {
                failures.push(format!(
                    "{region_id:?}: a hover leaves its pixels unchanged"
                ));
            }
            if press {
                let _ = h.mouse_down(center(r));
                h.tick_until_idle();
                let pressed = crop(&mut h, r);
                let _ = h.mouse_up(center(r));
                h.tick_until_idle();
                if differing(&hover, &pressed) == 0 {
                    failures.push(format!(
                        "{region_id:?}: a press leaves its hovered pixels unchanged"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-7] FindBar regions do not answer the pointer:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=behavioural; mechanism=with no match the Replace / Replace-all plates sit closer to the bar backdrop than with a match (the disabled rung)
#[test]
fn regions_without_a_match_dim() {
    crate::common::on_main(|| {
        setup();
        let dist = |p: [u8; 4], q: [u8; 4]| (0..3).map(|i| p[i].abs_diff(q[i]) as u32).sum::<u32>();
        let mut matched = live_bar("alpha");
        let mut unmatched = live_bar("zzzz");
        let mut failures = Vec::new();
        for region_id in [FindBarRegion::ReplaceBtn, FindBarRegion::ReplaceAllBtn] {
            let r = region(&matched, region_id, true);
            // A plate pixel clear of its label (the capsule's leading quarter,
            // mid height) and the backdrop just outside the plate.
            let plate = Rect::new(
                r.origin.x + r.size.height * 0.5,
                r.origin.y + r.size.height * 0.5,
                1.0,
                1.0,
            );
            let ground = Rect::new(r.origin.x - 3.0, r.origin.y + r.size.height * 0.5, 1.0, 1.0);
            let (on, off) = (crop(&mut matched, plate)[0], crop(&mut unmatched, plate)[0]);
            let (g_on, g_off) = (
                crop(&mut matched, ground)[0],
                crop(&mut unmatched, ground)[0],
            );
            if dist(off, g_off) >= dist(on, g_on) {
                failures.push(format!(
                    "{region_id:?}: with no match its plate {off:?} is not closer to the backdrop \
                    {g_off:?} than with a match ({on:?} over {g_on:?})"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-7] a FindBar region with nothing to act on does not dim:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=under increase-contrast the FindBar's hairline, its fields' resting ring and the loading Button's on-ground spinner track are not lighter than with it off
#[test]
fn find_bar_lines_and_the_loading_track_follow_increase_contrast() {
    crate::common::on_main(|| {
        setup();
        let mut ic = AccessibilityPreferences::default();
        ic.increase_contrast = true;
        let mut failures = Vec::new();
        for host in [Theme::light(), Theme::dark()] {
            let adapted = host.adapted_for_accessibility(&ic);
            let mut bar = FindBarFixture::new(find_bar().build(), viewport());
            bar.toggle_replace_mode();
            let paint = |t: &Theme| {
                let mut p = MockPainter::new();
                bar.paint(&mut p, t);
                p.calls
            };
            let (off, on) = (paint(&host), paint(&adapted));
            // Every bar line (the hairline, both field rings) is a solid
            // StrokeRrect; paired heaviest-to-heaviest, none may get lighter.
            let alphas = |calls: &[PaintCall]| {
                let mut a: Vec<u8> = calls
                    .iter()
                    .filter_map(|c| match c {
                        PaintCall::StrokeRrect {
                            paint: Paint::Solid(c),
                            ..
                        } => Some(c.a()),
                        _ => None,
                    })
                    .collect();
                a.sort_unstable();
                a
            };
            let (a_off, a_on) = (alphas(&off), alphas(&on));
            if a_off.is_empty()
                || a_off.len() != a_on.len()
                || a_on.iter().zip(&a_off).any(|(n, f)| n < f)
            {
                failures.push(format!(
                    "FindBar lines ({}): IC stroke alphas {a_on:?} vs off {a_off:?}",
                    if host.is_dark() { "dark" } else { "light" }
                ));
            }
            let track = |t: &Theme| {
                let b = detached_build(|| button("OK").loading(true));
                let mut p = MockPainter::new();
                paint_prepared_fixture(
                    (
                        &b as &dyn Widget,
                        Rect::new(0.0, 0.0, 120.0, 32.0),
                        &PaintFixture::new(t),
                    ),
                    &mut p,
                );
                let s: Vec<Color> = p
                    .calls
                    .iter()
                    .filter_map(|c| match c {
                        PaintCall::StrokePath {
                            paint: Paint::Solid(c),
                            ..
                        } => Some(*c),
                        _ => None,
                    })
                    .collect();
                s[s.len() - 2]
            };
            let (t_off, t_on) = (track(&host), track(&adapted));
            if t_on.a() < t_off.a() {
                failures.push(format!(
                    "loading Button track ({}): IC {t_on:?} is lighter than off {t_off:?}",
                    if host.is_dark() { "dark" } else { "light" }
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-11 A] FindBar lines / the loading track ignore increase-contrast:\n{}",
            failures.join("\n")
        );
    });
}
