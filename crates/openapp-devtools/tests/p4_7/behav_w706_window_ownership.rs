//! One public opening door, one actual session, no implicit owner window.
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_widget::WidgetApp;
fn id(raw: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(raw).unwrap())
}
#[test]
fn public_open_refuses_missing_owner_and_wrong_subject_before_minting_another_window() {
    crate::common::on_main(|| {
        let mut resets = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut resets,
            openapp_platform::__test_resets(),
        )
        .unwrap();
        let owner = id(317);
        let missing = id(399);
        let app = WidgetApp::new_as(owner, || {
            WidgetApp::root(openapp_widgets::text("Inspected"))
        })
        .with_per_window_body(|_| openapp_devtools::build_devtools_root_widget());
        let (cell, dispatcher) = app.install_for_test_support();
        let previous =
            openapp_platform::window::install_window_open_dispatcher_for_test_support(dispatcher);
        let handle =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        if let Some(tool) = openapp_devtools::devtools_opened_window_id() {
            openapp_platform::window::notify_window_close_observers_for_test_support(tool);
        }
        let before = cell.borrow().runtime_count();
        assert!(
            matches!(WindowHandle::open(WindowConfig::default().owned_by(missing)),
            Err(openapp_platform::PlatformError::MissingWindowOwner{owner:refused}) if refused==missing)
        );
        assert_eq!(
            openapp_devtools::open_devtools_window(handle, missing),
            Err(openapp_devtools::OpenError::MissingOwner { owner: missing })
        );
        assert_eq!(
            cell.borrow().runtime_count(),
            before,
            "missing owner cannot allocate a window"
        );
        assert!(
            openapp_devtools::devtools_opened_window_id().is_none(),
            "missing owner cannot publish a session"
        );
        assert_eq!(
            openapp_devtools::open_devtools_window(handle, owner),
            Ok(())
        );
        let tool = openapp_devtools::devtools_opened_window_id().unwrap();
        assert_ne!(tool, owner);
        assert_ne!(tool, WindowId::MAIN);
        assert_eq!(cell.borrow().runtime_count(), before + 1);
        assert_eq!(
            openapp_devtools::open_devtools_window(handle, owner),
            Ok(())
        );
        assert_eq!(
            cell.borrow().runtime_count(),
            before + 1,
            "same-subject open is idempotent"
        );
        assert_eq!(
            openapp_devtools::open_devtools_window(handle, missing),
            Err(openapp_devtools::OpenError::SubjectMismatch {
                inspected: owner,
                requested: missing
            })
        );
        assert_eq!(
            cell.borrow().runtime_count(),
            before + 1,
            "wrong subject cannot silently retarget or mint"
        );
        // The real production factory reads the same opened subject under
        // the actual receiving tool arena; not a detached fixture alias.
        let native = openapp_platform::window::empty_window_handle_for_test_support(tool);
        cell.borrow_mut().window_created(
            tool,
            &WindowConfig::default()
                .kind(openapp_platform::WindowKind::FrameworkChrome)
                .owned_by(owner),
            &native,
        );
        let state = openapp_paint::WindowPainterState::for_test_raster((600, 400));
        let mut painter = openapp_paint::SkiaPainter::begin_test_frame_into(
            state,
            (600, 400),
            1.0,
            openapp_paint::Color::rgb(40, 40, 42),
        );
        cell.borrow_mut().draw(
            tool,
            &mut painter,
            openapp_geo::Size {
                width: 600.0,
                height: 400.0,
            },
        );
        let _ = painter.end_test_frame_into();
        {
            let app = cell.borrow();
            let rt = app.runtime(tool).unwrap();
            let arena = rt.arena();
            assert!(rt.descendants(rt.root().unwrap()).iter().any(|id|arena.get(*id).is_some_and(|widget|widget.type_name()=="DevToolsRoot")),
                "production opened-session factory mounts the real shell in the declared tool window");
        }
        let first_root = cell.borrow().runtime(tool).unwrap().root();
        cell.borrow_mut().window_created(
            tool,
            &WindowConfig::default()
                .kind(openapp_platform::WindowKind::FrameworkChrome)
                .owned_by(owner),
            &native,
        );
        assert_eq!(
            cell.borrow().runtime(tool).unwrap().root(),
            first_root,
            "repeat callback cannot rebuild an existing body"
        );
        openapp_platform::window::notify_window_close_observers_for_test_support(tool);
        assert!(openapp_devtools::devtools_opened_window_id().is_none());
        // Release the app-capturing dispatcher through its existing swap door
        // before invoking the guarded reset. No raw reset while a tree is live.
        drop(cell);
        let retired = openapp_platform::window::install_window_open_dispatcher_for_test_support(
            Box::new(|_| {
                Err(openapp_platform::PlatformError::RuntimeNotStarted {
                    message: "retired fixture".into(),
                })
            }),
        );
        drop(retired);
        resets
            .reset_selected(&["openapp_platform::window::open_dispatcher"])
            .unwrap();
        if let Some(previous) = previous {
            let _ =
                openapp_platform::window::install_window_open_dispatcher_for_test_support(previous);
        }
    });
}
#[test]
fn actual_production_queue_keeps_declared_owner_and_refuses_unknown_owner_without_enqueue() {
    crate::common::on_main(|| {
        let mut resets = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut resets,
            openapp_platform::__test_resets(),
        )
        .unwrap();
        let owner = id(417);
        let missing = id(499);
        resets
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .unwrap();
        let app = WidgetApp::new_as(owner, || {
            WidgetApp::root(openapp_widgets::text("Actual owner"))
        });
        let _guard = openapp_platform::window::install_production_dispatcher_for_test_support();
        let before = openapp_platform::window::open_window_request_count_for_test_support();
        assert!(
            matches!(WindowHandle::open(WindowConfig::default().owned_by(missing)),
            Err(openapp_platform::PlatformError::MissingWindowOwner{owner:refused}) if refused==missing)
        );
        assert_eq!(
            openapp_platform::window::open_window_request_count_for_test_support(),
            before
        );
        assert!(openapp_platform::window::drain_deferred_queue_for_test_support().is_empty());
        let child = WindowHandle::open(WindowConfig::default().owned_by(owner)).unwrap();
        let queued = openapp_platform::window::drain_deferred_queue_for_test_support();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].0, child.id());
        assert_eq!(queued[0].1.owner, Some(owner));
        assert_eq!(
            openapp_platform::window::open_window_request_count_for_test_support(),
            before + 1
        );
        drop(app);
        resets
            .reset_selected(&["openapp_platform::window::open_dispatcher"])
            .unwrap();
    });
}
