//! **A documented size band is a floor and a preference** (card `w3-34`).
//!
//! The rule (coordinator ruling, 2026-10-01): a widget's documented width band
//! `[floor, preferred]` means
//! - the FLOOR is a minimum — a narrower tight parent, or a declared
//!   `.width(..)` below it, gets the floor and overflows (CSS `min-width`; the
//!   author's override is `.min_width(..)`);
//! - the PREFERRED width is what the widget takes when the parent gives none
//!   (a loose parent, a row's max-content) — never a cap;
//! - a stretching or a tight parent at or above the floor WINS.
//!
//! One row per widget — the kind decides what "the parent gives none" means:
//!
//! | widget | kind | floor | preferred |
//! |---|---|---|---|
//! | Combobox | band | 120 | 180 |
//! | Dropdown | band | 120 | 220 |
//! | DatePicker | band | 120 | 220 |
//! | DateTimePicker | band | its preferred − 100 (the date half's `[120, 220]`) | date 220 + gap + time |
//! | CalendarView | band | `MIN_MONTH_W` 224 (7 × 32) | its natural month |
//! | SegmentedControl | band | 80 × segments | 80 × segments |
//! | TextField | fill (a measure leaf: hugs its floor in a row) | 120 | — (takes what a loose parent offers) |
//! | NumberField | fill (a MEASURED container — its box is one measure-proxy child: hugs its floor in a row AND in a loose column, which ask a container for max-content; fills a tight or stretching parent) | 120 | — |
//! | InlineFilePicker | fill (a CONTAINER — field + button: grows into a row's free space, as every Container does) | `inline_file_picker_min_width` (16 em) | — |
//! | Slider | default | — | 160 |
//! | RangeSlider | default | — | 160 |
//! | ProgressBar | default | — | 200 |
//! | Sidebar | EXCEPTION — its RAIL (the placed content) keeps its own width (240) under every parent, or the declared frame width when narrower; the FRAME fills by design (a Right sidebar lands flush right, the resize handle stays inside the frame) |
//! | Badge | EXCEPTION — its own pill under every parent (a one-digit count is a circle: the 11-px label's line box + 5, i.e. 18 under R15's 1.2 em box; was a frozen 16); a declared width wins |
//!
//! The parents (a 500 × 300 window): `tight64` / `tight300` — a
//! `container().width(n)` that stretches its child to `n`; `loose` — a
//! start-aligned column (500 offered, nothing forced); `row` — max-content;
//! `column` — a cross-stretch to 500; `decl100` / `decl150` / `decl400` — the
//! widget's own `.width(n)` in a start-aligned column (100 sits below the
//! 120 floor of the triggers and the fields). Widths only (the vertical axis is
//! measured after the horizontal fixes land).
//!
//! RED before the card: DateTimePicker never tracks its width (tight64,
//! tight300, decl150); NumberField does not fill a tight 300;
//! RangeSlider ignores a tight and a declared width; CalendarView and
//! SegmentedControl shrink below their floor for a declared 150;
//! InlineFilePicker does not fill a tight 300.
//!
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
    badge, calendar_view, column, combobox, container, date_picker, date_time_picker, dropdown,
    inline_file_picker, number_field, progress_bar, range_slider, row, segmented_control, sidebar,
    slider, text, text_field_bound, CalendarDate, DateTime, Time,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 500.0,
    height: 300.0,
};

/// What a widget's documented band says.
#[derive(Clone, Copy)]
enum Kind {
    /// `[floor, preferred]`; `None` floor/preferred = read from the row
    /// (max-content) measure, minus `floor_below_preferred`.
    Band {
        floor: Floor,
        preferred: Option<f32>,
    },
    /// A floor and no preference; a tight or stretching parent fills it. The
    /// leaf / container line decides the rest: a measure LEAF hugs its floor
    /// in a row and takes a loose parent's offer (`Shape::Leaf`); a MEASURED
    /// container hugs its floor in both, which ask a container for
    /// max-content (`Shape::Measured`); a fill CONTAINER grows into a row's
    /// free space and takes a loose parent's offer (`Shape::Grows`).
    Fill { floor: Floor, shape: Shape },
    /// A default length when the parent gives none; no floor.
    Default { preferred: f32 },
    /// The widget's own width under every parent; a declared width wins
    /// (`caps: false`) or, for a rail inside a declared frame, caps it
    /// (`caps: true` — the rail is the narrower of its width and the frame).
    Own { width: f32, caps: bool },
}

/// How a fill widget sits in a row and a loose column (see [`Kind::Fill`]).
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Leaf,
    Measured,
    Grows,
}

#[derive(Clone, Copy)]
enum Floor {
    Px(f32),
    /// The preferred width less this much (the DateTimePicker's date half).
    BelowPreferred(f32),
    /// The InlineFilePicker's token at the theme's body size.
    FilePickerToken,
}

type Ctor = fn(Option<f32>) -> Box<dyn Widget>;

fn sized<W: Widget + Sizable + 'static>(w: W, width: Option<f32>) -> Box<dyn Widget> {
    match width {
        Some(n) => Box::new(w.width(n)),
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

/// `(label, the type whose box is measured, kind, constructor)`.
/// A one-digit Badge's pill width: the circle as tall as the badge — the
/// 11-px label's line box (`NORMALISED_LINE_HEIGHT` em, rounded to a whole px)
/// plus the pill's 5 px of vertical room (its 16-px floor less the 11-px font).
fn badge_pill() -> f32 {
    (11.0 * openapp_text::NORMALISED_LINE_HEIGHT).round() + (16.0 - 11.0)
}

fn roster() -> Vec<(&'static str, &'static str, Kind, Ctor)> {
    vec![
        (
            "Combobox",
            "Combobox",
            Kind::Band {
                floor: Floor::Px(120.0),
                preferred: Some(180.0),
            },
            |w| sized(combobox::<String>(Signal::new(String::new())), w),
        ),
        (
            "Dropdown",
            "Dropdown",
            Kind::Band {
                floor: Floor::Px(120.0),
                preferred: Some(220.0),
            },
            |w| {
                sized(
                    dropdown(Signal::new(0u32))
                        .options(vec![(0, "Zero".into()), (1, "One".into())]),
                    w,
                )
            },
        ),
        (
            "DatePicker",
            "DatePicker",
            Kind::Band {
                floor: Floor::Px(120.0),
                preferred: Some(220.0),
            },
            |w| sized(date_picker(Signal::new(Some(today()))), w),
        ),
        (
            "DateTimePicker",
            "DateTimePicker",
            Kind::Band {
                floor: Floor::BelowPreferred(220.0 - 120.0),
                preferred: None,
            },
            |w| {
                sized(
                    date_time_picker(Signal::new(DateTime::new(
                        today(),
                        Time::from_hms(9, 30, 0),
                    ))),
                    w,
                )
            },
        ),
        (
            "CalendarView",
            "CalendarView",
            Kind::Band {
                floor: Floor::Px(7.0 * 32.0),
                preferred: None,
            },
            |w| sized(calendar_view(Signal::new(today())), w),
        ),
        (
            "SegmentedControl",
            "SegmentedControl",
            Kind::Band {
                floor: Floor::Px(2.0 * 80.0),
                preferred: Some(2.0 * 80.0),
            },
            |w| {
                sized(
                    segmented_control(Signal::new(0u32))
                        .segment(0, "One")
                        .segment(1, "Two"),
                    w,
                )
            },
        ),
        (
            "TextField",
            "TextField",
            Kind::Fill {
                floor: Floor::Px(120.0),
                shape: Shape::Leaf,
            },
            |w| sized(text_field_bound(Signal::new(String::new())).build(), w),
        ),
        (
            "NumberField",
            "NumberField",
            Kind::Fill {
                floor: Floor::Px(120.0),
                shape: Shape::Measured,
            },
            |w| sized(number_field(Signal::new(Some(1.0f64))), w),
        ),
        (
            "InlineFilePicker",
            "InlineFilePicker",
            Kind::Fill {
                floor: Floor::FilePickerToken,
                shape: Shape::Grows,
            },
            |w| sized(inline_file_picker(std::path::PathBuf::from("/tmp")), w),
        ),
        (
            "Slider",
            "Slider",
            Kind::Default { preferred: 160.0 },
            |w| sized(slider(Signal::new(0.5)), w),
        ),
        (
            "RangeSlider",
            "RangeSlider",
            Kind::Default { preferred: 160.0 },
            |w| sized(range_slider(Signal::new((0.2, 0.8))), w),
        ),
        (
            "ProgressBar",
            "ProgressBar",
            Kind::Default { preferred: 200.0 },
            |w| sized(progress_bar(Signal::new(0.5f32)), w),
        ),
        (
            "Sidebar (its rail)",
            "Text",
            Kind::Own {
                width: 240.0,
                caps: true,
            },
            |w| sized(sidebar(text("nav")), w),
        ),
        // The pill is derived, never a frozen pixel count: a one-digit count is
        // a circle as tall as the badge — its 11-px label's line box (R15's
        // 1.2 em, rounded to a whole px by the shaper) plus the pill's 5-px
        // vertical room.
        (
            "Badge",
            "Badge",
            Kind::Own {
                width: badge_pill(),
                caps: false,
            },
            |w| sized(badge(3u32), w),
        ),
    ]
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Parent {
    Tight64,
    Tight300,
    Loose,
    Row,
    Column,
    Decl100,
    Decl150,
    Decl400,
}

const PARENTS: [Parent; 8] = [
    Parent::Tight64,
    Parent::Tight300,
    Parent::Loose,
    Parent::Row,
    Parent::Column,
    Parent::Decl100,
    Parent::Decl150,
    Parent::Decl400,
];

thread_local! {
    static CASE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

fn build() -> openapp_widget::build_arena::Child {
    let (wi, pi) = CASE.with(|c| c.get());
    let ctor = roster()[wi].3;
    let root: Box<dyn Widget> = match PARENTS[pi] {
        Parent::Tight64 => Box::new(
            column()
                .align(AlignItems::Start)
                .child(container().width(64.0).body(ctor(None))),
        ),
        Parent::Tight300 => Box::new(
            column()
                .align(AlignItems::Start)
                .child(container().width(300.0).body(ctor(None))),
        ),
        Parent::Loose => Box::new(column().align(AlignItems::Start).child(ctor(None))),
        Parent::Row => Box::new(row().child(ctor(None))),
        Parent::Column => Box::new(column().child(ctor(None))),
        Parent::Decl100 => Box::new(column().align(AlignItems::Start).child(ctor(Some(100.0)))),
        Parent::Decl150 => Box::new(column().align(AlignItems::Start).child(ctor(Some(150.0)))),
        Parent::Decl400 => Box::new(column().align(AlignItems::Start).child(ctor(Some(400.0)))),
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

fn measure(wi: usize, pi: usize, ty: &str) -> Option<f32> {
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
    box_of(&h, ty).map(|r| r.size.width)
}

/// The width the rule asks for, given the row (max-content) measure for the
/// kinds whose preferred width is the widget's natural one.
fn want(kind: Kind, parent: Parent, row_measure: f32) -> f32 {
    let floor_of = |floor: Floor, preferred: f32| match floor {
        Floor::Px(f) => f,
        Floor::BelowPreferred(d) => preferred - d,
        Floor::FilePickerToken => {
            openapp_style::defaults::inline_file_picker_min_width(Theme::light().font_size_body())
        }
    };
    match kind {
        Kind::Band { floor, preferred } => {
            let preferred = preferred.unwrap_or(row_measure);
            let floor = floor_of(floor, preferred);
            match parent {
                Parent::Tight64 => floor.max(64.0),
                Parent::Tight300 => floor.max(300.0),
                Parent::Loose | Parent::Row => preferred,
                Parent::Column => WIN.width.max(floor),
                Parent::Decl100 => floor.max(100.0),
                Parent::Decl150 => floor.max(150.0),
                Parent::Decl400 => floor.max(400.0),
            }
        }
        Kind::Fill { floor, shape } => {
            let floor = floor_of(floor, 0.0);
            match parent {
                Parent::Tight64 => floor.max(64.0),
                Parent::Tight300 => floor.max(300.0),
                Parent::Column => WIN.width.max(floor),
                Parent::Loose if shape == Shape::Measured => floor,
                Parent::Loose => WIN.width.max(floor),
                Parent::Row if shape == Shape::Grows => WIN.width.max(floor),
                Parent::Row => floor,
                Parent::Decl100 => floor.max(100.0),
                Parent::Decl150 => floor.max(150.0),
                Parent::Decl400 => floor.max(400.0),
            }
        }
        Kind::Default { preferred } => match parent {
            Parent::Tight64 => 64.0,
            Parent::Tight300 => 300.0,
            Parent::Loose | Parent::Row => preferred,
            Parent::Column => WIN.width,
            Parent::Decl100 => 100.0,
            Parent::Decl150 => 150.0,
            Parent::Decl400 => 400.0,
        },
        Kind::Own { width, caps } => match parent {
            Parent::Decl100 if caps => width.min(100.0),
            Parent::Decl150 if caps => width.min(150.0),
            Parent::Decl400 if caps => width.min(400.0),
            Parent::Decl100 => 100.0,
            Parent::Decl150 => 150.0,
            Parent::Decl400 => 400.0,
            _ => width,
        },
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=behavioural; mechanism=every widget with a documented width band lays out by the one rule — the floor is a minimum (a narrower tight parent or a declared width below it overflows), the preferred width holds where the parent gives none (loose, row), a stretching or tight parent at or above the floor wins; Sidebar's rail and Badge keep their own width — over 14 widgets × 8 parents
#[test]
fn a_documented_band_is_a_floor_and_a_preference() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        let mut checked = 0usize;
        for (wi, (label, ty, kind, _)) in roster().into_iter().enumerate() {
            let row_index = PARENTS.iter().position(|p| *p == Parent::Row).unwrap();
            let Some(row_measure) = measure(wi, row_index, ty) else {
                failures.push(format!("{label}: not laid out in a row"));
                continue;
            };
            for (pi, parent) in PARENTS.iter().enumerate() {
                let want = want(kind, *parent, row_measure);
                match measure(wi, pi, ty) {
                    Some(got) if (got - want).abs() <= 0.5 => checked += 1,
                    Some(got) => failures.push(format!(
                        "{label} in {parent:?}: {got} wide, the rule asks {want}"
                    )),
                    None => failures.push(format!("{label} in {parent:?}: not laid out")),
                }
            }
        }
        assert!(
            checked > 0 || !failures.is_empty(),
            "non-vacuity: the roster measured something"
        );
        assert!(
            failures.is_empty(),
            "[w3-34] {} of {} cells break the documented-band rule:\n{}",
            failures.len(),
            roster().len() * PARENTS.len(),
            failures.join("\n")
        );
    });
}
