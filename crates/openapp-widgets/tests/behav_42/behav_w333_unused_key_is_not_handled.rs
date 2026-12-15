//! **A key a field did nothing with is not `Handled`** (card `w3-33`).
//!
//! A single-line field has no line above or below its caret, so ArrowUp /
//! ArrowDown move nothing in it. Reporting them `Handled` anyway told every
//! ancestor that the key was used, and swallowed it: an enclosing pane's key
//! hook never saw it, and a combobox could not open its list from its own
//! focused field. The field reports a vertical arrow `Handled` only when the
//! caret moved; otherwise the key bubbles.
//!
//! Converse control: a multi-line `TextArea` whose caret moves down a line
//! keeps the key (`Handled`) — the ancestor never sees it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::event::Key;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    container, rich_text_field_bound, text_area_bound, text_field_bound, KeyClaim,
};

use crate::common::on_main;

/// A field under test, built fresh per run.
type BuildField = fn() -> Box<dyn Widget>;

/// A pane that claims both vertical arrows around `field`, the field focused
/// (the pane is a tab stop too, so the field is the second stop). Returns the
/// keys the pane's hook saw.
fn pane_around(field: BuildField, presses: &[Key]) -> (Vec<Key>, Option<&'static str>) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let seen: Rc<RefCell<Vec<Key>>> = Rc::new(RefCell::new(Vec::new()));
    let app = {
        let seen = Rc::clone(&seen);
        WidgetApp::new(move || {
            let pane = container()
                .keys(KeyClaim::Only(vec![Key::ArrowUp, Key::ArrowDown]))
                .body(field());
            let seen = Rc::clone(&seen);
            pane.key_pressed()
                .listen(move |ev| seen.borrow_mut().push(ev.key.clone()));
            WidgetApp::root(pane)
        })
        .theme(Signal::new(Theme::light()))
    };
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 400.0,
            height: 300.0,
        };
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
    let _ = h.press_key(Key::Tab);
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let focused_id = h.focused_widget();
    let focused = {
        let rt = h
            .app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime");
        ["TextField", "RichTextField", "TextArea", "Container"]
            .into_iter()
            .find(|name| {
                focused_id.is_some_and(|id| {
                    rt.find(openapp_platform::query::Query::type_name(name))
                        .contains(&id)
                })
            })
    };
    for key in presses {
        let _ = h.press_key(key.clone());
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let seen = seen.borrow().clone();
    (seen, focused)
}

#[test]
fn a_single_line_field_does_not_claim_a_vertical_arrow_it_did_nothing_with() {
    on_main(|| {
        let fields: [(&str, BuildField); 2] = [
            ("TextField", || {
                Box::new(text_field_bound(Signal::new("one line".to_string())).build())
            }),
            ("RichTextField", || {
                Box::new(rich_text_field_bound(Signal::new("one line".to_string())).build())
            }),
        ];
        let mut out = Vec::new();
        for (name, field) in fields {
            let (seen, focused) = pane_around(field, &[Key::ArrowDown, Key::ArrowUp]);
            assert_eq!(focused, Some(name), "fixture: the {name} holds focus");
            if seen != vec![Key::ArrowDown, Key::ArrowUp] {
                out.push(format!(
                    "{name}: the enclosing pane saw {seen:?} of [ArrowDown, ArrowUp] — the field \
                     claimed a vertical arrow it had no line to move to"
                ));
            }
        }
        assert!(out.is_empty(), "{}", out.join("\n"));
    });
}

#[test]
fn a_multi_line_area_keeps_the_arrow_that_moved_its_caret() {
    on_main(|| {
        let (seen, focused) = pane_around(
            || Box::new(text_area_bound(Signal::new("first\nsecond".to_string())).build()),
            &[Key::ArrowDown],
        );
        assert_eq!(
            focused,
            Some("TextArea"),
            "fixture: the TextArea holds focus"
        );
        assert!(
            seen.is_empty(),
            "the caret moved down a line, so the area keeps the key: the pane saw {seen:?}"
        );
    });
}
