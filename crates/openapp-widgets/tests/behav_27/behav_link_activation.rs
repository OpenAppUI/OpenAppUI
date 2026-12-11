//! Launch lane C — activating a link (a `Text` link run and a link `Button`).
//!
//! The PLAN's activation contract (veto 1 at its default):
//!
//! - a link run activates on a **click** inside its own AX frame (the frame
//!   hit-tests to the run), on **Return** while Tab has it, and on the AT's
//!   **press**; each fires `Text::link_activated` exactly ONCE with the run's
//!   target, and a click on the plain prose around it fires nothing;
//! - a `Url` target ALSO reaches the runtime URL door (a recording fake
//!   installed through `openapp_widget::install_url_opener`) exactly once; an
//!   `App` target only fires (in-app navigation) and never reaches the door;
//! - under an RTL paragraph the frames still activate their own runs;
//! - a `ButtonVariant::Link` button with `.link_target(..)`: click, Return and
//!   AX press each fire `clicked` once and open its `Url` once (an `App`
//!   target never reaches the door); it announces `AxRole::Link`; and it paints
//!   the theme's link ink (a probe primary) as its label, with no fill.
//!
//! COMPILE-GATED (heat rule): `LinkTarget`, `Text::link_activated`,
//! `ButtonVariant::Link`, `Button::link_target` and the URL door land with
//! lane C's implementation commit, which registers this module in `main.rs`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_paint::Color;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::build_arena::Child;
use openapp_widget::{AxRole, WidgetApp};
use openapp_widgets::{button, column, text_run, text_spans, ButtonVariant, LinkTarget};

const WIN: Size = Size {
    width: 420.0,
    height: 160.0,
};
const DOCS: &str = "https://example.test/docs";
const FAQ: &str = "https://example.test/faq";
const PROBE_GREEN: Color = Color::rgb(0x0B, 0x5E, 0x2A);

/// What one fixture observed: every activation the widget fired, and every
/// URL the door was asked to open.
#[derive(Clone, Default)]
struct Log {
    fired: Rc<RefCell<Vec<String>>>,
    opened: Rc<RefCell<Vec<String>>>,
}

impl Log {
    fn take(&self) -> (Vec<String>, Vec<String>) {
        (
            std::mem::take(&mut *self.fired.borrow_mut()),
            std::mem::take(&mut *self.opened.borrow_mut()),
        )
    }
}

fn describe(target: &LinkTarget) -> String {
    match target {
        LinkTarget::Url(url) => url.clone(),
        LinkTarget::App(id) => format!("app:{id}"),
    }
}

/// Install the recording door for this fixture.
fn record_door(log: &Log) {
    let opened = Rc::clone(&log.opened);
    openapp_widget::install_url_opener(move |url: &str| {
        opened.borrow_mut().push(url.to_owned());
        Ok(())
    });
}

fn mount(
    build: impl FnOnce() -> Child + 'static,
    theme: Theme,
    dir: LayoutDirection,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(build).theme(Signal::new(theme));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, dir);
    for _ in 0..3 {
        let _ = h.advance(Duration::from_millis(16));
    }
    h
}

/// A paragraph with a `Url` run, an `App` run and a second `Url` run, then a
/// button; every activation lands in `log`.
fn paragraph(
    log: &Log,
    runs: [(&'static str, Option<LinkTarget>); 5],
) -> impl FnOnce() -> Child + 'static {
    let fired = Rc::clone(&log.fired);
    move || {
        let text = text_spans(runs.into_iter().map(|(t, target)| match target {
            Some(target) => text_run(t).link(target),
            None => text_run(t),
        }));
        text.link_activated()
            .listen(move |target| fired.borrow_mut().push(describe(target)));
        WidgetApp::root(column().child(text).child(button("Next")))
    }
}

fn latin(log: &Log) -> impl FnOnce() -> Child + 'static {
    paragraph(
        log,
        [
            ("Read the ", None),
            ("docs", Some(DOCS.into())),
            (", open ", None),
            ("Settings", Some(LinkTarget::App("settings".into()))),
            (" or the FAQ", None),
        ],
    )
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// The AX frame of the Link node announced as `name`.
fn frame(h: &HeadlessHarness<WidgetApp>, name: &str) -> Option<Rect> {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.node.role == AxRole::Link && hit.announced_label.as_deref() == Some(name))
        .and_then(|hit| hit.bounds)
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=a click at the centre of a link run's AX frame fires link_activated once with that run's target; a Url target reaches the recording URL door once, an App target never does; a click on the plain prose fires nothing
#[test]
fn a_click_on_a_link_run_activates_it_once() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let log = Log::default();
        record_door(&log);
        let mut h = mount(latin(&log), Theme::light(), LayoutDirection::Ltr);
        for (run, fired, opened) in [
            ("docs", vec![DOCS.to_owned()], vec![DOCS.to_owned()]),
            ("Settings", vec!["app:settings".to_owned()], vec![]),
        ] {
            let Some(r) = frame(&h, run) else {
                findings.push(format!("click: no framed Link node {run:?}"));
                continue;
            };
            let _ = h.click_at(center(r));
            let _ = h.advance(Duration::from_millis(16));
            let got = log.take();
            if got != (fired.clone(), opened.clone()) {
                findings.push(format!(
                    "click {run:?}: fired / opened {got:?}, want {:?}",
                    (fired, opened)
                ));
            }
        }
        let text = h
            .widget_bounds(h.find(Query::type_name("Text"))[0].owner)
            .expect("Text bounds");
        let _ = h.click_at(Point::new(
            text.origin.x + 3.0,
            text.origin.y + text.size.height / 2.0,
        ));
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != (vec![], vec![]) {
            findings.push(format!("a click on the plain prose fired / opened {got:?}"));
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — click] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=Tab onto the first link run then Return fires one activation and opens its Url once; Tab to the App run then Return fires once and opens nothing
#[test]
fn return_activates_the_focused_link_run_once() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let log = Log::default();
        record_door(&log);
        let mut h = mount(latin(&log), Theme::light(), LayoutDirection::Ltr);
        let _ = h.press_key(Key::Tab);
        let _ = h.press_key(Key::Enter);
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != (vec![DOCS.to_owned()], vec![DOCS.to_owned()]) {
            findings.push(format!(
                "Tab, Return: fired / opened {got:?}, want the docs run once"
            ));
        }
        let _ = h.press_key(Key::Tab);
        let _ = h.press_key(Key::Enter);
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != (vec!["app:settings".to_owned()], vec![]) {
            findings.push(format!(
                "Tab, Tab, Return: fired / opened {got:?}, want the App run once and no door"
            ));
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — Return] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=the AT's press on each link run's Link node fires one activation with its target; only the Url run reaches the door
#[test]
fn an_ax_press_activates_a_link_run_once() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let log = Log::default();
        record_door(&log);
        let mut h = mount(latin(&log), Theme::light(), LayoutDirection::Ltr);
        for (run, fired, opened) in [
            ("docs", vec![DOCS.to_owned()], vec![DOCS.to_owned()]),
            ("Settings", vec!["app:settings".to_owned()], vec![]),
        ] {
            if let Err(why) = h.ax_press(run) {
                findings.push(format!("AX press {run:?} refused: {why:?}"));
                continue;
            }
            let _ = h.advance(Duration::from_millis(16));
            let got = log.take();
            if got != (fired.clone(), opened.clone()) {
                findings.push(format!(
                    "AX press {run:?}: fired / opened {got:?}, want {:?}",
                    (fired, opened)
                ));
            }
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — AX press] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=under an Arabic RTL paragraph a click at the centre of each link run's AX frame activates that run (its own Url), never its neighbour
#[test]
fn rtl_link_frames_activate_their_own_runs() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let log = Log::default();
        record_door(&log);
        let build = paragraph(
            &log,
            [
                ("اقرأ ", None),
                ("الدليل", Some(DOCS.into())),
                (" أو ", None),
                ("الأسئلة", Some(FAQ.to_owned().into())),
                (".", None),
            ],
        );
        let mut h = mount(build, Theme::light(), LayoutDirection::Rtl);
        for (run, url) in [("الدليل", DOCS), ("الأسئلة", FAQ)] {
            let Some(r) = frame(&h, run) else {
                findings.push(format!("rtl: no framed Link node {run:?}"));
                continue;
            };
            let _ = h.click_at(center(r));
            let _ = h.advance(Duration::from_millis(16));
            let got = log.take();
            if got != (vec![url.to_owned()], vec![url.to_owned()]) {
                findings.push(format!(
                    "rtl click {run:?}: fired / opened {got:?}, want {url:?} once"
                ));
            }
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — RTL] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// A link button (and a second, `App`-targeted one) whose `clicked` lands in
/// `log.fired`.
fn link_buttons(log: &Log) -> impl FnOnce() -> Child + 'static {
    let fired = Rc::clone(&log.fired);
    move || {
        let docs = button("Docs")
            .variant(ButtonVariant::Link)
            .link_target(DOCS);
        let f = Rc::clone(&fired);
        docs.clicked()
            .listen(move |_| f.borrow_mut().push("Docs".to_owned()));
        let prefs = button("Preferences")
            .variant(ButtonVariant::Link)
            .link_target(LinkTarget::App("prefs".into()));
        prefs
            .clicked()
            .listen(move |_| fired.borrow_mut().push("Preferences".to_owned()));
        WidgetApp::root(column().child(docs).child(prefs))
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=a ButtonVariant::Link button with a Url link_target fires clicked once and opens its Url once on click, on Tab+Return and on the AT's press; an App-targeted one fires clicked once and never reaches the door; both announce AxRole::Link
#[test]
fn a_link_button_activates_once_and_announces_link() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let log = Log::default();
        record_door(&log);
        let mut h = mount(link_buttons(&log), Theme::light(), LayoutDirection::Ltr);
        for name in ["Docs", "Preferences"] {
            let role = h
                .ax_hits()
                .into_iter()
                .find(|hit| hit.announced_label.as_deref() == Some(name))
                .map(|hit| hit.node.role);
            if role != Some(AxRole::Link) {
                findings.push(format!(
                    "the link button {name:?} announces {role:?}, want Link"
                ));
            }
        }
        let buttons: Vec<_> = h
            .find(Query::type_name("Button"))
            .iter()
            .map(|m| m.owner)
            .collect();
        let docs = h.widget_bounds(buttons[0]).expect("Docs bounds");
        let want_docs = (vec!["Docs".to_owned()], vec![DOCS.to_owned()]);
        let _ = h.click_at(center(docs));
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != want_docs {
            findings.push(format!(
                "click Docs: fired / opened {got:?}, want {want_docs:?}"
            ));
        }
        let _ = h.press_key(Key::Tab);
        if h.focused_widget() != Some(buttons[0]) {
            let _ = h.press_key(Key::Tab);
        }
        let _ = h.press_key(Key::Enter);
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != want_docs {
            findings.push(format!(
                "Return on Docs: fired / opened {got:?}, want {want_docs:?}"
            ));
        }
        if let Err(why) = h.ax_press("Docs") {
            findings.push(format!("AX press Docs refused: {why:?}"));
        }
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != want_docs {
            findings.push(format!(
                "AX press Docs: fired / opened {got:?}, want {want_docs:?}"
            ));
        }
        let prefs = h.widget_bounds(buttons[1]).expect("Preferences bounds");
        let _ = h.click_at(center(prefs));
        let _ = h.advance(Duration::from_millis(16));
        let got = log.take();
        if got != (vec!["Preferences".to_owned()], vec![]) {
            findings.push(format!("click Preferences (App target): fired / opened {got:?}, want clicked once and no door"));
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — link button] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=under a probe primary that clears 4.5:1 on the light page a ButtonVariant::Link button paints that primary as label ink, on fewer than a fifth of its box (no fill)
#[test]
fn a_link_button_paints_link_ink_and_no_fill() {
    let (ink, area) = on_main(|| {
        let log = Log::default();
        let theme = ThemeSpec::from(Theme::light())
            .with_primary(PROBE_GREEN)
            .resolve();
        let mut h = mount(link_buttons(&log), theme, LayoutDirection::Ltr);
        let r = h
            .widget_bounds(h.find(Query::type_name("Button"))[0].owner)
            .expect("Docs bounds");
        let width = h.physical_size().0 as usize;
        let fb = h.framebuffer_rgba();
        let mut ink = 0usize;
        for y in r.origin.y.floor() as usize..(r.origin.y + r.size.height).ceil() as usize {
            for x in r.origin.x.floor() as usize..(r.origin.x + r.size.width).ceil() as usize {
                let p = &fb[(y * width + x) * 4..][..3];
                let near = |c: u8, w: u8| (c as i32 - w as i32).abs() <= 2;
                if near(p[0], PROBE_GREEN.r())
                    && near(p[1], PROBE_GREEN.g())
                    && near(p[2], PROBE_GREEN.b())
                {
                    ink += 1;
                }
            }
        }
        (ink, (r.size.width * r.size.height) as usize)
    });
    assert!(ink > 0, "[links lane C — link button ink] the label paints no pixel of the link ink (the probe primary)");
    assert!(ink * 5 < area, "[links lane C — link button ink] {ink} of {area} pixels wear the link ink: a fill, not a link");
}
