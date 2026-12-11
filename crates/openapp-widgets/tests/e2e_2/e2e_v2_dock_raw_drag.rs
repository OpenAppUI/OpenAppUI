//! DockPanel titles originate real mouse drags; content remains interactive.
//! Every transition goes through HeadlessHarness input dispatch, never a
//! fabricated DragEvent::Start/Drop/Cancel. Assertions inspect DockLayout.
use crate::common;
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{
    dock_area, dock_panel, text_field_bound, DockAxis, DockLayout, DockNode, TextFieldHandle,
};

const TEXT: &str = "Selecting this editor text must never move its dock panel";
const A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
const B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
const C: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");

struct Rig {
    h: HeadlessHarness<WidgetApp>,
    layout: Signal<DockLayout>,
    editor: TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
}
fn mount() -> Rig {
    mount_mode(false)
}
fn mount_mode(retained: bool) -> Rig {
    openapp_text::install_default_text_model_registry_factory();
    let tree = DockLayout::Split {
        axis: DockAxis::Horizontal,
        children: [A, B, C]
            .into_iter()
            .map(|id| DockNode::new(DockLayout::leaf(id), 1.0))
            .collect(),
    };
    let layout = Signal::new_shared_payload(tree.clone());
    let field = text_field_bound(Signal::new(TEXT.to_owned()));
    let editor = field.handle();
    let field = field.build();
    let signal = layout.clone();
    let build = move || {
        dock_area(tree)
            .layout(signal)
            .panel(dock_panel(A, field).title("Panel A"))
            .panel(dock_panel(B, common::test_box(40.0, 40.0)).title("Panel B"))
            .panel(dock_panel(C, common::test_box(40.0, 40.0)).title("Panel C"))
    };
    let app = if retained {
        // Exercise the sanctioned pending-child adoption path as well as live construction.
        let dock = openapp_widget::build_arena::paint_build(build);
        WidgetApp::new_once(move || WidgetApp::root(dock))
    } else {
        WidgetApp::new_once(move || WidgetApp::root(build()))
    };
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 900.0,
            height: 600.0,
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
    Rig { h, layout, editor }
}
fn header(h: &HeadlessHarness<WidgetApp>, label: &str) -> Rect {
    let hit = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .expect("title publishes accessible drag handle");
    let bounds = hit.bounds.expect("header has committed bounds");
    assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
    let chain = h.hit_chain(center(bounds));
    assert_eq!(chain.first().map(|entry| entry.widget), hit.widget_id());
    assert!(
        chain
            .iter()
            .skip(1)
            .any(|entry| entry.type_name.ends_with("DockPanelHeader")),
        "title hit must reach its composed header source: {chain:?}"
    );
    bounds
}
fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}
fn body(h: &HeadlessHarness<WidgetApp>, label: &str) -> Point {
    let r = header(h, label);
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height + 70.0,
    )
}
fn press(h: &mut HeadlessHarness<WidgetApp>, at: Point) {
    h.raw_mouse(MouseButton::Left, true, at, Modifiers::NONE);
}
fn release(h: &mut HeadlessHarness<WidgetApp>, at: Point) {
    h.raw_mouse(MouseButton::Left, false, at, Modifiers::NONE);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}
fn drag(h: &mut HeadlessHarness<WidgetApp>, from: Point, to: Point) {
    press(h, from);
    h.mouse_move(Point::new(from.x + 12.0, from.y));
    h.mouse_move(to);
    release(h, to);
}
fn floats(tree: &DockLayout) -> Vec<openapp_widgets::DockPanelId> {
    match tree {
        DockLayout::Float { panel, base, .. } => {
            let mut ids = vec![*panel];
            ids.extend(floats(base));
            ids
        }
        DockLayout::Split { children, .. } => {
            children.iter().flat_map(|n| floats(&n.layout)).collect()
        }
        _ => vec![],
    }
}
fn panels(tree: &DockLayout) -> Vec<openapp_widgets::DockPanelId> {
    let mut ids = match tree {
        DockLayout::Leaf(id) => vec![*id],
        DockLayout::Tabbed { panels, .. } => panels.clone(),
        DockLayout::Float { panel, base, .. } => {
            let mut ids = vec![*panel];
            ids.extend(panels(base));
            ids
        }
        DockLayout::Split { children, .. } => {
            children.iter().flat_map(|n| panels(&n.layout)).collect()
        }
    };
    ids.sort_unstable();
    ids
}
/// Every panel, in the order `panels` sorts ids (a named id
/// sorts by its hash).
fn all_panels() -> Vec<openapp_widgets::DockPanelId> {
    let mut all = vec![A, B, C];
    all.sort_unstable();
    all
}
fn siblings(
    tree: &DockLayout,
    a: openapp_widgets::DockPanelId,
    b: openapp_widgets::DockPanelId,
) -> bool {
    match tree {
        DockLayout::Split { children, .. } => {
            let direct: Vec<_> = children
                .iter()
                .filter_map(|n| {
                    if let DockLayout::Leaf(id) = &n.layout {
                        Some(*id)
                    } else {
                        None
                    }
                })
                .collect();
            direct.contains(&a) && direct.contains(&b)
                || children.iter().any(|n| siblings(&n.layout, a, b))
        }
        DockLayout::Float { base, .. } => siblings(base, a, b),
        _ => false,
    }
}
#[test]
fn header_drag_rearranges_then_floats_and_redocks_without_losing_panels() {
    common::on_main(|| {
        for retained in [false, true] {
            let mut r = mount_mode(retained);
            let from = center(header(&r.h, "Panel A"));
            let target = body(&r.h, "Panel C");
            drag(&mut r.h, from, target);
            let state = r.layout.peek();
            assert!(
                siblings(&state, A, C),
                "A docks next to actual target C: {state:?}"
            );
            assert!(
                !siblings(&state, A, B),
                "A leaves former sibling B: {state:?}"
            );
            assert!(floats(&state).is_empty());
            assert_eq!(panels(&state), all_panels());

            // The established self-body drop region is the float gesture.
            let from = center(header(&r.h, "Panel A"));
            let target = body(&r.h, "Panel A");
            drag(&mut r.h, from, target);
            assert_eq!(floats(&r.layout.peek()), vec![A]);
            assert_eq!(panels(&r.layout.peek()), all_panels());
            // Re-find after re-layout: a floating header must itself be hittable.
            let from = center(header(&r.h, "Panel A"));
            let target = body(&r.h, "Panel C");
            drag(&mut r.h, from, target);
            let state = r.layout.peek();
            assert!(floats(&state).is_empty(), "floating A re-docks: {state:?}");
            assert!(siblings(&state, A, C));
            assert_eq!(panels(&state), all_panels());
        }
    });
}
#[test]
fn pending_and_active_escape_make_later_release_inert_then_allow_a_new_drag() {
    common::on_main(|| {
        for active in [false, true] {
            let mut r = mount();
            let before = r.layout.peek();
            let from = center(header(&r.h, "Panel A"));
            let target = body(&r.h, "Panel C");
            press(&mut r.h, from);
            if active {
                r.h.mouse_move(target);
            }
            assert_eq!(
                r.h.raw_key(Key::Escape, true, Modifiers::NONE, None),
                EventResult::Handled
            );
            r.h.raw_key(Key::Escape, false, Modifiers::NONE, None);
            r.h.mouse_move(target);
            release(&mut r.h, target);
            assert_eq!(
                r.layout.peek(),
                before,
                "Escape cancels pending/active drag, active={active}"
            );
            drag(&mut r.h, from, target);
            assert!(siblings(&r.layout.peek(), A, C));
            assert!(
                !siblings(&r.layout.peek(), A, B),
                "fresh drag after cancel still works"
            );
        }
    });
}
#[test]
fn subthreshold_click_and_outside_drop_leave_layout_unchanged() {
    common::on_main(|| {
        let mut r = mount();
        let before = r.layout.peek();
        let from = center(header(&r.h, "Panel A"));
        press(&mut r.h, from);
        let close = Point::new(from.x + 1.0, from.y + 1.0);
        r.h.mouse_move(close);
        release(&mut r.h, close);
        assert_eq!(
            r.layout.peek(),
            before,
            "movement below drag threshold is just a click"
        );
        drag(&mut r.h, from, Point::new(1200.0, 900.0));
        assert_eq!(
            r.layout.peek(),
            before,
            "outside all panels is an invalid drop"
        );
    });
}
#[test]
fn dragging_editor_content_selects_text_without_starting_panel_drag() {
    common::on_main(|| {
        let mut r = mount();
        let before = r.layout.peek();
        let rect =
            r.h.widget_bounds(r.editor.widget_id().expect("mounted editor"))
                .expect("editor bounds");
        assert!(
            rect.size.height > 28.0,
            "title leaves usable editor content"
        );
        // TextField uses top alignment in the full-height dock region.
        let y = rect.origin.y + 12.0;
        drag(
            &mut r.h,
            Point::new(rect.origin.x + 12.0, y),
            Point::new(rect.origin.x + 130.0, y),
        );
        let selection = r
            .editor
            .caret()
            .expect("live caret")
            .selection()
            .expect("content drag selects text");
        assert!(selection.start < selection.end, "real nonempty selection");
        assert_eq!(r.editor.text(), TEXT);
        assert_eq!(
            r.layout.peek(),
            before,
            "text selection does not move/float panels"
        );
    });
}

/// Pointer-transparent content exposes the panel background itself, rather
/// than a child whose lack of composed-source opt-in already blocks dragging.
struct TransparentDockContent;
impl openapp_widget::Renderable for TransparentDockContent {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for TransparentDockContent {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "TransparentDockContent"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new()
            .skip_hits(openapp_widget::MappingValue::computed(move |_bounds| true))
    }
}

#[test]
fn transparent_titled_panel_body_never_becomes_the_legacy_drag_source() {
    common::on_main(|| {
        let tree = DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: [A, B, C]
                .into_iter()
                .map(|id| DockNode::new(DockLayout::leaf(id), 1.0))
                .collect(),
        };
        let layout = Signal::new_shared_payload(tree.clone());
        let observed = layout.clone();
        let before = tree.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                dock_area(tree)
                    .layout(layout)
                    .panel(dock_panel(A, TransparentDockContent).title("Panel A"))
                    .panel(dock_panel(B, common::test_box(40.0, 40.0)).title("Panel B"))
                    .panel(dock_panel(C, common::test_box(40.0, 40.0)).title("Panel C")),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 900.0,
                height: 600.0,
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
        let from = body(&h, "Panel A");
        let to = body(&h, "Panel C");
        let chain = h.hit_chain(from);
        assert!(
            chain
                .first()
                .is_some_and(|entry| entry.type_name == "DockPanel"),
            "the real hit leaf must expose the parent source gate: {chain:?}"
        );
        drag(&mut h, from, to);
        assert_eq!(
            observed.peek(),
            before,
            "titled panel background must not originate a legacy panel drag"
        );
        let from = center(header(&h, "Panel A"));
        drag(&mut h, from, to);
        let state = observed.peek();
        assert!(siblings(&state, A, C));
        assert!(
            !siblings(&state, A, B),
            "the separate title source still works"
        );
        assert_eq!(panels(&state), all_panels());
    });
}

/// PR #230 (`DockArea::layout_snapshot`): a dock bound to a persisted snapshot
/// that is one field of an application model writes a real header drag back into
/// that field synchronously, preserving the model's sibling field; an
/// application edit of the snapshot re-solves the mounted dock.
#[test]
fn snapshot_bound_dock_writes_a_header_drag_into_the_application_model() {
    common::on_main(|| {
        let tree = DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: [A, B, C]
                .into_iter()
                .map(|id| DockNode::new(DockLayout::leaf(id), 1.0))
                .collect(),
        };
        let model = Signal::new((tree.to_snapshot(), 7_u32));
        let snapshot = model.project(|m| m.0.clone(), |m, value| m.0 = value);
        let placeholder = DockLayout::restore(&snapshot.peek());
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                dock_area(placeholder)
                    .layout_snapshot(snapshot)
                    .panel(dock_panel(A, common::test_box(40.0, 40.0)).title("Panel A"))
                    .panel(dock_panel(B, common::test_box(40.0, 40.0)).title("Panel B"))
                    .panel(dock_panel(C, common::test_box(40.0, 40.0)).title("Panel C")),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 900.0,
            height: 600.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let from = center(header(&h, "Panel A"));
        let target = body(&h, "Panel C");
        drag(&mut h, from, target);
        let (saved, sibling) = model.peek();
        let state = DockLayout::restore(&saved);
        assert!(
            siblings(&state, A, C),
            "the drag is written into the application's snapshot field: {state:?}"
        );
        assert_eq!(panels(&state), all_panels());
        assert_eq!(sibling, 7, "the model's sibling field is preserved");

        // The application edits its own snapshot: the mounted dock follows.
        let floated = {
            let mut tree = DockLayout::restore(&saved);
            tree.float_panel(
                B,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    10.0, 20.0, 300.0, 200.0,
                ),
            );
            tree.to_snapshot()
        };
        model.update(|m| m.0 = floated.clone());
        for _ in 0..3 {
            let _ = h.tick();
        }
        let b = header(&h, "Panel B");
        assert!(b.size.width > 0.0, "the floated panel is still mounted");
        assert_eq!(model.peek().0, floated, "re-solving writes nothing back");
        assert_eq!(model.peek().1, 7);
    });
}
