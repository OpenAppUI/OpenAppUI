//! **Menu-bar tracking session — the `menu_bar_group` enrolment scope (GAPS
//! G95).**
//!
//! G64 gave sibling [`MenuButton`]s the NSMenu-bar one-click switch +
//! hover-slide, but its membership had two tests a real header band fails: the
//! runtime's `is_menu_bar_trigger()` predicate (only `MenuButton` overrides it,
//! so a `FontPicker` over a [`Dropdown`] / a `ColorWell` — framework types — are
//! excluded) AND a shared `parent_of` (so even a real `MenuButton` in a
//! DIFFERENT layout cluster is excluded). A band's triggers are clustered for
//! LAYOUT, so bending the widget tree to satisfy the arena-shape test is the
//! app-side workaround the owner forbids.
//!
//! G95 is the enrolment seam: wrap the band in [`menu_bar_group`] once, and the
//! runtime's session owner reads the GROUP, not the type — any enrolled popup
//! trigger participates regardless of how deeply it is nested for layout. This
//! is the framework-side expression of the consumer's RED acceptance
//! `menu_polish_shipgate::the_font_trigger_joins_the_menu_bar_session`.
//!
//! # Assertion model
//!
//! `HeadlessHarness` + popup introspection (`open_popup_count()`), NEVER an
//! `EventResult` (a gesture over a popup trigger answers `Ignored` even when it
//! works — this file's model, verbatim the consumer ship-gate). The switched-to
//! popup's identity is read structurally: the menu's items disappear from the
//! AX walk, and the grouped picker publishes `expanded = true`.
//!
//! # The triggers are nested in DIFFERENT layout clusters
//!
//! Every grouped app puts `File` (a `MenuButton`) and `Font family` (a
//! `Dropdown`) in SEPARATE inner `row`s — so `parent_of(File) !=
//! parent_of(Font family)`. The pre-G95 shared-`parent_of` test would exclude
//! them from one bar; the group scope includes them. That is the whole point.
//!
//! # AP#18 revert-replay arms
//!
//! - Revert the runtime's `is_menu_bar_member` group arm (require
//!   `is_menu_bar_trigger`) → `a_click_on_a_grouped_picker_switches_the_menu`
//!   re-REDs (the grouped `Dropdown` is no longer a switch target, so the click
//!   only dismisses the menu).
//! - Revert `Dropdown`'s `MouseMove` slide arm → `hover_slides_between_a_menu_
//!   button_and_a_grouped_dropdown` re-REDs on the slide-to-dropdown leg.
//! - Revert `MenuBarGroup::is_menu_bar_group` (return `false`) → both grouped
//!   witnesses re-RED (no group ⇒ the pickers fall back to the ungrouped
//!   non-member behaviour pinned by `an_ungrouped_picker_keeps_todays_
//!   behaviour`).

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, UiEvent};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, WidgetApp};
use openapp_widgets::{column, dropdown, menu_bar_group, menu_button, row, Dropdown};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 900.0,
    height: 600.0,
};

// ─────────────────────────────────────────────────────────────────────────
// PressProbe — a full-bleed leaf below the bar counting the MouseDown presses
// that REACH it. A switching press must never leak to the content behind the
// menu (the G64 invariant, carried to grouped switches).
// ─────────────────────────────────────────────────────────────────────────
struct PressProbe {
    sizing: openapp_widget::LayoutStyle,
    presses: Rc<Cell<u32>>,
}

impl Renderable for PressProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for PressProbe {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl openapp_widget::Widget for PressProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            self.presses.set(self.presses.get() + 1);
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        false
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "PressProbe"
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
}

fn probe(presses: &Rc<Cell<u32>>) -> PressProbe {
    PressProbe {
        sizing: openapp_widget::LayoutStyle::default(),
        presses: presses.clone(),
    }
}

fn file_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::item(
                "New File",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g95_menu_bar_group.rs:132",
                openapp_signals::Event::new(),
            ),
            MenuItem::item(
                "Open File",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g95_menu_bar_group.rs:133",
                openapp_signals::Event::new(),
            ),
        ],
    )
}

fn font_dropdown() -> Dropdown<u32> {
    dropdown(Signal::new(0u32))
        .option(0, "Helvetica")
        .option(1, "Times New Roman")
        .accessibility_label("Font family")
}

/// A GROUPED bar: `File` (a `MenuButton`) and `Font family` (a `Dropdown`) in
/// SEPARATE inner rows, the whole band wrapped in ONE `menu_bar_group`.
fn grouped_app() -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    let presses = Rc::new(Cell::new(0u32));
    let presses_for_widget = presses.clone();
    let build = move || {
        let bar = menu_bar_group(
            row()
                .child(row().child(menu_button(file_def())))
                .child(row().child(font_dropdown())),
        );
        WidgetApp::root(column().child(bar).child(probe(&presses_for_widget)))
    };
    let app = openapp_widget::build_arena::paint_build(|| WidgetApp::new(build));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 5;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, presses)
}

/// An UNGROUPED bar: the same two triggers in separate inner rows but with NO
/// `menu_bar_group` — the pre-G95 shape, where the picker is not a session
/// member.
fn ungrouped_app() -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    let presses = Rc::new(Cell::new(0u32));
    let presses_for_widget = presses.clone();
    let build = move || {
        let bar = row()
            .child(row().child(menu_button(file_def())))
            .child(row().child(font_dropdown()));
        WidgetApp::root(column().child(bar).child(probe(&presses_for_widget)))
    };
    let app = openapp_widget::build_arena::paint_build(|| WidgetApp::new(build));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 5;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, presses)
}

/// TWO independent groups: group A (`A File` + `A Font`) and group B (`B File` +
/// `B Font`), each its own `menu_bar_group`.
fn two_groups_app() -> HeadlessHarness<WidgetApp> {
    let build = move || {
        let group_a = menu_bar_group(
            row()
                .child(menu_button(MenuDef::new(
                    "A File",
                    vec![MenuItem::item("A New", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g95_menu_bar_group.rs:190", openapp_signals::Event::new())],
                )))
                .child(
                    dropdown(Signal::new(0u32))
                        .option(0, "A-Helvetica")
                        .accessibility_label("A Font"),
                ),
        );
        let group_b = menu_bar_group(
            row()
                .child(menu_button(MenuDef::new(
                    "B File",
                    vec![MenuItem::item("B New", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g95_menu_bar_group.rs:202", openapp_signals::Event::new())],
                )))
                .child(
                    dropdown(Signal::new(0u32))
                        .option(0, "B-Helvetica")
                        .accessibility_label("B Font"),
                ),
        );
        // A bar: the two groups side by side in a row that hugs its height
        // (a column's child). w5-150 — a menu-bar group is its row's box, so
        // a window-filling row would stretch the triggers to the window's
        // height, as it does bare.
        WidgetApp::root(column().child(row().child(group_a).child(group_b)))
    };
    let app = openapp_widget::build_arena::paint_build(|| WidgetApp::new(build));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 5;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// `true` when the AX node announced as `label` publishes `expanded = Some(true)`
/// (a grouped picker whose popup is up).
fn is_expanded(h: &HeadlessHarness<WidgetApp>, label: &str) -> bool {
    h.find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .map(|hit| hit.node.state.expanded == Some(true))
        .unwrap_or(false)
}

fn hover(h: &mut HeadlessHarness<WidgetApp>, label: &str) {
    let b = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("trigger {label:?} is laid out"))
        .bounds
        .unwrap_or_else(|| panic!("trigger {label:?} has bounds"));
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(
                    b.origin.x + b.size.width / 2.0,
                    b.origin.y + b.size.height / 2.0,
                ),
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// ─────────────────────────────────────────────────────────────────────────
// G95a — one click on a grouped picker switches the band's open popup.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn a_click_on_a_grouped_picker_switches_the_menu() {
    on_main(|| {
        let (mut h, presses) = grouped_app();

        h.click_label("File");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.open_popup_count(), 1, "precondition: File is open");
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_some(),
            "precondition: the File menu is the open popup"
        );

        // ONE click on the grouped Font-family Dropdown trigger.
        let font = h
            .find(openapp_platform::query::Query::label("Font family"))
            .unique_ax()
            .expect("the font trigger is in the band");
        h.click_hit(&font);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            h.open_popup_count(),
            1,
            "one click on the grouped picker SWITCHES the band's open popup (it \
             did not close to nothing, nor stack a second popup)"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_none(),
            "the File menu closed"
        );
        assert!(
            is_expanded(&h, "Font family"),
            "…and what is open is the font picker (it publishes expanded=true)"
        );
        assert_eq!(
            presses.get(),
            0,
            "the switching press never leaks to the content under the bar"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// G95b — hover-slide between a MenuButton and a grouped Dropdown (both ways).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hover_slides_between_a_menu_button_and_a_grouped_dropdown() {
    on_main(|| {
        let (mut h, _presses) = grouped_app();

        // File open → hover the grouped Dropdown → the open popup slides to it.
        h.click_label("File");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_some(),
            "precondition: File open"
        );

        hover(&mut h, "Font family");
        assert_eq!(
            h.open_popup_count(),
            1,
            "hover-slide switches (not stacks) — exactly one popup open"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_none(),
            "the File menu closed on the slide to the picker"
        );
        assert!(
            is_expanded(&h, "Font family"),
            "hovering the grouped picker slid the open popup to it"
        );

        // …and back: hover File → the open popup slides back to the menu.
        hover(&mut h, "File");
        assert_eq!(h.open_popup_count(), 1, "still exactly one popup open");
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_some(),
            "hovering the MenuButton slid the open popup back to the File menu"
        );
        assert!(
            !is_expanded(&h, "Font family"),
            "the picker closed on the slide back"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// G95c — an UN-grouped picker keeps today's (pre-G95) behaviour: a click on it
// while a menu is open just dismisses the menu (no one-click switch).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn an_ungrouped_picker_keeps_todays_behaviour() {
    on_main(|| {
        let (mut h, presses) = ungrouped_app();

        h.click_label("File");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.open_popup_count(), 1, "precondition: File open");

        // ONE click on the UN-grouped Dropdown.
        let font = h
            .find(openapp_platform::query::Query::label("Font family"))
            .unique_ax()
            .expect("the font trigger is present");
        h.click_hit(&font);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            h.open_popup_count(),
            0,
            "an un-grouped picker is NOT a menu-bar member: the click only \
             dismissed the File menu and opened nothing (the pre-G95 behaviour)"
        );
        assert!(
            !is_expanded(&h, "Font family"),
            "the un-grouped picker did not open on the switching click"
        );
        assert_eq!(
            presses.get(),
            0,
            "the dismissing outside-click is eaten, not leaked to the content"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// G95d — two groups are independent: hovering group B's trigger while group A's
// menu is open does NOT slide A's popup to B.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn two_groups_are_independent() {
    on_main(|| {
        let mut h = two_groups_app();

        h.click_label("A File");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.open_popup_count(), 1, "precondition: A File open");
        assert!(
            h.find(openapp_platform::query::Query::label("A New"))
                .unique_ax()
                .is_some(),
            "group A's menu is open"
        );

        // Hover group B's MenuButton — a DIFFERENT bar.
        hover(&mut h, "B File");

        assert_eq!(
            h.open_popup_count(),
            1,
            "group B is an independent bar — hovering it does not slide group A's \
             popup (nor stack a second one)"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("A New"))
                .unique_ax()
                .is_some(),
            "group A's menu is still the open popup — the two groups are \
             independent tracking sessions"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("B New"))
                .unique_ax()
                .is_none(),
            "group B did not open on the cross-group hover"
        );
    });
}
