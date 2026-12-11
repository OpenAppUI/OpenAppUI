//! **A disclosure group built by a `dynamic` takes the same room as one placed
//! directly** (a layout witness).
//!
//! A `dynamic` is a transparent wrapper: its child lays out as if it stood in
//! the wrapper's place. A disclosure group pins its own height after the solve
//! (header + body); under a `dynamic` that pin did not reach the wrapper, so
//! the column gave the group too little room and the widget after it was
//! drawn over the group's body.
//!
//! Both trees are measured: the same group placed directly, and built by a
//! `dynamic`, in a plain column and in a scroll area. The widget after the
//! group must start at the same place in each pair.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::HashMap;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::dynamic;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, row, scroll_area, text, DisclosureGroup};

use crate::common::on_main;

const WINDOW: Size = Size {
    width: 400.0,
    height: 500.0,
};

fn group(open: bool) -> DisclosureGroup {
    let cell = |n: &str| {
        column()
            .gap(5.0)
            .child(text(n.to_string()).font_size(18.0))
            .child(text("caption").font_size(12.0))
            .fill()
    };
    let body = column()
        .gap(12.0)
        .child(row().gap(12.0).child(cell("74")).child(cell("23")))
        .child(container().width(100.0).height(30.0));
    DisclosureGroup::new("Details", Signal::new(open))
        .font_size(12.0)
        .body(body)
}

/// `(the group's box, the box of the widget after it)`.
fn measure(wrapped: bool, in_scroll: bool) -> (Rect, Rect) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let swap = Signal::new(0u8);
    let key = swap.clone();
    let app = WidgetApp::new_once(move || {
        let mut content = column().gap(12.0).padding(14.0).child(text("before"));
        content = if wrapped {
            content.child(dynamic(key.clone(), (), |k, _| group(*k == 1)))
        } else {
            content.child(group(true))
        };
        let content = content.child(container().width(50.0).height(20.0));
        let root: Box<dyn Widget> = if in_scroll {
            // The scroll area's content is itself built by a `dynamic`, as a
            // panel that rebuilds on a key is.
            let content = std::cell::RefCell::new(Some(content));
            Box::new(
                row().child(container().fill()).child(
                    container().width(246.0).fill().min_height(0.0).body(
                        scroll_area(dynamic(Signal::new(0u8), (), move |_, _| {
                            content.borrow_mut().take().expect("built once")
                        }))
                        .fill()
                        .min_height(0.0),
                    ),
                ),
            )
        } else {
            Box::new(content)
        };
        WidgetApp::root(root)
    });
    let mut harness = openapp_widgets_testkit::MountSpec::new(WINDOW)
        .unpainted()
        .install(app);
    // The group opens over time: advance the clock until it has.
    for _ in 0..40 {
        let _ = harness.advance(std::time::Duration::from_millis(50));
    }
    // The key changes: the dynamic builds a new group in the old one's place.
    swap.set(1);
    for _ in 0..40 {
        let _ = harness.advance(std::time::Duration::from_millis(50));
    }
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: HashMap<WidgetId, Rect> = rt.bounds_snapshot_for_test().into_iter().collect();
    let mut group_box = None;
    let mut after_box = None;
    let mut stack = vec![rt.root().expect("root set")];
    while let Some(id) = stack.pop() {
        let arena = rt.arena();
        let Some(w) = arena.get(id) else {
            continue;
        };
        match w.type_name() {
            // The group's own parts carry its name too: the group is the
            // outermost (tallest) of them.
            "DisclosureGroup" => {
                let b = bounds.get(&id).copied();
                if b.map(|b| b.size.height) > group_box.map(|g: Rect| g.size.height) {
                    group_box = b;
                }
            }
            "Container" => {
                let b = bounds.get(&id).copied();
                if b.is_some_and(|b| (b.size.width - 50.0).abs() < 0.5) {
                    after_box = b;
                }
            }
            _ => {}
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids);
    }
    (
        group_box.expect("the group is laid out"),
        after_box.expect("the widget after the group is laid out"),
    )
}

// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=geometry; mechanism=a structural container's post-solve own-size pin reaches the transparent wrapper around it
#[test]
fn a_disclosure_group_inside_a_dynamic_keeps_its_height() {
    on_main(|| {
        let mut failures = Vec::new();
        for in_scroll in [false, true] {
            let (plain_group, plain_after) = measure(false, in_scroll);
            let (wrapped_group, wrapped_after) = measure(true, in_scroll);
            let place = if in_scroll {
                "in a scroll area"
            } else {
                "in a column"
            };
            if (plain_group.size.height - wrapped_group.size.height).abs() > 0.5 {
                failures.push(format!(
                    "{place}: the group is {} high placed directly and {} high built by a dynamic",
                    plain_group.size.height, wrapped_group.size.height
                ));
            }
            if (plain_after.origin.y - wrapped_after.origin.y).abs() > 0.5 {
                failures.push(format!(
                    "{place}: the widget after the group starts at y={} placed directly and \
                     y={} built by a dynamic",
                    plain_after.origin.y, wrapped_after.origin.y
                ));
            }
            if plain_group.size.height < 60.0 {
                failures.push(format!(
                    "{place}: placed directly, the open group is only {} high — its body is not shown",
                    plain_group.size.height
                ));
            }
            if plain_after.origin.y + 0.5 < plain_group.origin.y + plain_group.size.height {
                failures.push(format!(
                    "{place}: placed directly, the widget after the group overlaps it"
                ));
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
