//! **Launch-widgets heat, lane D — the widget-showcase Popover card.**
//!
//! Rebuilt from the showcase's constructors (the showcase crate is no
//! dev-dependency here): three popovers, each wrapping its button — Details
//! (below), Rename… (trailing, a form), Hint (above). Light, dark and
//! right-to-left, each popover opened in turn; and the card at the window's
//! bottom edge, where Details has no room below and flips above. Every open
//! panel lies inside the window and off its trigger. Dumped under
//! `launch_d_popover/<mode>_<popover>` for the LOOK.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Dimension, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    button, column, popover, row, text, text_field_bound, Button, Column, Popover, PopoverSide,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 640.0,
    height: 320.0,
};
const NAMES: [&str; 3] = ["Details", "Rename…", "Hint"];

fn close_button(open: Signal<bool>) -> Button {
    let done = button("Done");
    done.clicked().listen(move |_| open.set(false));
    done
}

fn demo<W: Widget + 'static>(
    label: &'static str,
    open: Signal<bool>,
    side: PopoverSide,
    body: impl Fn(Signal<bool>) -> W + 'static,
) -> Popover {
    let trigger = button(label);
    trigger.clicked().listen({
        let open = open.clone();
        move |_| open.set(true)
    });
    let close = open.clone();
    popover(open, move || body(close.clone()))
        .placement(side)
        .trigger(trigger)
}

/// The showcase's Popover card, its three popovers bound to `opens`.
fn card(opens: &[Signal<bool>; 3]) -> Column {
    column().gap(12.0).child(text("Popover")).child(
        row()
            .gap(12.0)
            .child(demo(
                NAMES[0],
                opens[0].clone(),
                PopoverSide::Below,
                |open| {
                    column()
                        .gap(8.0)
                        .child(text("Saved two minutes ago"))
                        .child(close_button(open))
                },
            ))
            .child(demo(
                NAMES[1],
                opens[1].clone(),
                PopoverSide::Trailing,
                |open| {
                    column()
                        .gap(8.0)
                        .child(
                            text_field_bound(Signal::new(String::from("Report.pdf")))
                                .build()
                                .width(Dimension::Px(200.0)),
                        )
                        .child(close_button(open))
                },
            ))
            .child(demo(NAMES[2], opens[2].clone(), PopoverSide::Above, |_| {
                text("Opens above its trigger")
            })),
    )
}

fn mount(top: f32, dark: bool, rtl: bool) -> (HeadlessHarness<WidgetApp>, [Signal<bool>; 3]) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let opens = [Signal::new(false), Signal::new(false), Signal::new(false)];
    let app = WidgetApp::new({
        let opens = opens.clone();
        move || {
            WidgetApp::root(
                column()
                    .child(column().height(top))
                    .child(row().child(row().width(24.0)).child(card(&opens))),
            )
        }
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    let window = h.app().primary_window();
    if rtl {
        h.app_mut()
            .set_layout_direction(window, LayoutDirection::Rtl);
    }
    h.env()
        .set_system_theme(if dark { Theme::dark() } else { Theme::light() });
    frames(&mut h);
    (h, opens)
}

fn frames(h: &mut HeadlessHarness<WidgetApp>) {
    for _ in 0..3 {
        let _ = h.tick();
    }
}

fn id(h: &HeadlessHarness<WidgetApp>, label: &str) -> WidgetId {
    h.find(Query::label(label))
        .unique_ax()
        .and_then(|hit| hit.widget_id())
        .unwrap_or_else(|| panic!("no {label:?}"))
}

fn overlap(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// Open popover `i`, check and dump it, close it. Returns the panel and the trigger.
fn open_one(
    h: &mut HeadlessHarness<WidgetApp>,
    opens: &[Signal<bool>; 3],
    i: usize,
    tag: &str,
    failures: &mut Vec<String>,
) -> Option<(Rect, Rect)> {
    let trigger = h.widget_bounds(id(h, NAMES[i])).expect("trigger bounds");
    opens[i].set(true);
    frames(h);
    let found = h.find(Query::type_name("PopupPanel"));
    let Some(panel) = found.first().and_then(|m| h.widget_bounds(m.owner)) else {
        failures.push(format!("{tag}: no panel"));
        return None;
    };
    let window = Rect::new(0.0, 0.0, WIN.width, WIN.height);
    let inside = panel.origin.x >= window.origin.x
        && panel.origin.y >= window.origin.y
        && panel.origin.x + panel.size.width <= WIN.width
        && panel.origin.y + panel.size.height <= WIN.height;
    if !inside {
        failures.push(format!("{tag}: panel {panel:?} leaves the window"));
    }
    if overlap(panel, trigger) {
        failures.push(format!(
            "{tag}: panel {panel:?} covers its trigger {trigger:?}"
        ));
    }
    let dumped =
        openapp_widgets_testkit::dump(h, &format!("launch_d_popover/{tag}")).expect("dump");
    eprintln!("[launch-d LOOK] {tag}: {}", dumped.directory.display());
    opens[i].set(false);
    frames(h);
    Some((panel, trigger))
}

#[test]
fn every_showcase_popover_opens_inside_the_window_and_off_its_trigger() {
    on_main(|| {
        let mut failures = Vec::new();
        for (mode, dark, rtl) in [
            ("light", false, false),
            ("dark", true, false),
            ("rtl", false, true),
        ] {
            let (mut h, opens) = mount(80.0, dark, rtl);
            for i in 0..3 {
                let _ = open_one(&mut h, &opens, i, &format!("{mode}_{i}"), &mut failures);
            }
        }
        // At the window's bottom edge Details has no room below: it flips above.
        let (mut h, opens) = mount(WIN.height - 90.0, false, false);
        if let Some((panel, trigger)) = open_one(&mut h, &opens, 0, "flip_details", &mut failures) {
            if panel.origin.y + panel.size.height > trigger.origin.y + 0.5 {
                failures.push(format!(
                    "flip: Details' panel {panel:?} is not above its trigger {trigger:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "the showcase popovers:\n{}",
            failures.join("\n")
        );
    });
}
