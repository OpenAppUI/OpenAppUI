//! Launch lane C — `Text` link runs are real links (structure).
//!
//! OWNER RULING (2026-10-23): no `link()` widget; a `Text` run marked
//! `.link(..)` is a first-class link. This file pins what a link run IS,
//! through API that already exists (`text_run(..).link(String)`):
//!
//! 1. **AX** — every link run publishes its OWN `AxRole::Link` child under the
//!    Text's node, named by the run's text, in reading order, with a frame
//!    inside the Text's box; two runs are two disjoint frames. Under an RTL
//!    base the first run in reading order sits to the RIGHT of the second.
//! 2. **Keyboard** — a Text with link runs is a Tab stop; Tab walks the runs in
//!    reading order (the published AX focus names the run, not the paragraph),
//!    and the Tab after the last run leaves for the next control; Shift+Tab
//!    comes back to the last run.
//! 3. **Look** — a link run paints the theme's link ink, read from the primary
//!    role (two probe primaries, two inks: a role, not a literal); the rest of
//!    the paragraph never paints it.
//! 4. The old "paint-only" doc line on `TextRun::link` is gone.
//!
//! Activation (click / Return / AX press, the URL door) is pinned in
//! `behav_link_activation` (compile-gated on the new API).
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::time::Duration;

use openapp_geo::{LayoutDirection, Rect, Size};
use openapp_paint::Color;
use openapp_platform::event::{Key, Modifiers};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::build_arena::Child;
use openapp_widget::{AxRole, WidgetApp};
use openapp_widgets::{button, column, text_run, text_spans};

const WIN: Size = Size {
    width: 420.0,
    height: 160.0,
};

/// Two probe primaries no stock ink paints: each clears 4.5:1 on the light
/// page, so the link ink derived from the role is the role itself.
const PROBE_GREEN: Color = Color::rgb(0x0B, 0x5E, 0x2A);
const PROBE_PLUM: Color = Color::rgb(0x6A, 0x12, 0x5C);

/// A paragraph with two link runs between plain runs, then a button.
fn latin() -> Child {
    WidgetApp::root(
        column()
            .child(text_spans([
                text_run("Read the "),
                text_run("docs").link("https://example.test/docs"),
                text_run(" or the "),
                text_run("FAQ").link("https://example.test/faq"),
                text_run(" first."),
            ]))
            .child(button("Next")),
    )
}

/// The same shape in Arabic: an RTL paragraph.
fn arabic() -> Child {
    WidgetApp::root(column().child(text_spans([
        text_run("اقرأ "),
        text_run("الدليل").link("https://example.test/docs"),
        text_run(" أو "),
        text_run("الأسئلة").link("https://example.test/faq"),
        text_run("."),
    ])))
}

fn mounted(build: fn() -> Child, theme: Theme, dir: LayoutDirection) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(build).theme(Signal::new(theme));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN).install(app);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, dir);
    for _ in 0..3 {
        let _ = h.advance(Duration::from_millis(16));
    }
    h
}

fn text_bounds(h: &HeadlessHarness<WidgetApp>) -> Rect {
    let ids = h.find(Query::type_name("Text"));
    assert_eq!(ids.len(), 1, "one Text in the fixture");
    h.widget_bounds(ids[0].owner).expect("the Text is laid out")
}

/// The Link nodes the AX walk publishes, in walk (reading) order.
fn links(h: &HeadlessHarness<WidgetApp>) -> Vec<(String, Option<Rect>)> {
    h.ax_hits()
        .into_iter()
        .filter(|hit| hit.node.role == AxRole::Link)
        .map(|hit| (hit.announced_label.unwrap_or_default(), hit.bounds))
        .collect()
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.origin.x >= outer.origin.x - 0.5
        && inner.origin.y >= outer.origin.y - 0.5
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + 0.5
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + 0.5
}

fn disjoint(a: Rect, b: Rect) -> bool {
    a.origin.x + a.size.width <= b.origin.x + 0.5
        || b.origin.x + b.size.width <= a.origin.x + 0.5
        || a.origin.y + a.size.height <= b.origin.y + 0.5
        || b.origin.y + b.size.height <= a.origin.y + 0.5
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=a Text with two link runs publishes two AxRole::Link children named by the runs in reading order, each framed inside the Text and disjoint from the other; under an Arabic RTL paragraph the first run in reading order frames to the right of the second
#[test]
fn every_link_run_is_its_own_framed_ax_link() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        for (what, build, dir, names) in [
            (
                "ltr",
                latin as fn() -> Child,
                LayoutDirection::Ltr,
                ["docs", "FAQ"],
            ),
            ("rtl", arabic, LayoutDirection::Rtl, ["الدليل", "الأسئلة"]),
        ] {
            let h = mounted(build, Theme::light(), dir);
            let text = text_bounds(&h);
            let links = links(&h);
            let got: Vec<&str> = links.iter().map(|(n, _)| n.as_str()).collect();
            if got != names {
                findings.push(format!(
                    "{what}: Link nodes {got:?}, want one per run in reading order {names:?}"
                ));
                continue;
            }
            let frames: Vec<Rect> = links.iter().filter_map(|(_, r)| *r).collect();
            if frames.len() != 2 {
                findings.push(format!("{what}: a link run without a frame: {links:?}"));
                continue;
            }
            for (name, frame) in names.iter().zip(&frames) {
                if !(frame.size.width > 0.0 && frame.size.height > 0.0 && inside(*frame, text)) {
                    findings.push(format!(
                        "{what}: {name:?} frame {frame:?} is not a box inside the Text {text:?}"
                    ));
                }
            }
            if !disjoint(frames[0], frames[1]) {
                findings.push(format!("{what}: the two runs share a frame: {frames:?}"));
            }
            let first_leads = frames[0].origin.x < frames[1].origin.x;
            if first_leads != (dir == LayoutDirection::Ltr) {
                findings.push(format!(
                    "{what}: the first run in reading order frames at x {} and the second at x {}",
                    frames[0].origin.x, frames[1].origin.x
                ));
            }
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — AX link runs] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// The label of the node the published tree focuses.
fn ax_focus(h: &HeadlessHarness<WidgetApp>) -> Option<String> {
    let full = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .publish_full_ax_tree()
        .into_accesskit();
    full.nodes
        .iter()
        .find(|(id, _)| *id == full.focus)
        .and_then(|(_, n)| n.label().map(str::to_owned))
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=a Text with two link runs is a Tab stop: Tab focuses it with the AX focus on the first run, Tab again moves the AX focus to the second run, the next Tab leaves for the following button, and Shift+Tab returns to the second run
#[test]
fn tab_walks_the_link_runs_in_reading_order() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let mut h = mounted(latin, Theme::light(), LayoutDirection::Ltr);
        let text = h.find(Query::type_name("Text"))[0].owner;
        let next = h.find(Query::type_name("Button"))[0].owner;
        if !h.tab_order().contains(&text) {
            findings.push("the Text with link runs is not a Tab stop".to_owned());
        }
        let _ = h.press_key(Key::Tab);
        let step = |h: &HeadlessHarness<WidgetApp>,
                    findings: &mut Vec<String>,
                    at: &str,
                    widget,
                    label: Option<&str>| {
            if h.focused_widget() != Some(widget) {
                findings.push(format!(
                    "{at}: focus on {:?}, want {widget:?}",
                    h.focused_widget()
                ));
            }
            if let Some(label) = label {
                let focus = ax_focus(h);
                if focus.as_deref() != Some(label) {
                    findings.push(format!(
                        "{at}: the AX focus names {focus:?}, want the run {label:?}"
                    ));
                }
            }
        };
        step(&h, &mut findings, "Tab 1", text, Some("docs"));
        let _ = h.press_key(Key::Tab);
        step(&h, &mut findings, "Tab 2", text, Some("FAQ"));
        let _ = h.press_key(Key::Tab);
        step(&h, &mut findings, "Tab 3", next, None);
        let _ = h.chord(Modifiers::SHIFT, Key::Tab);
        step(&h, &mut findings, "Shift+Tab", text, Some("FAQ"));
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — Tab order] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// Pixels within `tol` (per channel) of `ink` inside `r` (logical = physical
/// at the fixture's 1x scale).
fn count_ink(fb: &[u8], width: usize, r: Rect, ink: Color, tol: i32) -> usize {
    let (x0, y0) = (
        r.origin.x.floor().max(0.0) as usize,
        r.origin.y.floor().max(0.0) as usize,
    );
    let (x1, y1) = (
        (r.origin.x + r.size.width).ceil() as usize,
        (r.origin.y + r.size.height).ceil() as usize,
    );
    let height = fb.len() / 4 / width;
    let mut n = 0;
    for y in y0..y1.min(height) {
        for x in x0..x1.min(width) {
            let p = &fb[(y * width + x) * 4..][..3];
            if (p[0] as i32 - ink.r() as i32).abs() <= tol
                && (p[1] as i32 - ink.g() as i32).abs() <= tol
                && (p[2] as i32 - ink.b() as i32).abs() <= tol
            {
                n += 1;
            }
        }
    }
    n
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=under two probe primaries (each clears 4.5:1 on the light page) a Text's link runs paint that primary inside their AX frames and the plain runs never paint it: link ink is the theme role, not a literal
#[test]
fn link_runs_paint_the_link_ink_role() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        for (name, probe, other) in [
            ("green", PROBE_GREEN, PROBE_PLUM),
            ("plum", PROBE_PLUM, PROBE_GREEN),
        ] {
            let theme = ThemeSpec::from(Theme::light())
                .with_primary(probe)
                .resolve();
            let mut h = mounted(latin, theme, LayoutDirection::Ltr);
            let text = text_bounds(&h);
            let frames: Vec<(String, Rect)> = links(&h)
                .into_iter()
                .filter_map(|(n, r)| Some((n, r?)))
                .collect();
            if frames.len() != 2 {
                findings.push(format!(
                    "{name}: no framed link runs to look at ({frames:?})"
                ));
                continue;
            }
            let width = h.physical_size().0 as usize;
            let fb = h.framebuffer_rgba();
            for (run, frame) in &frames {
                if count_ink(&fb, width, *frame, probe, 2) == 0 {
                    findings.push(format!(
                        "{name}: the link run {run:?} paints no pixel of the link ink {probe:?}"
                    ));
                }
                if count_ink(&fb, width, *frame, other, 2) != 0 {
                    findings.push(format!(
                        "{name}: the link run {run:?} paints the OTHER theme's primary {other:?}"
                    ));
                }
            }
            // The paragraph outside the link frames never wears the link ink.
            let total = count_ink(&fb, width, text, probe, 2);
            let in_links: usize = frames
                .iter()
                .map(|(_, f)| count_ink(&fb, width, *f, probe, 2))
                .sum();
            if total > in_links {
                findings.push(format!(
                    "{name}: {} link-ink pixel(s) outside the link runs",
                    total - in_links
                ));
            }
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — link ink] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L2; kind=source-presence; mechanism=the TextRun::link doc no longer calls link runs paint-only or promises a future activation surface
#[test]
fn the_paint_only_link_doc_line_is_gone() {
    let lexed = xtask::walk::lex(include_str!("../../src/text.rs")).expect("text.rs lexes");
    // The item itself, found in the code view (comments and literals blank),
    // and the outer doc rustdoc attaches to it — read through the one lexer.
    let at = lexed
        .code()
        .find("pub fn link(")
        .expect("TextRun::link exists");
    let doc: Vec<&str> = lexed
        .doc_before(at)
        .iter()
        .map(|comment| comment.text)
        .collect();
    assert!(!doc.is_empty(), "TextRun::link has no doc");
    let doc = doc.join("\n");
    for stale in ["paint-only", "no activation surface yet"] {
        assert!(
            !doc.contains(stale),
            "TextRun::link's doc still says {stale:?}:\n{doc}"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=behavioural; mechanism=the pointer parked over a link run resolves the pointing hand, moved onto the plain prose resolves Default, and moved back resolves the hand again (the Text's cursor_icon producer, mounted)
#[test]
fn a_link_run_shows_the_pointing_hand() {
    let findings = on_main(|| {
        let mut findings = Vec::new();
        let mut h = mounted(latin, Theme::light(), LayoutDirection::Ltr);
        let text = text_bounds(&h);
        let Some(docs) = links(&h)
            .into_iter()
            .find(|(n, _)| n == "docs")
            .and_then(|(_, r)| r)
        else {
            return vec!["no framed docs link".to_owned()];
        };
        let over = openapp_geo::Point::new(
            docs.origin.x + docs.size.width / 2.0,
            docs.origin.y + docs.size.height / 2.0,
        );
        let prose =
            openapp_geo::Point::new(text.origin.x + 3.0, text.origin.y + text.size.height / 2.0);
        for (at, pos, want) in [
            ("over the link", over, openapp_platform::CursorIcon::Pointer),
            (
                "over the prose",
                prose,
                openapp_platform::CursorIcon::Default,
            ),
            (
                "back over the link",
                over,
                openapp_platform::CursorIcon::Pointer,
            ),
        ] {
            let _ = h.mouse_move(pos);
            let got = h.last_resolved_cursor();
            if got != want {
                findings.push(format!("{at}: cursor {got:?}, want {want:?}"));
            }
        }
        findings
    });
    assert!(
        findings.is_empty(),
        "[links lane C — cursor] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// One ink fixture: its runs (text, is a link), in order.
type Runs = &'static [(&'static str, bool)];

/// The showcase's sentence: punctuation directly after two of the links.
const SHOWCASE: Runs = &[
    ("Read the ", false),
    ("documentation", true),
    (", browse the ", false),
    ("release notes", true),
    (", or open ", false),
    ("Settings", true),
    (".", false),
];

/// The same shape in Arabic: an Arabic comma directly after the link.
const ARABIC: Runs = &[
    ("اقرأ ", false),
    ("الدليل", true),
    ("، ثم ", false),
    ("الأسئلة", true),
    (".", false),
];

/// A link long enough to wrap in the narrow window, a comma directly after.
const WRAPPING: Runs = &[
    ("Read the ", false),
    ("documentation pages for everything", true),
    (", then the FAQ.", false),
];

/// `runs` as one paragraph — with its links, or as plain prose (the ink
/// twin: the same glyphs at the same places, no underline, no ring).
fn paragraph_of(runs: Runs, links: bool) -> Child {
    WidgetApp::root(column().child(text_spans(runs.iter().map(|&(t, link)| {
        if link && links {
            text_run(t).link("https://example.test/link")
        } else {
            text_run(t)
        }
    }))))
}

fn mount_runs(
    runs: Runs,
    links: bool,
    theme: &Theme,
    dir: LayoutDirection,
    size: Size,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || paragraph_of(runs, links)).theme(Signal::new(theme.clone()));
    let mut h = openapp_widgets_testkit::MountSpec::new(size).install(app);
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, dir);
    for _ in 0..3 {
        let _ = h.advance(Duration::from_millis(16));
    }
    h
}

/// One ring fixture: name, runs, theme, direction, window, Tabs to the run.
type RingCase = (&'static str, Runs, Theme, LayoutDirection, Size, usize);

/// Every pixel the keyboard ring of the run `tabs` Tabs reach changes, that
/// lands on GLYPH ink — the ink twin's pixels that differ from the page.
/// Ring over the run's own glyphs and over a neighbour's are the same fault;
/// punctuation abutting the run is inside the ring (ruling (A)), so a ring
/// stroke over it is one too.
fn ring_over_ink(case: &RingCase) -> Vec<String> {
    let (what, runs, theme, dir, size, tabs) = case;
    let mut twin = mount_runs(runs, false, theme, *dir, *size);
    let mut h = mount_runs(runs, true, theme, *dir, *size);
    let (width, height) = (h.physical_size().0 as usize, h.physical_size().1 as usize);
    let ink = twin.framebuffer_rgba();
    let before = h.framebuffer_rgba();
    for _ in 0..*tabs {
        let _ = h.press_key(Key::Tab);
    }
    let after = h.framebuffer_rgba();
    if let Some(directory) = std::env::var_os("OPENAPP_LINK_RING_EVIDENCE_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        let name: String = what
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        for (suffix, bytes) in [("ink", &ink), ("before", &before), ("after", &after)] {
            std::fs::write(
                directory.join(format!("{name}-{width}x{height}-{suffix}.rgba")),
                bytes,
            )
            .unwrap();
        }
    }
    let px = |fb: &[u8], i: usize| [fb[i * 4] as i32, fb[i * 4 + 1] as i32, fb[i * 4 + 2] as i32];
    let differs =
        |a: [i32; 3], b: [i32; 3], tol: i32| a.iter().zip(b).any(|(a, b)| (a - b).abs() > tol);
    // A short RTL paragraph can occupy the top-right corner. Sample below
    // the paragraph so glyph ink cannot become the presumed page color.
    let ground = px(&ink, width * height - 1);
    let mut findings = Vec::new();
    let mut ringed = 0;
    for i in 0..width * height {
        if !differs(px(&before, i), px(&after, i), 8) {
            continue;
        }
        ringed += 1;
        if differs(px(&ink, i), ground, 24) {
            findings.push(format!(
                "{what}: ring ink at ({}, {}) over glyph ink",
                i % width,
                i / width
            ));
        }
    }
    if ringed == 0 {
        findings.push(format!("{what}: Tab painted no ring at all"));
    }
    let n = findings.len();
    findings.truncate(4);
    if n > 4 {
        findings.push(format!("{what}: … {n} pixels in all"));
    }
    findings
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=the keyboard ring around a focused inline link run changes no pixel that is glyph ink in a plain-prose twin of the same paragraph — neither the run's own glyphs nor a neighbour's — for the showcase sentence (punctuation directly after the link) in light and dark, an Arabic RTL paragraph with a comma after the link, and a run wrapping in a narrow window
#[test]
fn a_link_runs_focus_ring_covers_no_glyph_ink() {
    let findings = on_main(|| {
        let narrow = Size {
            width: 200.0,
            height: 160.0,
        };
        let cases: [RingCase; 5] = [
            (
                "light, documentation + comma",
                SHOWCASE,
                Theme::light(),
                LayoutDirection::Ltr,
                WIN,
                1,
            ),
            (
                "light, Settings + full stop",
                SHOWCASE,
                Theme::light(),
                LayoutDirection::Ltr,
                WIN,
                3,
            ),
            (
                "dark, documentation + comma",
                SHOWCASE,
                Theme::dark(),
                LayoutDirection::Ltr,
                WIN,
                1,
            ),
            (
                "rtl, Arabic link + Arabic comma",
                ARABIC,
                Theme::light(),
                LayoutDirection::Rtl,
                WIN,
                1,
            ),
            (
                "light, wrapping link + comma",
                WRAPPING,
                Theme::light(),
                LayoutDirection::Ltr,
                narrow,
                1,
            ),
        ];
        cases.iter().flat_map(ring_over_ink).collect::<Vec<_>>()
    });
    assert!(
        findings.is_empty(),
        "[links lane C — ring vs glyph ink] {} finding(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}
