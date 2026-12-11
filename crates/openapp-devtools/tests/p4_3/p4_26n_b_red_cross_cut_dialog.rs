//! Per-window dialog Escape isolation through actual window dispatch. (The live
//! "a dialog in the inspected app does not steal the inspector's focus"
//! readback is in the harness-less `native_lifecycle` target, card `w5-68`.)
use openapp_paint::test_support::MockPainter;
use openapp_platform::{App as _, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=real inspector Escape leaves inspected modal open while same Escape dispatched to inspected window closes it
#[test]
fn escape_in_devtools_does_not_close_inspected_dialog() {
    crate::common::on_main(|| {
        let mut inspector = crate::common::lifecycle::Inspector::new();
        let visible = inspector
            .app
            .runtime(WindowId::MAIN)
            .unwrap()
            .scope_run(|| Signal::new(true));
        let state = visible.clone();
        inspector.app.set_body(WindowId::MAIN, move || {
            WidgetApp::root(openapp_widgets::modal_dialog(
                state,
                openapp_widgets::button("Inspected modal"),
            ))
        });
        inspector.app.draw(
            WindowId::MAIN,
            &mut MockPainter::new(),
            crate::common::lifecycle::SIZE,
        );
        assert_eq!(
            inspector
                .app
                .runtime(WindowId::MAIN)
                .unwrap()
                .dialog_stack_depth(),
            1,
            "real inspected modal is mounted"
        );
        let root = inspector.app.runtime(inspector.window).unwrap().root();
        inspector
            .app
            .runtime_mut(inspector.window)
            .unwrap()
            .set_focus(root);
        let escape = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build();
        inspector.app.on_event(inspector.window, &escape);
        assert!(
            visible.get(),
            "inspector Escape must not dismiss inspected modal"
        );
        assert_eq!(
            inspector
                .app
                .runtime(WindowId::MAIN)
                .unwrap()
                .dialog_stack_depth(),
            1
        );
        // Positive control proves the modal can dismiss, just through its own window.
        inspector.app.on_event(WindowId::MAIN, &escape);
        assert!(
            !visible.get(),
            "same Escape routed to inspected window dismisses its dialog"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=dedicated CmdF respects real runtime modal boundary and preserves generic fallback
#[test]
fn dedicated_find_cannot_focus_search_behind_modal() {
    use openapp_geo::WidgetId;
    use openapp_widget::{OverlayDismissPolicy, PaintCtx, Renderable, Runtime, Widget};
    struct Node {
        children: Vec<WidgetId>,
        search: Option<WidgetId>,
    }
    impl Renderable for Node {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Node {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn children(&self, out: &mut Vec<WidgetId>) {
            out.extend(&self.children);
        }
        fn is_focusable(&self) -> bool {
            true
        }
        fn find_focus_target(&self) -> Option<WidgetId> {
            self.search
        }
    }
    crate::common::on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let leaf = |runtime: &mut Runtime| {
            runtime
                .arena_mut()
                .insert_dyn(Box::new(Node {
                    children: vec![],
                    search: None,
                }))
                .0
        };
        let search = leaf(&mut runtime);
        let modal_field = leaf(&mut runtime);
        let detached_search = leaf(&mut runtime);
        let modal = runtime
            .arena_mut()
            .insert_dyn(Box::new(Node {
                children: vec![modal_field],
                search: Some(detached_search),
            }))
            .0;
        let root = runtime
            .arena_mut()
            .insert_dyn(Box::new(Node {
                children: vec![search, modal],
                search: Some(search),
            }))
            .0;
        runtime.set_root(root);
        let cmd_f = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".into()),
            modifiers: Modifiers::NONE.with_accelerator(true),
            repeat: false,
        }
        .build();
        runtime.set_focus(Some(modal_field));
        runtime.dispatch_event(&cmd_f);
        assert_eq!(
            runtime.focus().focused().unwrap().id(),
            search,
            "without modal, ancestor's active search field receives CmdF"
        );
        runtime.set_focus(Some(modal_field));
        let dialog = runtime.push_dialog(
            modal,
            OverlayDismissPolicy::new(true, true),
            None,
            Box::new(|| {}),
        );
        runtime.dispatch_event(&cmd_f);
        assert_ne!(
            runtime.focus().focused().map(|h| h.id()),
            Some(search),
            "CmdF must not escape modal into background search"
        );
        assert_eq!(runtime.dialog_stack_topmost_id(), Some(modal));
        assert!(runtime.pop_dialog(dialog));
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=structural hidden modal visibility schedules its own native frame without a forced draw
#[test]
fn hidden_modal_visibility_change_schedules_its_own_frame() {
    use openapp_platform::NextWake;
    crate::common::on_main(|| {
        let saved = std::rc::Rc::new(std::cell::RefCell::new(None));
        let build_saved = saved.clone();
        let mut app = WidgetApp::new_once(move || {
            let visible = Signal::new(false);
            *build_saved.borrow_mut() = Some(visible.clone());
            WidgetApp::root(openapp_widgets::modal_dialog(
                visible,
                openapp_widgets::button("Modal body"),
            ))
        });
        let size = crate::common::lifecycle::SIZE;
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        let visible = saved.borrow().as_ref().unwrap().clone();
        assert_eq!(app.runtime(WindowId::MAIN).unwrap().dialog_stack_depth(), 0);
        visible.set(true);
        assert!(matches!(app.about_to_wait(), NextWake::Soon));
        assert!(
            app.window_needs_redraw(WindowId::MAIN),
            "visibility alone must select the window for native redraw"
        );
        // Draw only after the real scheduling predicates request it.
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        assert_eq!(app.runtime(WindowId::MAIN).unwrap().dialog_stack_depth(), 1);
        visible.set(false);
        assert!(matches!(app.about_to_wait(), NextWake::Soon));
        assert!(app.window_needs_redraw(WindowId::MAIN));
        app.draw(WindowId::MAIN, &mut MockPainter::new(), size);
        assert_eq!(app.runtime(WindowId::MAIN).unwrap().dialog_stack_depth(), 0);
    });
}
