//! **Launch-widgets heat, lane B — `alert` and `confirm`: a modal that
//! interrupts with a message and answers exactly once, through the real
//! runtime (keys, clicks, the published accessibility tree, pixels).**
//!
//! Built on `ModalDialog` (focus trap, Escape, outside click). The rulings:
//!
//! - every ending of a `confirm` closes it AND answers exactly once — a
//!   Confirm click answers `Confirmed`; a Cancel click, Escape, an outside
//!   click and a programmatic close answer `Cancelled`; never two answers;
//! - the default (Return) button is Confirm, and Cancel on a `.destructive()`
//!   confirm (Return must never delete) — the initial focus follows it;
//! - focus returns to the opener when the modal ends;
//! - a destructive Confirm paints the theme's destructive role (moving
//!   `Theme::error` moves it; a plain confirm does not follow `error`);
//! - AX: an `AlertDialog` named by the title, described by the message;
//! - RTL: the action row mirrors.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp, WidgetArena, WidgetId};
use openapp_widgets::{alert, button, column, confirm, text, ConfirmAnswer};

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// What a fixture puts on the page under the opener button.
type Build = Rc<dyn Fn(Signal<bool>) -> Box<dyn Widget>>;

/// A page: an "Open" button (it opens the modal) above the modal under test.
fn mount(theme: Theme, open: Signal<bool>, build: Build) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        let opener = button("Open");
        let o = open.clone();
        opener.clicked().listen(move |_| o.set(true));
        WidgetApp::root(
            column()
                .child(text("page"))
                .child(opener)
                .child_boxed(build(open.clone())),
        )
    })
    .theme(Signal::new(theme));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    frames(&mut h, 3);
    h
}

fn frames(h: &mut HeadlessHarness<WidgetApp>, n: u64) {
    let _ = h.now();
    for _ in 0..n {
        let _ = h.tick();
    }
}

fn walk(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        walk(arena, k, out);
    }
}

/// Every mounted `Button` (dialog stack first, then the page) with its
/// accessible name and committed rect.
fn buttons(h: &HeadlessHarness<WidgetApp>) -> Vec<(String, WidgetId, Rect)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let mut ids = Vec::new();
    for root in rt.dialog_stack_ids_for_test().into_iter().chain(rt.root()) {
        walk(&rt.arena(), root, &mut ids);
    }
    let mut out: Vec<(String, WidgetId, Rect)> = Vec::new();
    for id in ids {
        let arena = rt.arena();
        let Some(w) = arena.get(id) else { continue };
        if w.type_name() != "Button" || out.iter().any(|b| b.1 == id) {
            continue;
        }
        let name = w.accessibility().and_then(|n| n.name).unwrap_or_default();
        if let Some(r) = h.widget_bounds(id) {
            out.push((name, id, r));
        }
    }
    out
}

fn button_named(h: &HeadlessHarness<WidgetApp>, name: &str) -> Option<(WidgetId, Rect)> {
    buttons(h)
        .into_iter()
        .find(|b| b.0 == name)
        .map(|b| (b.1, b.2))
}

/// A confirm "Delete file?" / "This cannot be undone." whose answers are
/// recorded into `log`.
fn delete_confirm(destructive: bool, log: Rc<RefCell<Vec<ConfirmAnswer>>>) -> Build {
    Rc::new(move |open| {
        let c = confirm(open, "Delete file?")
            .message("This cannot be undone.")
            .confirm_label("Delete");
        let c = if destructive { c.destructive() } else { c };
        let l = log.clone();
        c.answered().listen(move |a| l.borrow_mut().push(*a));
        Box::new(c)
    })
}

/// How a test ends the open confirm.
#[derive(Clone, Copy, Debug)]
enum Ending {
    ConfirmClick,
    CancelClick,
    Return,
    Escape,
    OutsideClick,
    Programmatic,
}

/// Open a confirm, end it one way, settle; `(answers, open afterwards)`.
fn end(destructive: bool, ending: Ending) -> (Vec<ConfirmAnswer>, bool) {
    let log = Rc::new(RefCell::new(Vec::new()));
    let open = Signal::new(false);
    let mut h = mount(
        Theme::light(),
        open.clone(),
        delete_confirm(destructive, log.clone()),
    );
    open.set(true);
    frames(&mut h, 3);
    match ending {
        Ending::ConfirmClick => {
            let (_, r) = button_named(&h, "Delete").expect("the Confirm button is mounted");
            let _ = h.click_at(Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            ));
            frames(&mut h, 3);
        }
        Ending::CancelClick => {
            let (_, r) =
                button_named(&h, "Cancel").expect("the Cancel button is mounted (catalog label)");
            let _ = h.click_at(Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            ));
            frames(&mut h, 3);
        }
        Ending::Return => {
            let _ = h.press_key(Key::Enter);
            frames(&mut h, 3);
        }
        Ending::Escape => {
            let _ = h.press_key(Key::Escape);
            frames(&mut h, 3);
        }
        Ending::OutsideClick => {
            let _ = h.click_at(Point::new(8.0, WIN.height - 8.0));
            frames(&mut h, 3);
        }
        Ending::Programmatic => {
            open.set(false);
            frames(&mut h, 3);
        }
    }
    // More frames: a second answer would show up here.
    frames(&mut h, 4);
    let answers = log.borrow().clone();
    (answers, open.peek())
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=every ending of a confirm closes it and answers exactly once: Confirm click → Confirmed; Cancel click, Escape, outside click and a programmatic close → Cancelled; Return on a plain confirm → Confirmed; never a second answer over later frames
#[test]
fn every_ending_answers_exactly_once() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        for (ending, want) in [
            (Ending::ConfirmClick, ConfirmAnswer::Confirmed),
            (Ending::CancelClick, ConfirmAnswer::Cancelled),
            (Ending::Return, ConfirmAnswer::Confirmed),
            (Ending::Escape, ConfirmAnswer::Cancelled),
            (Ending::OutsideClick, ConfirmAnswer::Cancelled),
            (Ending::Programmatic, ConfirmAnswer::Cancelled),
        ] {
            let (answers, open) = end(false, ending);
            if answers != vec![want] || open {
                f.push(format!(
                    "{ending:?}: answers {answers:?} (want [{want:?}]), open afterwards {open}"
                ));
            }
        }
        assert!(f.is_empty(), "[confirm answers] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=keyboard-invariant; mechanism=on a destructive confirm Return answers Cancelled (Return never deletes) and the initial focus is on Cancel; a click on the destructive Confirm still answers Confirmed
#[test]
fn return_on_a_destructive_confirm_cancels_and_focus_starts_on_cancel() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        let (answers, open) = end(true, Ending::Return);
        if answers != vec![ConfirmAnswer::Cancelled] || open {
            f.push(format!("Return on a destructive confirm: answers {answers:?} (want [Cancelled]), open afterwards {open}"));
        }
        let (answers, _) = end(true, Ending::ConfirmClick);
        if answers != vec![ConfirmAnswer::Confirmed] {
            f.push(format!(
                "a click on the destructive Confirm: answers {answers:?} (want [Confirmed])"
            ));
        }
        // Initial focus.
        let log = Rc::new(RefCell::new(Vec::new()));
        let open = Signal::new(false);
        let mut h = mount(Theme::light(), open.clone(), delete_confirm(true, log));
        open.set(true);
        frames(&mut h, 3);
        let focused = h.focused_widget();
        let cancel = button_named(&h, "Cancel").map(|b| b.0);
        if focused.is_none() || focused != cancel {
            f.push(format!(
                "a destructive confirm opens with focus on {focused:?} (want Cancel {cancel:?})"
            ));
        }
        assert!(f.is_empty(), "[destructive] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=focus-invariant; mechanism=a confirm and an alert opened from a focused button (Tab, then Return) give the focus back to that opener when they end (Escape, and the OK / Cancel button)
#[test]
fn focus_returns_to_the_opener() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        let fixtures: [(&str, Build, Ending); 3] = [
            (
                "confirm / Escape",
                delete_confirm(false, Rc::new(RefCell::new(Vec::new()))),
                Ending::Escape,
            ),
            (
                "confirm / Cancel click",
                delete_confirm(false, Rc::new(RefCell::new(Vec::new()))),
                Ending::CancelClick,
            ),
            (
                "alert / Return",
                Rc::new(|open| Box::new(alert(open, "Saved").message("Your changes are saved."))),
                Ending::Return,
            ),
        ];
        for (name, build, ending) in fixtures {
            let open = Signal::new(false);
            let mut h = mount(Theme::light(), open.clone(), build);
            let opener = button_named(&h, "Open").expect("the opener").0;
            // Keyboard-open: Tab to the opener, Return on it.
            for _ in 0..4 {
                if h.focused_widget() == Some(opener) {
                    break;
                }
                let _ = h.press_key(Key::Tab);
                frames(&mut h, 2);
            }
            let _ = h.press_key(Key::Enter);
            frames(&mut h, 3);
            if !open.peek() {
                f.push(format!(
                    "{name}: Return on the focused opener did not open the modal"
                ));
                continue;
            }
            match ending {
                Ending::CancelClick => {
                    let (_, r) = button_named(&h, "Cancel").expect("Cancel");
                    let _ = h.click_at(Point::new(
                        r.origin.x + r.size.width / 2.0,
                        r.origin.y + r.size.height / 2.0,
                    ));
                    frames(&mut h, 3);
                }
                Ending::Escape => {
                    let _ = h.press_key(Key::Escape);
                    frames(&mut h, 3);
                }
                _ => {
                    let _ = h.press_key(Key::Enter);
                    frames(&mut h, 3);
                }
            }
            if open.peek() {
                f.push(format!("{name}: the modal did not close"));
            } else if h.focused_widget() != Some(opener) {
                f.push(format!(
                    "{name}: focus went to {:?} (want the opener {opener:?})",
                    h.focused_widget()
                ));
            }
        }
        assert!(f.is_empty(), "[focus return] {}", f.join("\n"));
    });
}

/// The confirm button's fill: a pixel inside its left edge, at mid height.
fn fill_of(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> [u8; 3] {
    let (w, _) = h.physical_size();
    let scale = w as f32 / WIN.width;
    let (x, y) = (
        ((r.origin.x + 3.0) * scale) as u32,
        ((r.origin.y + r.size.height / 2.0) * scale) as u32,
    );
    let fb = h.framebuffer_rgba();
    let i = ((y * w + x) * 4) as usize;
    [fb[i], fb[i + 1], fb[i + 2]]
}

/// The Confirm button's fill under `theme`, the confirm open.
fn confirm_fill(theme: Theme, destructive: bool) -> Option<[u8; 3]> {
    let open = Signal::new(true);
    let mut h = mount(
        theme,
        open,
        delete_confirm(destructive, Rc::new(RefCell::new(Vec::new()))),
    );
    let (_, r) = button_named(&h, "Delete")?;
    Some(fill_of(&mut h, r))
}

/// Light, with the destructive role moved to a probe colour no stock role is.
fn with_error_moved() -> Theme {
    let mut t = Theme::light();
    t.error = openapp_paint::Color::rgb(0x2B, 0x8C, 0x5E);
    t
}

// SEAM-TEST-TAXONOMY: cell=D5 × L1; kind=token-invariant; mechanism=a destructive confirm's Confirm button paints the theme's destructive role — moving Theme::error moves its fill — while a plain confirm's Confirm button does not follow Theme::error (a role, never a literal)
#[test]
fn a_destructive_confirm_paints_the_destructive_role() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        match (
            confirm_fill(Theme::light(), true),
            confirm_fill(with_error_moved(), true),
        ) {
            (Some(a), Some(b)) if a != b => {}
            (a, b) => f.push(format!(
                "a destructive Confirm's fill does not follow Theme::error ({a:?} → {b:?})"
            )),
        }
        match (confirm_fill(Theme::light(), false), confirm_fill(with_error_moved(), false)) {
            (Some(a), Some(b)) if a == b => {}
            (a, b) => f.push(format!("a plain Confirm's fill follows Theme::error ({a:?} → {b:?}): it is not destructive")),
        }
        assert!(f.is_empty(), "[destructive role] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L3; kind=a11y-invariant; mechanism=an open confirm and an open alert publish an AlertDialog node named by the title and described by the message (a described_by edge to the message's node, whose text is the message)
#[test]
fn an_alert_and_a_confirm_publish_an_alert_dialog_named_and_described() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        let fixtures: [(&str, &str, &str, Build); 2] = [
            (
                "confirm",
                "Delete file?",
                "This cannot be undone.",
                delete_confirm(false, Rc::new(RefCell::new(Vec::new()))),
            ),
            (
                "alert",
                "Saved",
                "Your changes are saved.",
                Rc::new(|open| Box::new(alert(open, "Saved").message("Your changes are saved."))),
            ),
        ];
        for (kind, title, message, build) in fixtures {
            let open = Signal::new(true);
            let h = mount(Theme::light(), open, build);
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let update = rt.publish_full_ax_tree().into_accesskit();
            let Some((id, node)) = update
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::AlertDialog)
            else {
                f.push(format!(
                    "{kind}: no AlertDialog node is published (roles: {:?})",
                    update
                        .nodes
                        .iter()
                        .map(|(_, n)| n.role())
                        .collect::<Vec<_>>()
                ));
                continue;
            };
            if node.label() != Some(title) {
                f.push(format!(
                    "{kind}: the AlertDialog is named {:?} (want {title:?})",
                    node.label()
                ));
            }
            let described: Vec<_> = node.described_by().to_vec();
            let text_of = |nid: &accesskit::NodeId| {
                update
                    .nodes
                    .iter()
                    .find(|(i, _)| i == nid)
                    .and_then(|(_, n)| n.label().or(n.value()).map(str::to_owned))
            };
            if !described
                .iter()
                .any(|d| text_of(d).as_deref() == Some(message))
            {
                f.push(format!(
                    "{kind}: node {id:?} is described by {:?} (want the message {message:?})",
                    described.iter().map(text_of).collect::<Vec<_>>()
                ));
            }
        }
        assert!(f.is_empty(), "[alert dialog AX] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L6; kind=rtl-invariant; mechanism=the confirm's action row mirrors under a right-to-left window: Cancel lies left of Confirm in LTR and right of it in RTL
#[test]
fn the_action_row_mirrors_in_rtl() {
    crate::common::on_main(|| {
        let mut order = Vec::new();
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let open = Signal::new(true);
            let mut h = mount(
                Theme::light(),
                open,
                delete_confirm(false, Rc::new(RefCell::new(Vec::new()))),
            );
            let window = h.window_id();
            h.app_mut().set_layout_direction(window, direction);
            frames(&mut h, 4);
            let cancel = button_named(&h, "Cancel").map(|b| b.1.origin.x);
            let delete = button_named(&h, "Delete").map(|b| b.1.origin.x);
            order.push((direction, cancel, delete));
        }
        let ok = matches!(order[0], (_, Some(c), Some(d)) if c < d)
            && matches!(order[1], (_, Some(c), Some(d)) if c > d);
        assert!(
            ok,
            "[rtl] the action row does not mirror: (direction, Cancel x, Delete x) = {order:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=an alert closes on its OK button (catalog label), on Return and on Escape
#[test]
fn an_alert_closes_on_ok_return_and_escape() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        for ending in [Ending::ConfirmClick, Ending::Return, Ending::Escape] {
            let open = Signal::new(true);
            let mut h = mount(
                Theme::light(),
                open.clone(),
                Rc::new(|open| Box::new(alert(open, "Saved").message("Your changes are saved."))),
            );
            match ending {
                Ending::ConfirmClick => match button_named(&h, "OK") {
                    Some((_, r)) => {
                        let _ = h.click_at(Point::new(
                            r.origin.x + r.size.width / 2.0,
                            r.origin.y + r.size.height / 2.0,
                        ));
                        frames(&mut h, 3);
                    }
                    None => {
                        f.push("the alert has no OK button (catalog label)".to_owned());
                        continue;
                    }
                },
                Ending::Return => {
                    let _ = h.press_key(Key::Enter);
                    frames(&mut h, 3);
                }
                _ => {
                    let _ = h.press_key(Key::Escape);
                    frames(&mut h, 3);
                }
            }
            if open.peek() {
                f.push(format!("{ending:?} did not close the alert"));
            }
        }
        assert!(f.is_empty(), "[alert] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural-invariant; mechanism=an app that asks again from its answer handler (re-opens the confirm on the first answer) gets an answer for the second opening too: Confirm click → Confirmed, the confirm open again, then Escape → Cancelled; two openings, two answers, closed
#[test]
fn asking_again_from_the_answer_handler_answers_the_second_opening_too() {
    crate::common::on_main(|| {
        let log = Rc::new(RefCell::new(Vec::new()));
        let open = Signal::new(false);
        let build: Build = {
            let log = log.clone();
            Rc::new(move |open: Signal<bool>| {
                let c = confirm(open.clone(), "Delete file?")
                    .message("This cannot be undone.")
                    .confirm_label("Delete");
                let l = log.clone();
                c.answered().listen(move |a| {
                    l.borrow_mut().push(*a);
                    if l.borrow().len() == 1 {
                        open.set(true);
                    }
                });
                Box::new(c)
            })
        };
        let mut h = mount(Theme::light(), open.clone(), build);
        open.set(true);
        frames(&mut h, 3);
        let (_, r) = button_named(&h, "Delete").expect("the Confirm button is mounted");
        let _ = h.click_at(Point::new(
            r.origin.x + r.size.width / 2.0,
            r.origin.y + r.size.height / 2.0,
        ));
        frames(&mut h, 3);
        frames(&mut h, 3);
        let reopened = open.peek();
        let _ = h.press_key(Key::Escape);
        frames(&mut h, 6);
        let answers = log.borrow().clone();
        assert!(
            reopened && answers == vec![ConfirmAnswer::Confirmed, ConfirmAnswer::Cancelled] && !open.peek(),
            "[re-ask] reopened after the first answer {reopened}; answers {answers:?} (want [Confirmed, Cancelled]); open afterwards {}",
            open.peek()
        );
    });
}

/// The showcase's Alerts card, rebuilt (the showcase crate is no dev-dependency
/// here): which of its three modals is open.
#[derive(Clone, Copy, Debug)]
enum Shown {
    Alert,
    Confirm,
    Destructive,
}

fn showcase_modal(shown: Shown) -> Build {
    Rc::new(move |open| match shown {
        Shown::Alert => Box::new(alert(open, "Saved").message("Your changes are saved.")),
        Shown::Confirm => Box::new(
            confirm(open, "Discard changes?")
                .message("Your edits since the last save will be lost.")
                .confirm_label("Discard"),
        ),
        Shown::Destructive => Box::new(
            confirm(open, "Delete \u{201C}Q3 report\u{201D}?")
                .message("This cannot be undone.")
                .confirm_label("Delete")
                .destructive(),
        ),
    })
}

// SEAM-TEST-TAXONOMY: cell=D5 × L6; kind=look-witness; mechanism=the showcase's three modals (alert, confirm, destructive confirm), open, light / dark / right-to-left: every action button lies inside the window and inside the dialog card's band (no button off the card, none overlapping another); each frame is dumped under target/style-axes-evidence/launch-lane-b for the LOOK
#[test]
fn the_showcase_modals_look_whole_in_light_dark_and_rtl() {
    crate::common::on_main(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/launch-lane-b");
        let mut f = Vec::new();
        for shown in [Shown::Alert, Shown::Confirm, Shown::Destructive] {
            for (mode, theme, rtl) in [
                ("light", Theme::light(), false),
                ("dark", Theme::dark(), false),
                ("rtl", Theme::light(), true),
            ] {
                let open = Signal::new(true);
                let mut h = mount(theme, open, showcase_modal(shown));
                if rtl {
                    let window = h.window_id();
                    h.app_mut()
                        .set_layout_direction(window, LayoutDirection::Rtl);
                }
                frames(&mut h, 4);
                h.snapshot()
                    .write_png(&dir.join(format!("{shown:?}-{mode}.png").to_lowercase()));
                let row: Vec<_> = buttons(&h).into_iter().filter(|b| b.0 != "Open").collect();
                let want = if matches!(shown, Shown::Alert) { 1 } else { 2 };
                if row.len() != want {
                    f.push(format!(
                        "{shown:?}/{mode}: {} action button(s) mounted (want {want})",
                        row.len()
                    ));
                    continue;
                }
                for (name, _, r) in &row {
                    let inside = r.origin.x >= 0.0
                        && r.origin.y >= 0.0
                        && r.origin.x + r.size.width <= WIN.width
                        && r.origin.y + r.size.height <= WIN.height;
                    if !inside || r.size.width <= 0.0 {
                        f.push(format!(
                            "{shown:?}/{mode}: {name:?} at {r:?} is not whole inside the window"
                        ));
                    }
                }
                if let [(a, _, ra), (b, _, rb)] = &row[..] {
                    let apart = ra.origin.x + ra.size.width <= rb.origin.x
                        || rb.origin.x + rb.size.width <= ra.origin.x;
                    if !apart {
                        f.push(format!(
                            "{shown:?}/{mode}: {a:?} {ra:?} overlaps {b:?} {rb:?}"
                        ));
                    }
                }
            }
        }
        assert!(f.is_empty(), "[showcase look] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L2; kind=lockstep-oracle; mechanism=an alert's and a confirm's card fits its content exactly as a plain ModalDialog with the same title, message body and actions does — every action button lands on the oracle's rect, light and dark — and never the 60 % cold card (the documented `min_width` / `min_height` 60 % spelling puts the buttons elsewhere), not even on the frame a closed one opens
#[test]
fn alert_and_confirm_cards_fit_like_a_plain_modal_dialog_and_never_the_cold_card() {
    crate::common::on_main(|| {
        type Rects = Vec<(String, Rect)>;
        let row = |h: &HeadlessHarness<WidgetApp>| -> Rects {
            let mut row: Vec<_> = buttons(h)
                .into_iter()
                .filter(|b| b.0 != "Open")
                .map(|b| (b.0, b.2))
                .collect();
            row.sort_by(|a, b| a.0.cmp(&b.0));
            row
        };
        let settled = |theme: Theme, build: Build| row(&mount(theme, Signal::new(true), build));
        // The first frame after a closed one opens.
        let opening = |theme: Theme, build: Build| {
            let open = Signal::new(false);
            let mut h = mount(theme, open.clone(), build);
            open.set(true);
            frames(&mut h, 1);
            row(&h)
        };
        let plain = |cold: bool,
                     title: &'static str,
                     body: &'static str,
                     actions: &'static [(&'static str, bool)]|
         -> Build {
            Rc::new(move |open| {
                let mut d =
                    openapp_widgets::modal_dialog(open, column().child(text(body))).title(title);
                for (label, default) in actions {
                    d = if *default {
                        d.default_action(button(*label))
                    } else {
                        d.action(button(*label).variant(openapp_widgets::ButtonVariant::Secondary))
                    };
                }
                if cold {
                    d = d
                        .min_width(openapp_widget::Dimension::Percent(0.6))
                        .min_height(openapp_widget::Dimension::Percent(0.6));
                }
                Box::new(d)
            })
        };
        let cases: [(&str, Build, Build, Build); 2] = [
            (
                "alert",
                Rc::new(|open| Box::new(alert(open, "Saved").message("Your changes are saved."))),
                plain(false, "Saved", "Your changes are saved.", &[("OK", true)]),
                plain(true, "Saved", "Your changes are saved.", &[("OK", true)]),
            ),
            (
                "confirm",
                Rc::new(|open| {
                    Box::new(
                        confirm(open, "Discard changes?")
                            .message("Your edits will be lost.")
                            .confirm_label("Discard"),
                    )
                }),
                plain(
                    false,
                    "Discard changes?",
                    "Your edits will be lost.",
                    &[("Cancel", false), ("Discard", true)],
                ),
                plain(
                    true,
                    "Discard changes?",
                    "Your edits will be lost.",
                    &[("Cancel", false), ("Discard", true)],
                ),
            ),
        ];
        let mut f = Vec::new();
        for (kind, template, oracle, cold) in cases {
            for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
                let (t, o, c) = (
                    settled(theme.clone(), template.clone()),
                    settled(theme.clone(), oracle.clone()),
                    settled(theme.clone(), cold.clone()),
                );
                if t.is_empty() || t != o {
                    f.push(format!("{kind}/{mode}: the action buttons {t:?} are not where a plain ModalDialog puts them {o:?}"));
                }
                if o == c {
                    f.push(format!("{kind}/{mode}: the oracle cannot tell a fitted card from the cold card ({o:?})"));
                }
                if t == c {
                    f.push(format!(
                        "{kind}/{mode}: the template shows the 60 % cold card ({t:?})"
                    ));
                }
                let first = opening(theme.clone(), template.clone());
                if first != o {
                    f.push(format!("{kind}/{mode}: on the frame it opens the buttons sit at {first:?}, not at the fitted card's {o:?}"));
                }
            }
        }
        assert!(f.is_empty(), "[card fit] {}", f.join("\n"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L2; kind=measurement; mechanism=an alert and a confirm ARE their modal (the `ContentFloor::WindowRooted` claim behav_22's `window_rooted_is_answered_only_where_it_was_measured` enrols them on): mounted in a hugging column, the template's committed box is the window, the dialog stack holds exactly the template, a click on the card (the message) leaves it open and a click on the scrim outside the card closes it
#[test]
fn an_alert_and_a_confirm_are_their_modal() {
    crate::common::on_main(|| {
        let mut f = Vec::new();
        let fixtures: [(&str, Build); 2] = [
            (
                "Alert",
                Rc::new(|open| Box::new(alert(open, "Saved").message("Your changes are saved."))),
            ),
            (
                "Confirm",
                Rc::new(|open| {
                    Box::new(confirm(open, "Discard changes?").message("Your edits will be lost."))
                }),
            ),
        ];
        for (ty, build) in fixtures {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let open = Signal::new(true);
            let o = open.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    column()
                        .hug()
                        .hug_cross()
                        .child(text("page"))
                        .child_boxed(build(o.clone())),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .unpainted()
                .install(app);
            frames(&mut h, 3);
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let mut ids = Vec::new();
            for root in rt.dialog_stack_ids_for_test().into_iter().chain(rt.root()) {
                walk(&rt.arena(), root, &mut ids);
            }
            let template = ids
                .into_iter()
                .find(|id| rt.arena().get(*id).is_some_and(|w| w.type_name() == ty));
            let stack = rt.dialog_stack_ids_for_test();
            let Some(template) = template else {
                f.push(format!("{ty}: not mounted"));
                continue;
            };
            let window = Rect {
                origin: Point::new(0.0, 0.0),
                size: WIN,
            };
            match h.widget_bounds(template) {
                Some(b) if b == window => {}
                b => f.push(format!(
                    "{ty}: committed at {b:?}, not the window {window:?}"
                )),
            }
            if stack != vec![template] {
                f.push(format!("{ty}: the dialog stack is {stack:?}; it must hold exactly the template {template:?}"));
            }
            let message = h
                .find(openapp_platform::query::Query::label(if ty == "Alert" {
                    "Your changes are saved."
                } else {
                    "Your edits will be lost."
                }))
                .unique_ax();
            match message.and_then(|m| {
                m.bounds
                    .or_else(|| m.widget_id().and_then(|id| h.widget_bounds(id)))
            }) {
                Some(r) => {
                    let _ = h.click_at(Point::new(
                        r.origin.x + 4.0,
                        r.origin.y + r.size.height / 2.0,
                    ));
                    frames(&mut h, 3);
                    if !open.peek() {
                        f.push(format!("{ty}: a click on the card's message closed it"));
                    }
                }
                None => f.push(format!("{ty}: the message is not published with bounds")),
            }
            let _ = h.click_at(Point::new(4.0, WIN.height - 4.0));
            frames(&mut h, 3);
            if open.peek() {
                f.push(format!(
                    "{ty}: a click on the scrim outside the card left it open"
                ));
            }
        }
        assert!(f.is_empty(), "[is its modal] {}", f.join("\n"));
    });
}
