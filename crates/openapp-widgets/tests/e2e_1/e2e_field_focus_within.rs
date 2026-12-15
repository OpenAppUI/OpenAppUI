//! ===========================================================================
//! **Field family — where keyboard focus LANDS, and what it paints**
//! (card `styleable-adoption` family 3, design gate).
//! ===========================================================================
//!
//! PROBE (report-only while the gate is open). For every control of the field
//! family, from a fresh mount with the pointer parked outside, `Tab` is
//! pressed up to three times. Each stop records WHICH node holds keyboard
//! focus — the control's own node, a DESCENDANT of it (a composite's inner
//! field), or something outside — and whether the control's own node carries
//! the runtime's `FOCUS` bit. At the first stop inside the control, the frame
//! is diffed against the resting frame inside the control's bounds grown by
//! the ring halo, split into pixels OUTSIDE the bounds (a ring outside the box
//! — TextField's owner-picked focus variant D) and INSIDE (a border swap, a
//! fill, the caret).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::event::{Key, Modifiers};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{pseudo, Widget, WidgetApp};
use openapp_widgets::{
    color_well, column, combobox, date_picker, date_time_picker, dropdown, font_picker,
    number_field, rich_text_area, rich_text_field, row, spacer_of, text_area, text_field,
    time_picker, CalendarDate, DateTime, Time,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 320.0,
};
const INSET: f32 = 24.0;
const PARK: Point = Point::new(470.0, 310.0);
const HALO: f32 = 6.0;

struct Case {
    name: &'static str,
    type_name: &'static str,
    build: fn() -> Box<dyn Widget>,
}

fn tf() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::from("hello".to_string()))
}

fn rich() -> StyledString {
    StyledString::with_text("hello", RichStyle::default())
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "TextField",
            type_name: "TextField",
            build: || Box::new(text_field(tf()).build()),
        },
        Case {
            name: "TextArea",
            type_name: "TextArea",
            build: || Box::new(text_area(tf()).build()),
        },
        Case {
            name: "RichTextField",
            type_name: "RichTextField",
            build: || Box::new(rich_text_field(rich()).build()),
        },
        Case {
            name: "RichTextArea",
            type_name: "RichTextArea",
            build: || Box::new(rich_text_area(rich()).build()),
        },
        Case {
            name: "NumberField",
            type_name: "NumberField",
            build: || Box::new(number_field(Signal::new(Some(5.0_f64)))),
        },
        // Card `w3-33` — no empty list, ever: the list only opens with a row
        // to show, so the combobox carries options its "ap" text matches.
        Case {
            name: "Combobox",
            type_name: "Combobox",
            build: || {
                Box::new(
                    combobox::<String>(Signal::new("ap".to_string()))
                        .options(Signal::new(vec![
                            "apple".to_string(),
                            "apricot".to_string(),
                        ]))
                        .option_label(|s: &String| s.clone()),
                )
            },
        },
        Case {
            name: "FontPicker",
            type_name: "FontPicker",
            build: || {
                Box::new(font_picker(Signal::new(
                    crate::style_support::roster::installed_font_picker_family(),
                )))
            },
        },
        Case {
            name: "Dropdown",
            type_name: "Dropdown",
            build: || {
                Box::new(
                    dropdown(Signal::new("a"))
                        .option("a", "Apple")
                        .option("b", "Banana"),
                )
            },
        },
        Case {
            name: "DatePicker",
            type_name: "DatePicker",
            build: || {
                Box::new(date_picker(Signal::new(Some(CalendarDate::from_ymd(
                    2026, 1, 15,
                )))))
            },
        },
        Case {
            name: "TimePicker",
            type_name: "TimePicker",
            build: || Box::new(time_picker(Signal::new(Time::from_hms(10, 30, 0)))),
        },
        Case {
            name: "DateTimePicker",
            type_name: "DateTimePicker",
            build: || {
                Box::new(date_time_picker(Signal::new(DateTime::new(
                    CalendarDate::from_ymd(2026, 1, 15),
                    Time::from_hms(10, 30, 0),
                ))))
            },
        },
        Case {
            name: "ColorWell",
            type_name: "ColorWell",
            build: || {
                Box::new(color_well(Signal::new(Some(openapp_paint::Color::rgb(
                    0x33, 0x99, 0x66,
                )))))
            },
        },
    ]
}

fn mount(build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(INSET))
                .child(row().child(spacer_of(INSET)).child(build()))
                .child(spacer_of(40.0)),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

fn short(type_name: &str) -> &str {
    let head = type_name.split('<').next().unwrap_or(type_name);
    head.rsplit("::").next().unwrap_or(head)
}

/// The control's node + bounds, by type name in the hit chain.
fn locate(h: &HeadlessHarness<WidgetApp>, ty: &str) -> Option<(WidgetId, Rect)> {
    for (dx, dy) in [(4.0, 4.0), (10.0, 10.0), (30.0, 12.0), (60.0, 14.0)] {
        let p = Point::new(INSET + dx, INSET + dy);
        if let Some(e) = h
            .hit_chain(p)
            .into_iter()
            .find(|e| short(e.type_name) == ty)
        {
            return Some((e.widget, e.bounds));
        }
    }
    None
}

fn type_of(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> String {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.arena()
        .get(id)
        .map_or_else(|| "?".to_string(), |w| short(w.type_name()).to_string())
}

fn bits(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> openapp_widget::PseudoBits {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.arena().pseudo_state_bits(id)
}

struct Frame {
    w: u32,
    rgba: Vec<u8>,
}

impl Frame {
    fn take(h: &mut HeadlessHarness<WidgetApp>) -> Self {
        let (w, _) = h.physical_size();
        Self {
            w,
            rgba: h.framebuffer_rgba(),
        }
    }
    fn px(&self, x: u32, y: u32) -> [u8; 3] {
        let o = (y as usize * self.w as usize + x as usize) * 4;
        [self.rgba[o], self.rgba[o + 1], self.rgba[o + 2]]
    }
}

#[derive(Debug)]
struct Diff {
    outside: usize,
    inside: usize,
    bbox: Option<(u32, u32, u32, u32)>,
}

fn diff(rest: &Frame, now: &Frame, r: Rect) -> Diff {
    let x0 = (r.origin.x - HALO).max(0.0) as u32;
    let y0 = (r.origin.y - HALO).max(0.0) as u32;
    let x1 = (r.origin.x + r.size.width + HALO) as u32;
    let y1 = (r.origin.y + r.size.height + HALO) as u32;
    let mut d = Diff {
        outside: 0,
        inside: 0,
        bbox: None,
    };
    for y in y0..y1 {
        for x in x0..x1 {
            if rest.px(x, y) == now.px(x, y) {
                continue;
            }
            let inside = (x as f32) >= r.origin.x
                && (x as f32) < r.origin.x + r.size.width
                && (y as f32) >= r.origin.y
                && (y as f32) < r.origin.y + r.size.height;
            if inside {
                d.inside += 1;
            } else {
                d.outside += 1;
            }
            d.bbox = Some(match d.bbox {
                None => (x, y, x, y),
                Some((a, b, c, e)) => (a.min(x), b.min(y), c.max(x), e.max(y)),
            });
        }
    }
    d
}

fn probe(case: &Case) -> String {
    let mut h = mount(case.build);
    let Some((id, bounds)) = locate(&h, case.type_name) else {
        return format!("{:<15} NOT LOCATED", case.name);
    };
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: PARK,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let rest = Frame::take(&mut h);
    let mut out = format!(
        "{:<15} bounds=({:.0},{:.0} {:.0}x{:.0})",
        case.name, bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height
    );
    let mut first_inside: Option<Diff> = None;
    for stop in 1..=3 {
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let own = bits(&h, id);
        let where_ = match h.focused_widget() {
            None => "none".to_string(),
            Some(f) if f == id => "SELF".to_string(),
            Some(f) if h.focus_path(f).contains(&id) => format!("DESCENDANT:{}", type_of(&h, f)),
            Some(f) => format!("outside:{}", type_of(&h, f)),
        };
        out.push_str(&format!(
            "\n    tab{stop}: focus={where_} own.FOCUS={} own.bits={own:#010b}",
            own & pseudo::FOCUS != 0
        ));
        let inside = h
            .focused_widget()
            .is_some_and(|f| f == id || h.focus_path(f).contains(&id));
        if inside && first_inside.is_none() {
            let now = Frame::take(&mut h);
            first_inside = Some(diff(&rest, &now, bounds));
        }
    }
    match first_inside {
        Some(d) => out.push_str(&format!(
            "\n    first stop inside: changed outside-box={} inside-box={} bbox={:?}",
            d.outside, d.inside, d.bbox
        )),
        None => out.push_str("\n    Tab NEVER reached the control or its descendants"),
    }
    out
}

/// With the control's popup OPEN: where focus is, whether the control's own
/// node keeps `FOCUS`, and how many ring pixels (outside the box) survive.
/// Opened from the keyboard (Tab, then Space) where Tab reaches the control,
/// otherwise by a click on its centre.
fn probe_open(case: &Case) -> String {
    let mut h = mount(case.build);
    let Some((id, bounds)) = locate(&h, case.type_name) else {
        return format!("{:<15} NOT LOCATED", case.name);
    };
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: PARK,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let rest = Frame::take(&mut h);
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let reached = h
        .focused_widget()
        .is_some_and(|f| f == id || h.focus_path(f).contains(&id));
    let (how, focused_ring) = if reached {
        let ring = diff(&rest, &Frame::take(&mut h), bounds).outside;
        let _ = h.press_key(Key::Space);
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        ("Tab+Space", ring)
    } else {
        let c = Point::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: c,
                button: openapp_platform::event::MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: c,
                button: openapp_platform::event::MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: PARK,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        ("click", 0)
    };
    let own = bits(&h, id);
    let where_ = match h.focused_widget() {
        None => "none".to_string(),
        Some(f) if f == id => "SELF".to_string(),
        Some(f) if h.focus_path(f).contains(&id) => format!("DESCENDANT:{}", type_of(&h, f)),
        Some(f) => format!(
            "elsewhere:{} path_len={}",
            type_of(&h, f),
            h.focus_path(f).len()
        ),
    };
    let ring_open = diff(&rest, &Frame::take(&mut h), bounds).outside;
    format!(
        "{:<15} {how}: popups={} focus={where_} own.FOCUS={} ring px before={focused_ring} after={ring_open}",
        case.name,
        popup_depth(&h),
        own & pseudo::FOCUS != 0
    )
}

/// REPORT-ONLY until the family-3 design gate is ruled.
#[test]
fn report_focus_while_each_field_popup_is_open() {
    let lines = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        cases()
            .iter()
            .filter(|c| {
                matches!(
                    c.name,
                    "Combobox" | "FontPicker" | "Dropdown" | "DatePicker" | "ColorWell"
                )
            })
            .map(probe_open)
            .collect::<Vec<_>>()
    });
    eprintln!("\n── field family: focus while the popup is open ──");
    for l in lines {
        eprintln!("{l}");
    }
}

/// REPORT-ONLY: the NumberField's inner focus holder's box against the
/// field's own box — where a ring painted by the inner field would sit.
#[test]
fn report_number_field_inner_focus_box() {
    let line = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(|| Box::new(number_field(Signal::new(Some(5.0_f64)))));
        let (_, outer) = locate(&h, "NumberField").expect("NumberField located");
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let inner = h.focused_widget().and_then(|f| h.widget_bounds(f));
        format!("NumberField outer={outer:?} inner focus holder={inner:?}")
    });
    eprintln!("\n{line}");
}

/// **Every field control is a keyboard stop and shows its focus on its
/// primary surface** — TextField's owner-picked focus variant D: the ring
/// OUTSIDE the box, the box itself unchanged but for the caret.
///
/// For each control: `Tab` from a fresh mount must land on the control or on
/// a descendant of it (a composite's inner field); the frame must then change
/// OUTSIDE the control's bounds (the ring), and inside them by no more than a
/// caret's worth of pixels. A control Tab never reaches is NAMED, never
/// skipped — the class w3-19 found in the focus-visual sniffer.
///
/// RED before family 3: Combobox and FontPicker are not in the tab ring at
/// all (the trigger is not focusable; the search field exists only inside the
/// open popup).
///
/// The NAMED exception (card `w5-122`, the owner's ruling (a)): the
/// TimePicker's active-field mark — the fill behind the field the keyboard
/// edits — IS the picker's caret. Its pixels (inside the active segment) count
/// as the caret's; the rest of the box keeps variant D, and the mark must be
/// there (a picker that marks nothing is not excused).
#[test]
fn every_field_control_is_a_keyboard_stop_and_shows_focus_on_its_primary_surface() {
    /// The most pixels a text caret changes inside the box (a 1-2 px bar at
    /// the field's line height, anti-aliased): measured 14-20 on the text
    /// family, so a border swap or a fill (hundreds) cannot hide under it.
    const CARET_PX: usize = 64;
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in cases() {
            // A composite that paints no surface of its own: its halves are
            // the focus surfaces and are cased on their own.
            if case.name == "DateTimePicker" {
                continue;
            }
            let mut h = mount(case.build);
            let Some((id, bounds)) = locate(&h, case.type_name) else {
                offenders.push(format!("{}: not located in the hit chain", case.name));
                continue;
            };
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: PARK,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let rest = Frame::take(&mut h);
            let _ = h.press_key(Key::Tab);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let reached = h
                .focused_widget()
                .is_some_and(|f| f == id || h.focus_path(f).contains(&id));
            if !reached {
                offenders.push(format!(
                    "{}: Tab from a fresh mount never reaches it or any descendant — \
                     not a keyboard stop",
                    case.name
                ));
                continue;
            }
            let now = Frame::take(&mut h);
            let mut d = diff(&rest, &now, bounds);
            if case.name == "TimePicker" {
                // The named exception: the active field's mark is the caret.
                let mark = time_picker_active_segment(&h, id, bounds);
                let in_mark = changed_in(&rest, &now, mark);
                if in_mark == 0 {
                    offenders.push(format!(
                        "{}: focused from the keyboard, but its active field shows no mark in {mark:?}",
                        case.name
                    ));
                }
                d.inside = d.inside.saturating_sub(in_mark);
            }
            if d.outside == 0 {
                offenders.push(format!(
                    "{}: focused, but nothing changes OUTSIDE its box — no ring (variant D)",
                    case.name
                ));
            }
            if d.inside > CARET_PX {
                offenders.push(format!(
                    "{}: focus changes {} px INSIDE its box — variant D keeps the box \
                     (only the caret may change)",
                    case.name, d.inside
                ));
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} field control(s) are not a keyboard stop with the variant-D focus visual:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The focused TimePicker's active segment (the hour: the field the keyboard
/// lands on), in window coordinates.
fn time_picker_active_segment(h: &HeadlessHarness<WidgetApp>, id: WidgetId, bounds: Rect) -> Rect {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN");
    let arena = runtime.arena();
    let picker = (arena.get(id).expect("the picker is mounted") as &dyn std::any::Any)
        .downcast_ref::<openapp_widgets::TimePicker>()
        .expect("a TimePicker");
    let r = picker.hour_segment_rect_for_test();
    Rect::new(
        bounds.origin.x + r.origin.x,
        bounds.origin.y + r.origin.y,
        r.size.width,
        r.size.height,
    )
}

/// Changed pixels inside `r`.
fn changed_in(rest: &Frame, now: &Frame, r: Rect) -> usize {
    let (x0, y0) = (r.origin.x.max(0.0) as u32, r.origin.y.max(0.0) as u32);
    let (x1, y1) = (
        (r.origin.x + r.size.width) as u32,
        (r.origin.y + r.size.height) as u32,
    );
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| rest.px(x, y) != now.px(x, y))
        .count()
}

/// Changed pixels in the band ABOVE the box (inside the ring halo) — where a
/// ring outside the box shows and an open popup (below the trigger) never
/// reaches.
fn ring_above(rest: &Frame, now: &Frame, r: Rect) -> usize {
    let x0 = (r.origin.x - HALO).max(0.0) as u32;
    let x1 = (r.origin.x + r.size.width + HALO) as u32;
    let y0 = (r.origin.y - HALO).max(0.0) as u32;
    let y1 = r.origin.y as u32;
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| rest.px(x, y) != now.px(x, y))
        .count()
}

/// **A popup trigger keeps its focus ring while its popup is open** — native
/// parity (ruling on the family-3 gate): opening the list from the keyboard
/// must not make the control lose its place. A popup whose content takes
/// keyboard focus (the Combobox's search field) keeps its OWNER's ring through
/// the runtime's `FOCUS_WITHIN`, which flows from the popup's focused node to
/// the popup's owner.
///
/// Opened by `Tab` then `Space` from a fresh mount, pointer parked. The ring
/// is read in the band ABOVE the trigger, which the popup below never covers.
///
/// RED before family 3: Combobox and FontPicker (not a keyboard stop at all).
fn popup_depth(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// The keys that open a focused trigger's popup (ruling (1), family 3): Space
/// and Enter for every popup trigger; the text-entry pickers — whose trigger IS
/// an editable field (card `w3-33`), where Space types a space — open on Enter
/// and on ArrowDown, the arrow that walks into their list.
fn opening_keys(name: &str) -> &'static [Key] {
    match name {
        "Combobox" | "FontPicker" => &[Key::Enter, Key::ArrowDown],
        _ => &[Key::Space, Key::Enter],
    }
}

#[test]
fn a_popup_trigger_keeps_its_focus_ring_while_its_popup_is_open() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in cases().iter().filter(|c| {
            matches!(
                c.name,
                "Combobox" | "FontPicker" | "Dropdown" | "DatePicker" | "ColorWell"
            )
        }) {
            for key in opening_keys(case.name) {
                let mut h = mount(case.build);
                let Some((id, bounds)) = locate(&h, case.type_name) else {
                    offenders.push(format!("{}: not located in the hit chain", case.name));
                    break;
                };
                {
                    let __w606_input_0 = &mut h;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: PARK,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let rest = Frame::take(&mut h);
                let _ = h.press_key(Key::Tab);
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let reached = h
                    .focused_widget()
                    .is_some_and(|f| f == id || h.focus_path(f).contains(&id));
                if !reached {
                    offenders.push(format!(
                        "{}: Tab never reaches it — its popup cannot be opened from the keyboard",
                        case.name
                    ));
                    break;
                }
                let holder = h.focused_widget();
                let closed = ring_above(&rest, &Frame::take(&mut h), bounds);
                let _ = h.press_key(key.clone());
                {
                    let __w606_frame_count: u64 = 6;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if popup_depth(&h) == 0 {
                    offenders.push(format!(
                        "{}: {key:?} on the focused trigger opens no popup — it cannot be opened \
                         from the keyboard",
                        case.name
                    ));
                    continue;
                }
                let open = ring_above(&rest, &Frame::take(&mut h), bounds);
                if closed == 0 || open < closed {
                    offenders.push(format!(
                        "{} ({key:?}): ring pixels above the trigger — {closed} focused and \
                         closed, {open} with its popup open (the trigger must keep its ring)",
                        case.name
                    ));
                }
                // Esc closes the popup and hands focus back to the node that
                // held it before it opened; focus inside the trigger drops.
                let _ = h.press_key(Key::Escape);
                {
                    let __w606_frame_count: u64 = 6;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if popup_depth(&h) != 0 {
                    offenders.push(format!("{} ({key:?}): Esc left the popup open", case.name));
                } else if h.focused_widget() != holder {
                    offenders.push(format!(
                        "{} ({key:?}): after Esc focus is on {:?}, not back on the trigger that \
                         opened the popup",
                        case.name,
                        h.focused_widget().map(|f| type_of(&h, f))
                    ));
                } else if bits(&h, id) & pseudo::FOCUS_WITHIN != 0 && holder == Some(id) {
                    offenders.push(format!(
                        "{} ({key:?}): FOCUS_WITHIN survived Esc",
                        case.name
                    ));
                }
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} popup trigger fact(s) wrong — a focused trigger opens its popup from the \
         keyboard, keeps its ring while it is open and gets focus back on Esc:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// REPORT-ONLY until the family-3 design gate is ruled.
#[test]
fn report_where_tab_lands_in_each_field_control() {
    let lines = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        cases().iter().map(probe).collect::<Vec<_>>()
    });
    eprintln!("\n── field family: where Tab lands, what it paints ──");
    for l in lines {
        eprintln!("{l}");
    }
}

/// The nodes of `path` (root first, the focused node last) that break the
/// focus-within invariant: every strict ancestor carries `FOCUS_WITHIN`, the
/// focused node itself does not.
fn chain_offenders(h: &HeadlessHarness<WidgetApp>, path: &[WidgetId], what: &str) -> Vec<String> {
    let Some((focused, ancestors)) = path.split_last() else {
        return vec![format!("{what}: no focused node")];
    };
    let mut out: Vec<String> = ancestors
        .iter()
        .filter(|a| bits(h, **a) & pseudo::FOCUS_WITHIN == 0)
        .map(|a| {
            format!(
                "{what}: ancestor {} ({a:?}) carries no FOCUS_WITHIN ({:#010b})",
                type_of(h, *a),
                bits(h, *a)
            )
        })
        .collect();
    if bits(h, *focused) & pseudo::FOCUS_WITHIN != 0 {
        out.push(format!(
            "{what}: the focused {} itself carries FOCUS_WITHIN",
            type_of(h, *focused)
        ));
    }
    out
}

/// **Witness (c): the runtime produces `FOCUS_WITHIN` on the declaring chain
/// and takes it back** (ruling A, family 3).
///
/// * NumberField: Tab lands on its embedded field; every strict ancestor —
///   NumberField included — carries the bit, the field does not. A second Tab
///   moves focus to the sibling TextField: NumberField loses the bit, the row
///   both share keeps it.
/// * Combobox (card `w3-33`: the trigger IS its editable field): a click opens
///   its list and focuses the trigger's own field — an arena descendant — so
///   the Combobox and its ancestors carry the bit, the field does not. The
///   list is an ACCESSORY of that field: Esc closes it and focus stays in the
///   field, so the trigger keeps the bit; Tab to the sibling field takes it
///   back.
#[test]
fn the_runtime_marks_focus_within_on_the_declaring_chain_and_takes_it_back() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();

        let mut h = mount(|| {
            Box::new(
                row()
                    .child(number_field(Signal::new(Some(5.0_f64))))
                    .child(text_field(tf()).build()),
            )
        });
        let Some((number, _)) = locate(&h, "NumberField") else {
            return vec!["NumberField: not located in the hit chain".to_string()];
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: PARK,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        match h.focused_widget() {
            Some(f) if f != number && h.focus_path(f).contains(&number) => {
                out.extend(chain_offenders(
                    &h,
                    &h.focus_path(f),
                    "NumberField after Tab",
                ));
            }
            other => out.push(format!(
                "NumberField after Tab: focus is {other:?}, not the embedded field (precondition)"
            )),
        }
        let row = h.focus_path(number).iter().rev().nth(1).copied();
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        match h.focused_widget() {
            Some(f) if !h.focus_path(f).contains(&number) => {
                out.extend(chain_offenders(
                    &h,
                    &h.focus_path(f),
                    "sibling TextField after 2nd Tab",
                ));
                if bits(&h, number) & pseudo::FOCUS_WITHIN != 0 {
                    out.push("NumberField keeps FOCUS_WITHIN after focus left it".to_string());
                }
                if row.is_none_or(|r| bits(&h, r) & pseudo::FOCUS_WITHIN == 0) {
                    out.push("the row shared by both lost FOCUS_WITHIN".to_string());
                }
            }
            other => out.push(format!(
                "2nd Tab: focus is {other:?}, still inside NumberField (precondition)"
            )),
        }

        let mut h = mount(|| {
            Box::new(
                openapp_widgets::row()
                    .child(
                        combobox::<String>(Signal::new("ap".to_string()))
                            .options(Signal::new(vec![
                                "apple".to_string(),
                                "apricot".to_string(),
                            ]))
                            .option_label(|s: &String| s.clone()),
                    )
                    .child(text_field(tf()).build()),
            )
        });
        let Some((trigger, bounds)) = locate(&h, "Combobox") else {
            return vec!["Combobox: not located in the hit chain".to_string()];
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: PARK,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = bounds;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let r: Rect = __w606_input_1;

            let c = Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            );
            let button = openapp_platform::event::MouseButton::Left;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 6;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: PARK,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if popup_depth(&h) != 1 {
            out.push("Combobox click: the list did not open (precondition)".to_string());
        }
        let field = match h.focused_widget() {
            Some(f) if f != trigger && h.focus_path(f).contains(&trigger) => {
                out.extend(chain_offenders(
                    &h,
                    &h.focus_path(f),
                    "Combobox's own field",
                ));
                Some(f)
            }
            other => {
                out.push(format!(
                    "Combobox click: focus is {other:?}, not the trigger's own field (precondition)"
                ));
                None
            }
        };
        let _ = h.press_key(Key::Escape);
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if popup_depth(&h) != 0 {
            out.push("Combobox: Esc left its list open".to_string());
        }
        if h.focused_widget() != field {
            out.push(format!(
                "Combobox: Esc moved focus off the trigger's field to {:?} (the list never took it)",
                h.focused_widget()
            ));
        } else if bits(&h, trigger) & pseudo::FOCUS_WITHIN == 0 {
            out.push("Combobox lost FOCUS_WITHIN although its field still holds focus".to_string());
        }
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if h.focused_widget()
            .is_some_and(|f| h.focus_path(f).contains(&trigger))
        {
            out.push(
                "Tab from the Combobox's field stayed inside the Combobox (precondition)"
                    .to_string(),
            );
        } else if bits(&h, trigger) & pseudo::FOCUS_WITHIN != 0 {
            out.push("Combobox keeps FOCUS_WITHIN after focus left it".to_string());
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} focus-within fact(s) the runtime got wrong:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **A `FOCUS_WITHIN` flip repaints the composite that paints it — in the
/// same frame.** The runtime marks nothing dirty when the bit flips (every
/// ancestor flips on a focus move; marking them would repaint the window).
/// NumberField paints its focus ring from the bit, so it must SUBSCRIBE
/// (`read_pseudo_state_source`). Without that, the frame after Tab repaints
/// only the embedded field: the ring outside the NumberField box shows up a
/// frame (or a wake) LATE, a stale frame on a live window.
///
/// Read: the pixels outside the NumberField box in the ONE frame `press_key`
/// paints equal the settled frame's. Both directions: Tab onto the embedded
/// field (ring appears), Tab on to the sibling TextField (ring goes).
#[test]
fn a_focus_within_flip_repaints_the_composite_that_paints_it() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut h = mount(|| {
            Box::new(
                row()
                    .child(number_field(Signal::new(Some(5.0_f64))))
                    .child(spacer_of(INSET))
                    .child(text_field(tf()).build()),
            )
        });
        let (number, bounds) = locate(&h, "NumberField").expect("NumberField in the hit chain");
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: PARK,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let mut out = Vec::new();
        for (step, within) in [
            ("Tab onto the embedded field", true),
            ("Tab on to the sibling", false),
        ] {
            let before = Frame::take(&mut h);
            let _ = h.press_key(Key::Tab);
            let first = Frame::take(&mut h);
            {
                let __w606_frame_count: u64 = 4;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let settled = Frame::take(&mut h);
            if (bits(&h, number) & pseudo::FOCUS_WITHIN != 0) != within {
                out.push(format!(
                    "{step}: premise — FOCUS_WITHIN on the NumberField is not {within}"
                ));
                continue;
            }
            let moved = diff(&before, &settled, bounds).outside;
            let late = diff(&first, &settled, bounds).outside;
            if moved == 0 {
                out.push(format!(
                    "{step}: premise — the ring band outside the box never changed"
                ));
            }
            if late != 0 {
                out.push(format!(
                    "{step}: {late} of {moved} ring pixels outside the NumberField box arrived \
                     AFTER the frame the focus move painted (the composite was not repainted)"
                ));
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "a focus-within flip left a stale frame:\n  {}",
        offenders.join("\n  ")
    );
}

/// Whether a trigger shows its focus ring for POINTER-acquired focus: the text
/// family rings on any focus (owner's variant D), the other triggers only for
/// keyboard focus (the focus-visible discipline).
fn rings_on_pointer_focus(name: &str) -> bool {
    matches!(name, "Combobox" | "FontPicker" | "DatePicker")
}

/// **The opening MODALITY reaches the trigger's ring** (ruling (1), family 3).
/// A click opens the popup, whose content autofocuses; the trigger then holds
/// focus INSIDE with the click's modality (the runtime mirrors the focused
/// node's `FOCUS_POINTER` onto the focus-within chain). A keyboard-only ring
/// (Dropdown, ColorWell) therefore stays OFF, while the text family (Combobox,
/// FontPicker, DatePicker) rings on any focus. The keyboard direction is arm
/// (b). Esc then closes the popup.
#[test]
fn a_click_opened_trigger_rings_per_its_focus_visible_rule() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut offenders = Vec::new();
        for case in cases().iter().filter(|c| {
            matches!(
                c.name,
                "Combobox" | "FontPicker" | "Dropdown" | "DatePicker" | "ColorWell"
            )
        }) {
            let mut h = mount(case.build);
            let Some((_, bounds)) = locate(&h, case.type_name) else {
                offenders.push(format!("{}: not located in the hit chain", case.name));
                continue;
            };
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: PARK,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let rest = Frame::take(&mut h);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = bounds;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let r: Rect = __w606_input_1;

                let c = Point::new(
                    r.origin.x + r.size.width / 2.0,
                    r.origin.y + r.size.height / 2.0,
                );
                let button = openapp_platform::event::MouseButton::Left;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: c,
                        button,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: c,
                        button,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 6;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: PARK,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if popup_depth(&h) == 0 {
                offenders.push(format!(
                    "{}: a click opens no popup (precondition)",
                    case.name
                ));
                continue;
            }
            let ring = ring_above(&rest, &Frame::take(&mut h), bounds);
            match (rings_on_pointer_focus(case.name), ring) {
                (false, px) if px > 0 => offenders.push(format!(
                    "{}: a CLICK-opened popup shows {px} ring px above the trigger — its ring is \
                     keyboard-only",
                    case.name
                )),
                (true, 0) => offenders.push(format!(
                    "{}: a click-opened popup shows no ring — the text family rings on any focus",
                    case.name
                )),
                _ => {}
            }
            let _ = h.press_key(Key::Escape);
            {
                let __w606_frame_count: u64 = 6;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if popup_depth(&h) != 0 {
                offenders.push(format!(
                    "{}: Esc left the click-opened popup open",
                    case.name
                ));
            }
        }
        offenders
    });
    assert!(
        offenders.is_empty(),
        "{} click-open fact(s) wrong:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
