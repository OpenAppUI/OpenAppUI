//! **Menu-bar tracking session — click-through + hover-slide (GAPS G64).**
//!
//! Sibling [`MenuButton`]s that share a parent form an implicit menu-bar
//! **tracking session**: while any one of them has its menu open,
//!
//!  1. **PRESS on a sibling trigger** closes the open menu and opens the
//!     sibling's — in the SAME click (macOS `NSMenu` bar convention, and the
//!     original CoWriter behavior). Today the outside-click arm runs at
//!     [`OutsideClickDelivery::Eat`] (the menu default), so the dismissing
//!     press is swallowed before the sibling trigger's hit-test and a SECOND
//!     click is needed. The fix must let that press reach a sibling menu-bar
//!     trigger — but ONLY a genuine sibling trigger; a press on the editor /
//!     content behind the menu stays eaten (never `Anywhere`).
//!  2. **HOVER onto a sibling trigger** slides the open menu to it (the
//!     submenu-row hover semantic, lifted to the top-level triggers).
//!     `MenuButton` had ZERO `MouseMove` arms, so hover did nothing.
//!
//! The coordination is derived from the LIVE popup stack (the session owner is
//! the menu-bar trigger anchoring the open root menu) + the arena `parent_of`
//! sibling relation — no stored session state to drift.
//!
//! # Assertion model
//!
//! `HeadlessHarness` + the AX walk (which covers the popup tree), exactly like
//! the consumer `menu_polish_shipgate`: `click_label` / `find_by_label` on a
//! popup trigger, `open_popup_count()` for the switch arithmetic, and a leaf
//! [`PressProbe`] mounted UNDER the bar whose `MouseDown` counter proves the
//! press never leaks to content.
//!
//! # AP#18 revert-replay arms
//!
//! - Revert the runtime click arm's menu-bar-sibling fall-through (re-eat the
//!   press) → `clicking_a_sibling_trigger_switches_menus_in_one_click` re-REDs
//!   (the sibling needs a 2nd click again).
//! - Revert `MenuButton`'s `MouseMove` slide arm (or the runtime hover-arming)
//!   → `hovering_a_sibling_trigger_slides_the_open_menu` re-REDs.
//! - Revert `MenuButton::open`'s `begin_menu_bar_session()` (the takeover that
//!   dismisses the prior chain) → the switch tests leave TWO menus open.
//!
//! Run:
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_menu_bar_tracking
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, WidgetApp};
use openapp_widgets::{column, menu_button, row};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 800.0,
    height: 600.0,
};

// ─────────────────────────────────────────────────────────────────────────
// PressProbe — a full-bleed leaf under the bar that counts the MouseDown
// presses that REACH it. A press that leaks past the eaten-outside-click
// policy would bump this; the whole point of the tracking session is that a
// sibling-trigger press switches menus WITHOUT the editor ever seeing it.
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
        // Grow to fill the column's free main space + stretch cross, so a click
        // anywhere below the bar lands on the probe.
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
}

/// The File menu def — items named so they never collide with a sibling
/// TRIGGER label ("File" / "Edit").
fn file_def(fired: Rc<Cell<u32>>) -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            {
                let __u48_label = "New File";
                let __u48_shortcut = None;
                let __u48_callback = move || {
                    fired.set(fired.get() + 1);
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_bar_tracking.rs:128", __u48_sink)
            },
            MenuItem::item(
                "Open File",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_bar_tracking.rs:131",
                openapp_signals::Event::new(),
            ),
        ],
    )
}

fn edit_def() -> MenuDef {
    MenuDef::new(
        "Edit",
        vec![
            MenuItem::item(
                "Undo Thing",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_bar_tracking.rs:140",
                openapp_signals::Event::new(),
            ),
            MenuItem::item(
                "Redo Thing",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_menu_bar_tracking.rs:141",
                openapp_signals::Event::new(),
            ),
        ],
    )
}

/// Build a two-trigger menu bar (File + Edit, siblings in one `row`) over a
/// full-bleed [`PressProbe`], and return the harness plus the probe counter.
fn menu_bar_app(fired: Rc<Cell<u32>>) -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    let presses = Rc::new(Cell::new(0u32));
    let presses_for_widget = presses.clone();
    let build = move || {
        let bar = row()
            .child(menu_button(file_def(fired.clone())))
            .child(menu_button(edit_def()));
        let probe = PressProbe {
            sizing: openapp_widget::LayoutStyle::default(),
            presses: presses_for_widget.clone(),
        };
        WidgetApp::root(column().child(bar).child(probe))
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
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, presses)
}

/// A single-trigger app (File only) over the probe, to pin that the
/// tracking session leaves a LONE MenuButton byte-identical.
fn single_menu_app(fired: Rc<Cell<u32>>) -> (HeadlessHarness<WidgetApp>, Rc<Cell<u32>>) {
    let presses = Rc::new(Cell::new(0u32));
    let presses_for_widget = presses.clone();
    let build = move || {
        let bar = row().child(menu_button(file_def(fired.clone())));
        let probe = PressProbe {
            sizing: openapp_widget::LayoutStyle::default(),
            presses: presses_for_widget.clone(),
        };
        WidgetApp::root(column().child(bar).child(probe))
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
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, presses)
}

/// A point in the probe area (far right, below the bar) that is clear of the
/// open File menu (anchored below the left-most trigger) and of every trigger.
fn content_point() -> Point {
    Point::new(720.0, 420.0)
}

// ─────────────────────────────────────────────────────────────────────────
// G64a — one-click sibling switch (+ the press never leaks to content).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn clicking_a_sibling_trigger_switches_menus_in_one_click() {
    on_main(|| {
        let fired = Rc::new(Cell::new(0u32));
        let (mut h, presses) = menu_bar_app(fired);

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
            "precondition: File is the open menu"
        );
        assert_eq!(
            h.open_popup_count(),
            1,
            "precondition: exactly File is open"
        );

        // ONE click on the Edit trigger.
        h.click_label("Edit");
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
            "exactly one menu is open after clicking the sibling trigger — the \
             press switched menus rather than opening a second one on top"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("Undo Thing"))
                .unique_ax()
                .is_some(),
            "the OPEN menu is Edit's — one click switched menus (the eaten press \
             reached the sibling trigger's open arm)"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_none(),
            "the File menu closed"
        );
        assert_eq!(
            presses.get(),
            0,
            "the switching press must NEVER leak to the content under the bar — \
             a menu-bar sibling switch is not a fall-through to `Anywhere`"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// G64b — hover-slide switches the open menu.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hovering_a_sibling_trigger_slides_the_open_menu() {
    on_main(|| {
        let fired = Rc::new(Cell::new(0u32));
        let (mut h, _presses) = menu_bar_app(fired);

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
            "precondition: File is the open menu"
        );

        // Hover the Edit trigger — no press.
        let edit = h
            .find(openapp_platform::query::Query::label("Edit"))
            .unique_ax()
            .expect("the Edit trigger is laid out");
        let b = edit.bounds.expect("the Edit trigger has bounds");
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

        assert_eq!(
            h.open_popup_count(),
            1,
            "hover-slide switches (not stacks) — exactly one menu open"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("Undo Thing"))
                .unique_ax()
                .is_some(),
            "hovering the sibling trigger slid the open menu to Edit"
        );
        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_none(),
            "the File menu closed on the slide"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// G64b edge — hover-slide onto a NON-trigger does nothing.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hovering_a_non_trigger_does_not_slide() {
    on_main(|| {
        let fired = Rc::new(Cell::new(0u32));
        let (mut h, _presses) = menu_bar_app(fired);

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

        // Move the pointer over the empty content region (the probe), not a
        // sibling trigger.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: content_point(),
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

        assert!(
            h.find(openapp_platform::query::Query::label("New File"))
                .unique_ax()
                .is_some(),
            "hovering a non-trigger must NOT slide or close the open menu"
        );
        assert_eq!(h.open_popup_count(), 1, "File is still the only open menu");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Existing semantics pinned — a click on CONTENT closes the menu and is eaten.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn click_on_content_closes_and_is_eaten() {
    on_main(|| {
        let fired = Rc::new(Cell::new(0u32));
        let (mut h, presses) = menu_bar_app(fired);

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

        h.click_at(content_point());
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
                .is_none(),
            "a click on the content behind the menu dismisses it (NSMenu)"
        );
        assert_eq!(
            presses.get(),
            0,
            "the dismissing content click is EATEN — the content never sees it"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Single-MenuButton behavior unchanged — no sibling, so a content click just
// closes+eats, and the trigger is re-openable.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn single_menu_button_behavior_unchanged() {
    on_main(|| {
        let fired = Rc::new(Cell::new(0u32));
        let (mut h, presses) = single_menu_app(fired);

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
            "File opened"
        );
        assert_eq!(h.open_popup_count(), 1);

        // A content click closes + is eaten (no sibling to switch to).
        h.click_at(content_point());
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
                .is_none(),
            "content click closed the lone menu"
        );
        assert_eq!(
            presses.get(),
            0,
            "content click eaten for a lone MenuButton too"
        );

        // The lone trigger re-opens on a fresh click.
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
            "the lone trigger is re-openable"
        );
        assert_eq!(h.open_popup_count(), 1);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Keyboard menu navigation unaffected — ArrowDown highlights, Enter fires.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn keyboard_menu_navigation_unaffected() {
    on_main(|| {
        let fired = Rc::new(Cell::new(0u32));
        let fired_probe = fired.clone();
        let (mut h, _presses) = menu_bar_app(fired);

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
            "File opened"
        );

        // ArrowDown highlights the first selectable row; Enter activates it.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::default(),
                    repeat: false,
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

        assert_eq!(
            fired_probe.get(),
            1,
            "keyboard nav (ArrowDown + Enter) must still fire the first row's \
             action — the tracking-session change touches only pointer arms"
        );
    });
}
