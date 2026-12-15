//! **w5-73 — a widget lays out the same inside a scroll area's content as in
//! flow.**
//!
//! A scroll area's content is solved as its own root (unbounded along the
//! scroll axis) after the window solve. Found by openapp-65's translation
//! sweep (w5-68 (d)): a press inside a NumberField reached through a 260 px
//! scroll focused nothing. Measured, the cause was LAYOUT, not dispatch: the
//! NumberField's embedded TextField was committed 94×26 inside the scroll
//! content and 94×198 in flow, so the press landed below the field. The
//! FontPicker differed the other way (300 wide scrolled, 180 in flow).
//!
//! The invariant, over the whole roster: every roster widget is mounted in a
//! 300×200 box at the same window position, once in flow and once inside a
//! `scroll_area` scrolled 260 px, and every node of its subtree must commit
//! the SAME size in both. Only the translation may differ.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::style_support::roster::roster;
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{Sizable, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{column, container, row, spacer_of};

const WIN: Size = Size {
    width: 1000.0,
    height: 700.0,
};
const BOX: Size = Size {
    width: 300.0,
    height: 200.0,
};
/// The box's window position in both placements.
const AT: Point = Point::new(150.0, 110.0);
/// How far the scrolled placement's content scrolls.
const SCROLL: f32 = 260.0;

fn mount(build: fn() -> Box<dyn Widget>, scrolled: bool) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let controller = openapp_widgets::ScrollController::new();
    let scroller = controller.clone();
    let app = WidgetApp::new(move || {
        let boxed = container()
            .width(BOX.width)
            .height(BOX.height)
            .body(build());
        if scrolled {
            WidgetApp::root(
                openapp_widgets::scroll_area(
                    column()
                        .child(spacer_of(SCROLL + AT.y))
                        .child(row().child(spacer_of(AT.x)).child(boxed))
                        .child(spacer_of(WIN.height)),
                )
                .with_controller(scroller.clone()),
            )
        } else {
            WidgetApp::root(
                column()
                    .child(spacer_of(AT.y))
                    .child(row().child(spacer_of(AT.x)).child(boxed)),
            )
        }
    });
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
    if scrolled {
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL));
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn walk(arena: &WidgetArena, id: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(id);
    let mut kids = Vec::new();
    if let Some(w) = arena.get(id) {
        w.children(&mut kids);
    }
    for k in kids {
        walk(arena, k, out);
    }
}

/// The widget's subtree under the box, as `(type name, committed size)` in
/// walk order. The box is THE `Container` committed at exactly `BOX`.
/// Read the actual committed store: HeadlessHarness::widget_bounds reports
/// mapped native ink/hit coordinates, whose affine envelopes are not layout
/// extents and can include floating-point corner subtraction.
fn extents(h: &HeadlessHarness<WidgetApp>) -> Vec<(&'static str, Option<Size>)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = rt.arena();
    let mut all = Vec::new();
    walk(&arena, rt.root().expect("a root"), &mut all);
    let Some(boxed) = all.into_iter().find(|&id| {
        arena.get(id).is_some_and(|w| w.type_name() == "Container")
            && rt
                .bounds_for_test_support()
                .get(id)
                .is_some_and(|r| r.size == BOX)
    }) else {
        return Vec::new();
    };
    let mut kids = Vec::new();
    arena.get(boxed).expect("the box").children(&mut kids);
    let mut sub = Vec::new();
    for k in kids {
        walk(&arena, k, &mut sub);
    }
    sub.into_iter()
        .map(|id| {
            (
                arena.get(id).map_or("?", |w| w.type_name()),
                rt.bounds_for_test_support().get(id).map(|r| r.size),
            )
        })
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D2 × L3; kind=layout-invariant; mechanism=every roster widget's subtree commits the same sizes inside a scroll_area's content (scrolled 260 px) as in flow at the same window position — the scroll-content structural pass runs the window pass's content-floor step and placement fixed point
#[test]
fn every_roster_widget_keeps_its_extents_inside_scroll_content() {
    let mut offenders = Vec::new();
    for case in roster() {
        let in_flow = extents(&mount(case.build, false));
        let scrolled = extents(&mount(case.build, true));
        if in_flow.len() != scrolled.len() {
            offenders.push(format!(
                "{}: {} nodes in flow, {} inside scroll content",
                case.name,
                in_flow.len(),
                scrolled.len()
            ));
            continue;
        }
        for ((name, a), (_, b)) in in_flow.iter().zip(&scrolled) {
            if a != b {
                offenders.push(format!(
                    "{}: {name} commits {a:?} in flow but {b:?} inside scroll content",
                    case.name
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} node(s) lay out differently inside a scroll area's content than in flow:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}
