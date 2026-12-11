//! **D7 anti-vacuity — for a canonical laid-out `WidgetApp` every harness
//! introspection probe answers with real content.**
//!
//! D7 gave the nine `HeadlessHarness` probes (`widget_bounds`,
//! `mounted_popup_ids`, `ax_hits`, `hit_chain`, `tab_order`, `focus_path`,
//! `last_damage_rects`, `bounds_snapshot`, `layout_node_count`) an OUTER
//! `Option`: `None` = the `App` does not implement the probe (a bare
//! non-widget `App` — the harness accessor then PANICS, pinned by
//! `openapp-platform` `class_d7_bare_app_probe_panics`); `Some(..)` = it does.
//!
//! This is the POSITIVE half of that contract, asserted through the HARNESS
//! ACCESSORS (which unwrap the outer `Option`), never the trait: a real
//! `WidgetApp` laid out with content must make every accessor return a
//! non-empty, real answer — so `Some` is reached (no panic) AND the answer is
//! not a vacuous empty. It guards against a future `WidgetApp` override
//! regressing to the outer `None` (which would make a real app panic) or to an
//! empty inner (the vacuity D7 exists to kill).
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E "test(behav_headless_probe_anti_vacuity::)"
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::UiEvent;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widgets::{button, column, menu_button};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SIZE: Size = Size {
    width: 360.0,
    height: 240.0,
};
/// The MenuButton trigger height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;

/// Prime the process-global accessibility-prefs signal inside a leaked scope so
/// the MenuButton paint body has a live handle (the shared `behav_menu_button`
/// idiom, reused from `behav_headless_hit_and_focus.rs`).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

fn fixture_def(fired: Rc<Cell<u32>>) -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            {
                let __u48_label = "New";
                let __u48_shortcut = None;
                let __u48_callback = move || {
                    fired.set(fired.get() + 1);
                };
                let __u48_sink = openapp_signals::Event::new();
                __u48_sink.listen(move |_| __u48_callback());
                MenuItem::item(__u48_label, __u48_shortcut, "u48.fixture.crates.openapp-widgets.tests.behav_43.behav_headless_probe_anti_vacuity.rs:63", __u48_sink)
            },
            MenuItem::separator(),
            MenuItem::disabled("Nope"),
        ],
    )
}

/// Every one of the nine probes, read through the harness accessor over a
/// laid-out `WidgetApp` with content, returns a real (non-empty) answer.
#[test]
fn every_probe_is_non_empty_for_a_laid_out_widget_app() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = Rc::new(Cell::new(0u32));
                // MenuButton at the top of the column, button "A" directly below
                // it — the dropdown paints over A, so a later popup open is
                // observable.
                let mut h = common::mount(SIZE, {
                    let fired = fired.clone();
                    move || {
                        column()
                            .child(menu_button(fixture_def(fired)))
                            .child(button("A"))
                    }
                });

                // layout_node_count — the tree has real nodes.
                assert!(
                    h.layout_node_count() > 0,
                    "a laid-out WidgetApp has layout nodes; got 0"
                );

                // bounds_snapshot (via annotations().bounds) — real widget bounds.
                let ann = h.annotations();
                assert!(
                    !ann.bounds.is_empty(),
                    "annotations().bounds (bounds_snapshot) must list laid-out \
                     widgets; got empty"
                );

                // ax_hits — button "A" publishes an AX node.
                assert!(
                    !h.ax_hits().is_empty(),
                    "ax_hits() must publish nodes for a laid-out WidgetApp; got empty"
                );
                let a_id = h
                    .find(openapp_platform::query::Query::label("A"))
                    .unique_ax()
                    .expect("button A publishes an AX node named \"A\"")
                    .widget_id()
                    .expect("button A is a real arena widget");

                // widget_bounds — the inner Option resolves to real bounds
                // (Some(Some(rect)) survives the accessor's outer unwrap as
                // Some(rect)).
                let a_rect = h
                    .widget_bounds(a_id)
                    .expect("button A is laid out after mount");
                assert!(
                    a_rect.size.width > 0.0 && a_rect.size.height > 0.0,
                    "button A has positive laid-out bounds; got {a_rect:?}"
                );

                // tab_order — at least the focusable menu trigger + button.
                assert!(
                    !h.tab_order().is_empty(),
                    "tab_order() must list focusables; got empty"
                );

                // focus_path — the ancestor chain to A is non-empty and ends at A.
                let path = h.focus_path(a_id);
                assert!(
                    !path.is_empty(),
                    "focus_path(A) must be the ancestor chain; got empty"
                );
                assert_eq!(
                    path.last().copied(),
                    Some(a_id),
                    "focus_path ends at the queried widget; path={path:?}"
                );

                // hit_chain — the point at A's centre resolves to at least one
                // candidate.
                let a_center = Point::new(
                    a_rect.origin.x + a_rect.size.width / 2.0,
                    a_rect.origin.y + a_rect.size.height / 2.0,
                );
                assert!(
                    !h.hit_chain(a_center).is_empty(),
                    "hit_chain at A's centre must list candidates; got empty"
                );

                // mounted_popup_ids — non-empty once the menu popup is open.
                let _ = h.click_at(Point::new(20.0, TRIGGER_HEIGHT / 2.0));
                h.tick();
                assert_eq!(
                    h.open_popup_count(),
                    1,
                    "the trigger click must open the menu popup (0 -> 1)"
                );
                assert!(
                    !h.mounted_popup_ids().is_empty(),
                    "mounted_popup_ids() must name the open popup; got empty"
                );

                // last_damage_rects — a forced full repaint (resize) produces a
                // non-empty damage set.
                let grown = Size {
                    width: SIZE.width + 60.0,
                    height: SIZE.height + 40.0,
                };
                h.resize(grown);
                let _ = h.dispatch_event(&UiEvent::Resize { new_size: grown });
                h.tick();
                assert!(
                    !h.last_damage_rects().is_empty(),
                    "a full-repaint frame must report damage rects; got empty"
                );
            });
        });
    });
}
