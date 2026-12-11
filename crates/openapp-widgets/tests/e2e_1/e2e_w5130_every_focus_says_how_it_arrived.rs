//! **Every focus says how it arrived** (card `w5-130`).
//!
//! A focusable widget learns with its `FocusGained` why the focus came
//! (`EventCtx::focus_arrival`): Tab → `Forward`, Shift+Tab → `Backward`, the
//! `wants_tab` fallback in its direction, a click → `Pointer`, the program →
//! `Pointer`-free `Programmatic`. And a press reaches the pressed widget BEFORE
//! the focus it causes — the order a composite (the TimePicker) relies on to
//! land its cursor on the pressed part.
//!
//! A spy leaf logs what it is handed, through the real runtime (App seam).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{headless::HeadlessHarness, EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, FocusArrival, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::column;

use crate::common::on_main;

type Log = Rc<RefCell<Vec<String>>>;

/// A focusable leaf that logs presses and focus arrivals; with `wants_tab` it
/// takes Tab and leaves it (the runtime's fallback then moves the focus on).
struct Spy {
    name: &'static str,
    wants_tab: bool,
    log: Log,
}

impl Renderable for Spy {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Spy {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match e {
            UiEvent::MouseDown { .. } => self.log.borrow_mut().push(format!("{} press", self.name)),
            UiEvent::FocusGained => self.log.borrow_mut().push(format!(
                "{} gained {:?}",
                self.name,
                ctx.focus_arrival()
            )),
            _ => {}
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn wants_tab(&self) -> bool {
        self.wants_tab
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Button)
                .with_name(Some(self.name.to_owned())),
        )
    }
    fn type_name(&self) -> &'static str {
        "Spy"
    }
}

/// Spies `a` (optionally taking Tab) and `b` in a column.
fn mount(a_wants_tab: bool) -> (HeadlessHarness<WidgetApp>, Log) {
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let (la, lb) = (log.clone(), log.clone());
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(Spy {
                    name: "a",
                    wants_tab: a_wants_tab,
                    log: la.clone(),
                })
                .child(Spy {
                    name: "b",
                    wants_tab: false,
                    log: lb.clone(),
                }),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 320.0,
            height: 200.0,
        };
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
    (h, log)
}

fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
}

fn centre(h: &HeadlessHarness<WidgetApp>, name: &str) -> Point {
    let b = h
        .find(openapp_platform::query::Query::label(name))
        .unique_ax()
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("spy {name} has bounds"));
    Point::new(
        b.origin.x + b.size.width * 0.5,
        b.origin.y + b.size.height * 0.5,
    )
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a focusable widget's FocusGained carries how the focus arrived — Tab Forward, Shift+Tab Backward, the wants_tab fallback in its direction, a click Pointer, the program Programmatic — through the real runtime
#[test]
fn every_focus_says_how_it_arrived() {
    on_main(|| {
        let mut failures = Vec::new();
        let mut check = |what: &str, got: Vec<String>, want: &[&str]| {
            if got != want {
                failures.push(format!("{what}: the spies saw {got:?}, want {want:?}"));
            }
        };
        let shift = Modifiers::NONE.with_shift(true);

        let (mut h, log) = mount(false);
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check("Tab from nothing", take(&log), &["a gained Some(Forward)"]);
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check("Tab", take(&log), &["b gained Some(Forward)"]);
        let _ = h.chord(shift, Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check("Shift+Tab", take(&log), &["a gained Some(Backward)"]);
        let at = centre(&h, "b");
        let _ = h.click_at(at);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check(
            "a click",
            take(&log),
            &["b press", "b gained Some(Pointer)"],
        );
        let a = h
            .find(openapp_platform::query::Query::label("a"))
            .unique_ax()
            .and_then(|hit| hit.widget_id())
            .expect("spy a");
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN")
            .set_focus(Some(a));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check(
            "the program's set_focus",
            take(&log),
            &["a gained Some(Programmatic)"],
        );

        // The wants_tab fallback: `a` takes Tab and leaves it; the runtime
        // moves the focus on in the key's direction.
        let (mut h, log) = mount(true);
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = take(&log);
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check(
            "the wants_tab fallback, forward",
            take(&log),
            &["b gained Some(Forward)"],
        );
        let _ = h.chord(shift, Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        check(
            "Shift+Tab back into a",
            take(&log),
            &["a gained Some(Backward)"],
        );

        assert!(
            failures.is_empty(),
            "[w5-130 arrivals]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a pointer press reaches the pressed widget BEFORE the FocusGained it causes, and that FocusGained says Pointer — the order a composite relies on to land its cursor on the pressed part
#[test]
fn a_press_reaches_the_widget_before_the_focus_it_causes() {
    on_main(|| {
        let (mut h, log) = mount(false);
        let at = centre(&h, "a");
        let _ = h.click_at(at);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let seen = take(&log);
        assert_eq!(
            seen,
            vec!["a press".to_owned(), "a gained Some(Pointer)".to_owned()],
            "[w5-130 press order] the press must reach the widget before its focus, which says Pointer"
        );
        let _ = FocusArrival::Pointer;
    });
}
