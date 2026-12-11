//! **w5-131 — a theme change reaches every look in the frame it wakes.**
//!
//! Measured on aaac79c72: after the system switches its appearance, every
//! widget PAINTS in the frame the flip wakes, and the picture is still stale —
//! a Text's ink and a TextField keep the old theme (11 277 px against a fresh
//! mount in the new theme, dark → light; 11 302 px light → dark), until an
//! unrelated relayout. The window's theme edge writes the theme cells and a
//! paint flag but moves no Signal, no bounds and no epoch, so the geometry
//! preparation gate skips its walk and paint draws paragraphs shaped with the
//! old ink. A theme scope's flip and an increase-contrast flip are clean: they
//! move a Signal read under tracking.
//!
//! The legs flip through the REAL path — the appearance observer's system
//! signal — and wait on the live redraw gate: the flip wakes the window after
//! the frame's flush (`about_to_wait`), then ONE tick is compared with a fresh
//! mount in the target look. Every row's precondition: the widget's OWN two
//! looks DIFFER, measured on a fixed ground that never follows the theme
//! (w5-138: a difference met only through the window's ground showing through
//! makes a vacuous row); a row with no own theme pixel is listed by name with
//! its reason.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::rda_source;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_platform_services::MenuDef;
use openapp_signals::Signal;
use openapp_style::platform_bridge::{
    force_system_theme_for_test, register_appearance_observer_hook,
};
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 360.0,
    height: 240.0,
};

pub(super) type Build = fn() -> Box<dyn Widget>;

/// One row: the census file that reads the theme, and the widget it mounts.
pub(super) struct Row {
    file: &'static str,
    pub(super) name: &'static str,
    pub(super) build: Build,
}

macro_rules! row {
    ($file:literal, $name:literal, $body:expr) => {
        Row {
            file: $file,
            name: $name,
            build: || Box::new($body),
        }
    };
}

pub(super) fn roster() -> Vec<Row> {
    vec![
        row!("text.rs", "text", text("A label in the theme's ink")),
        row!(
            "text_field.rs",
            "text_field",
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "typed text"
            )))
            .build()
        ),
        row!(
            "text_area.rs",
            "text_area",
            text_area_bound(Signal::new("line one\nline two".to_string())).build()
        ),
        row!(
            "rich_text_field.rs",
            "rich_text_field",
            rich_text_field_bound(Signal::new("rich field".to_string())).build()
        ),
        row!(
            "rich_text_area.rs",
            "rich_text_area",
            rich_text_area_bound(Signal::new("rich area".to_string())).build()
        ),
        row!("rich_doc_area.rs", "rich_doc_area", rich_doc_area()),
        row!("button.rs", "button", button("Press")),
        row!(
            "button.rs",
            "toggle_button",
            toggle_button("Toggle", Signal::new(false))
        ),
        row!(
            "checkbox.rs",
            "checkbox",
            checkbox("Check", Signal::new(false))
        ),
        row!("switch.rs", "switch", switch(Signal::new(false))),
        row!("slider.rs", "slider", slider(Signal::new(0.4))),
        row!(
            "range_slider.rs",
            "range_slider",
            range_slider(Signal::new((0.2, 0.7)))
        ),
        row!("dial.rs", "dial", dial(Signal::new(0.3))),
        row!(
            "progress.rs",
            "progress_bar",
            progress_bar(Signal::new(0.6f32).read_only())
        ),
        row!("progress.rs", "progress_spinner", progress_spinner()),
        row!("avatar.rs", "avatar", avatar("AB")),
        row!("badge.rs", "badge", badge(3u32)),
        row!("chip/chip_widget.rs", "chip", chip("Chip")),
        // w5-138: populated (a chip builder) — without one the group paints nothing.
        row!(
            "chip/group.rs",
            "chip_group",
            chip_group(Signal::new(vec!["one".to_string(), "two".to_string()]))
                .chip_builder(|t| chip(t.clone()))
        ),
        row!(
            "divider.rs",
            "divider",
            column()
                .child(text("above"))
                .child(divider())
                .child(text("below"))
        ),
        row!(
            "icon.rs",
            "icon",
            icon(openapp_paint::Icon::template(SVG).expect("svg"))
        ),
        row!("lcd_display.rs", "lcd_display", lcd_display("12:34")),
        // The canvas editors: track, clip, node and port ink.
        row!(
            "timeline_view/mod.rs",
            "timeline_view",
            crate::style_support::canvas_editor_fixtures::timeline()
        ),
        row!(
            "node_graph/mod.rs",
            "node_graph",
            crate::style_support::canvas_editor_fixtures::graph()
        ),
        // Chart heat lane A: the cartesian ink (grid, baseline, marks, labels),
        // the state text, and the widget's paint (motion, the series hues).
        row!(
            "chart/cartesian.rs",
            "line_chart",
            Chart::from(line_chart(vec![3.0, 5.0, 4.0, 6.0]).title("Units"))
        ),
        row!(
            "chart/states.rs",
            "chart_empty_state",
            Chart::from(line_chart(Vec::<f64>::new()))
        ),
        row!(
            "chart/widget.rs",
            "bar_chart",
            Chart::from(bar_chart([("Mon", 3.0), ("Tue", 5.0)]))
        ),
        // Lane D: a chart inside a document (the seeded `ChartRenderer` paints it
        // through the widget's ink path) follows the theme like the widget does.
        row!("chart/embed.rs", "chart_in_document", {
            let mut model = openapp_text::RichDocModel::new();
            model.push_paragraph("Quarter", openapp_text::RichStyle::plain());
            model.push_embed(std::rc::Rc::new(Chart::from(bar_chart([
                ("Mon", 3.0),
                ("Tue", 5.0),
            ]))));
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
        }),
        // Chart heat lane C: the legend (two series: swatches in their slots, labels).
        row!(
            "chart/legend.rs",
            "chart_legend",
            Chart::from(
                line_chart(vec![
                    (0.0, 3.0, "North"),
                    (1.0, 5.0, "North"),
                    (0.0, 2.0, "South"),
                    (1.0, 4.0, "South")
                ])
                .x(|r: &(f64, f64, &str)| r.0)
                .y(|r: &(f64, f64, &str)| r.1)
                .series(|r: &(f64, f64, &str)| r.2)
            )
        ),
        row!(
            "notification_banner.rs",
            "notification_banner",
            notification_banner("Saved")
        ),
        row!(
            "group_box.rs",
            "group_box",
            group_box("Group").body(text("inside"))
        ),
        row!(
            "disclosure_group.rs",
            "disclosure_group",
            disclosure_group("More", Signal::new(true))
        ),
        row!(
            "breadcrumb.rs",
            "breadcrumb",
            breadcrumb(
                Signal::new(vec!["a".to_string(), "b".to_string()]).read_only(),
                |s: &String| s.clone(),
            )
        ),
        row!(
            "color_picker.rs",
            "color_picker",
            color_picker(Signal::new(openapp_paint::Color::rgb(0x20, 0x80, 0xE0)))
        ),
        row!(
            "color_picker.rs",
            "color_well",
            color_well(Signal::new(Some(openapp_paint::Color::rgb(
                0x20, 0x80, 0xE0
            ))))
        ),
        row!(
            "calendar_view.rs",
            "calendar_view",
            calendar_view(Signal::new(CalendarDate::from_ymd(2026, 9, 29)))
        ),
        row!(
            "date_picker.rs",
            "date_picker",
            date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 29))))
        ),
        row!(
            "time_picker.rs",
            "time_picker",
            time_picker(Signal::new(Time::from_hms(9, 30, 0)))
        ),
        row!(
            "date_time_picker.rs",
            "date_time_picker",
            date_time_picker(Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 9, 29),
                Time::from_hms(9, 30, 0)
            )))
        ),
        row!(
            "combobox.rs",
            "combobox",
            combobox::<String>(Signal::new("combo".to_string()))
        ),
        row!(
            "dropdown.rs",
            "dropdown",
            dropdown(Signal::new(1u8)).option(1, "One").option(2, "Two")
        ),
        row!(
            "radio.rs",
            "radio_group",
            radio_group(Signal::new(1u8))
                .option(1, "One")
                .option(2, "Two")
        ),
        row!(
            "segmented_control/mod.rs",
            "segmented_control",
            segmented_control(Signal::new(1u8))
                .segment(1, "One")
                .segment(2, "Two")
        ),
        row!(
            "tab_panel.rs",
            "tab_panel",
            tab_panel(Signal::new(1u8))
                .tab(1, "One", text("first"))
                .tab(2, "Two", text("second"))
        ),
        row!(
            "number/mod.rs",
            "number_field",
            number_field(Signal::new(Some(3.0f64)))
        ),
        row!(
            "search_field.rs",
            "search_field",
            openapp_widgets::search_field(Signal::new("query".to_string()))
        ),
        // w5-138: one page — without a page the wizard paints nothing.
        row!(
            "wizard.rs",
            "wizard",
            wizard(Signal::new(0usize)).page(WizardPage::new("Step one", text("page body")))
        ),
        // Heat 3 / U5-1 c — a populated bar: an EMPTY toolbar fills its
        // parent's content box, which the centred, content-sized column of
        // the fixed ground does not have.
        row!(
            "toolbar.rs",
            "toolbar",
            toolbar().child(openapp_widgets::text("Tool"))
        ),
        row!("sidebar.rs", "sidebar", sidebar(text("side"))),
        row!(
            "splitter.rs",
            "splitter_two",
            Splitter::new_boxed(vec![
                (text("leading")).into_boxed_widget(),
                (text("trailing")).into_boxed_widget()
            ])
        ),
        row!(
            "splitter.rs",
            "splitter",
            splitter(vec![text("a"), text("b")])
        ),
        row!(
            "selectable_row.rs",
            "selectable_row",
            selectable_row(text("row"))
        ),
        row!(
            "container.rs",
            "container",
            container().body(text("in a container"))
        ),
        row!("row.rs", "row", row().child(text("in a row"))),
        row!("column.rs", "column", column().child(text("in a column"))),
        row!(
            "menu_button.rs",
            "menu_button",
            menu_button(MenuDef::new("File", vec![]))
        ),
        row!(
            "split_button.rs",
            "split_button",
            split_button(Signal::new(false), MenuDef::new("More", vec![]))
        ),
        row!(
            "about_dialog.rs",
            "about_dialog",
            about_dialog(Signal::new(true))
        ),
        row!(
            "dialog.rs",
            "modal_dialog",
            modal_dialog(Signal::new(true), text("body"))
        ),
        row!(
            "chart/pie.rs",
            "pie_chart",
            openapp_widgets::pie_chart(vec![("A", 1.0), ("B", 2.0)])
        ),
        row!(
            "chart/scatter.rs",
            "scatter_chart",
            openapp_widgets::scatter_chart(vec![(1.0, 1.0), (2.0, 3.0)])
        ),
    ]
}

/// Census files that read the theme but mount no look of their own in a row,
/// each with the reason (the roster arm closes both ways over this and the
/// rows).
const NO_ROW: &[(&str, &str)] = &[
    ("editor/paint.rs", "shared content/caret painter of the text_field, text_area, rich_text_field and rich_text_area rows; conf_w5105a_start_follows_the_window validates each actual Renderable::paint delegation"),
    ("popup_viewport.rs", "shared popup geometry derives row metrics from the app theme; the Combobox and Dropdown rows exercise its two mounted callers"),
    ("typography.rs", "shared typography resolver: the editor and picker rows exercise its theme recipes"),
    ("field_chrome.rs", "paint helper of the field rows (text_field, number_field, combobox)"),
    ("canvas_editor.rs", "label painter of the canvas editors: the timeline_view and node_graph rows exercise it"),
    ("menu_chrome.rs", "paint helper of the menu surfaces (menu_button's and split_button's menus)"),
    ("popup_panel.rs", "paint helper of the popup surfaces"),
    // w6-05b2-ii: `pseudo_state_paint.rs` reads no theme any more — its
    // row-ink cascade (`row_ink_style`, `with_row_ink`) is gone.
    ("menu_bar.rs", "the app menu bar overlay painter: no widget of its own"),
    ("toast.rs", "a queue, not a widget: its surface is notification_banner's row"),
    ("scroll.rs", "the viewport has no stock look: it paints only a declared surface, whose theme-colour tokens resolve against the painting theme (behav_51 behav_h2_lane6_binding_and_surface paints a declared background)"),
    ("tooltip.rs", "a hover overlay: shown only under a held pointer, not a mounted look"),
    ("chart/interact.rs", "the chart's hover / focus / selection overlay: shown only under the pointer, the keyboard cursor or a selection, not a mounted look"),
    ("menu_widget.rs", "the open menu of menu_button / split_button: shown only while open"),
    ("command_palette.rs", "an overlay opened by a shortcut: shown only while open"),
    ("find_bar.rs", "an overlay surfaced by Cmd+F over a findable: shown only while open"),
    ("form_dialog.rs", "modal_dialog's form variant: modal_dialog's row"),
    ("image.rs", "its look is the image it shows; the theme only feeds its placeholder"),
    ("list_view.rs", "needs a model and a row view"),
    ("tree/widget.rs", "needs a tree model and a cell view"),
    ("table_view.rs", "needs a table model"),
    ("column_view.rs", "needs a tree model and a cell view"),
    ("virtual_list/widget.rs", "needs a list model and a row view"),
    ("sheet_view.rs", "needs a grid model"),
    ("sheet_view/sheet_overflow.rs", "SheetView paint helper over the same native grid model/theme owner; covered by sheet text overflow and header/style native witnesses"),
    ("code_area.rs", "needs a code model"),
    ("reorderable_column.rs", "needs items, a key and a view"),
]
;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect x="2" y="2" width="12" height="12"/></svg>"#;

/// Every production source file of the widgets crate that resolves a look
/// from the theme (`app_theme()` or `ctx.theme`).
fn census() -> BTreeSet<String> {
    fn walk(dir: &PathBuf, root: &PathBuf, out: &mut BTreeSet<String>) {
        for e in std::fs::read_dir(dir).expect("src dir") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "rs") && !rda_source::is_inlined_module(&p)
            {
                let text = rda_source::read_to_string(&p).expect("source");
                let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
                let code: String = lexed
                    .without_comments()
                    .lines()
                    .collect::<Vec<_>>()
                    .join("\n");
                if code.contains("app_theme()") || code.contains("ctx.theme") {
                    out.insert(
                        p.strip_prefix(root)
                            .expect("under src")
                            .to_string_lossy()
                            .replace('\\', "/"),
                    );
                }
            }
        }
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = BTreeSet::new();
    walk(&root, &root, &mut out);
    out
}

/// The system's appearance, captured from the appearance observer.
type SystemSignals = Rc<RefCell<Vec<Signal<Theme>>>>;

fn capture_system_signals() -> SystemSignals {
    let signals: SystemSignals = Default::default();
    let hook = signals.clone();
    register_appearance_observer_hook(Box::new(move |s| hook.borrow_mut().push(s)));
    signals
}

/// The process setup every leg runs first: the text model registry and the
/// OS-independent test font.
pub(super) fn setup() {
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
}

fn mount(build: Build, scope: Option<Signal<ThemeSpec>>) -> HeadlessHarness<WidgetApp> {
    let mut app = WidgetApp::new_once(move || match scope {
        Some(spec) => WidgetApp::root(stack().child(with_theme(spec, build()))),
        None => WidgetApp::root(stack().child(build())),
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5131"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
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
    h
}

fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count()
}

/// The fresh render of `build` in the system look `host`.
fn fresh(build: Build, host: &Theme) -> Vec<u8> {
    let _g = force_system_theme_for_test(host.clone());
    mount(build, None).framebuffer_rgba()
}

/// The frame the live gate wakes for after `flip`: the flip, the frame's flush
/// (`about_to_wait`), then ONE tick.
fn woken_frame(h: &mut HeadlessHarness<WidgetApp>, flip: impl FnOnce()) -> Vec<u8> {
    flip();
    let _ = h.app_mut().about_to_wait();
    let _ = h.tick();
    h.framebuffer_rgba()
}

/// Each row in `from`, the system flipped to `to`: the woken frame against a
/// fresh mount in `to`.
fn system_flip_failures(from: &Theme, to: &Theme, dir: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for r in roster().into_iter().filter(|r| !is_modal_overlay(r.name)) {
        if NO_OWN_THEME_PIXEL.iter().any(|(n, _)| *n == r.name) {
            continue;
        }
        // Precondition on a FIXED ground (w5-138): the widget's OWN look
        // differs. A difference met only through the window's ground showing
        // through would make the row vacuous.
        if differing(&grounded(r.build, from, None), &grounded(r.build, to, None)) == 0 {
            failures.push(format!(
                "{} ({dir}): precondition — its own looks do not differ on a fixed ground (list it in NO_OWN_THEME_PIXEL)",
                r.name
            ));
            continue;
        }
        let target = fresh(r.build, to);
        let _g = force_system_theme_for_test(from.clone());
        let signals = capture_system_signals();
        let mut h = mount(r.build, None);
        let to = to.clone();
        let frame = woken_frame(&mut h, move || {
            for s in signals.borrow().iter() {
                s.set(to.clone());
            }
        });
        let n = differing(&frame, &target);
        if n != 0 {
            failures.push(format!(
                "{} ({dir}): the woken frame differs from a fresh mount by {n} px",
                r.name
            ));
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=every widget that resolves a look from the theme, mounted alone in a window that follows the system, shows the new look in the ONE frame a system appearance change (the observer's signal) wakes, dark → light and light → dark, equal to a fresh mount in the new look; precondition per row: its OWN dark and light looks differ on a fixed ground (w5-138; rows with no own theme pixel are listed in NO_OWN_THEME_PIXEL)
#[test]
fn a_system_theme_change_reaches_every_look_in_the_frame_it_wakes() {
    on_main(|| {
        setup();
        let mut failures = system_flip_failures(&Theme::dark(), &Theme::light(), "dark → light");
        failures.extend(system_flip_failures(
            &Theme::light(),
            &Theme::dark(),
            "light → dark",
        ));
        assert!(
            failures.is_empty(),
            "[w5-131] a system theme change leaves looks stale:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=a system appearance change wakes the window through the frame's flush: right after the observer's write the window owes no frame yet, after about_to_wait (the live loop's flush) it does — a window idle when the system switches repaints by itself
#[test]
fn a_system_theme_change_wakes_its_window_through_the_flush() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::dark());
        let signals = capture_system_signals();
        let mut h = mount(roster()[0].build, None);
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "precondition: the settled window owes no frame"
        );
        for s in signals.borrow().iter() {
            s.set(Theme::light());
        }
        let right_after = h.app().window_needs_redraw(WindowId::MAIN);
        let _ = h.app_mut().about_to_wait();
        let after_flush = h.app().window_needs_redraw(WindowId::MAIN);
        assert!(
            !right_after && after_flush,
            "[w5-131] the system flip's wake: right after the write {right_after} (expected false), after about_to_wait {after_flush} (expected true)"
        );
    });
}

/// Roster widgets that are modal overlays: a theme change does not reach their
/// look (w5-139, the RED `a_theme_change_reaches_a_modal_overlays_look`). The
/// three flip legs leave them out.
const MODAL_OVERLAYS: &[(&str, &str)] = &[
    ("about_dialog", "the modal overlay's look (w5-139)"),
    ("modal_dialog", "the modal overlay's look (w5-139)"),
];

fn is_modal_overlay(name: &str) -> bool {
    MODAL_OVERLAYS.iter().any(|(n, _)| *n == name)
}

/// Roster widgets that paint NO theme-dependent pixel of their own — on a
/// fixed ground their dark and light looks are identical; the window's ground
/// showing through is all that differs (measured by w5-138). A scope, which
/// paints no ground, cannot change their look, so the scope guard leaves them
/// out and `every_roster_look_follows_its_scope` holds the list to its reason.
const NO_OWN_THEME_PIXEL: &[(&str, &str)] = &[
    ("avatar", "its disc is keyed on the initials and its ink is on_primary in both themes: no theme-dependent pixel of its own (w5-138)"),
    ("color_picker", "its gradient and swatch are the colour it edits: no theme-dependent pixel of its own in this fixture (w5-138)"),
];

/// The widget on a FIXED ground that fills the window (a background that never
/// follows the theme), in the system look `host`, optionally inside a scope:
/// what differs between two such renders is the widget's OWN pixels.
pub(super) fn grounded(build: Build, host: &Theme, scope: Option<ThemeSpec>) -> Vec<u8> {
    use openapp_widget::{Sizable as _, Styled as _};
    let _g = force_system_theme_for_test(host.clone());
    let mut app = WidgetApp::new_once(move || {
        let ground = || {
            container()
                .width(VIEWPORT.width)
                .height(VIEWPORT.height)
                .background(openapp_paint::Paint::Solid(openapp_paint::Color::rgb(
                    0x7E, 0x7E, 0x7E,
                )))
                .align(openapp_geo::Alignment::Center)
                .body(column().child_boxed(build()))
        };
        match scope.clone() {
            Some(spec) => WidgetApp::root(with_theme(Signal::new(spec), ground())),
            None => WidgetApp::root(ground()),
        }
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5131-ground"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEWPORT;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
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
    h.framebuffer_rgba()
}

fn scoped(build: Build, spec: ThemeSpec) -> Vec<u8> {
    mount(build, Some(Signal::new(spec))).framebuffer_rgba()
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=mechanism-witness; mechanism=every roster widget whose look follows its scope, inside a theme scope whose spec flips dark → light in a window whose own theme stays dark, shows the new look in the ONE woken frame, equal to a fresh mount inside a light scope; precondition per row: the two scoped looks differ
#[test]
fn a_theme_scope_change_reaches_every_look_in_the_frame_it_wakes() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::dark());
        let mut failures = Vec::new();
        for r in roster() {
            if NO_OWN_THEME_PIXEL.iter().any(|(n, _)| *n == r.name) || is_modal_overlay(r.name) {
                continue;
            }
            let target = scoped(r.build, ThemeSpec::light());
            let origin = scoped(r.build, ThemeSpec::dark());
            if differing(&origin, &target) == 0 {
                failures.push(format!(
                    "{}: precondition — its two scoped looks do not differ",
                    r.name
                ));
                continue;
            }
            let spec = Signal::new(ThemeSpec::dark());
            let mut h = mount(r.build, Some(spec.clone()));
            let frame = woken_frame(&mut h, move || spec.set(ThemeSpec::light()));
            let n = differing(&frame, &target);
            if n != 0 {
                failures.push(format!(
                    "{}: the woken frame differs from a fresh mount by {n} px",
                    r.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-131] a theme scope change leaves looks stale:\n{}",
            failures.join("\n")
        );
    });
}

// The leg asks about the widget's OWN pixels on a fixed ground: the window's
// ground showing through is not the widget's look.
// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=mechanism-witness; mechanism=every roster widget whose OWN look (on a fixed ground that never follows the theme) differs between a dark and a light system theme also differs between a dark and a light theme scope; a widget whose own look does not differ is listed in NO_OWN_THEME_PIXEL with its reason, and the list holds only such widgets
#[test]
fn every_roster_look_follows_its_scope() {
    on_main(|| {
        setup();
        let mut failures = Vec::new();
        for r in roster().into_iter().filter(|r| !is_modal_overlay(r.name)) {
            let own_differs = differing(
                &grounded(r.build, &Theme::dark(), None),
                &grounded(r.build, &Theme::light(), None),
            ) != 0;
            let listed = NO_OWN_THEME_PIXEL.iter().any(|(n, _)| *n == r.name);
            if !own_differs {
                if !listed {
                    failures.push(format!(
                        "{} ({}): on a fixed ground its dark and light looks are identical — list it in NO_OWN_THEME_PIXEL with its reason",
                        r.name, r.file
                    ));
                }
                continue;
            }
            if listed {
                failures.push(format!("{} ({}): listed in NO_OWN_THEME_PIXEL, but its own look now differs with the theme — drop the entry", r.name, r.file));
            }
            let scope_differs = differing(
                &grounded(r.build, &Theme::dark(), Some(ThemeSpec::dark())),
                &grounded(r.build, &Theme::dark(), Some(ThemeSpec::light())),
            ) != 0;
            if !scope_differs {
                failures.push(format!(
                    "{} ({}): its own look differs with the system theme but is the same inside a dark and a light scope — it reads the window's theme outside the cascade",
                    r.name, r.file
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-131 → w5-138] a roster widget ignores its theme scope:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=every roster widget, in a light and in a dark window, shows the increase-contrast look in the ONE frame the system's accessibility preference wakes, equal to a fresh mount with the preference on; precondition per row: its OWN look on a fixed ground changes with the preference in at least one host (w5-138; CONTRAST_UNCHANGED otherwise)
#[test]
fn an_increase_contrast_change_reaches_every_look_in_the_frame_it_wakes() {
    on_main(|| {
        setup();
        let prefs = AccessibilityPreferences::signal();
        let off = prefs.peek();
        let mut on = off;
        on.increase_contrast = true;
        let mut failures = Vec::new();
        for r in roster().into_iter().filter(|r| !is_modal_overlay(r.name)) {
            if NO_OWN_THEME_PIXEL.iter().any(|(n, _)| *n == r.name) {
                continue;
            }
            let mut differs_somewhere = false;
            for host in [Theme::light(), Theme::dark()] {
                // Precondition on a FIXED ground (w5-138): the widget's OWN
                // look changes with increase-contrast in this host.
                AccessibilityPreferences::set_system_for_test(on);
                let own_on = grounded(r.build, &host, None);
                AccessibilityPreferences::set_system_for_test(off);
                let own_off = grounded(r.build, &host, None);
                if differing(&own_off, &own_on) == 0 {
                    continue;
                }
                differs_somewhere = true;
                let _g = force_system_theme_for_test(host.clone());
                AccessibilityPreferences::set_system_for_test(on);
                let target = mount(r.build, None).framebuffer_rgba();
                AccessibilityPreferences::set_system_for_test(off);
                let mut h = mount(r.build, None);
                let value = on;
                let frame = woken_frame(&mut h, move || {
                    AccessibilityPreferences::set_system_for_test(value)
                });
                AccessibilityPreferences::set_system_for_test(off);
                let n = differing(&frame, &target);
                if n != 0 {
                    let look = if host.is_dark() { "dark" } else { "light" };
                    failures.push(format!(
                        "{} ({look}): the woken frame differs from a fresh mount by {n} px",
                        r.name
                    ));
                }
            }
            let listed = CONTRAST_UNCHANGED.iter().any(|(n, _)| *n == r.name);
            if !differs_somewhere && !listed {
                failures.push(format!(
                    "{}: precondition — its own look (on a fixed ground) does not change with increase-contrast in either host (list it in CONTRAST_UNCHANGED)",
                    r.name
                ));
            }
            if differs_somewhere && listed {
                failures.push(format!("{}: listed in CONTRAST_UNCHANGED, but its own look now changes with increase-contrast — drop the entry", r.name));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-131] an increase-contrast change leaves looks stale:\n{}",
            failures.join("\n")
        );
    });
}

/// Roster widgets whose OWN look (on a fixed ground) increase-contrast does
/// not change in either host, with the measured reason; a listed row whose
/// look starts to change fails.
/// The measured reason every entry below shares (w5-138 follow-up): on a fixed
/// ground its own pixels are identical with increase-contrast on and off, in the
/// light host and in the dark host — the roles it reads already sit at the
/// poles or are not among those increase-contrast adapts (`Theme::
/// adapted_for_accessibility`); only the window's ground used to change.
const SAME_UNDER_CONTRAST: &str = "its own look is identical with increase-contrast on and off in both hosts (measured on a fixed ground)";

const CONTRAST_UNCHANGED: &[(&str, &str)] = &[
    ("text", SAME_UNDER_CONTRAST),
    // Chart heat lane B: a pie paints the chart palette (validated ≥ 3:1 per
    // mode, not among the roles increase-contrast adapts) and its labels in
    // `on_background`, already at the pole.
    ("pie_chart", SAME_UNDER_CONTRAST),
    ("chip", SAME_UNDER_CONTRAST),
    ("chip_group", SAME_UNDER_CONTRAST),
    ("icon", SAME_UNDER_CONTRAST),
    ("lcd_display", SAME_UNDER_CONTRAST),
    ("splitter_two", SAME_UNDER_CONTRAST),
    ("splitter", SAME_UNDER_CONTRAST),
    ("selectable_row", SAME_UNDER_CONTRAST),
    ("container", SAME_UNDER_CONTRAST),
    ("row", SAME_UNDER_CONTRAST),
    ("column", SAME_UNDER_CONTRAST),
];

/// The single composite of the current state (w5-139): one frame of
/// whole-window damage in the same harness — the frame clears the whole
/// surface, walks the tree and composites each overlay ONCE.
fn composite(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    assert!(
        rt.mark_root_paint_dirty_window_scoped(),
        "the single composite needs a root"
    );
    let _ = h.tick();
    h.framebuffer_rgba()
}

// The reference is the SINGLE COMPOSITE of the woken state in the same harness
// (a fresh mount's idle frames re-composite the overlay over its own pixels),
// and an idle-stability line joins the flips.
// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=a modal overlay (about_dialog, modal_dialog) shows, in the ONE frame a system flip, a theme-scope flip or an increase-contrast flip wakes, the look of that state's single composite (one whole-window-damage frame), and an idle frame with it open equals its single composite (w5-139: the overlay composites over a fresh copy of the store)
#[test]
fn a_theme_change_reaches_a_modal_overlays_look() {
    on_main(|| {
        setup();
        let prefs = AccessibilityPreferences::signal();
        let off = prefs.peek();
        let mut on = off;
        on.increase_contrast = true;
        let mut failures = Vec::new();
        for r in roster().into_iter().filter(|r| is_modal_overlay(r.name)) {
            for (from, to, dir) in [
                (Theme::dark(), Theme::light(), "system dark → light"),
                (Theme::light(), Theme::dark(), "system light → dark"),
            ] {
                let _g = force_system_theme_for_test(from);
                let signals = capture_system_signals();
                let mut h = mount(r.build, None);
                let frame = woken_frame(&mut h, move || {
                    for s in signals.borrow().iter() {
                        s.set(to.clone());
                    }
                });
                let n = differing(&frame, &composite(&mut h));
                if n != 0 {
                    failures.push(format!(
                        "{} ({dir}): the woken frame differs from its single composite by {n} px",
                        r.name
                    ));
                }
            }
            {
                let _g = force_system_theme_for_test(Theme::dark());
                let spec = Signal::new(ThemeSpec::dark());
                let mut h = mount(r.build, Some(spec.clone()));
                let frame = woken_frame(&mut h, move || spec.set(ThemeSpec::light()));
                let n = differing(&frame, &composite(&mut h));
                if n != 0 {
                    failures.push(format!("{} (scope dark → light): the woken frame differs from its single composite by {n} px", r.name));
                }
            }
            {
                let _g = force_system_theme_for_test(Theme::light());
                let mut h = mount(r.build, None);
                let value = on;
                let frame = woken_frame(&mut h, move || {
                    AccessibilityPreferences::set_system_for_test(value)
                });
                let n = differing(&frame, &composite(&mut h));
                AccessibilityPreferences::set_system_for_test(off);
                if n != 0 {
                    failures.push(format!("{} (increase-contrast, light): the woken frame differs from its single composite by {n} px", r.name));
                }
            }
            {
                let _g = force_system_theme_for_test(Theme::light());
                let mut h = mount(r.build, None);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let idle = h.framebuffer_rgba();
                let n = differing(&idle, &composite(&mut h));
                if n != 0 {
                    failures.push(format!("{} (idle, light): after idle frames the frame differs from its single composite by {n} px", r.name));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-131 → w5-139] a theme change does not reach a modal overlay's look:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=mechanism-witness; mechanism=a system theme whose type scale differs (a layout-affecting delta) relays the text out in the ONE woken frame, equal to a fresh mount under that theme; precondition: the two renders differ
#[test]
fn a_type_scale_change_at_the_window_relays_out_in_the_frame_it_wakes() {
    on_main(|| {
        setup();
        let build: Build = || {
            Box::new(
                column()
                    .child(text("A label that grows"))
                    .child(button("Press")),
            )
        };
        let mut large = Theme::light();
        large.type_scale.body *= 1.5;
        large.type_scale.small *= 1.5;
        large.type_scale.title *= 1.5;
        let target = fresh(build, &large);
        let origin = fresh(build, &Theme::light());
        assert_ne!(
            differing(&origin, &target),
            0,
            "precondition: the two type scales render differently"
        );
        let _g = force_system_theme_for_test(Theme::light());
        let signals = capture_system_signals();
        let mut h = mount(build, None);
        let frame = woken_frame(&mut h, move || {
            for s in signals.borrow().iter() {
                s.set(large.clone());
            }
        });
        let n = differing(&frame, &target);
        assert_eq!(n, 0, "[w5-131] a type-scale change at the window: the woken frame differs from a fresh mount by {n} px");
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=mechanism-witness; mechanism=a frame WITHOUT a theme change prepares no geometry: the preparation gate skips (the steady state is unchanged); precondition: the same window's flip frame does prepare — RED on the base THROUGH that precondition (the flip frame prepared 0 nodes: the defect itself)
#[test]
fn a_frame_without_a_theme_change_prepares_nothing() {
    on_main(|| {
        setup();
        use openapp_widget::geometry_discovery_probe::{capture, Mode};
        let _g = force_system_theme_for_test(Theme::dark());
        let signals = capture_system_signals();
        let mut h = mount(roster()[1].build, None);
        let (_, idle) = capture(Mode::Counts, || {
            let _ = h.tick();
        });
        let (_, flip) = capture(Mode::Counts, || {
            for s in signals.borrow().iter() {
                s.set(Theme::light());
            }
            let _ = h.app_mut().about_to_wait();
            let _ = h.tick();
        });
        assert!(
            flip.work.preparations > 0,
            "precondition: the flip frame prepares geometry (preparations {})",
            flip.work.preparations
        );
        assert!(
            idle.work.preparations == 0 && idle.work.gate_skips > 0,
            "[w5-131] a frame without a flip: preparations {} (expected 0), gate skips {} (expected > 0)",
            idle.work.preparations,
            idle.work.gate_skips
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L1; kind=source-presence; mechanism=the roster is the census: every widgets source file that resolves a look from the theme has a row or a named reason, and every row and reason names a census file
#[test]
fn the_roster_is_the_census_of_theme_readers() {
    let census = census();
    let rows: BTreeSet<&str> = roster().iter().map(|r| r.file).collect();
    let reasons: BTreeSet<&str> = NO_ROW.iter().map(|(f, _)| *f).collect();
    let mut failures = Vec::new();
    for f in &census {
        if !rows.contains(f.as_str()) && !reasons.contains(f.as_str()) {
            failures.push(format!("{f}: reads the theme but has no row and no reason"));
        }
    }
    for f in rows.iter().chain(reasons.iter()) {
        if !census.contains(*f) {
            failures.push(format!(
                "{f}: a row or reason names a file that reads no theme"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-131] the theme-reader roster and the census disagree:\n{}",
        failures.join("\n")
    );
}
