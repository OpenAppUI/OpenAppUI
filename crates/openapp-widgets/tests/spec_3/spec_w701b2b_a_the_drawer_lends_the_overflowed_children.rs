//! **w7-01b2b — the Toolbar's overflow drawer lends the overflowed children**
//! (card `w7-01`, stage b2b).
//!
//! The overflow drawer listed only `child_with_popup_builder`
//! rows: every bare `.child(..)` that overflowed was SKIPPED, so a toolbar of
//! plain buttons opened an empty panel. Ruled: the drawer shows the
//! overflowed children THEMSELVES — the arena LENDS each one to the drawer
//! for the drawer's life (a lifecycle fact through the one writer, with its
//! illegal edges), every structure walker reads ONE view that hides a lent
//! id from its lender, and every dismissal returns the loan in one place
//! before the drawer drops. (Re-ruled after Reconcile's LOOK: a borrower's
//! drop and a lent node's sever are legal endings through the writer's
//! observable backstop, the public door refuses invalid loans typed, and a
//! loan is no focus event — focus inside the dismissed drawer is released.)
//!
//! Real runtime, real input, real paint. Every arm is RED with the exact
//! reason on the base.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Point, Size, WidgetId};
use openapp_platform::app::AxTarget;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{PopupDismissReason, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, column, toolbar, ButtonVariant, CollapsePriority, Toolbar};

use crate::common::on_main;

const LABELS: [&str; 7] = ["A", "B", "C", "D", "E", "F", "G"];
/// Narrow enough that most of A–G overflow (the misc_21 golden's width).
const NARROW: Size = Size {
    width: 120.0,
    height: 260.0,
};
const WIDE: Size = Size {
    width: 800.0,
    height: 260.0,
};

thread_local! {
    static CLICKS: [Cell<u32>; 7] = Default::default();
}

fn clicks(i: usize) -> u32 {
    CLICKS.with(|c| c[i].get())
}

/// A–G toolbar buttons (each counting its clicks) in a published toolbar,
/// mounted while `present` is true.
fn harness(direction: LayoutDirection, present: Signal<bool>) -> HeadlessHarness<WidgetApp> {
    CLICKS.with(|c| c.iter().for_each(|n| n.set(0)));
    let app = WidgetApp::new(move || {
        WidgetApp::root(openapp_widget::dynamic(
            present.clone(),
            (),
            |present: &bool, _| {
                let mut bar = toolbar().collapse_priority(CollapsePriority::RightToLeft);
                for (i, label) in LABELS.iter().enumerate() {
                    let b = button(*label).variant(ButtonVariant::Toolbar);
                    b.clicked()
                        .listen(move |_| CLICKS.with(|c| c[i].set(c[i].get() + 1)));
                    bar = bar.child(b);
                }
                let bar = bar.accessibility_label("Main toolbar");
                if *present {
                    column().child(bar)
                } else {
                    column()
                }
            },
        ))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = NARROW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Open the drawer: a press on the trailing "More" chip (mirrored under Rtl).
fn open_drawer(h: &mut HeadlessHarness<WidgetApp>, direction: LayoutDirection) {
    let x = if direction == LayoutDirection::Rtl {
        16.0
    } else {
        NARROW.width - 16.0
    };
    let _ = h.click_at(Point::new(x, Toolbar::stock_bar_height_for_test() * 0.5));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The one visible AX node named `label`, if exactly one has a non-empty rect.
fn visible(h: &HeadlessHarness<WidgetApp>, label: &str) -> Option<openapp_geo::Rect> {
    let rects: Vec<_> = h
        .find(openapp_platform::query::Query::label(label))
        .into_ax()
        .into_iter()
        .filter_map(|hit| hit.bounds)
        .filter(|r| r.size.width > 0.5 && r.size.height > 0.5)
        .collect();
    (rects.len() == 1).then(|| rects[0])
}

/// The labels the open drawer shows: visible, below the toolbar's band.
fn in_drawer(h: &HeadlessHarness<WidgetApp>) -> Vec<&'static str> {
    LABELS
        .iter()
        .copied()
        .filter(|l| {
            visible(h, l).is_some_and(|r| r.origin.y >= Toolbar::stock_bar_height_for_test() - 0.5)
        })
        .collect()
}

fn widget_of(h: &HeadlessHarness<WidgetApp>, label: &str) -> Option<WidgetId> {
    h.find(openapp_platform::query::Query::label(label))
        .into_ax()
        .into_iter()
        .find_map(|hit| match hit.target {
            AxTarget::Widget(id) => Some(id),
            _ => None,
        })
}

#[test]
fn the_drawer_lists_the_overflowed_children_and_they_act() {
    on_main(|| {
        let mut findings = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let mut h = harness(direction, Signal::new(true));
            open_drawer(&mut h, direction);
            if h.open_popup_count() != 1 {
                findings.push(format!("{direction:?}: the chip opened no drawer"));
                continue;
            }
            let unseen: Vec<_> = LABELS
                .iter()
                .copied()
                .filter(|l| visible(&h, l).is_none())
                .collect();
            if !unseen.is_empty() {
                findings.push(format!("{direction:?}: with the drawer open, {unseen:?} are on screen nowhere — \
                    neither in the toolbar nor in its drawer (the drawer skips bare `.child(..)` items)"));
            }
            let drawer = in_drawer(&h);
            let Some(first) = drawer.first().copied() else {
                findings.push(format!("{direction:?}: the open drawer lists none of A–G"));
                continue;
            };
            let i = LABELS.iter().position(|l| *l == first).unwrap();
            let _ = h.click_label(first);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if clicks(i) != 1 {
                findings.push(format!(
                    "{direction:?}: a click on {first:?} in the drawer fired its own action \
                    {} time(s), want 1 (the drawer shows the real child, not a copy)",
                    clicks(i)
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "the drawer lends the overflowed children:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[derive(Clone, Copy, Debug)]
enum Dismissal {
    Escape,
    OutsideClick,
    /// The window widens, so the chip dissolves (`dismiss_when_open`).
    Widen,
    Programmatic,
}

#[test]
fn every_dismissal_returns_the_lent_children_and_focus() {
    on_main(|| {
        let mut findings = Vec::new();
        for dismissal in [
            Dismissal::Escape,
            Dismissal::OutsideClick,
            Dismissal::Widen,
            Dismissal::Programmatic,
        ] {
            let mut h = harness(LayoutDirection::Ltr, Signal::new(true));
            open_drawer(&mut h, LayoutDirection::Ltr);
            if !in_drawer(&h).contains(&"G") {
                findings.push(format!(
                    "{dismissal:?}: precondition — the open drawer does not list \"G\""
                ));
                continue;
            }
            let _ = h.ax_focus("G");
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let g = widget_of(&h, "G");
            match dismissal {
                Dismissal::Escape => {
                    let _ = h.press_key(Key::Escape);
                }
                Dismissal::OutsideClick => {
                    let _ = h.click_at(Point::new(10.0, NARROW.height - 10.0));
                }
                Dismissal::Widen => h.resize(WIDE),
                Dismissal::Programmatic => {
                    let _ = h
                        .app_mut()
                        .runtime_mut(WindowId::MAIN)
                        .unwrap()
                        .dismiss_topmost_popup(PopupDismissReason::Programmatic);
                }
            }
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if h.open_popup_count() != 0 {
                findings.push(format!("{dismissal:?}: the drawer is still open"));
                continue;
            }
            // A loan is content moving back, not a focus event: the
            // dismissal's own focus rule holds, and focus stays on nothing
            // the drawer showed — the returned child sits in the overflow.
            if g.is_some() && h.focused_widget() == g {
                findings.push(format!(
                    "{dismissal:?}: focus stays on the returned \"G\" ({g:?}), now in the \
                    toolbar's overflow"
                ));
            }
            h.resize(WIDE);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            match visible(&h, "G") {
                Some(r) if r.origin.y < Toolbar::stock_bar_height_for_test() => {}
                other => findings.push(format!(
                    "{dismissal:?}: after the return and a widen, \"G\" is not back in \
                    the toolbar's band (visible at {other:?})"
                )),
            }
            // The door's open fact is reset on THIS route: the chip opens
            // the drawer again (a stuck flag leaves the chip dead).
            h.resize(NARROW);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            open_drawer(&mut h, LayoutDirection::Ltr);
            if h.open_popup_count() != 1 || !in_drawer(&h).contains(&"G") {
                findings.push(format!(
                    "{dismissal:?}: the chip does not open the drawer again ({} open, rows {:?})",
                    h.open_popup_count(),
                    in_drawer(&h)
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "every dismissal returns the loan:\n  {}",
            findings.join("\n  ")
        );
    });
}

#[test]
fn removing_the_toolbar_with_the_drawer_open_takes_its_lent_children_with_it() {
    on_main(|| {
        let present = Signal::new(true);
        let mut h = harness(LayoutDirection::Ltr, present.clone());
        open_drawer(&mut h, LayoutDirection::Ltr);
        assert!(
            in_drawer(&h).contains(&"G"),
            "precondition — the open drawer lists \"G\" (it lists {:?})",
            in_drawer(&h)
        );
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .scope_run(move || present.set(false));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(h.open_popup_count() == 0 && LABELS.iter().all(|l| h.find(openapp_platform::query::Query::label(l)).into_ax().is_empty()),
            "the toolbar left with its drawer open: the drawer is gone ({} open) and so are its lent children \
             (none of A–G remains)", h.open_popup_count());
    });
}

/// `lifecycle::loan_returned` events by their `by` (`dismiss` /
/// `writer_backstop`).
fn returns(sub: &openapp_trace::InstalledTestSubscriber, by: &str) -> usize {
    sub.subscriber()
        .records()
        .iter()
        .filter(|r| {
            r.name == "lifecycle::loan_returned"
                && r.fields.iter().any(|(k, v)| {
                    k == "by" && *v == openapp_trace::OwnedFieldValue::Str(by.to_string())
                })
        })
        .count()
}

/// The NORMAL route — open, then dismiss — returns every loan through the
/// popup funnel and raises NO backstop return: the backstop is the
/// exception, and it stays visible as one.
#[test]
fn the_normal_route_returns_through_the_funnel_and_never_the_backstop() {
    on_main(|| {
        let mut h = harness(LayoutDirection::Ltr, Signal::new(true));
        let sub = openapp_trace::TestSubscriber::install();
        open_drawer(&mut h, LayoutDirection::Ltr);
        let lent = in_drawer(&h).len();
        let _ = h.press_key(Key::Escape);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            lent > 0,
            "precondition — the drawer lent the overflowed children"
        );
        assert_eq!((returns(&sub, "dismiss"), returns(&sub, "writer_backstop")), (lent, 0),
            "open → dismiss returns each of the {lent} loans through the funnel and none through the backstop");
    });
}

/// A popup (mounted with the public `Runtime::push_popup`, in `role`) whose
/// content is rebuilt reactively: while `present`, a focusable borrower of
/// `children`.
fn borrowing_popup(
    h: &mut HeadlessHarness<WidgetApp>,
    children: Vec<WidgetId>,
    present: Signal<bool>,
    role: openapp_widget::PopupFocus,
) {
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let popup = rt.scope_run(move || {
        openapp_widget::Popup::new(openapp_widget::dynamic(present, (), move |p: &bool, _| {
            if *p {
                column().child(FocusBorrower {
                    children: children.clone(),
                    refused: Rc::default(),
                })
            } else {
                column()
            }
        }))
        .focus_role(role)
    });
    let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn set(h: &mut HeadlessHarness<WidgetApp>, signal: &Signal<bool>, value: bool) {
    let signal = signal.clone();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .scope_run(move || signal.set(value));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// A wide toolbar (nothing overflows) and its "F" / "G".
fn wide_bar() -> (HeadlessHarness<WidgetApp>, WidgetId, WidgetId) {
    let mut h = harness(LayoutDirection::Ltr, Signal::new(true));
    h.resize(WIDE);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let f = widget_of(&h, "F").expect("\"F\" is in the wide toolbar");
    let g = widget_of(&h, "G").expect("\"G\" is in the wide toolbar");
    (h, f, g)
}

fn in_bar(h: &HeadlessHarness<WidgetApp>, label: &str) -> bool {
    visible(h, label).is_some_and(|r| r.origin.y < Toolbar::stock_bar_height_for_test())
}

/// A PUBLIC route that drops a borrower without the funnel — a reactive
/// rebuild inside the open popup — meets the writer's backstop: no panic,
/// exactly the loans it held come back, the children are their lender's
/// again.
#[test]
fn a_rebuilt_borrower_returns_its_loans_through_the_backstop() {
    on_main(|| {
        let (mut h, f, g) = wide_bar();
        let at_bar = (visible(&h, "F"), visible(&h, "G"));
        let present = Signal::new(true);
        borrowing_popup(
            &mut h,
            vec![f, g],
            present.clone(),
            openapp_widget::PopupFocus::Modal,
        );
        assert!(visible(&h, "F") != at_bar.0 && visible(&h, "G") != at_bar.1,
            "precondition — the popup borrows \"F\" and \"G\" (they left their toolbar rects {at_bar:?})");
        let sub = openapp_trace::TestSubscriber::install();
        set(&mut h, &present, false);
        assert_eq!(
            (returns(&sub, "writer_backstop"), returns(&sub, "dismiss")),
            (2, 0),
            "the rebuilt-away borrower's two loans came back through the backstop"
        );
        assert_eq!(
            (visible(&h, "F"), visible(&h, "G")),
            at_bar,
            "\"F\" and \"G\" are back at their toolbar rects"
        );
    });
}

/// The backstop never touches focus: a lent child focused when its borrower
/// is rebuilt away stays focused, alive, its lender's again. (In an ACCESSORY
/// popup: a MODAL one traps focus, and its trap rule — a node outside the
/// trap is blurred at the next ring rebuild — applies to the returned child
/// like to any node behind it.)
#[test]
fn a_focused_lent_child_keeps_focus_when_its_borrower_is_rebuilt_away() {
    on_main(|| {
        let (mut h, _f, g) = wide_bar();
        let present = Signal::new(true);
        borrowing_popup(
            &mut h,
            vec![g],
            present.clone(),
            openapp_widget::PopupFocus::Accessory,
        );
        let _ = h.ax_focus("G");
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.focused_widget(),
            Some(g),
            "precondition — the lent \"G\" holds focus"
        );
        set(&mut h, &present, false);
        assert_eq!(
            h.focused_widget(),
            Some(g),
            "the backstop returned \"G\" alive; focus stays on it"
        );
        assert!(in_bar(&h, "G"));
    });
}

/// A focusable BORROWER holding focus when it is rebuilt away falls under
/// the existing drop rule (focus leaves the dying subtree), and its loan
/// comes back.
#[test]
fn a_focused_borrower_rebuilt_away_releases_focus_and_returns_its_loan() {
    on_main(|| {
        let (mut h, _f, g) = wide_bar();
        let present = Signal::new(true);
        borrowing_popup(
            &mut h,
            vec![g],
            present.clone(),
            openapp_widget::PopupFocus::Modal,
        );
        let borrower = widget_of(&h, "Borrower");
        assert!(
            borrower.is_some(),
            "precondition — the borrower is published"
        );
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_focus(borrower);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.focused_widget(),
            borrower,
            "precondition — the borrower holds focus"
        );
        set(&mut h, &present, false);
        assert_eq!(
            h.focused_widget(),
            None,
            "focus left the dropped borrower (the existing drop rule)"
        );
        assert!(
            in_bar(&h, "G"),
            "the borrower's loan came back: \"G\" is in the toolbar again"
        );
    });
}

/// A focusable borrower (the public door, at its mount); what the door
/// refused lands in `refused`.
struct FocusBorrower {
    children: Vec<WidgetId>,
    refused: Rc<RefCell<Vec<(WidgetId, openapp_widget::LoanRefused)>>>,
}

impl openapp_widget::Renderable for FocusBorrower {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for FocusBorrower {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(AxRole::Generic)
                .with_name(Some("Borrower".into())),
        )
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let refused = mount.borrow_children(&self.children);
        self.refused.borrow_mut().extend(refused);
    }
}

/// The PUBLIC door returns what it refused, typed, with one
/// `lifecycle::loan_refused` event per refusal: two borrowers of one child —
/// the second is told `AlreadyLent` and lends nothing.
#[test]
fn the_door_returns_its_refusals_typed_with_one_event_each() {
    on_main(|| {
        let (mut h, _f, g) = wide_bar();
        let (first, second) = (
            Rc::new(RefCell::new(Vec::new())),
            Rc::new(RefCell::new(Vec::new())),
        );
        let sub = openapp_trace::TestSubscriber::install();
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let (a, b) = (Rc::clone(&first), Rc::clone(&second));
        let popup = rt.scope_run(move || {
            openapp_widget::Popup::new(
                column()
                    .child(FocusBorrower {
                        children: vec![g],
                        refused: a,
                    })
                    .child(FocusBorrower {
                        children: vec![g],
                        refused: b,
                    }),
            )
        });
        let _ = rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let refused_events: Vec<_> = sub
            .subscriber()
            .records()
            .into_iter()
            .filter(|r| r.name == "lifecycle::loan_refused")
            .filter_map(|r| {
                r.fields
                    .into_iter()
                    .find(|(k, _)| k == "reason")
                    .map(|(_, v)| v)
            })
            .collect();
        assert_eq!(
            (first.borrow().clone(), second.borrow().clone()),
            (
                Vec::new(),
                vec![(g, openapp_widget::LoanRefused::AlreadyLent)]
            ),
            "the first borrower lends \"G\"; the second is refused, typed"
        );
        assert_eq!(
            refused_events,
            vec![openapp_trace::OwnedFieldValue::Str("already_lent".into())],
            "one loan_refused event, carrying the reason"
        );
    });
}

/// The drawer's door is IDEMPOTENT: a press on the chip while the drawer is
/// open mounts no second drawer, lends nothing twice (no refusal anywhere),
/// and panics nowhere.
#[test]
fn a_chip_press_while_the_drawer_is_open_mounts_no_second_drawer() {
    on_main(|| {
        let mut h = harness(LayoutDirection::Ltr, Signal::new(true));
        open_drawer(&mut h, LayoutDirection::Ltr);
        let rows = in_drawer(&h);
        assert!(
            !rows.is_empty() && h.open_popup_count() == 1,
            "precondition — one drawer, rows {rows:?}"
        );
        let sub = openapp_trace::TestSubscriber::install();
        let _ = h.mouse_down(Point::new(
            NARROW.width - 16.0,
            Toolbar::stock_bar_height_for_test() * 0.5,
        ));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.open_popup_count() <= 1,
            "a second press mounted a second drawer ({} open)",
            h.open_popup_count()
        );
        assert_eq!(
            sub.subscriber()
                .count_events_named("lifecycle::loan_refused"),
            0,
            "no loan was refused: the open drawer's children were never lent twice"
        );
    });
}

fn source(rel: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The loan is a lifecycle fact: its transitions and its edges are in the
/// one table, applied by the one writer — by NAME (re-ruled 2026-10-03 after
/// Reconcile's LOOK: a borrower's drop and a lent node's sever are legal
/// endings whose loans the writer returns first; "lent twice" stays illegal).
#[test]
fn the_lifecycle_table_names_the_loan_and_its_illegal_edges() {
    let lifecycle = source("crates/openapp-widget/src/lifecycle.rs");
    let mut findings = Vec::new();
    for needle in [
        "Lend {",
        "Return,",
        "lent twice: Illegal",
        "Severed while lent: the loan ends first",
        "borrower dropped: its loans return first",
    ] {
        if !lifecycle.contains(needle) {
            findings.push(format!("lifecycle.rs names no `{needle}`"));
        }
    }
    assert!(
        findings.is_empty(),
        "the loan is a lifecycle fact with its illegal edges:\n  {}",
        findings.join("\n  ")
    );
}

/// Every structure walker reads ONE view (`WidgetArena::structural_children`),
/// which hides a lent id from its lender: no direct `Widget::children` read
/// outside it. Not a walk: a widget's own `fn children` (its declaration,
/// forwarding to an inner collection), a widget reading `self.children(..)`,
/// and test code (`*_tests.rs`, `#[cfg(test)]` modules).
#[test]
fn every_structure_walker_reads_the_one_view() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in [
        "crates/openapp-widget/src",
        "crates/openapp-widgets/src",
        "crates/openapp-devtools/src",
    ] {
        collect(&root.join(dir), &mut files);
    }
    let mut findings = Vec::new();
    for file in &files {
        let rel = file
            .strip_prefix(&root)
            .unwrap_or(file)
            .display()
            .to_string();
        if rel.ends_with("_tests.rs") {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(file) else {
            continue;
        };
        // Exempt regions: (opening depth) of a `fn children(` /
        // `fn structural_children(` body or a `#[cfg(test)]` module.
        let mut depth = 0isize;
        let mut exempt: Option<isize> = None;
        let mut cfg_test_pending = false;
        for (n, line) in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
            .enumerate()
        {
            let code = line;
            let trimmed = code.trim();
            if exempt.is_none() {
                if trimmed.starts_with("#[cfg(") && trimmed.contains("test") {
                    cfg_test_pending = true;
                } else if cfg_test_pending && !trimmed.is_empty() && !trimmed.starts_with("#[") {
                    if trimmed.contains("mod ") && trimmed.ends_with('{') {
                        exempt = Some(depth);
                    }
                    cfg_test_pending = false;
                }
                if code.contains("fn children(") || code.contains("fn structural_children(") {
                    exempt = Some(depth);
                }
            }
            let reads = [".children(&mut ", ".children(out)", ".children(child_buf)"]
                .iter()
                .any(|p| code.contains(p))
                && !code.contains("self.children(")
                && !code.contains("tree.children(")
                && !code.contains("model.children(");
            if reads && exempt.is_none() {
                findings.push(format!(
                    "{rel}:{}: `{}` reads a widget's children directly",
                    n + 1,
                    trimmed
                ));
            }
            depth += code.matches('{').count() as isize - code.matches('}').count() as isize;
            if exempt.is_some_and(|d| depth <= d) && code.contains('}') {
                exempt = None;
            }
        }
    }
    assert!(
        findings.is_empty(),
        "{} direct child read(s) outside the one structural view:\n  {}",
        findings.len(),
        findings.join("\n  ")
    );
}

fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}
