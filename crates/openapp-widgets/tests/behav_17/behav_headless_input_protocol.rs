//! The harness input-protocol layer drives REAL widgets the way hand-built
//! `UiEvent`s do: `mount` / `tick_until_idle`, `type_str` / `press_key` /
//! `chord`, `click_with` (shift-extend), `double_click_at` (word select),
//! `right_click_at` (context-menu popup), `drag` (slider), `scroll_at`
//! (scroll offset), `compose` / `commit` (IME), plus the `Runtime` arena
//! queries (`find_widgets`, `find_by_type_name`, `descendants`, `widget`) and
//! the testkit `main_runtime` / `popup_menu_labels`.
//!
//! Every observable is widget state (a handle, a signal, the popup stack), so
//! a helper that encodes its gesture wrongly (a missing release, a lost
//! modifier, a `click_count` of 1 on the second click, a scroll with the wrong
//! sign) turns a test here red instead of silently mis-driving hundreds of
//! consumers.

#![forbid(unsafe_code)]

use crate::common;
use common::{main_runtime, mount, on_main, popup_menu_labels};
#[allow(unused_imports)]
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.

use std::time::Duration;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::golden::GoldenMode;
use openapp_paint::{Color, Paint};
use openapp_platform::ContextMenuPolicy;
use openapp_platform::{Key, Modifiers};
use openapp_platform_services::{set_context_menu_policy, MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Sizable, Styled};
use openapp_widgets::{
    button, column, container, menu_button, rich_text_field, scroll_area, text, text_field, Button,
    MenuButton, ScrollController, Slider,
};

const SIZE: Size = Size {
    width: 320.0,
    height: 240.0,
};

fn center(r: openapp_geo::Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

#[test]
fn mount_settles_and_the_arena_queries_agree() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut h = mount(SIZE, || {
            column()
                .child(button("A"))
                .child(button("B"))
                .child(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build())
        });
        // A settled mount owes nothing: one more idle pass is a single frame.
        assert_eq!(
            h.tick_until_idle(),
            1,
            "a settled mount is idle after one frame"
        );

        let rt = main_runtime(&h);
        let buttons = rt.find(openapp_platform::query::Query::of::<Button>());
        assert_eq!(buttons.len(), 2, "both buttons are mounted");
        let name = rt
            .arena()
            .get(buttons[0])
            .expect("button in arena")
            .type_name();
        assert_eq!(
            rt.find(openapp_platform::query::Query::type_name(name)),
            buttons,
            "find_by_type_name and find_widgets agree on the same pre-order ids"
        );
        let root = rt.root().expect("root set");
        let all = rt.descendants(root);
        assert_eq!(all[0], root, "descendants starts at the queried id");
        assert!(
            buttons.iter().all(|b| all.contains(b)),
            "descendants of the root include every button"
        );
        assert!(
            rt.widget::<Button>(buttons[1]).is_some(),
            "widget::<T> downcasts a button"
        );
        assert!(
            rt.widget::<Slider>(buttons[1]).is_none(),
            "widget::<T> refuses the wrong type"
        );
    });
}

#[test]
fn type_str_press_key_and_chord_edit_a_text_field() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "ab".to_string(),
        )));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        h.click(id);
        handle.caret_to_end();
        h.tick_until_idle();

        h.type_str("cd");
        assert_eq!(
            handle.text(),
            "abcd",
            "type_str delivers one keystroke per char"
        );
        h.press_key(Key::Backspace);
        assert_eq!(
            handle.text(),
            "abc",
            "press_key delivers a key edge the field acts on"
        );
        h.chord(Modifiers::ACCELERATOR, Key::Character("a".to_string()));
        let sel = handle.caret().and_then(|c| c.selection());
        assert_eq!(
            sel,
            Some(0..3),
            "Cmd+A through chord selects the whole text"
        );
        h.type_str("z");
        assert_eq!(
            handle.text(),
            "z",
            "typing over the chord's selection replaces it"
        );
    });
}

#[test]
fn click_with_shift_extends_the_selection_from_the_plain_click() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        let b = h.widget_bounds(id).expect("field bounds");
        let y = b.origin.y + b.size.height / 2.0;
        h.click_at(Point::new(b.origin.x + 4.0, y));
        let anchor = handle.caret().expect("focused caret").position_value().0;
        assert!(
            handle.caret().and_then(|c| c.selection()).is_none(),
            "a plain click leaves a collapsed caret"
        );
        h.click_with(
            Point::new(b.origin.x + b.size.width - 4.0, y),
            Modifiers::SHIFT,
        );
        let sel = handle
            .caret()
            .and_then(|c| c.selection())
            .expect("shift-click produces a selection");
        assert_eq!(
            sel.start, anchor,
            "the selection is anchored at the plain click's caret"
        );
        assert!(
            sel.end > sel.start,
            "the selection extends to the shift-click"
        );
    });
}

#[test]
fn double_click_selects_a_word_in_a_rich_text_field() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let builder = rich_text_field(StyledString::with_text("alpha beta", RichStyle::plain()));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        let b = h.widget_bounds(id).expect("field bounds");
        h.double_click_at(Point::new(
            b.origin.x + 12.0,
            b.origin.y + b.size.height / 2.0,
        ));
        // `selection_signal` only mirrors the explicit selection paths; the
        // live mouse selection is on the caret.
        assert_eq!(
            handle.caret().and_then(|c| c.selection()),
            Some(0..5),
            "the second click carries click_count 2, which selects the word under it"
        );
    });
}

#[test]
fn right_click_opens_the_in_canvas_context_menu() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
        set_context_menu_policy(ContextMenuPolicy::InCanvas).expect("InCanvas policy");
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from("ctx".to_string())))
            .context_menu(|_, defaults| Some(defaults.into_menu())) /* Was: custom source without host edit ops. */;
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        let at = center(h.widget_bounds(id).expect("field bounds"));
        assert!(!h.has_open_popup(), "no popup before the right click");
        h.right_click_at(at);
        assert!(
            h.has_open_popup(),
            "a right click opens the field's context menu"
        );
        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform_services::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform_services::context_menu::policy"])
                .expect("reset after fixture teardown")
        };
    });
}

#[test]
fn popup_menu_labels_reads_the_menu_button_dropdown() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let def = MenuDef::new(
            "File",
            vec![
                MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_17.behav_headless_input_protocol.rs:235", openapp_signals::Event::new()),
                MenuItem::separator(),
                MenuItem::disabled("Nope"),
            ],
        );
        let mut h = mount(SIZE, move || column().child(menu_button(def)));
        let trigger = main_runtime(&h).find(openapp_platform::query::Query::of::<MenuButton>())[0];
        assert_eq!(
            popup_menu_labels(main_runtime(&h)),
            None,
            "closed: no popup"
        );
        h.click(trigger);
        assert_eq!(
            popup_menu_labels(main_runtime(&h)),
            Some(vec!["New".to_string()]),
            "open: the Action labels in row order (separator + disabled rows excluded)"
        );
    });
}

#[test]
fn drag_moves_a_slider_thumb() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let value = Signal::new(0.0_f32);
        let v = value.clone();
        let mut h = mount(SIZE, move || {
            column().child(Slider::new(v).range(0.0, 100.0))
        });
        let id = main_runtime(&h).find(openapp_platform::query::Query::of::<Slider>())[0];
        let b = h.widget_bounds(id).expect("slider bounds");
        let y = b.origin.y + b.size.height / 2.0;
        h.drag(
            Point::new(b.origin.x + 4.0, y),
            Point::new(b.origin.x + b.size.width * 0.75, y),
            4,
        );
        let got = value.peek();
        assert!(
            (50.0..=100.0).contains(&got),
            "dragging the thumb to three quarters of the track lands the value there, got {got}"
        );
    });
}

#[test]
fn scroll_at_moves_the_scroll_offset() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let ctrl = ScrollController::new();
        let c = ctrl.clone();
        let mut h = mount(SIZE, move || {
            let mut col = column();
            for i in 0..60 {
                col = col.child(text(format!("row {i}")));
            }
            scroll_area(col).with_controller(c)
        });
        assert_eq!(ctrl.offset_signal().peek().y, 0.0, "starts at the top");
        h.scroll_at(Point::new(SIZE.width / 2.0, SIZE.height / 2.0), 0.0, 120.0);
        let y = ctrl.offset_signal().peek().y;
        assert!(
            y > 0.0,
            "a positive delta_y scrolls the content up (offset grows), got {y}"
        );
    });
}

#[test]
fn compose_and_commit_reach_the_focused_field() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        h.click(id);
        h.compose("ni", Some((0, 2)));
        h.commit("你");
        assert_eq!(
            handle.text(),
            "你",
            "the commit replaces the preedit in the field"
        );
    });
}

#[test]
fn snapshot_diff_locates_the_repaint_of_a_keystroke() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || column().child(builder.build()));
        let id = handle.widget_id().expect("field id");
        h.click(id);
        let field = h.widget_bounds(id).expect("field bounds");
        let before = h.snapshot();
        assert!(
            before.diff(&before).is_empty(),
            "a frame does not differ from itself"
        );
        h.type_str("W");
        let after = h.snapshot();
        let d = before.diff(&after);
        assert!(!d.is_empty(), "typing a glyph changes pixels");
        let bbox = d
            .bbox_logical()
            .expect("changed pixels have a bounding box");
        assert!(
            field.contains(bbox.origin)
                && field.contains(Point::new(
                    bbox.origin.x + bbox.size.width - 1.0,
                    bbox.origin.y + bbox.size.height - 1.0,
                )),
            "the change stays inside the field {field:?}, got {bbox:?}"
        );
        assert!(d.max_channel_delta() > 0 && d.changed_pixels() > 0);
        let phys = d.bbox().expect("physical bbox");
        assert_eq!(
            phys, bbox,
            "at scale 1 the physical and logical boxes coincide"
        );
        assert_eq!(
            (after.width(), after.height(), after.rgba().len()),
            (
                SIZE.width as u32,
                SIZE.height as u32,
                (SIZE.width * SIZE.height * 4.0) as usize
            ),
            "a frame is the whole window at physical size"
        );
        assert_eq!(
            after.pixel_logical(bbox.origin.x, bbox.origin.y),
            after.pixel(bbox.origin.x as u32, bbox.origin.y as u32),
            "logical and physical reads agree at scale 1"
        );
        let out = openapp_platform::headless::dump_dir("behav_headless_input_protocol")
            .join("openapp-behav_17-keystroke.png");
        after.write_png(&out);
        assert!(out.exists(), "write_png writes the frame");
    });
}

#[test]
fn typing_repaints_only_inside_the_reported_damage() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "abc".to_string(),
        )));
        let handle = builder.handle();
        let mut h = mount(SIZE, move || {
            column()
                .child(text("a label above"))
                .child(builder.build())
                .child(text("a label below"))
        });
        let id = handle.widget_id().expect("field id");
        h.click(id);
        h.tick_until_idle();
        let text_after = h.assert_repaint_confined(|h| {
            h.type_str("xyz");
            handle.text()
        });
        assert_eq!(
            text_after, "abcxyz",
            "the gesture's result is passed through"
        );
    });
}

#[test]
fn counted_advance_steps_reach_the_clock_deadline() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let mut h = mount(SIZE, || column().child(text("clock")));
        let start = h.now();
        // Keep the before-step predicate and exact counted advances through
        // the sole production clock door.
        let mut steps = 0;
        while h.now() < start {
            assert!(steps < 10, "clock witness exhausted its bound");
            h.advance(Duration::from_millis(16));
            steps += 1;
        }
        assert_eq!(steps, 0, "an already-reached deadline costs no step");
        let target = start + Duration::from_millis(50);
        while h.now() < target {
            assert!(steps < 10, "clock witness exhausted its bound");
            h.advance(Duration::from_millis(16));
            steps += 1;
        }
        assert_eq!(
            steps, 4,
            "50 ms at 16 ms steps is reached on the fourth step"
        );
        assert_eq!(h.now(), start + Duration::from_millis(64));
    });
}

#[test]
fn assert_golden_compares_the_mounted_frame() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // A solid full-window fill: independent of theme, font and platform.
        let mut h = mount(
            Size {
                width: 48.0,
                height: 24.0,
            },
            || {
                container()
                    .width(48.0)
                    .height(24.0)
                    .background(Paint::Solid(Color::rgba(200, 40, 40, 255)))
            },
        );
        assert_eq!(h.snapshot().pixel(1, 1), [200, 40, 40, 255]);
        h.assert_golden("behav_17/headless_solid_scene", GoldenMode::LocalChange /* text-bearing: raster differs per OS even under the bundled test font (Windows-port dev-05) */);
    });
}
