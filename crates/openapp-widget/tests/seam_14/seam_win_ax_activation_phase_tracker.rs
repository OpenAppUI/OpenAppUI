//! plat-02: activation must request one complete tree before incremental updates.
use openapp_widget::adapter_handle::{ActivationPhaseTracker, AdapterDemand};

#[test]
fn activation_requires_successful_full_tree_before_incremental() {
    let tracker = ActivationPhaseTracker::default();
    assert_eq!(tracker.demand(), AdapterDemand::Inactive);
    tracker.on_update_result(false);
    assert_eq!(tracker.demand(), AdapterDemand::Inactive);
    tracker.on_request_initial_tree();
    assert_eq!(tracker.demand(), AdapterDemand::FullTree);
    tracker.on_update_result(false);
    assert_eq!(tracker.demand(), AdapterDemand::FullTree);
    tracker.on_update_result(true);
    assert_eq!(tracker.demand(), AdapterDemand::Incremental);
}

#[test]
fn repeated_activation_requires_another_complete_tree() {
    let tracker = ActivationPhaseTracker::default();
    tracker.on_request_initial_tree();
    tracker.on_update_result(true);
    tracker.on_request_initial_tree();
    assert_eq!(tracker.demand(), AdapterDemand::FullTree);
}

#[cfg(all(windows, feature = "__test-support"))]
mod live {
    use super::*;
    use openapp_geo::Size;
    use openapp_paint::Painter;
    use openapp_platform::{
        App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId,
    };
    use openapp_widget::adapter_handle::AdapterHandle;
    use openapp_widget::register_action_handler;
    use std::sync::Arc;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_GETOBJECT};

    #[derive(Default)]
    struct Probe {
        adapters: Vec<(WindowHandle, AdapterHandle)>,
        failure: Option<String>,
        shown: bool,
        worker: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
        worker_done: bool,
        action_received: bool,
        verified: std::rc::Rc<std::cell::Cell<bool>>,
    }
    impl App for Probe {
        fn window_created(&mut self, _: WindowId, _: &WindowConfig, handle: &WindowHandle) {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_eq!(
                    handle.is_visible_for_test_support(),
                    Some(false),
                    "adapter must install before showing"
                );
                let hwnd = handle.hwnd().expect("registered HWND");
                let router = Arc::new(register_action_handler(|_| {}));
                let adapter = AdapterHandle::windows_from_hwnd(hwnd, router);
                assert_eq!(adapter.demand(), AdapterDemand::Inactive);
                // SAFETY: synchronous query targets only the probe's own live HWND.
                let result = unsafe {
                    SendMessageW(
                        HWND(hwnd as _),
                        WM_GETOBJECT,
                        Some(WPARAM(0)),
                        Some(LPARAM(-25)),
                    )
                };
                assert_ne!(result.0, 0, "UIA root provider must be returned");
                assert_eq!(adapter.demand(), AdapterDemand::FullTree);
                let root_id = accesskit::NodeId(1);
                let mut root = accesskit::Node::new(accesskit::Role::Window);
                let button_id = accesskit::NodeId(2);
                root.set_children(vec![button_id]);
                let mut button = accesskit::Node::new(accesskit::Role::Button);
                button.set_label("Windows invoke café 😀");
                button.add_action(accesskit::Action::Click);
                button.set_bounds(accesskit::Rect::new(0.0, 0.0, 100.0, 40.0));
                // A hidden window has no host focus. AccessKit can consume a full
                // tree yet return None for queued events: that still completes activation.
                adapter.update_if_active(openapp_widget::AxTreeUpdate::from(
                    accesskit::TreeUpdate {
                        nodes: vec![(root_id, root), (button_id, button)],
                        tree: Some(accesskit::Tree::new(root_id)),
                        focus: root_id,
                        tree_id: accesskit::TreeId::ROOT,
                    },
                ));
                assert_eq!(adapter.demand(), AdapterDemand::Incremental);
                self.adapters.push((handle.clone(), adapter));
                if self.adapters.len() == 1 {
                    WindowHandle::open(
                        WindowConfig::default()
                            .title("plat-02 deferred adapter probe")
                            .backend(openapp_platform::Backend::Softbuffer),
                    )
                    .unwrap();
                }
            }));
            if let Err(error) = result {
                self.failure = Some(
                    error
                        .downcast_ref::<String>()
                        .cloned()
                        .unwrap_or_else(|| "native adapter assertion failed".into()),
                );
                openapp_platform::request_quit();
            }
        }
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn about_to_wait(&mut self) -> NextWake {
            if self.failure.is_none() && self.adapters.len() == 2 {
                self.shown = self
                    .adapters
                    .iter()
                    .all(|(h, _)| h.is_visible_for_test_support() == Some(true));
                if !self.shown {
                    self.failure =
                        Some("created window was not shown after adapter installation".into());
                }
                if self.worker.is_none() && self.failure.is_none() {
                    let hwnd = self.adapters[0].0.hwnd().unwrap();
                    let (sender, receiver) = std::sync::mpsc::channel();
                    self.worker = Some(receiver);
                    std::thread::spawn(move || {
                        let result = std::panic::catch_unwind(|| invoke_button(hwnd))
                            .map_err(|_| "UIA worker assertion failed".to_owned())
                            .and_then(|r| r.map_err(|e| e.to_string()));
                        sender.send(result).unwrap();
                        openapp_platform::wake_event_loop();
                    });
                }
                if let Some(receiver) = &self.worker {
                    if let Ok(result) = receiver.try_recv() {
                        self.worker_done = true;
                        if let Err(error) = result {
                            self.failure = Some(error);
                        }
                    }
                }
                // The AT worker only queues. The actual router drains on this
                // owner thread, the same door Runtime::tick uses.
                let requests = openapp_widget::drain_pending_actions(self.adapters[0].1.router());
                for request in requests {
                    if request.target_tree == accesskit::TreeId::ROOT
                        && request.target_node == accesskit::NodeId(2)
                        && request.action == accesskit::Action::Click
                    {
                        self.action_received = true;
                    } else if request.target_tree != accesskit::TreeId::ROOT
                        || request.target_node != accesskit::NodeId(2)
                        || request.action != accesskit::Action::Focus
                    {
                        self.failure = Some(format!("unexpected UIA action: {request:?}"));
                    }
                    // UIA can request focus before invocation. Focus alone
                    // never satisfies the required invocation assertion.
                }
                if self.failure.is_some() || (self.worker_done && self.action_received) {
                    self.verified
                        .set(self.shown && self.failure.is_none() && self.action_received);
                    if let Some(error) = &self.failure {
                        eprintln!("native UIA probe: {error}");
                    }
                    openapp_platform::request_quit();
                }
            }
            NextWake::Soon
        }
        fn on_window_close(&mut self, id: WindowId) -> bool {
            self.adapters.retain(|(handle, _)| handle.id() != id);
            true
        }
    }

    fn invoke_button(hwnd: isize) -> windows::core::Result<()> {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        };
        use windows::Win32::UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
            UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_InvokePatternId,
            UIA_NamePropertyId,
        };
        // SAFETY: a dedicated test worker initializes its own COM apartment.
        // All interfaces leave scope before the matching uninitialize guard.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            struct Apartment;
            impl Drop for Apartment {
                fn drop(&mut self) {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
            let _apartment = Apartment;
            let client: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let root = client.ElementFromHandle(HWND(hwnd as _))?;
            let condition = client.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &windows::Win32::System::Variant::VARIANT::from(UIA_ButtonControlTypeId.0),
            )?;
            let name = client.CreatePropertyCondition(
                UIA_NamePropertyId,
                &windows::Win32::System::Variant::VARIANT::from("Windows invoke café 😀"),
            )?;
            let condition = client.CreateAndCondition(&condition, &name)?;
            let button = root.FindFirst(TreeScope_Descendants, &condition)?;
            assert_eq!(button.CurrentName()?.to_string(), "Windows invoke café 😀");
            let invoke: IUIAutomationInvokePattern =
                button.GetCurrentPatternAs(UIA_InvokePatternId)?;
            invoke.Invoke()?;
        }
        Ok(())
    }

    #[test]
    #[ignore = "real Windows desktop required; run manually with __test-support and --run-ignored only"]
    fn hidden_initial_and_deferred_windows_activate_then_show() {
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(15));
            std::process::exit(2);
        });
        let verified = std::rc::Rc::new(std::cell::Cell::new(false));
        let probe = Probe {
            verified: verified.clone(),
            ..Probe::default()
        };
        openapp_platform::run_app(
            WindowConfig::default()
                .title("plat-02 adapter probe")
                .backend(openapp_platform::Backend::Softbuffer),
            probe,
        )
        .unwrap();
        assert!(
            verified.get(),
            "initial/deferred hidden activation and show ordering must complete"
        );
    }
}
