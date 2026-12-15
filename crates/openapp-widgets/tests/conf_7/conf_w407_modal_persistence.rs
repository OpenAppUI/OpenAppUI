//! w4-07: retained modal trees must match a cold solve and retire at unmount.
//! Production geometry/work assertions run BEFORE the diagnostic fresh solve.
//! The width-dependent leaf models measurement input, not layout or commit math.
#![forbid(unsafe_code)]

use openapp_geo::{Insets, Size, WidgetId};
use std::{
    collections::HashMap,
    num::NonZeroU64,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use crate::common::{on_main, MockPainter};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::test_support::layout_work_counts_for_test;
use openapp_widget::{
    for_each, FlexDirection, ModalControl, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    Widget, WidgetArena,
};
use openapp_widgets::{column, modal_dialog, text};

const VIEW: Size = Size {
    width: 700.0,
    height: 600.0,
};
fn runtime() -> Runtime {
    static NEXT: AtomicU64 = AtomicU64::new(407_700);
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(NEXT.fetch_add(1, Ordering::Relaxed)).unwrap(),
    ))
}
fn setup() {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
}
fn tick(runtime: &mut Runtime, size: Size) {
    runtime.tick(&[], size, &mut MockPainter::new());
}
fn rect_bits(rect: Rect) -> [u32; 4] {
    [
        rect.origin.x.to_bits(),
        rect.origin.y.to_bits(),
        rect.size.width.to_bits(),
        rect.size.height.to_bits(),
    ]
}
fn snapshot(runtime: &Runtime) -> Vec<(String, [u32; 4])> {
    let arena = runtime.arena();
    let bounds: HashMap<_, _> = runtime.bounds_snapshot_for_test().into_iter().collect();
    let mut pending = vec![runtime.root().expect("root")];
    let mut out = Vec::new();
    while let Some(id) = pending.pop() {
        let widget = arena.get(id).expect("live tree node");
        let rect = *bounds
            .get(&id)
            .expect("every live fixture node has committed bounds");
        out.push((widget.type_name().to_owned(), rect_bits(rect)));
        let mut children = Vec::new();
        widget.children(&mut children);
        pending.extend(children.into_iter().rev());
    }
    assert!(!out.is_empty());
    out
}
#[track_caller]
fn assert_cold(runtime: &Runtime) {
    let before = runtime.bounds_snapshot_for_test();
    assert!(
        runtime.modal_shadow_node_count_for_test() > 0,
        "a live retained tree is required"
    );
    assert_eq!(
        runtime.check_modal_layouts_for_test(),
        Ok(1),
        "one actual modal must be independently compared"
    );
    let after: HashMap<_, _> = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .map(|(id, rect)| (id, rect_bits(rect)))
        .collect();
    let before: HashMap<_, _> = before
        .into_iter()
        .map(|(id, rect)| (id, rect_bits(rect)))
        .collect();
    assert_eq!(
        before, after,
        "diagnosis must not rewrite committed candidate geometry"
    );
}
fn label_id(runtime: &Runtime, label: &str) -> WidgetId {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find_map(|(id, _)| {
            runtime
                .arena()
                .get(id)
                .and_then(|w| w.accessibility())
                .filter(|node| node.name.as_deref() == Some(label))
                .map(|_| id)
        })
        .unwrap_or_else(|| panic!("real mounted label {label:?} is required"))
}

#[test]
fn retained_modal_matches_cold_after_edits_keyed_changes_visibility_resize_and_theme() {
    on_main(|| {
        setup();
        let mut runtime = runtime();
        let (visible, message, rows, theme) = runtime.scope_run(|| {
            (
                Signal::new(true),
                Signal::new("Seed body".to_owned()),
                Signal::new(vec![1_u64, 2]),
                Signal::new(Theme::light()),
            )
        });
        runtime.subscribe_theme(theme.clone());
        let content_rows = rows.clone();
        let dialog = runtime.scope_run(|| {
            modal_dialog(
                visible.clone(),
                column().child(text(message.clone())).child(for_each(
                    move || content_rows.get(),
                    |id| *id,
                    |id| text(format!("Keyed row {id}")),
                )),
            )
            .title("Persistent dialog")
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(dialog));
        runtime.set_root(root);
        for _ in 0..3 {
            tick(&mut runtime, VIEW);
        }
        assert_eq!(runtime.dialog_stack_depth(), 1);
        let retained = label_id(&runtime, "Keyed row 1");
        let removed = label_id(&runtime, "Keyed row 2");
        assert_cold(&runtime);

        message.set("A longer edited modal body".to_owned());
        tick(&mut runtime, VIEW);
        let _ = label_id(&runtime, "A longer edited modal body");
        assert_cold(&runtime);

        let old_nodes = runtime.modal_shadow_node_count_for_test();
        rows.set(vec![1, 2, 3]);
        tick(&mut runtime, VIEW);
        assert_eq!(
            label_id(&runtime, "Keyed row 1"),
            retained,
            "keyed survivor identity"
        );
        let _ = label_id(&runtime, "Keyed row 3");
        assert!(
            runtime.modal_shadow_node_count_for_test() > old_nodes,
            "new row must enter the retained tree"
        );
        assert_cold(&runtime);

        rows.set(vec![1, 3]);
        tick(&mut runtime, VIEW);
        tick(&mut runtime, VIEW); // canonical deferred-drop drain, no diagnostic repair
        assert!(
            runtime.arena().get(removed).is_none(),
            "removed keyed child must leave the arena"
        );
        assert_eq!(label_id(&runtime, "Keyed row 1"), retained);
        assert_eq!(
            runtime.modal_shadow_node_count_for_test(),
            old_nodes,
            "removed node must leave the retained tree"
        );
        assert_cold(&runtime);

        let resized = Size {
            width: 530.0,
            height: 440.0,
        };
        let before = snapshot(&runtime);
        tick(&mut runtime, resized);
        assert_ne!(
            snapshot(&runtime),
            before,
            "viewport edit must change actual candidate geometry"
        );
        assert_cold(&runtime);

        let before = snapshot(&runtime);
        let mut larger = Theme::light();
        larger.type_scale.body *= 1.5;
        larger.type_scale.heading *= 1.5;
        theme.set(larger);
        tick(&mut runtime, resized);
        assert_ne!(
            snapshot(&runtime),
            before,
            "type-ramp edit must change actual candidate geometry"
        );
        assert_cold(&runtime);

        visible.set(false);
        tick(&mut runtime, resized);
        assert_eq!(runtime.dialog_stack_depth(), 0);
        assert_eq!(runtime.modal_shadow_node_count_for_test(), 0);
        assert_eq!(runtime.check_modal_layouts_for_test(), Ok(0));
        visible.set(true);
        tick(&mut runtime, resized);
        assert_eq!(runtime.dialog_stack_depth(), 1);
        assert_cold(&runtime);
    });
}

#[test]
fn fifty_modal_mounts_retire_every_persistent_shadow_tree() {
    on_main(|| {
        setup();
        let mut runtime = runtime();
        let visible = runtime.scope_run(|| Signal::new(false));
        let dialog =
            runtime.scope_run(|| modal_dialog(visible.clone(), text("Repeated modal body")));
        let (root, _) = runtime.insert_dyn_scoped(Box::new(dialog));
        runtime.set_root(root);
        tick(&mut runtime, VIEW);
        let baseline = runtime.modal_shadow_node_count_for_test();
        assert_eq!(baseline, 0);
        for cycle in 0..50 {
            visible.set(true);
            tick(&mut runtime, VIEW);
            assert_eq!(runtime.dialog_stack_depth(), 1, "open cycle {cycle}");
            assert!(runtime.modal_shadow_node_count_for_test() > baseline);
            assert_cold(&runtime);
            visible.set(false);
            tick(&mut runtime, VIEW);
            assert_eq!(runtime.dialog_stack_depth(), 0, "close cycle {cycle}");
            assert_eq!(
                runtime.modal_shadow_node_count_for_test(),
                baseline,
                "retire cycle {cycle}"
            );
            assert_eq!(runtime.check_modal_layouts_for_test(), Ok(0));
        }
    });
}

// Same width-dependent measurement contract as memo_p71: both inputs consume
// 192×40 at wide width; at 100px the new input needs 60px, the old only40px.
struct WrapLeaf {
    marker: Signal<u32>,
}
impl Renderable for WrapLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WrapLeaf {
    fn type_name(&self) -> &'static str {
        "W407WrapLeaf"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, _: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let glyphs: f32 = if self.marker.get() == 0 { 20.0 } else { 25.0 };
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                match width {
                    Some(width) => Size {
                        width: (glyphs * 10.0).min(width),
                        height: (glyphs / (width / 10.0).floor().max(1.0)).ceil() * 20.0,
                    },
                    None => Size {
                        width: glyphs * 10.0,
                        height: 20.0,
                    },
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}
struct ModalColumn {
    visible: Signal<bool>,
    marker: Signal<u32>,
    child: Option<WidgetId>,
}
impl Renderable for ModalColumn {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ModalColumn {
    fn type_name(&self) -> &'static str {
        "W407ModalColumn"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = Some(
            arena
                .insert_dyn(Box::new(WrapLeaf {
                    marker: self.marker.clone(),
                }))
                .0,
        );
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_padding(Insets::uniform(4.0)))
    }
    fn as_modal_control(&self) -> Option<ModalControl> {
        Some(
            ModalControl::new(self.visible.clone())
                .dismiss_on_escape(false)
                .dismiss_on_outside_click(false),
        )
    }
}
fn wrap_rig(marker: u32, size: Size) -> (Runtime, Signal<u32>, WidgetId) {
    let mut runtime = runtime();
    let (visible, marker) = runtime.scope_run(|| (Signal::new(true), Signal::new(marker)));
    let (root, _) = runtime.insert_dyn_scoped(Box::new(ModalColumn {
        visible,
        marker: marker.clone(),
        child: None,
    }));
    runtime.set_root(root);
    for _ in 0..3 {
        tick(&mut runtime, size);
    }
    assert_eq!(runtime.dialog_stack_depth(), 1);
    let leaf = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find_map(|(id, _)| {
            (runtime.arena().get(id).unwrap().type_name() == "W407WrapLeaf").then_some(id)
        })
        .unwrap();
    (runtime, marker, leaf)
}
fn leaf_rect(runtime: &Runtime, leaf: WidgetId) -> Rect {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| *id == leaf)
        .unwrap()
        .1
}

#[test]
fn modal_equal_size_downgrade_preserves_new_measurement_across_resize() {
    on_main(|| {
        setup();
        let wide = Size {
            width: 200.0,
            height: 300.0,
        };
        let narrow = Size {
            width: 108.0,
            height: 300.0,
        };
        let (mut warm, marker, leaf) = wrap_rig(0, wide);
        let original = snapshot(&warm);
        let old = leaf_rect(&warm, leaf);
        assert_eq!(
            [old.size.width.to_bits(), old.size.height.to_bits()],
            [192.0_f32.to_bits(), 40.0_f32.to_bits()]
        );
        marker.set(2);
        let _ = warm.flush_signals();
        let dirty = warm.arena().dirty_bits_for(leaf).unwrap();
        assert!(
            dirty.paint_dirty() && !dirty.layout_dirty(),
            "edit must really take modal-owner equal-size downgrade"
        );
        let _ = layout_work_counts_for_test();
        tick(&mut warm, wide);
        assert_eq!(
            layout_work_counts_for_test(),
            (0, 0),
            "same-size edit must not solve either tree"
        );
        assert_eq!(
            snapshot(&warm),
            original,
            "same-size edit keeps candidate geometry"
        );
        tick(&mut warm, narrow);
        let resized = leaf_rect(&warm, leaf);
        assert_eq!(
            [resized.size.width.to_bits(), resized.size.height.to_bits()],
            [100.0_f32.to_bits(), 60.0_f32.to_bits()],
            "resize must use NEW content, not the cached old closure"
        );
        let (cold, _, cold_leaf) = wrap_rig(2, narrow);
        let (old_cold, _, old_leaf) = wrap_rig(0, narrow);
        assert_eq!(
            leaf_rect(&old_cold, old_leaf).size.height.to_bits(),
            40.0_f32.to_bits(),
            "old input is a negative control"
        );
        assert_eq!(rect_bits(resized), rect_bits(leaf_rect(&cold, cold_leaf)));
        assert_eq!(
            snapshot(&warm),
            snapshot(&cold),
            "fresh arena, same final declaration, complete DFS geometry bits"
        );
        // No fresh diagnostic solve has run on warm before these assertions.
        assert_cold(&warm);
        assert_cold(&cold);
    });
}

/// The declared modal target, rather than the first focusable, wins on mount.
#[test]
fn declared_modal_initial_focus_is_final_in_the_mount_frame() {
    struct Choice;
    impl Renderable for Choice {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect) {}
    }
    impl Widget for Choice {
        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::new(Size {
                width: 80.0,
                height: 24.0,
            }))
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn is_focusable(&self) -> bool {
            true
        }
        fn layout_style(&self) -> openapp_widget::LayoutStyle {
            openapp_widget::LayoutStyle::default()
                .with_width(openapp_style::Dimension::Px(80.0))
                .with_height(openapp_style::Dimension::Px(24.0))
        }
    }
    struct DeclaredTarget {
        visible: Signal<bool>,
        children: Vec<WidgetId>,
    }
    impl Renderable for DeclaredTarget {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect) {}
    }
    impl Widget for DeclaredTarget {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn register_children(&mut self, arena: &mut WidgetArena) {
            self.children.push(arena.insert_dyn(Box::new(Choice)).0);
            self.children.push(arena.insert_dyn(Box::new(Choice)).0);
        }
        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(self.children.iter().copied());
        }
        fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
            Some(TaffyStyleContribution::flex(FlexDirection::Column))
        }
        fn as_modal_control(&self) -> Option<ModalControl> {
            let target = self.children.get(1).copied();
            Some(
                ModalControl::new(self.visible.clone())
                    .dismiss_on_escape(false)
                    .dismiss_on_outside_click(false)
                    .initial_focus(Rc::new(move |_| target)),
            )
        }
    }
    on_main(|| {
        let mut rt = runtime();
        let visible = rt.scope_run(|| Signal::new(true));
        let (root, _) = rt.insert_dyn_scoped(Box::new(DeclaredTarget {
            visible,
            children: Vec::new(),
        }));
        rt.set_root(root);
        let target = {
            let arena = rt.arena();
            let mut children = Vec::new();
            arena.get(root).unwrap().children(&mut children);
            assert_eq!(children.len(), 2);
            children[1]
        };
        tick(&mut rt, VIEW);
        assert_eq!(
            rt.focus().focused().map(|handle| handle.id()),
            Some(target),
            "mount frame keeps the exact ModalControl target"
        );
        assert!(rt
            .bounds_for_test_support()
            .get(target)
            .is_some_and(|rect| rect.size.width > 0.0 && rect.size.height > 0.0));
        let work = rt.root_solve_work_for_test();
        tick(&mut rt, VIEW);
        assert_eq!(rt.focus().focused().map(|handle| handle.id()), Some(target));
        assert_eq!(
            rt.root_solve_work_for_test(),
            work,
            "unchanged focus introduces no idle solve"
        );
    });
}
