//! **A placeholder stands where its field's text would** (card `w5-153`).
//!
//! The FindBar paints its two fields' placeholders ("Find", "Replace with")
//! itself, at the origin of the embedded editor's EMPTY line. That origin is
//! the line's leading edge: in a left-to-right window the line starts there, in
//! a right-to-left window it ENDS there (typed text right-aligns to it). Drawn
//! AT the origin, a right-to-left placeholder ran rightward over the field's
//! leading icon (the magnifier, the swap glyph) and, for "Replace with", past
//! the field's edge — measured: RTL "Find" 357.5..382.8 over the magnifier
//! 364..378, where typed "Find" paints 332.2..357.5.
//!
//! Three legs:
//! - the FindBar (search and replace mode, 360 and 800 px, both directions):
//!   each placeholder lies inside its field and clears the field's icon;
//! - the roster of placeholder painters (`placeholder_support`, every
//!   `.placeholder(` builder, plus the FindBar's search field), both
//!   directions: the placeholder shares an edge with the text the field shows
//!   when it holds text — it stands on the side its text takes. A multi-line
//!   area keeps its paragraph's OWN start for text with a strong character
//!   (w5-105a's rule: Latin stays left in a right-to-left window), and its
//!   placeholder agrees — that is the rule holding, not an exemption;
//! - a source arm: the FindBar places both placeholders through one helper,
//!   never at the bare `prepared_ink()` origin.
//!
//! RED before the card: the FindBar's right-to-left placeholders.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{LayoutDirection, Rect, Size};
#[path = "../support/native_paint_recorder.rs"]
mod native_paint_recorder;
use native_paint_recorder::NativePaintRecorder;
use openapp_platform::headless::{Frame, HeadlessHarness};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Key, Modifiers, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{FindBarRegion, Widget, WidgetApp};
use openapp_widgets::{
    column, combobox, container, dropdown, number_field, rich_text_area, rich_text_field, text,
    text_area, text_field,
};

use crate::common::on_main;
use crate::placeholder_support::{placeholder_cases, PlaceholderCase};

const DIRECTIONS: [LayoutDirection; 2] = [LayoutDirection::Ltr, LayoutDirection::Rtl];

fn install_catalog() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US catalog"),
    ));
    openapp_text::caret::install_default_text_model_registry_factory();
}

fn center_in(p: &Rect, r: &Rect) -> bool {
    let (cx, cy) = (
        p.origin.x + p.size.width * 0.5,
        p.origin.y + p.size.height * 0.5,
    );
    cx >= r.origin.x
        && cx <= r.origin.x + r.size.width
        && cy >= r.origin.y
        && cy <= r.origin.y + r.size.height
}

fn overlaps_x(a: &Rect, b: &Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width - 0.5 && b.origin.x < a.origin.x + a.size.width - 0.5
}

/// A window with the FindBar open (Cmd+F), in `d`, `width` wide; `typed` goes
/// into the search field; `replace` opens the replace row.
fn find_bar_window(
    d: LayoutDirection,
    width: f32,
    typed: &str,
    replace: bool,
) -> HeadlessHarness<WidgetApp> {
    let mut app = WidgetApp::new(|| WidgetApp::root(text("haystack")))
        .with_find_bar(openapp_widgets::find_bar_surface);
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width,
            height: 160.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, d);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if !typed.is_empty() {
        h.type_str(typed);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    if replace {
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("runtime")
            .find_bar_mut()
            .expect("the open find bar")
            .toggle_replace_mode();
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    h
}

/// The paragraph boxes and icon rects the FindBar paints inside `region`.
fn field_paint(
    h: &mut HeadlessHarness<WidgetApp>,
    width: f32,
    region: FindBarRegion,
    replace: bool,
) -> (Rect, Vec<Rect>, Vec<Rect>) {
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).expect("runtime");
    rt.layout(Size {
        width,
        height: 160.0,
    });
    let mut m = NativePaintRecorder::new();
    rt.paint(&mut m);
    let field = rt
        .find_bar_region_rect_for_test(region, replace)
        .expect("the field region");
    // Observe actual native submissions, including every painter transform.
    let paragraphs = m
        .paragraph_rectangles
        .iter()
        .filter(|r| center_in(r, &field))
        .copied()
        .collect();
    let icons = m
        .image_rectangles
        .iter()
        .filter(|r| center_in(r, &field))
        .copied()
        .collect();
    (field, paragraphs, icons)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the FindBar's placeholders ("Find", "Replace with") lie inside their fields and clear the fields' leading icons — search and replace mode, 360 and 800 px, both directions
#[test]
fn the_find_bars_placeholders_clear_their_icons() {
    on_main(|| {
        install_catalog();
        let mut failures = Vec::new();
        for d in DIRECTIONS {
            for width in [800.0f32, 360.0] {
                for (name, region, replace) in [
                    ("search", FindBarRegion::SearchField, false),
                    ("replace", FindBarRegion::ReplaceField, true),
                ] {
                    let mut h = find_bar_window(d, width, "", replace);
                    let (field, paragraphs, icons) = field_paint(&mut h, width, region, replace);
                    let Some(p) = paragraphs.first() else {
                        failures.push(format!("{d:?} {width} px {name}: no placeholder painted in the field {field:?}"));
                        continue;
                    };
                    if p.origin.x < field.origin.x - 0.5
                        || p.origin.x + p.size.width > field.origin.x + field.size.width + 0.5
                    {
                        failures.push(format!(
                            "{d:?} {width} px {name}: the placeholder {:.1}..{:.1} runs past its field {:.1}..{:.1}",
                            p.origin.x,
                            p.origin.x + p.size.width,
                            field.origin.x,
                            field.origin.x + field.size.width
                        ));
                    }
                    for icon in &icons {
                        if overlaps_x(p, icon) {
                            failures.push(format!(
                                "{d:?} {width} px {name}: the placeholder {:.1}..{:.1} runs over the field's icon {:.1}..{:.1}",
                                p.origin.x,
                                p.origin.x + p.size.width,
                                icon.origin.x,
                                icon.origin.x + icon.size.width
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-153] a FindBar placeholder runs over its icon or out of its field\n{}",
            failures.join("\n")
        );
    });
}

// ── The roster: the placeholder stands on the side its text takes ────────────

const WIN: Size = Size {
    width: 420.0,
    height: 220.0,
};
const SAMPLE: &str = "Search notes";

/// The text a case shows when it holds text, and how it gets there: built
/// holding it, or typed into the focused field after `prepare`.
enum Content {
    Built(fn() -> Box<dyn Widget>),
    Typed(&'static str),
}

/// The sample placeholder a case shows (a number for the NumberField) and the
/// content to compare it with.
fn content_of(case: &PlaceholderCase) -> (&'static str, Content) {
    match case.name {
        "TextField" => (
            SAMPLE,
            Content::Built(|| {
                Box::new(
                    text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        SAMPLE.to_owned(),
                    )))
                    .build(),
                )
            }),
        ),
        "TextArea" => (
            SAMPLE,
            Content::Built(|| {
                Box::new(
                    text_area(EditHistory::new(openapp_text::GapBuffer::from(
                        SAMPLE.to_owned(),
                    )))
                    .build(),
                )
            }),
        ),
        "RichTextField" => (
            SAMPLE,
            Content::Built(|| {
                Box::new(
                    rich_text_field(StyledString::with_text(SAMPLE, RichStyle::default())).build(),
                )
            }),
        ),
        "RichTextArea" => (
            SAMPLE,
            Content::Built(|| {
                Box::new(
                    rich_text_area(StyledString::with_text(SAMPLE, RichStyle::default())).build(),
                )
            }),
        ),
        "NumberField" => (
            "7",
            Content::Built(|| Box::new(number_field(Signal::new(Some(7.0_f64))))),
        ),
        "Dropdown" => (
            SAMPLE,
            Content::Built(|| Box::new(dropdown(Signal::new("a")).option("a", SAMPLE))),
        ),
        "DatePicker" => (
            SAMPLE,
            Content::Built(|| {
                Box::new(openapp_widgets::date_picker(Signal::new(Some(
                    openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                ))))
            }),
        ),
        "Combobox" => (
            SAMPLE,
            Content::Built(|| {
                Box::new(
                    combobox::<String>(Signal::new(SAMPLE.to_owned()))
                        .options(Signal::new(vec![SAMPLE.to_owned()]))
                        .option_label(|s: &String| s.clone()),
                )
            }),
        ),
        // The CommandPalette holds the query the user types.
        _ => (SAMPLE, Content::Typed(SAMPLE)),
    }
}

fn mount(
    build: impl Fn() -> Box<dyn Widget> + 'static,
    d: LayoutDirection,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(column().child(container().body(build()))))
        .with_find_bar(openapp_widgets::find_bar_surface)
        .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, d);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn focus_and_type(h: &mut HeadlessHarness<WidgetApp>, s: &str) {
    if h.focused_widget().is_none() {
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    h.type_str(s);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn shares_an_edge(p: Rect, t: Rect) -> bool {
    (p.origin.x - t.origin.x).abs() <= 2.0
        || ((p.origin.x + p.size.width) - (t.origin.x + t.size.width)).abs() <= 2.0
}

fn span(r: Rect) -> String {
    format!("{:.1}..{:.1}", r.origin.x, r.origin.x + r.size.width)
}

fn roster_row(case: &PlaceholderCase, d: LayoutDirection) -> Result<(), String> {
    let (sample, content) = content_of(case);
    let build = case.build;
    let prepare = case.prepare;
    let frame_with = |placeholder: &'static str| -> Frame {
        let mut h = mount(move || build(placeholder, false), d);
        prepare(&mut h);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.snapshot()
    };
    // A blank placeholder (a space): the placeholder mode, no ink — a
    // DatePicker with an empty placeholder shows its date instead.
    let blank = frame_with(" ");
    let placeholder = frame_with(sample);
    let text = match content {
        Content::Built(b) => {
            let mut h = mount(b, d);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.snapshot()
        }
        Content::Typed(s) => {
            let mut h = mount(move || build(" ", false), d);
            prepare(&mut h);
            focus_and_type(&mut h, s);
            h.snapshot()
        }
    };
    let (Some(p), Some(t)) = (
        blank.diff(&placeholder).bbox_logical(),
        blank.diff(&text).bbox_logical(),
    ) else {
        return Err(format!(
            "{} ({d:?}): the placeholder or the text painted nothing",
            case.name
        ));
    };
    if shares_an_edge(p, t) {
        Ok(())
    } else {
        Err(format!(
            "{} ({d:?}): the placeholder paints at {}, the field's text at {} — they share no edge",
            case.name,
            span(p),
            span(t)
        ))
    }
}

fn find_bar_row(d: LayoutDirection) -> Result<(), String> {
    // The FindBar's placeholder is "Find" (en-US); its text is "Find" typed.
    let mut empty = find_bar_window(d, 800.0, "", false);
    let (_, p, _) = field_paint(&mut empty, 800.0, FindBarRegion::SearchField, false);
    let mut typed = find_bar_window(d, 800.0, "Find", false);
    let (_, t, _) = field_paint(&mut typed, 800.0, FindBarRegion::SearchField, false);
    let (Some(p), Some(t)) = (p.first().copied(), t.first().copied()) else {
        return Err(format!(
            "FindBar search ({d:?}): no placeholder or no typed line painted"
        ));
    };
    if shares_an_edge(p, t) {
        Ok(())
    } else {
        Err(format!("FindBar search ({d:?}): the placeholder paints at {}, the typed \"Find\" at {} — they share no edge", span(p), span(t)))
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=every placeholder painter (placeholder_support's `.placeholder(` roster + the FindBar's search field), both directions: the placeholder's ink shares an edge with the text the field shows when it holds text — it stands on the side its text takes (an area's Latin text keeps its own start, w5-105a, and its placeholder agrees)
#[test]
fn every_placeholder_stands_on_the_side_its_text_takes() {
    on_main(|| {
        install_catalog();
        let mut failures = Vec::new();
        for d in DIRECTIONS {
            for case in placeholder_cases() {
                if let Err(e) = roster_row(&case, d) {
                    failures.push(e);
                }
            }
            if let Err(e) = find_bar_row(d) {
                failures.push(e);
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-153] a placeholder stands off the side its text takes\n{}",
            failures.join("\n")
        );
    });
}

// Parse syntax so generic arguments, comments and string decoys cannot reject
// a space-generic definition or undercount real calls.
fn placeholder_helper_counts(src: &str) -> (usize, usize) {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Count {
        definitions: usize,
        calls: usize,
    }
    impl<'ast> Visit<'ast> for Count {
        fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
            if item.sig.ident == "placeholder_origin" {
                self.definitions += 1;
            }
            syn::visit::visit_item_fn(self, item);
        }
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = &*call.func
                && path
                    .path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "placeholder_origin")
            {
                self.calls += 1;
            }
            syn::visit::visit_expr_call(self, call);
        }
    }
    let parsed = syn::parse_file(src).expect("FindBar source parses");
    let mut count = Count::default();
    count.visit_file(&parsed);
    (count.definitions, count.calls)
}
#[test]
fn placeholder_helper_scanner_counts_generic_calls_but_not_text_decoys() {
    let source = r#"fn placeholder_origin<S>(p: S) -> S { p }
        fn paint() { placeholder_origin(1); placeholder_origin::<u8>(2); }
        // placeholder_origin(3)
        const NOTE: &str = "placeholder_origin(4)";"#;
    assert_eq!(placeholder_helper_counts(source), (1, 2));
    assert_eq!(
        placeholder_helper_counts(&source.replace("placeholder_origin::<u8>(2);", "")),
        (1, 1)
    );
    assert_eq!(
        placeholder_helper_counts(
            "// fn placeholder_origin(p)
fn paint() {}"
        ),
        (0, 0)
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=the FindBar shapes and places NO placeholder of its own — each embedded field carries its placeholder and paints it in its own line box (card w5-172; the behaviour is `typography::one_line_box` R1)
// The placeholder is the field's, so there is no placement left to share — a
// reintroduced bar-side placeholder is the drift.
#[test]
fn the_find_bar_places_its_placeholders_through_one_helper() {
    let src = std::fs::read_to_string(format!("{}/src/find_bar.rs", env!("CARGO_MANIFEST_DIR")))
        .expect("find_bar.rs");
    let mut failures = Vec::new();
    let (definitions, calls) = placeholder_helper_counts(&src);
    if definitions != 0 || calls != 0 {
        failures.push(format!("find_bar.rs: {definitions} placeholder_origin definition(s), {calls} call(s) — the bar places no placeholder of its own (w5-172)"));
    }
    let carried = src
        .matches(".placeholder(openapp_widget::MaybeSignal::computed(")
        .count();
    if carried != 2 {
        failures.push(format!("find_bar.rs: {carried} embedded field(s) carry their placeholder — the search and the replace field both do"));
    }
    if src.contains("draw_paragraph(&placeholder, origin)") {
        failures.push("find_bar.rs: a placeholder is drawn at the bare `prepared_ink()` origin (`draw_paragraph(&placeholder, origin)`)".to_owned());
    }
    assert!(
        failures.is_empty(),
        "[w5-153] the FindBar's placeholders do not stand in their fields' own line\n{}",
        failures.join("\n")
    );
}
