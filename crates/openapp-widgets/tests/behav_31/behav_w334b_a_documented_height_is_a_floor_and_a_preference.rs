//! **A documented height is a floor and a preference** (card `w3-34b`, the
//! vertical axis of `w3-34`).
//!
//! The same rule on the height axis (coordinator ruling, 2026-10-02): a
//! widget's documented height is its FLOOR (a shorter tight parent, or a
//! declared `.height(..)` below it, gets the floor and overflows — the box
//! exists so the content is never clipped; `.min_height(..)` is the author's
//! override and wins) and its PREFERRED height where the parent gives none; a
//! stretching or tight parent at or above the floor WINS — the BOX follows
//! the parent. The INK is the widget's own: a bar or a slider stretched by its
//! row paints its track centred at its own height, exactly as unstretched.
//!
//! | widget | kind | floor = preferred |
//! |---|---|---|
//! | DatePicker | band | the trigger's 28 (the text's height when taller) |
//! | Combobox | band | `INPUT_HEIGHT` 28 |
//! | Dropdown | band | `TRIGGER_HEIGHT` 28 |
//! | SegmentedControl | band | its size's height (Standard 28) |
//! | TextField | band | its line box (`font_size × 1.4` + padding) |
//! | NumberField | band | its 28 row (G23) |
//! | DateTimePicker | band | its halves' row (CONTENT floor) |
//! | CalendarView | band | its grid (CONTENT floor) |
//! | DisclosureGroup | band | its 32 header (collapsed) |
//! | ProgressBar | default — the box follows the parent; the INK is `bar_height` |
//! | Slider / RangeSlider | default — the box follows the parent; the INK is the track and thumb |
//! | Badge | EXCEPTION — a fixed pill: its ink is its box (16), under every parent; a declared height wins |
//!
//! The floor = preferred height is read from the widget in a top-aligned row
//! (the parent gives none) — the leg pins the RULE, not a number.
//!
//! The parents (a 500 × 300 window): `tight20` / `tight200` — a
//! `container().height(n)` in a top-aligned row, stretching its child to `n`;
//! `loose` — a top-aligned row; `column` — a column's max-content; `rowstretch`
//! — a row's cross-stretch to 300; `decl10` / `decl100` / `decl400` — the
//! widget's own `.height(n)` in a top-aligned row.
//!
//! RED before the card: DatePicker, Combobox, Dropdown, SegmentedControl,
//! TextField, DateTimePicker and CalendarView give way to a 20-px tight parent
//! and a declared 10 (CalendarView also to a tight 200 and a declared 100) —
//! their content clipped.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    badge, calendar_view, column, combobox, container, date_picker, date_time_picker,
    disclosure_group, dropdown, number_field, progress_bar, range_slider, row, segmented_control,
    slider, text_field_bound, CalendarDate, DateTime, Time,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 500.0,
    height: 300.0,
};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Floor = preferred = the height the widget takes where the parent
    /// gives none.
    Band,
    /// The box follows the parent; the preferred height where it gives none;
    /// the INK keeps its own height under a stretch.
    Default,
    /// The widget's own height under every parent; a declared height wins.
    Own,
}

type Ctor = fn(Option<f32>) -> Box<dyn Widget>;

fn sized<W: Widget + Sizable + 'static>(w: W, height: Option<f32>) -> Box<dyn Widget> {
    match height {
        Some(n) => Box::new(w.height(n)),
        None => Box::new(w),
    }
}

fn today() -> CalendarDate {
    CalendarDate {
        year: 2026,
        month: 10,
        day: 1,
    }
}

fn roster() -> Vec<(&'static str, Kind, Ctor)> {
    vec![
        ("DatePicker", Kind::Band, |h| {
            sized(date_picker(Signal::new(Some(today()))), h)
        }),
        ("Combobox", Kind::Band, |h| {
            sized(combobox::<String>(Signal::new(String::new())), h)
        }),
        ("Dropdown", Kind::Band, |h| {
            sized(
                dropdown(Signal::new(0u32)).options(vec![(0, "Zero".into())]),
                h,
            )
        }),
        ("SegmentedControl", Kind::Band, |h| {
            sized(
                segmented_control(Signal::new(0u32))
                    .segment(0, "One")
                    .segment(1, "Two"),
                h,
            )
        }),
        ("TextField", Kind::Band, |h| {
            sized(text_field_bound(Signal::new(String::new())).build(), h)
        }),
        ("NumberField", Kind::Band, |h| {
            sized(number_field(Signal::new(Some(1.0f64))), h)
        }),
        ("DateTimePicker", Kind::Band, |h| {
            sized(
                date_time_picker(Signal::new(DateTime::new(
                    today(),
                    Time::from_hms(9, 30, 0),
                ))),
                h,
            )
        }),
        ("CalendarView", Kind::Band, |h| {
            sized(calendar_view(Signal::new(today())), h)
        }),
        ("DisclosureGroup", Kind::Band, |h| {
            sized(disclosure_group("Group", Signal::new(false)), h)
        }),
        ("ProgressBar", Kind::Default, |h| {
            sized(progress_bar(Signal::new(0.5f32)), h)
        }),
        ("Slider", Kind::Default, |h| {
            sized(slider(Signal::new(0.5)), h)
        }),
        ("RangeSlider", Kind::Default, |h| {
            sized(range_slider(Signal::new((0.2, 0.8))), h)
        }),
        ("Badge", Kind::Own, |h| sized(badge(3u32), h)),
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Parent {
    Tight20,
    Tight200,
    Loose,
    Column,
    RowStretch,
    Decl10,
    Decl100,
    Decl400,
}

const PARENTS: [Parent; 8] = [
    Parent::Tight20,
    Parent::Tight200,
    Parent::Loose,
    Parent::Column,
    Parent::RowStretch,
    Parent::Decl10,
    Parent::Decl100,
    Parent::Decl400,
];

thread_local! {
    static CASE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

fn build() -> openapp_widget::build_arena::Child {
    let (wi, pi) = CASE.with(|c| c.get());
    let ctor = roster()[wi].2;
    let top = || row().align(AlignItems::Start);
    let root: Box<dyn Widget> = match PARENTS[pi] {
        Parent::Tight20 => Box::new(top().child(container().height(20.0).body(ctor(None)))),
        Parent::Tight200 => Box::new(top().child(container().height(200.0).body(ctor(None)))),
        Parent::Loose => Box::new(top().child(ctor(None))),
        Parent::Column => Box::new(column().child(ctor(None))),
        Parent::RowStretch => Box::new(row().child(ctor(None))),
        Parent::Decl10 => Box::new(top().child(ctor(Some(10.0)))),
        Parent::Decl100 => Box::new(top().child(ctor(Some(100.0)))),
        Parent::Decl400 => Box::new(top().child(ctor(Some(400.0)))),
    };
    WidgetApp::root(root)
}

/// The laid-out box of the widget whose short type name is `segment`.
fn box_of(
    h: &HeadlessHarness<WidgetApp>,
    segment: &str,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let rt = h.app().runtime(WindowId::MAIN)?;
    // w6-01: committed bounds are typed (the reconcile with wave 4).
    let bounds: std::collections::HashMap<WidgetId, _> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut stack = vec![rt.root()?];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
        if short.split('<').next().unwrap_or(short) == segment {
            return bounds.get(&id).copied();
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids.into_iter().rev());
    }
    None
}

/// The height, in physical pixels, of every pixel that differs from the
/// window's clear colour (sampled at the bottom-right corner, which no widget
/// of the roster reaches).
fn ink_height(h: &mut HeadlessHarness<WidgetApp>) -> Option<u32> {
    let (w, hgt) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let stride = w as usize * 4;
    let corner = (hgt as usize - 1) * stride + (w as usize - 1) * 4;
    let bg = [rgba[corner], rgba[corner + 1], rgba[corner + 2]];
    let (mut y0, mut y1) = (u32::MAX, 0u32);
    for y in 0..hgt {
        for x in 0..w {
            let o = y as usize * stride + x as usize * 4;
            if [rgba[o], rgba[o + 1], rgba[o + 2]] != bg {
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    (y0 != u32::MAX).then_some(y1 - y0)
}

/// `(the box's height, the ink's height)`.
fn measure(wi: usize, pi: usize, ty: &str) -> Option<(f32, Option<u32>)> {
    CASE.with(|c| c.set((wi, pi)));
    let app = WidgetApp::new(build).theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    let height = box_of(&h, ty)?.size.height;
    if ty == "DisclosureGroup"
        && let Some(root) = std::env::var_os("OPENAPP_DUMP_DIR")
    {
        let path = std::path::PathBuf::from(root)
            .join("disclosure-height")
            .join(format!("{:?}", PARENTS[pi]));
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &path, None)
            .expect("height-rule frame");
    }
    Some((height, ink_height(&mut h)))
}

/// The height the rule asks for, given the height where the parent gives none.
fn want(kind: Kind, parent: Parent, own: f32) -> f32 {
    let declared = |n: f32| match kind {
        Kind::Band => own.max(n),
        Kind::Default | Kind::Own => n,
    };
    match parent {
        Parent::Decl10 => declared(10.0),
        Parent::Decl100 => declared(100.0),
        Parent::Decl400 => declared(400.0),
        _ if kind == Kind::Own => own,
        Parent::Loose | Parent::Column => own,
        Parent::Tight20 => {
            if kind == Kind::Band {
                own.max(20.0)
            } else {
                20.0
            }
        }
        Parent::Tight200 => {
            if kind == Kind::Band {
                own.max(200.0)
            } else {
                200.0
            }
        }
        Parent::RowStretch => {
            if kind == Kind::Band {
                own.max(WIN.height)
            } else {
                WIN.height
            }
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=behavioural; mechanism=every widget with a documented height lays out by the one rule — the floor is a minimum (a shorter tight parent or a declared height below it overflows, never clips), the height where the parent gives none is its preferred, a stretching or tight parent at or above the floor wins the BOX; a stretched bar / slider keeps its INK height; Badge keeps its own — over 13 widgets × 8 parents
#[test]
fn a_documented_height_is_a_floor_and_a_preference() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        let loose = PARENTS.iter().position(|p| *p == Parent::Loose).unwrap();
        let stretch = PARENTS
            .iter()
            .position(|p| *p == Parent::RowStretch)
            .unwrap();
        let mut cells = 0usize;
        for (wi, (ty, kind, _)) in roster().into_iter().enumerate() {
            let Some((own, own_ink)) = measure(wi, loose, ty) else {
                failures.push(format!("{ty}: not laid out in a top-aligned row"));
                continue;
            };
            for (pi, parent) in PARENTS.iter().enumerate() {
                cells += 1;
                let want = want(kind, *parent, own);
                match measure(wi, pi, ty) {
                    Some((got, _)) if (got - want).abs() <= 0.5 => {}
                    Some((got, _)) => failures.push(format!(
                        "{ty} in {parent:?}: {got} tall, the rule asks {want}"
                    )),
                    None => failures.push(format!("{ty} in {parent:?}: not laid out")),
                }
            }
            if kind == Kind::Default {
                cells += 1;
                // One pixel of anti-alias slack: centred in a 300-px box the
                // track lands on a different sub-pixel phase than in its own.
                let stretched_ink = measure(wi, stretch, ty).and_then(|(_, ink)| ink);
                let same =
                    matches!((stretched_ink, own_ink), (Some(a), Some(b)) if a.abs_diff(b) <= 1);
                if !same {
                    failures.push(format!(
                        "{ty}: its ink is {stretched_ink:?} px tall in a stretching row, {own_ink:?} unstretched — the ink is the widget's own"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w3-34b] {} of {cells} cells break the documented-height rule:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}
