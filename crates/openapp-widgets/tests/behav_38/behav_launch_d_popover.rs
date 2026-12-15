//! **Launch-widgets heat, lane D — the popover.**
//!
//! `popover(open, build).trigger(widget)` is a panel anchored to the trigger
//! it wraps, composed from `popup_when` + `anchor_target` + the popup solve's
//! flip-on-overflow + THE popup panel. The real widget, mounted, opened by
//! its trigger:
//!
//! * it opens below the trigger by default and flips above near the window's
//!   bottom edge; `Above` opens above;
//! * `Leading` / `Trailing` resolve per layout direction (the leading side is
//!   the left in LTR, the right in RTL);
//! * focus moves into the popover; Escape and an outside click close it and
//!   focus returns to the trigger (opened by a click or by the keyboard);
//! * a nested popover (built in its parent's body, `within` the parent's
//!   binding) closes with it;
//! * the panel paints the theme's popup roles (surface floor, rule frame) in
//!   light and dark, `panel_style` reaches its pixels, and nothing paints
//!   outside the panel (no arrow);
//! * AX: a `Group` named by the trigger, a `Dialog` when it holds a form.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, SurfaceStyle, Widget, WidgetApp};
use openapp_widgets::{button, column, popover, row, text, text_field_bound, PopoverSide};

use crate::common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};
/// How far a directional popup may sit from its trigger's box: the trigger's
/// armed ring reach (w3-37), never more.
const REACH: f32 = 8.0;
const SLOP: f32 = 0.5;

/// What the popover shows.
#[derive(Clone, Copy, PartialEq)]
enum Body {
    /// A line of text and a focusable "Done" button.
    Info,
    /// A text field: a form.
    Form,
}

struct Fixture {
    /// The trigger's offset from the window's top-leading corner.
    at: (f32, f32),
    side: Option<PopoverSide>,
    body: Body,
    style: Option<SurfaceStyle>,
    dir: LayoutDirection,
}

impl Fixture {
    fn new(at: (f32, f32)) -> Self {
        Self {
            at,
            side: None,
            body: Body::Info,
            style: None,
            dir: LayoutDirection::Ltr,
        }
    }
}

struct Mounted {
    h: HeadlessHarness<WidgetApp>,
    open: Signal<bool>,
    trigger: WidgetId,
}

fn body(kind: Body) -> Box<dyn Widget> {
    match kind {
        Body::Info => Box::new(column().child(text("Details")).child(button("Done"))),
        Body::Form => {
            Box::new(column().child(text_field_bound(Signal::new(String::from("Ada"))).build()))
        }
    }
}

fn mount(f: Fixture) -> Mounted {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let open = Signal::new(false);
    let (side, kind, style) = (f.side, f.body, f.style.clone());
    let (lead, top) = f.at;
    let app = WidgetApp::new({
        let open = open.clone();
        move || {
            let trigger = button("Info");
            trigger.clicked().listen({
                let open = open.clone();
                move |_| open.set(true)
            });
            let mut pop = popover(open.clone(), move || body(kind)).trigger(trigger);
            if let Some(side) = side {
                pop = pop.placement(side);
            }
            if let Some(style) = style.clone() {
                pop = pop.panel_style(style);
            }
            WidgetApp::root(
                column()
                    .child(column().height(top))
                    .child(row().child(row().width(lead)).child(pop)),
            )
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, f.dir);
    let _ = h.tick();
    let _ = h.tick();
    let trigger = h
        .find(Query::label("Info"))
        .unique_ax()
        .and_then(|hit| hit.widget_id())
        .expect("the trigger button");
    Mounted { h, open, trigger }
}

fn frames(h: &mut HeadlessHarness<WidgetApp>) {
    for _ in 0..3 {
        let _ = h.tick();
    }
}

/// The open popover's panel, in window coordinates.
fn panel(h: &HeadlessHarness<WidgetApp>) -> Option<Rect> {
    let found = h.find(Query::type_name("PopupPanel"));
    assert!(
        found.len() <= 1,
        "one popover panel at most, found {}",
        found.len()
    );
    found.first().and_then(|m| h.widget_bounds(m.owner))
}

fn open_by_click(m: &mut Mounted) -> Result<Rect, String> {
    let _ = m.h.click(m.trigger);
    frames(&mut m.h);
    if !m.open.peek() {
        return Err("clicking the trigger did not set `open`".into());
    }
    panel(&m.h).ok_or_else(|| {
        format!(
            "`open` reads true but no panel is shown ({} popups)",
            m.h.open_popup_count()
        )
    })
}

fn right(r: Rect) -> f32 {
    r.origin.x + r.size.width
}

fn bottom(r: Rect) -> f32 {
    r.origin.y + r.size.height
}

/// `Some(gap)` when `gap` lies in `0 ..= REACH`.
fn within_reach(gap: f32) -> bool {
    (-SLOP..=REACH + SLOP).contains(&gap)
}

/// What is wrong with `p` as a popup on `side` of `t` in `dir`.
fn placement_fault(side: PopoverSide, dir: LayoutDirection, t: Rect, p: Rect) -> Option<String> {
    let rtl = dir == LayoutDirection::Rtl;
    let leading_aligned = if rtl {
        (right(p) - right(t)).abs() <= SLOP
    } else {
        (p.origin.x - t.origin.x).abs() <= SLOP
    };
    let ok = match side {
        PopoverSide::Below => within_reach(p.origin.y - bottom(t)) && leading_aligned,
        PopoverSide::Above => within_reach(t.origin.y - bottom(p)) && leading_aligned,
        // The leading side: the left in LTR, the right in RTL.
        PopoverSide::Leading if rtl => within_reach(p.origin.x - right(t)),
        PopoverSide::Leading => within_reach(t.origin.x - right(p)),
        PopoverSide::Trailing if rtl => within_reach(t.origin.x - right(p)),
        PopoverSide::Trailing => within_reach(p.origin.x - right(t)),
    };
    (!ok).then(|| format!("{side:?} in {dir:?}: panel {p:?} against trigger {t:?}"))
}

#[test]
fn it_opens_below_its_trigger_and_flips_above_near_the_window_bottom() {
    on_main(|| {
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            // The default side is Below.
            let mut m = mount(Fixture {
                dir,
                ..Fixture::new((40.0, 40.0))
            });
            match open_by_click(&mut m) {
                Ok(p) => {
                    let t = m.h.widget_bounds(m.trigger).expect("trigger bounds");
                    failures.extend(
                        placement_fault(PopoverSide::Below, dir, t, p)
                            .map(|f| format!("default side: {f}")),
                    );
                }
                Err(why) => failures.push(format!("{dir:?}: {why}")),
            }
            // Near the window's bottom edge there is no room below: it flips above.
            let mut m = mount(Fixture {
                dir,
                ..Fixture::new((40.0, 250.0))
            });
            match open_by_click(&mut m) {
                Ok(p) => {
                    let t = m.h.widget_bounds(m.trigger).expect("trigger bounds");
                    failures.extend(
                        placement_fault(PopoverSide::Above, dir, t, p)
                            .map(|f| format!("flip near the bottom: {f}")),
                    );
                }
                Err(why) => failures.push(format!("{dir:?} near the bottom: {why}")),
            }
            // `Above` opens above.
            let mut m = mount(Fixture {
                dir,
                side: Some(PopoverSide::Above),
                ..Fixture::new((40.0, 150.0))
            });
            match open_by_click(&mut m) {
                Ok(p) => {
                    let t = m.h.widget_bounds(m.trigger).expect("trigger bounds");
                    failures.extend(placement_fault(PopoverSide::Above, dir, t, p));
                }
                Err(why) => failures.push(format!("{dir:?} Above: {why}")),
            }
        }
        assert!(
            failures.is_empty(),
            "popover placement:\n{}",
            failures.join("\n")
        );
    });
}

#[test]
fn leading_and_trailing_resolve_per_layout_direction() {
    on_main(|| {
        let mut failures = Vec::new();
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            for side in [PopoverSide::Leading, PopoverSide::Trailing] {
                let mut m = mount(Fixture {
                    dir,
                    side: Some(side),
                    ..Fixture::new((160.0, 100.0))
                });
                match open_by_click(&mut m) {
                    Ok(p) => {
                        let t = m.h.widget_bounds(m.trigger).expect("trigger bounds");
                        failures.extend(placement_fault(side, dir, t, p));
                    }
                    Err(why) => failures.push(format!("{side:?} in {dir:?}: {why}")),
                }
            }
        }
        assert!(
            failures.is_empty(),
            "leading / trailing:\n{}",
            failures.join("\n")
        );
    });
}

/// The "Done" button inside the open popover.
fn done(h: &HeadlessHarness<WidgetApp>) -> Option<WidgetId> {
    h.find(Query::label("Done"))
        .unique_ax()
        .and_then(|hit| hit.widget_id())
}

#[test]
fn focus_moves_in_and_escape_or_an_outside_click_restores_the_trigger() {
    on_main(|| {
        let mut failures = Vec::new();
        for ending in ["Escape", "outside click"] {
            for opened_by in ["click", "keyboard"] {
                let mut m = mount(Fixture::new((40.0, 40.0)));
                let case = format!("opened by {opened_by}, closed by {ending}");
                if opened_by == "click" {
                    if let Err(why) = open_by_click(&mut m) {
                        failures.push(format!("{case}: {why}"));
                        continue;
                    }
                } else {
                    // Tab to the trigger, then activate it with Space.
                    for _ in 0..4 {
                        if m.h.focused_widget() == Some(m.trigger) {
                            break;
                        }
                        let _ = m.h.press_key(Key::Tab);
                        let _ = m.h.tick();
                    }
                    if m.h.focused_widget() != Some(m.trigger) {
                        failures.push(format!(
                            "{case}: precondition — Tab never focused the trigger"
                        ));
                        continue;
                    }
                    let _ = m.h.press_key(Key::Space);
                    frames(&mut m.h);
                    if !m.open.peek() || panel(&m.h).is_none() {
                        failures.push(format!(
                            "{case}: Space on the trigger did not show the popover"
                        ));
                        continue;
                    }
                }
                // Focus moves into the popover.
                let inside = done(&m.h);
                if inside.is_none() || m.h.focused_widget() != inside {
                    failures.push(format!("{case}: focus did not move into the popover (focused {:?}, Done {inside:?})", m.h.focused_widget()));
                }
                if ending == "Escape" {
                    let _ = m.h.press_key(Key::Escape);
                } else {
                    let _ = m.h.click_at(Point::new(390.0, 290.0));
                }
                frames(&mut m.h);
                if m.open.peek() {
                    failures.push(format!("{case}: `open` still reads true"));
                }
                if panel(&m.h).is_some() || m.h.open_popup_count() != 0 {
                    failures.push(format!("{case}: the popover is still shown"));
                }
                if m.h.focused_widget() != Some(m.trigger) {
                    failures.push(format!(
                        "{case}: focus went to {:?}, not back to the trigger {:?}",
                        m.h.focused_widget(),
                        m.trigger
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "popover focus:\n{}",
            failures.join("\n")
        );
    });
}

#[test]
fn a_nested_popover_within_its_parent_closes_with_it() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let (outer_open, inner_open) = (Signal::new(false), Signal::new(false));
        let app = WidgetApp::new({
            let (outer_open, inner_open) = (outer_open.clone(), inner_open.clone());
            move || {
                let trigger = button("Info");
                trigger.clicked().listen({
                    let open = outer_open.clone();
                    move |_| open.set(true)
                });
                let outer = popover(outer_open.clone(), {
                    let (outer_open, inner_open) = (outer_open.clone(), inner_open.clone());
                    move || {
                        let more = button("More");
                        more.clicked().listen({
                            let open = inner_open.clone();
                            move |_| open.set(true)
                        });
                        // The inner popover lives in the outer one's body, its
                        // trigger inside it.
                        let inner = popover(inner_open.clone(), || {
                            column().child(text("Inner")).child(button("Done"))
                        })
                        .placement(PopoverSide::Trailing)
                        .within(&outer_open)
                        .trigger(more);
                        column().child(text("Outer")).child(inner)
                    }
                })
                .trigger(trigger);
                WidgetApp::root(
                    column()
                        .child(column().height(40.0))
                        .child(row().child(row().width(40.0)).child(outer)),
                )
            }
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
        frames(&mut h);
        let trigger = h
            .find(Query::label("Info"))
            .unique_ax()
            .and_then(|hit| hit.widget_id())
            .expect("trigger");
        let _ = h.click(trigger);
        frames(&mut h);
        let Some(more) = h
            .find(Query::label("More"))
            .unique_ax()
            .and_then(|hit| hit.widget_id())
        else {
            panic!(
                "precondition: the outer popover did not open ({} popups, open={})",
                h.open_popup_count(),
                outer_open.peek()
            );
        };
        let _ = h.click(more);
        frames(&mut h);
        let mut failures = Vec::new();
        if h.open_popup_count() != 2 || !inner_open.peek() {
            failures.push(format!(
                "the inner popover did not open over the outer ({} popups)",
                h.open_popup_count()
            ));
        }
        // Escape closes only the inner one and gives focus back to its trigger.
        let _ = h.press_key(Key::Escape);
        frames(&mut h);
        if inner_open.peek() || !outer_open.peek() || h.open_popup_count() != 1 {
            failures.push(format!(
                "Escape: inner={} outer={} popups={}",
                inner_open.peek(),
                outer_open.peek(),
                h.open_popup_count()
            ));
        }
        if h.focused_widget() != Some(more) {
            failures.push(format!(
                "Escape on the inner popover: focus went to {:?}, not its trigger {more:?}",
                h.focused_widget()
            ));
        }
        // Reopen the inner one, then close the PARENT: both close.
        let _ = h.click(more);
        frames(&mut h);
        outer_open.set(false);
        frames(&mut h);
        if inner_open.peek() || h.open_popup_count() != 0 {
            failures.push(format!(
                "closing the parent left inner={} popups={}",
                inner_open.peek(),
                h.open_popup_count()
            ));
        }
        assert!(
            failures.is_empty(),
            "nested popover:\n{}",
            failures.join("\n")
        );
    });
}

/// `ink` composited over the opaque `floor` (the frame's rule ink is translucent).
fn over(ink: Color, floor: Color) -> Color {
    let a = ink.a() as f32 / 255.0;
    let mix = |i: u8, f: u8| (i as f32 * a + f as f32 * (1.0 - a)).round() as u8;
    Color::rgb(
        mix(ink.r(), floor.r()),
        mix(ink.g(), floor.g()),
        mix(ink.b(), floor.b()),
    )
}

fn distance(a: [u8; 4], b: Color) -> u32 {
    [(a[0], b.r()), (a[1], b.g()), (a[2], b.b())]
        .iter()
        .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs())
        .max()
        .unwrap_or(0)
}

/// Open the popover programmatically (no trigger state change), returning the
/// closed frame, the open frame and the panel.
fn open_frames(m: &mut Mounted) -> Result<(Vec<u8>, Vec<u8>, Rect), String> {
    frames(&mut m.h);
    let closed = m.h.framebuffer_rgba();
    m.open.set(true);
    frames(&mut m.h);
    let p = panel(&m.h).ok_or("`open.set(true)` showed no panel")?;
    Ok((closed, m.h.framebuffer_rgba(), p))
}

#[test]
fn the_panel_paints_the_popup_roles_light_and_dark_and_nothing_outside_it() {
    on_main(|| {
        let mut failures = Vec::new();
        for (name, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            let mut m = mount(Fixture::new((40.0, 40.0)));
            // The OS appearance, through the production theme cascade.
            m.h.env().set_system_theme(theme.clone());
            let (closed, open, p) = match open_frames(&mut m) {
                Ok(x) => x,
                Err(why) => {
                    failures.push(format!("{name}: {why}"));
                    continue;
                }
            };
            // The surface floor inside the frame, clear of the content.
            let mid = p.origin.y + p.size.height / 2.0;
            let floor = m.h.pixel_at_logical(p.origin.x + 4.0, mid);
            if distance(floor, theme.surface) > 2 {
                let page = m.h.pixel_at_logical(WIN.width - 4.0, WIN.height - 4.0);
                failures.push(format!("{name}: the panel floor is {floor:?}, not the theme surface {:?} (page {page:?})", theme.surface));
            }
            // THE rule ink as its frame (composited over the floor).
            let rule = over(openapp_style::defaults::rule(&theme), theme.surface);
            let frame = (-1..=2)
                .map(|dx| m.h.pixel_at_logical(p.origin.x + dx as f32, mid))
                .min_by_key(|px| distance(*px, rule))
                .expect("frame pixels");
            if distance(frame, rule) > 12 {
                failures.push(format!("{name}: no rule-ink frame at the panel's leading edge (closest {frame:?}, rule {rule:?})"));
            }
            // Nothing paints outside the panel: no arrow, no beak.
            let (pw, _) = m.h.physical_size();
            let (w, scale) = (pw as usize, pw as f32 / WIN.width);
            let mut outside = 0usize;
            for (i, (a, b)) in closed.chunks_exact(4).zip(open.chunks_exact(4)).enumerate() {
                if a == b {
                    continue;
                }
                let (x, y) = ((i % w) as f32 / scale, (i / w) as f32 / scale);
                let inside = x >= p.origin.x - 1.0
                    && x <= right(p) + 1.0
                    && y >= p.origin.y - 1.0
                    && y <= bottom(p) + 1.0;
                if !inside {
                    outside += 1;
                }
            }
            if outside != 0 {
                failures.push(format!(
                    "{name}: opening the popover changed {outside} px outside its panel {p:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "popover panel paint:\n{}",
            failures.join("\n")
        );
    });
}

#[test]
fn panel_style_reaches_the_panel_pixels() {
    on_main(|| {
        // A probe no theme paints.
        let probe = Color::rgb(17, 153, 61);
        let mut m = mount(Fixture {
            style: Some(SurfaceStyle::new().background(probe)),
            ..Fixture::new((40.0, 40.0))
        });
        m.h.env().set_system_theme(Theme::light());
        let (_, _, p) = open_frames(&mut m).expect("the popover opens");
        let floor =
            m.h.pixel_at_logical(p.origin.x + 4.0, p.origin.y + p.size.height / 2.0);
        assert!(
            distance(floor, probe) <= 2,
            "panel_style's background: the panel floor is {floor:?}, not the probe {probe:?}"
        );
        assert!(
            distance(floor, Theme::light().surface) > 2,
            "the stock surface still shows under panel_style"
        );
    });
}

#[test]
fn the_popover_is_a_group_named_by_its_trigger_and_a_dialog_when_it_holds_a_form() {
    on_main(|| {
        let mut failures = Vec::new();
        for (kind, role, other) in [
            (Body::Info, AxRole::Group, AxRole::Dialog),
            (Body::Form, AxRole::Dialog, AxRole::Group),
        ] {
            let mut m = mount(Fixture {
                body: kind,
                ..Fixture::new((40.0, 40.0))
            });
            m.open.set(true);
            frames(&mut m.h);
            if panel(&m.h).is_none() {
                failures.push(format!("{role:?}: `open.set(true)` showed no panel"));
                continue;
            }
            let named = m.h.find(Query::role(role, Some("Info"))).len();
            if named != 1 {
                failures.push(format!(
                    "expected one {role:?} named \"Info\" (the trigger), found {named}"
                ));
            }
            if !m.h.find(Query::role(other, Some("Info"))).is_empty() {
                failures.push(format!(
                    "the popover also publishes a {other:?} named \"Info\""
                ));
            }
        }
        assert!(failures.is_empty(), "popover AX:\n{}", failures.join("\n"));
    });
}
