//! **w5-139 — an overlay is never composited over its own earlier pixels.**
//!
//! Measured on `bb9a521d1`: the pixels an open overlay gets wrong sit only on
//! its ANTI-ALIASED RIM — the rounded corners and 1-px edges of a dialog card
//! or a popup panel. `Runtime::paint` repaints the overlay passes on every
//! frame, also on an idle-skip frame and outside a partial frame's damage
//! clip, over the RETAINED surface ("each overlay self-backgrounds → painting
//! over its own previous pixels is idempotent"). At an anti-aliased edge that
//! premise is false: a rim pixel of coverage `a` becomes `a·card + (1−a)·prev`
//! with `prev` last frame's already-blended pixel, not the ground — the rim
//! converges toward the card over a few frames. With partial repaint off
//! (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0`) every leg here is 0 px.
//!
//! **The reference is the SINGLE COMPOSITE of the state**: the same harness,
//! one frame of whole-window damage (the root marked paint-dirty, so the frame
//! clears the whole surface, walks the tree and composites each overlay once).
//! A fresh mount after a few frames is NOT a reference — its rims already
//! accumulated. `a_whole_window_frame_is_a_fixed_point` guards the reference.
//!
//! The roster is every overlay that can be open during a theme flip, each its
//! own row: the shared overlay openers of the style lanes
//! (`style_support::overlay::overlay_cases`) plus the modal rows, closed both
//! ways against the census of overlay mount sites in widgets source
//! (`the_roster_is_the_census_of_overlay_mount_sites`).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::{Alignment, Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::event::{Key, Modifiers};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::{
    force_system_theme_for_test, register_appearance_observer_hook,
};
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_text::EditHistory;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::*;

use crate::common::on_main;
use crate::style_support::overlay::{self as lane, overlay_cases};
use crate::style_support::roster::{FRAME, INSET};

const WIN: Size = lane::WIN;
/// The fixed ground behind every row (the style lanes' backdrop).
const GROUND: Color = Color::rgb(0x7E, 0x7E, 0x7E);

type Build = fn() -> Box<dyn Widget>;
type Open = fn(&mut HeadlessHarness<WidgetApp>, Rect);

/// One overlay, opened as a user opens it.
#[derive(Clone)]
pub(super) struct Row {
    pub(super) name: &'static str,
    /// The widgets source file that mounts it (the census key).
    file: &'static str,
    pub(super) type_name: &'static str,
    build: Build,
    customize: fn(WidgetApp) -> WidgetApp,
    pub(super) open: Opener,
    /// A trigger row's proof that it opened: its popup is on the popup stack.
    pub(super) mounted_popup: bool,
    /// ... or its window-level overlay announces this label.
    announcement: Option<&'static str>,
}

/// How a row's overlay opens.
#[derive(Clone, Copy)]
pub(super) enum Opener {
    /// The shared lane opener, on the trigger found by type name.
    Trigger(Open),
    /// Open at mount (a modal whose visibility Signal starts `true`), then
    /// this step (e.g. focus a field inside it).
    AtMount(Option<fn(&mut HeadlessHarness<WidgetApp>)>),
}

/// Census key of a shared overlay case.
fn file_of(case: &str) -> &'static str {
    match case {
        "Dropdown" => "dropdown.rs",
        "Combobox" => "combobox.rs",
        "FontPicker" => "font_picker.rs",
        "MenuButton" | "SplitButton" => "menu_button.rs",
        "DatePicker" | "DateTimePicker" => "date_picker.rs",
        "ColorWell" => "color_picker.rs",
        // A text field's / area's context menu is a `Menu` mounted as a popup.
        "TextField" | "TextArea" => "menu_widget.rs",
        "Tooltip (Button::tooltip)" => "tooltip.rs",
        "FindBar (Cmd+F over a TextArea)" => "find_bar.rs",
        "Toast (toast(..))" => "toast.rs",
        other => panic!(
            "w5-139: shared overlay case {other:?} has no census key — name its mount site here"
        ),
    }
}

struct NoFields;

impl FormFields for NoFields {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        vec![]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

pub(super) fn rows() -> Vec<Row> {
    let mut v: Vec<Row> = overlay_cases()
        .into_iter()
        .map(|c| Row {
            name: c.name,
            file: file_of(c.name),
            type_name: c.type_name,
            build: c.build,
            customize: c.customize,
            open: Opener::Trigger(c.open),
            mounted_popup: c.mounted_popup,
            announcement: c.announcement,
        })
        .collect();
    v.push(Row {
        name: "ModalDialog",
        file: "dialog.rs",
        type_name: "ModalDialog",
        build: || {
            Box::new(
                modal_dialog(Signal::new(true), text("Delete this item?")).action(button("OK")),
            )
        },
        customize: |app| app,
        open: Opener::AtMount(None),
        mounted_popup: false,
        announcement: None,
    });
    v.push(Row {
        name: "AboutDialog",
        file: "about_dialog.rs",
        type_name: "AboutDialog",
        build: || Box::new(about_dialog(Signal::new(true))),
        customize: |app| app,
        open: Opener::AtMount(None),
        mounted_popup: false,
        announcement: None,
    });
    v.push(Row {
        name: "FormDialog",
        file: "form_dialog.rs",
        type_name: "FormDialog",
        build: || Box::new(form_dialog(Signal::new(true), NoFields)),
        customize: |app| app,
        open: Opener::AtMount(None),
        mounted_popup: false,
        announcement: None,
    });
    v.push(Row {
        name: "CommandPalette",
        file: "command_palette.rs",
        type_name: "CommandPalette",
        build: || Box::new(command_palette::<String>(Signal::new(true))),
        customize: |app| app,
        open: Opener::AtMount(None),
        mounted_popup: false,
        announcement: None,
    });
    v
}

/// Census files with no row yet, each with its reason.
const NO_ROW: &[(&str, &str)] = &[
    ("correction_menu.rs", "the shared Button/editor point presenter; TextField/TextArea roster rows exercise its context body, while spell-correction actions require their own misspelling fixture"),
    ("sheet_view.rs", "its grid cell editor opens on a cell edit (needs a sheet model fixture)"),
    ("sheet_view/sheet_context.rs", "delegates addressed menu data to the stock context popup, whose Menu surface is the existing overlay owner; sheet_context native witnesses cover selection, dismiss and focus"),
];

fn mounts_overlay(body: &str) -> bool {
    let lexed = xtask::walk::lex(body).expect("overlay census source must lex");
    let code: String = lexed
        .code()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    [
        ".mount_popup(",
        ".present_context_popup(",
        ".push_popup(",
        ".push_dialog(",
        "Overlayfor",
        "implFindBarOverlayfor",
        "implopenapp_widget::FindBarOverlayfor",
        "grid_cell_editor::",
    ]
    .iter()
    .any(|needle| code.contains(needle))
}

#[test]
fn overlay_mount_census_recognizes_the_typed_point_door_and_ignores_text() {
    for body in [
        "ctx.mount_popup(body);",
        "ctx . present_context_popup (request);",
        "runtime.present_context_popup(request, origin);",
        "runtime.push_popup(body, origin);",
        "impl Overlay for Panel {}",
    ] {
        assert!(mounts_overlay(body), "actual overlay declaration: {body}");
    }
    for body in [
        "// ctx.present_context_popup(request);",
        "/* runtime.push_popup(body, origin); */",
        r#"let text=".present_context_popup(";"#,
        r###"let text=r##".mount_popup("##;"###,
        "ctx.present_popup(request);",
        "fn present_context_popup(request: Request) {}",
    ] {
        assert!(
            !mounts_overlay(body),
            "text or unrelated declaration: {body}"
        );
    }
}

/// The census: every widgets source file that mounts an overlay.
fn census() -> BTreeSet<String> {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = BTreeSet::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read widgets src") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let body = std::fs::read_to_string(&path).expect("read source");
            if mounts_overlay(&body) {
                let rel = path
                    .strip_prefix(&src)
                    .expect("under src")
                    .to_string_lossy()
                    .replace('\\', "/");
                found.insert(rel);
            }
        }
    }
    found
}

pub(super) fn setup() {
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    // Without the findable registry the find bar mounts an invisible
    // whole-window popup (card w5-148), and its row would pass vacuously.
}

/// The style lanes' frame (so the shared openers find their trigger), with
/// the window following the SYSTEM appearance, optionally inside a scope.
pub(super) fn mount(row: &Row, scope: Option<Signal<ThemeSpec>>) -> HeadlessHarness<WidgetApp> {
    let build = row.build;
    let app = WidgetApp::new(move || {
        let framed = container()
            .width(FRAME.width)
            .height(FRAME.height)
            .background(Paint::Solid(GROUND))
            .align(Alignment::TopLeft)
            .body(
                column()
                    .width(FRAME.width)
                    .height(FRAME.height)
                    .child_boxed(build()),
            );
        let page = column()
            .child(spacer_of(INSET))
            .child(openapp_widgets::row().child(spacer_of(INSET)).child(framed))
            .child(spacer_of(48.0));
        // The scope wraps the whole page: its box is the window, so a scope
        // flip's damage covers everything inside it.
        match scope.clone() {
            Some(spec) => WidgetApp::root(with_theme(spec, page)),
            None => WidgetApp::root(page),
        }
    })
    .with_find_bar(openapp_widgets::find_bar_surface);
    // The window is created as the platform creates it, so it follows the
    // system appearance (and the accessibility preferences) through its theme
    // subscription.
    let mut app = (row.customize)(app);
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5139"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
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
    match row.open {
        Opener::Trigger(open) => {
            let r = lane::locate(&h, row.type_name)
                .unwrap_or_else(|| panic!("{}: trigger did not mount", row.name));
            open(&mut h, r);
            // Precondition: the row's overlay is really open.
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            if row.mounted_popup {
                assert!(
                    rt.popup_stack_depth() > 0,
                    "{}: precondition — its popup did not open",
                    row.name
                );
            }
            if let Some(label) = row.announcement {
                assert!(
                    rt.publish_full_ax_tree()
                        .into_accesskit()
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(label)),
                    "{}: precondition — its overlay did not show",
                    row.name
                );
            }
        }
        Opener::AtMount(Some(step)) => step(&mut h),
        Opener::AtMount(None) => {}
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

pub(super) fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count()
}

/// The single composite of the current state: one frame of whole-window damage.
fn composite(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    let marked = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .mark_root_paint_dirty_window_scoped();
    assert!(marked, "the single composite needs a root");
    let _ = h.tick();
    h.framebuffer_rgba()
}

/// The frame the live gate wakes for after `flip`: the flip, the frame's
/// flush (`about_to_wait`), then ONE tick.
fn woken_frame(h: &mut HeadlessHarness<WidgetApp>, flip: impl FnOnce()) -> Vec<u8> {
    flip();
    let _ = h.app_mut().about_to_wait();
    let _ = h.tick();
    h.framebuffer_rgba()
}

type SystemSignals = Rc<RefCell<Vec<Signal<Theme>>>>;

fn capture_system_signals() -> SystemSignals {
    let signals: SystemSignals = Default::default();
    let hook = signals.clone();
    register_appearance_observer_hook(Box::new(move |s| hook.borrow_mut().push(s)));
    signals
}

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=mechanism-witness; mechanism=the single-composite reference is a fixed point: for every roster overlay, open, two frames of whole-window damage in a row are pixel-equal (guards the reference every other leg compares against)
#[test]
fn a_whole_window_frame_is_a_fixed_point() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::light());
        let mut failures = Vec::new();
        for r in rows() {
            let mut h = mount(&r, None);
            let first = composite(&mut h);
            let second = composite(&mut h);
            let n = differing(&first, &second);
            if n != 0 {
                failures.push(format!(
                    "{}: two whole-window frames differ by {n} px",
                    r.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139] the single composite is not a fixed point:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=mechanism-witness; mechanism=an overlay that stays open with nothing changing keeps the look of its single composite: after idle frames, every roster overlay's frame equals one frame of whole-window damage of the same state (no rim composited over its own earlier pixels)
#[test]
fn an_idle_frame_with_an_overlay_open_equals_its_single_composite() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::light());
        let mut failures = Vec::new();
        for r in rows() {
            let mut h = mount(&r, None);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let idle = h.framebuffer_rgba();
            let reference = composite(&mut h);
            let n = differing(&idle, &reference);
            if n != 0 {
                failures.push(format!(
                    "{}: after idle frames the frame differs from its single composite by {n} px",
                    r.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139] an open overlay drifts from its single composite:\n{}",
            failures.join("\n")
        );
    });
}

fn system_flip_failures(from: &Theme, to: &Theme, dir: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for r in rows() {
        let _g = force_system_theme_for_test(from.clone());
        let signals = capture_system_signals();
        let mut h = mount(&r, None);
        let before = composite(&mut h);
        let to = to.clone();
        let frame = woken_frame(&mut h, move || {
            for s in signals.borrow().iter() {
                s.set(to.clone());
            }
        });
        let reference = composite(&mut h);
        if differing(&before, &reference) == 0 {
            failures.push(format!(
                "{} ({dir}): precondition — its two looks do not differ",
                r.name
            ));
            continue;
        }
        let n = differing(&frame, &reference);
        if n != 0 {
            failures.push(format!(
                "{} ({dir}): the woken frame differs from its single composite by {n} px",
                r.name
            ));
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=mechanism-witness; mechanism=with each roster overlay open, a system appearance change (the observer's signal), dark → light and light → dark, shows in the ONE woken frame the look of that state's single composite; precondition per row: its two looks differ
#[test]
fn a_system_flip_reaches_an_open_overlays_look() {
    on_main(|| {
        setup();
        let mut failures =
            system_flip_failures(&Theme::dark(), &Theme::light(), "system dark → light");
        failures.extend(system_flip_failures(
            &Theme::light(),
            &Theme::dark(),
            "system light → dark",
        ));
        assert!(
            failures.is_empty(),
            "[w5-139] a system flip leaves an open overlay's look wrong:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=mechanism-witness; mechanism=with each roster overlay open inside a theme scope (window dark), the scope's flip dark → light shows in the ONE woken frame the look of that state's single composite; precondition per row: its two looks differ
#[test]
fn a_scope_flip_reaches_an_open_overlays_look() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::dark());
        let mut failures = Vec::new();
        for r in rows() {
            // Control: the same fixture with its overlay CLOSED (a trigger
            // row, not opened) — tells a stale overlay from a stale base.
            let closed = matches!(r.open, Opener::Trigger(_)).then(|| Row {
                open: Opener::AtMount(None),
                ..r.clone()
            });
            for (row, state) in [(Some(&r), "open"), (closed.as_ref(), "closed")] {
                let Some(row) = row else { continue };
                let spec = Signal::new(ThemeSpec::dark());
                let mut h = mount(row, Some(spec.clone()));
                let before = composite(&mut h);
                let frame = woken_frame(&mut h, move || spec.set(ThemeSpec::light()));
                let reference = composite(&mut h);
                if differing(&before, &reference) == 0 {
                    failures.push(format!("{} (scope dark → light, overlay {state}): precondition — its two looks do not differ", r.name));
                    continue;
                }
                let n = differing(&frame, &reference);
                if n != 0 {
                    failures.push(format!("{} (scope dark → light, overlay {state}): the woken frame differs from its single composite by {n} px", r.name));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139] a scope flip leaves an open overlay's look wrong:\n{}",
            failures.join("\n")
        );
    });
}

/// The shape the scope-flip finding needs: the scope placed in a `Row` next
/// to the inset spacer, so its box is SHORTER than the content it wraps.
fn mount_scope_in_a_row(row: &Row, spec: Signal<ThemeSpec>) -> HeadlessHarness<WidgetApp> {
    let build = row.build;
    let app = WidgetApp::new(move || {
        let framed = container()
            .width(FRAME.width)
            .height(FRAME.height)
            .background(Paint::Solid(GROUND))
            .align(Alignment::TopLeft)
            .body(
                column()
                    .width(FRAME.width)
                    .height(FRAME.height)
                    .child_boxed(build()),
            );
        WidgetApp::root(
            column()
                .child(spacer_of(INSET))
                .child(
                    openapp_widgets::row()
                        .child(spacer_of(INSET))
                        .child(with_theme(spec.clone(), framed)),
                )
                .child(spacer_of(48.0)),
        )
    })
    .with_find_bar(openapp_widgets::find_bar_surface);
    let mut app = (row.customize)(app);
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5139-row-scope"),
        &handle,
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        let __w606_mount_scale = 1.0;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 5;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

// SEAM-TEST-TAXONOMY: cell=THEME-SCOPE × L8; kind=finding; mechanism=a theme scope placed in a Row (its box shorter than the content it wraps) flips dark → light with NO overlay open (every trigger row closed): the ONE woken frame shows the look of the state's single composite; RED under partial repaint until w5-144 (green with OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0): the flip damaged only the scope's box, missing the content outside it; closed by the scope's descendant walk (DescendantReach::ThemeScope)
#[test]
fn a_scope_flip_reaches_content_outside_the_scopes_box() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::dark());
        let mut failures = Vec::new();
        for r in rows()
            .into_iter()
            .filter(|r| matches!(r.open, Opener::Trigger(_)))
        {
            let spec = Signal::new(ThemeSpec::dark());
            let mut h = mount_scope_in_a_row(&r, spec.clone());
            let before = composite(&mut h);
            let frame = woken_frame(&mut h, move || spec.set(ThemeSpec::light()));
            let reference = composite(&mut h);
            if differing(&before, &reference) == 0 {
                failures.push(format!(
                    "{} (scope in a row): precondition — its two looks do not differ",
                    r.name
                ));
                continue;
            }
            let n = differing(&frame, &reference);
            if n != 0 {
                failures.push(format!("{} (scope in a row): the woken frame differs from its single composite by {n} px", r.name));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139 → w5-144] a scope flip leaves content outside the scope's box stale:\n{}",
            failures.join("\n")
        );
    });
}

// The palette's focused search child delegates the stock text-family ring to the
// body, and that ring reads the adapted theme. Every row/host must prove a
// changed look and match the single-composite reference.

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=finding; mechanism=with each roster overlay open, an increase-contrast flip, in the light host and in the dark host, shows in the ONE woken frame the look of that state's single composite; precondition per row and host: its two looks differ; RED for the menu rows until w5-145 (one frame late: the popup anchored past a reach the paint records; closed by `Widget::anchor_reach`)
#[test]
fn an_increase_contrast_flip_reaches_an_open_overlays_look() {
    on_main(|| {
        setup();
        let prefs = AccessibilityPreferences::signal();
        let off = prefs.peek();
        let mut on = off;
        on.increase_contrast = true;
        let mut failures = Vec::new();
        for (host, host_name) in [(Theme::light(), "light"), (Theme::dark(), "dark")] {
            for r in rows() {
                let _g = force_system_theme_for_test(host.clone());
                let mut h = mount(&r, None);
                let before = composite(&mut h);
                let value = on;
                let frame = woken_frame(&mut h, move || {
                    AccessibilityPreferences::set_system_for_test(value)
                });
                let reference = composite(&mut h);
                AccessibilityPreferences::set_system_for_test(off);
                if differing(&before, &reference) == 0 {
                    failures.push(format!("{} (increase-contrast, {host_name}): precondition — its two looks do not differ", r.name));
                    continue;
                }
                let n = differing(&frame, &reference);
                if n != 0 {
                    failures.push(format!("{} (increase-contrast, {host_name}): the woken frame differs from its single composite by {n} px", r.name));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139 → w5-145] an increase-contrast flip leaves an open overlay's look wrong:\n{}",
            failures.join("\n")
        );
    });
}

/// An overlay's own change: what the user (or the clock) does to the open
/// overlay.
struct OwnChange {
    name: &'static str,
    row: &'static str,
    change: Change,
    /// Where the change lands, by widget type; `None`: anywhere.
    within: Option<&'static str>,
}

enum Change {
    /// Input delivered WITHOUT a frame; the live gate (`about_to_wait` →
    /// `window_needs_redraw`) must ask for one, then ONE tick.
    Input(fn(&mut HeadlessHarness<WidgetApp>)),
    /// Time-driven: the clock advances by `after` through the LIVE gate
    /// (`advance_live`: `about_to_wait` → `window_needs_redraw` decide the
    /// paint), which must paint. One step first to reach the blink phase.
    Timed(Duration),
}

fn field_in_a_modal() -> Box<dyn Widget> {
    Box::new(modal_dialog(
        Signal::new(true),
        text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "typed text",
        )))
        .build(),
    ))
}

fn own_changes() -> Vec<(OwnChange, Row)> {
    let shared = |name: &str| {
        rows()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("row {name}"))
    };
    vec![
        (
            OwnChange {
                name: "a keyboard-highlighted menu row (Dropdown, ArrowDown)",
                row: "Dropdown",
                within: None,
                change: Change::Input(|h| {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::ArrowDown,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyUp {
                            key: Key::ArrowDown,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                }),
            },
            shared("Dropdown"),
        ),
        (
            OwnChange {
                name: "a typed character in the find bar",
                row: "FindBar (Cmd+F over a TextArea)",
                within: None,
                change: Change::Input(|h| {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::TextInput {
                            text: "x".to_string(),
                        }
                        .build(),
                    );
                }),
            },
            shared("FindBar (Cmd+F over a TextArea)"),
        ),
        (
            OwnChange {
                name: "a caret blink in a modal's field",
                row: "ModalDialog (with a field)",
                within: Some("TextField"),
                change: Change::Timed(Duration::from_millis(600)),
            },
            Row {
                name: "ModalDialog (with a field)",
                file: "dialog.rs",
                type_name: "ModalDialog",
                build: field_in_a_modal,
                customize: |app| app,
                mounted_popup: false,
                announcement: None,
                open: Opener::AtMount(Some(|h| {
                    let id = h
                        .app()
                        .runtime(WindowId::MAIN)
                        .expect("MAIN")
                        .find(openapp_platform::query::Query::type_name("TextField"))[0];
                    let r = h.widget_bounds(id).expect("field bounds");
                    let c = lane::center(r);
                    let _ = h
                        .dispatch_event(&openapp_platform::input_recipe::MouseMove::new(c).build());
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let _ = h
                        .dispatch_event(&openapp_platform::input_recipe::MouseDown::new(c).build());
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let _ =
                        h.dispatch_event(&openapp_platform::input_recipe::MouseUp::new(c).build());
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                })),
            },
        ),
    ]
}

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=mechanism-witness; mechanism=an open overlay's OWN change (a keyboard-highlighted menu row, a typed character in the find bar, a caret blink in a modal's field) wakes the window (window_needs_redraw pinned BEFORE the tick) and reaches its pixels in the ONE woken frame: every pixel the change moves (pre-change frame vs the single composite after it) is already right in the woken frame
#[test]
fn an_overlays_own_change_reaches_its_pixels_in_the_frame_it_wakes() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::light());
        let mut failures = Vec::new();
        for (own, r) in own_changes() {
            let mut h = mount(&r, None);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let mut before = h.framebuffer_rgba();
            match own.change {
                Change::Input(input) => {
                    input(&mut h);
                    let _ = h.app_mut().about_to_wait();
                    if !h.app().window_needs_redraw(WindowId::MAIN) {
                        failures.push(format!(
                            "{} ({}): the change does not wake the window",
                            own.name, own.row
                        ));
                        continue;
                    }
                    let _ = h.tick();
                }
                Change::Timed(after) => {
                    let _ = h.advance_live(after);
                    before = h.framebuffer_rgba();
                    let frame = h.advance_live(after);
                    if !frame.painted {
                        failures.push(format!(
                            "{} ({}): the live gate paints no frame for the change",
                            own.name, own.row
                        ));
                        continue;
                    }
                }
            }
            let woken = h.framebuffer_rgba();
            let region = own.within.map(|name| {
                let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
                let id = rt.find(openapp_platform::query::Query::type_name(name))[0];
                h.widget_bounds(id).expect("region bounds")
            });
            let reference = composite(&mut h);
            let moved: Vec<usize> = before
                .chunks_exact(4)
                .zip(reference.chunks_exact(4))
                .enumerate()
                .filter(|(_, (p, q))| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
                .map(|(i, _)| i)
                .filter(|&i| {
                    region.is_none_or(|r| {
                        let (x, y) = (
                            (i % WIN.width as usize) as f32,
                            (i / WIN.width as usize) as f32,
                        );
                        x >= r.origin.x
                            && x < r.origin.x + r.size.width
                            && y >= r.origin.y
                            && y < r.origin.y + r.size.height
                    })
                })
                .collect();
            if moved.is_empty() {
                failures.push(format!(
                    "{} ({}): precondition — the change moves no pixel",
                    own.name, own.row
                ));
                continue;
            }
            let wrong = moved
                .iter()
                .filter(|&&i| {
                    let (p, q) = (&woken[i * 4..i * 4 + 4], &reference[i * 4..i * 4 + 4]);
                    p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8)
                })
                .count();
            if wrong != 0 {
                failures.push(format!(
                    "{} ({}): {wrong} of the {} px the change moves are wrong in the woken frame",
                    own.name,
                    own.row,
                    moved.len()
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139] an open overlay's own change does not reach its pixels:\n{}",
            failures.join("\n")
        );
    });
}

/// Rows the store-purity leg cannot compare, each with its reason.
const NO_STORE_ROW: &[(&str, &str)] = &[(
    "Toast (toast(..))",
    "pushed onto its queue before the mount: there is no closed state to compare the store against",
)];

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=mechanism-witness; mechanism=STORE PURITY — the painter's persistence store (the retained surface the widget tree paints into, read through the test door) holds no overlay pixel: opening each trigger row's overlay changes the store only inside its trigger's box (+ halo), and the presented frame differs from the store (the overlay is composited over it, not into it)
#[test]
fn after_a_frame_with_an_overlay_open_the_store_holds_no_overlay_pixel() {
    on_main(|| {
        setup();
        let _g = force_system_theme_for_test(Theme::light());
        let mut failures = Vec::new();
        for r in rows() {
            let Opener::Trigger(open) = r.open else {
                continue;
            };
            if NO_STORE_ROW.iter().any(|(name, _)| *name == r.name) {
                continue;
            }
            let mut h = mount(
                &Row {
                    open: Opener::AtMount(None),
                    ..r.clone()
                },
                None,
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let store_closed = h.store_rgba_for_test();
            let trigger = lane::locate(&h, r.type_name)
                .unwrap_or_else(|| panic!("{}: trigger did not mount", r.name));
            open(&mut h, trigger);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let store_open = h.store_rgba_for_test();
            let presented = h.framebuffer_rgba();
            let halo = lane::HALO;
            let inside = |i: usize| {
                let (x, y) = (
                    (i % WIN.width as usize) as f32,
                    (i / WIN.width as usize) as f32,
                );
                x >= trigger.origin.x - halo
                    && x < trigger.origin.x + trigger.size.width + halo
                    && y >= trigger.origin.y - halo
                    && y < trigger.origin.y + trigger.size.height + halo
            };
            let in_store = store_closed
                .chunks_exact(4)
                .zip(store_open.chunks_exact(4))
                .enumerate()
                .filter(|(i, (p, q))| {
                    !inside(*i) && p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8)
                })
                .count();
            if in_store != 0 {
                failures.push(format!("{}: opening the overlay changed {in_store} store px outside its trigger — the overlay is painted INTO the store", r.name));
            }
            if differing(&presented, &store_open) == 0 {
                failures.push(format!(
                    "{}: the presented frame is the store — the overlay was not composited over it",
                    r.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-139] the store holds overlay pixels:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=OVERLAY × L8; kind=census; mechanism=the roster is the census of overlay mount sites in widgets source (typed point presentation / push_popup / push_dialog / Overlay impls / the find bar / the grid editor), closed both ways: every census file has a row or a named reason, every named reason is a census file
#[test]
fn the_roster_is_the_census_of_overlay_mount_sites() {
    let census = census();
    let covered: BTreeSet<&str> = rows()
        .iter()
        .map(|r| r.file)
        .chain(NO_ROW.iter().map(|(f, _)| *f))
        .collect();
    let mut failures = Vec::new();
    for file in &census {
        if !covered.contains(file.as_str()) {
            failures.push(format!(
                "{file}: mounts an overlay, has no row and no named reason"
            ));
        }
    }
    for (file, _) in NO_ROW {
        if !census.contains(*file) {
            failures.push(format!(
                "{file}: named reason for a file that mounts no overlay"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-139] the overlay roster is not the census:\n{}",
        failures.join("\n")
    );
}
