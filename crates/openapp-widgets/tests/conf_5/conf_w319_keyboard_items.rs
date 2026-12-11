//! ===========================================================================
//! **A breadcrumb and a list row are reachable and operable from the
//! keyboard** (w3-19, routed to family 4).
//! ===========================================================================
//!
//! Measured by openapp-46: Breadcrumb segments and SelectableRow publish
//! `ListItem` AX nodes, but Tab reached neither — a keyboard user could not
//! activate a crumb or a row. Ruled: they become reachable, truthfully.
//!
//! * Breadcrumb — the bar is ONE Tab stop; the arrows move a cursor between
//!   the segments ON SCREEN, Home / End to the ends; Space / Enter activate
//!   the cursor segment through the click's path (`clicked` fires with its
//!   index).
//! * SelectableRow — a row is a Tab stop and Space / Enter (or a primary
//!   click the content did not consume) fire its `activated()`; a row whose
//!   content is itself a Tab stop (a Button) is reached through that content,
//!   so N rows are N Tab stops either way (the Chip rule). Arrows between rows
//!   are the container's cursor (`RowCursor`), not the row's.
//!
//! Real runtime, real input.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{breadcrumb, button, column, selectable_row, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 240.0,
};

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(column().child(build())))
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

/// The short type name of the focused node, if any.
fn focused_type(h: &HeadlessHarness<WidgetApp>) -> Option<String> {
    let id = h.focused_widget()?;
    let rt = h.app().runtime(WindowId::MAIN)?;
    let arena = rt.arena();
    let name = arena.get(id)?.type_name();
    Some(
        name.rsplit("::")
            .next()
            .unwrap_or(name)
            .split('<')
            .next()
            .unwrap_or(name)
            .to_string(),
    )
}

/// Every node of `type_name`, with its bounds, in arena order.
fn nodes(
    h: &HeadlessHarness<WidgetApp>,
    type_name: &str,
) -> Vec<(
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<_, _> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    rt.descendants(rt.root().expect("root"))
        .into_iter()
        .filter(|id| {
            arena.get(*id).is_some_and(|w| {
                let n = w.type_name();
                n.rsplit("::").next().unwrap_or(n).split('<').next() == Some(type_name)
            })
        })
        .filter_map(|id| bounds.get(&id).map(|b| (id, *b)))
        .collect()
}

#[test]
fn a_breadcrumb_is_one_tab_stop_its_arrows_move_and_enter_activates() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let fired: Rc<RefCell<Vec<usize>>> = Rc::default();
        let sink = fired.clone();
        let mut h = mount(move || {
            let bc = breadcrumb(
                Signal::new(vec![
                    "Home".to_string(),
                    "Docs".to_string(),
                    "Guide".to_string(),
                ]),
                |s: &String| s.clone(),
            );
            let sink = sink.clone();
            bc.clicked()
                .listen(move |(idx, _)| sink.borrow_mut().push(*idx));
            Box::new(bc)
        });
        let mut out = Vec::new();
        h.press_key(Key::Tab);
        if focused_type(&h).as_deref() != Some("Breadcrumb") {
            out.push(format!(
                "Tab lands on {:?}, not the breadcrumb",
                focused_type(&h)
            ));
            return out;
        }
        for (keys, expected) in [
            (&[Key::End, Key::Enter][..], 2usize),
            (&[Key::ArrowLeft, Key::Enter][..], 1),
            (&[Key::Home, Key::Space][..], 0),
            (&[Key::ArrowRight, Key::ArrowRight, Key::Enter][..], 2),
        ] {
            fired.borrow_mut().clear();
            for key in keys {
                h.press_key(key.clone());
            }
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let got = fired.borrow().clone();
            if got != vec![expected] {
                out.push(format!(
                    "{keys:?} activates segment(s) {got:?}, expected [{expected}]"
                ));
            }
        }
        out
    });
    assert!(
        findings.is_empty(),
        "the breadcrumb is not keyboard-operable:\n  {}",
        findings.join("\n  ")
    );
}

#[test]
fn n_selectable_rows_are_n_tab_stops_and_a_row_activates() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();

        // Case 1 — text rows: each ROW is the Tab stop and activates.
        let fired: Rc<RefCell<Vec<&'static str>>> = Rc::default();
        let sink = fired.clone();
        let mut h = mount(move || {
            let mut col = column();
            for name in ["Inbox", "Drafts"] {
                let row = selectable_row(text(name)).selected(Signal::new(false));
                let sink = sink.clone();
                row.activated()
                    .listen(move |_| sink.borrow_mut().push(name));
                col = col.child(row.height(28.0));
            }
            Box::new(col)
        });
        let rows = nodes(&h, "SelectableRow");
        let mut stops = Vec::new();
        for _ in 0..2 {
            h.press_key(Key::Tab);
            stops.push((h.focused_widget(), focused_type(&h)));
        }
        let row_ids: Vec<_> = rows.iter().map(|(id, _)| Some(*id)).collect();
        if stops.iter().map(|(id, _)| *id).collect::<Vec<_>>() != row_ids {
            out.push(format!(
                "text rows: two Tabs land on {stops:?}, expected the two rows {row_ids:?}"
            ));
        }
        fired.borrow_mut().clear();
        h.press_key(Key::Enter);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if *fired.borrow() != vec!["Drafts"] {
            out.push(format!(
                "text rows: Enter on the focused second row fires {:?}, expected [\"Drafts\"]",
                fired.borrow()
            ));
        }
        fired.borrow_mut().clear();
        if let Some((_, r)) = rows.first() {
            h.click_at(openapp_geo::space::Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        if *fired.borrow() != vec!["Inbox"] {
            out.push(format!(
                "text rows: a click on the first row fires {:?}, expected [\"Inbox\"]",
                fired.borrow()
            ));
        }

        // Case 2 — button rows: the BUTTON is each row's Tab stop; the row is
        // never a second one.
        let mut h = mount(|| {
            let mut col = column();
            for name in ["One", "Two"] {
                col = col.child(selectable_row(button(name)).height(28.0));
            }
            Box::new(col)
        });
        let buttons: Vec<_> = nodes(&h, "Button")
            .into_iter()
            .map(|(id, _)| Some(id))
            .collect();
        let mut stops = Vec::new();
        for _ in 0..3 {
            h.press_key(Key::Tab);
            stops.push((h.focused_widget(), focused_type(&h)));
        }
        if stops
            .iter()
            .any(|(_, t)| t.as_deref() == Some("SelectableRow"))
        {
            out.push(format!(
                "button rows: Tab lands on a row {stops:?} — the row is a second Tab stop beside its button"
            ));
        }
        if stops[..2].iter().map(|(id, _)| *id).collect::<Vec<_>>() != buttons {
            out.push(format!(
                "button rows: two Tabs land on {stops:?}, expected the two buttons {buttons:?}"
            ));
        }
        out
    });
    assert!(
        findings.is_empty(),
        "selectable rows are not keyboard-reachable one stop each:\n  {}",
        findings.join("\n  ")
    );
}
