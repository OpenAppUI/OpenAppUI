//! Real umbrella WidgetApp installs native bars and drains popup requests after runtime dispatch.
use openapp::WidgetApp;
use openapp_geo::{Point, Size};
use openapp_paint::Painter;
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowHandle, WindowId};
use openapp_platform_services::{ActionId, MenuDef, MenuItem, MenuRole};
use openapp_signals::{Event, SignalRuntime};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetMenu, PostMessageW, WM_CANCELMODE, WM_KEYDOWN};
#[test]
#[ignore = "real owned Windows WidgetApp menu/popup; run separately on the native desktop"]
fn native_widget_app_installs_bar_and_presents_context_after_dispatch() {
    openapp_test_worker::on_main(|| {
        struct Probe {
            inner: WidgetApp,
            handle: Option<WindowHandle>,
            tested: bool,
            painted: bool,
            completed: Rc<Cell<bool>>,
        }
        impl App for Probe {
            fn primary_window(&self) -> WindowId {
                self.inner.primary_window()
            }
            fn window_created(
                &mut self,
                id: WindowId,
                config: &WindowConfig,
                handle: &WindowHandle,
            ) {
                self.inner.window_created(id, config, handle);
                self.handle = Some(handle.clone());
                let hwnd = HWND(handle.hwnd().unwrap() as *mut _);
                // SAFETY: query only the framework-created live owner.
                assert!(
                    !unsafe { GetMenu(hwnd) }.0.is_null(),
                    "the real WidgetApp hook must bind and install the native bar"
                );
                assert!(openapp_platform_services::windows::menu::is_active(id));
                assert!(
                    !openapp_platform_services::menu::registry::has_menu_bar(id),
                    "native activation suppresses the drawn inset"
                );
            }
            fn on_window_close(&mut self, id: WindowId) -> bool {
                self.inner.on_window_close(id)
            }
            fn on_event(&mut self, id: WindowId, event: &UiEvent) -> EventResult {
                self.inner.on_event(id, event)
            }
            fn draw(&mut self, id: WindowId, painter: &mut dyn Painter, size: Size) {
                self.inner.draw(id, painter, size);
                self.painted = true;
            }
            fn about_to_wait(&mut self) -> NextWake {
                if self.painted && !self.tested {
                    self.tested = true;
                    let handle = self.handle.as_ref().unwrap();
                    let hwnd = handle.hwnd().unwrap();
                    let chosen = Rc::new(Cell::new(0));
                    let count = chosen.clone();
                    let _ = openapp_widget::take_native_context_menu_request_count_for_test();
                    let selections = Event::new();
                    let _selection_subscription = selections.subscribe(move |id: &ActionId| {
                        assert_eq!(id, &ActionId::from("widget-popup.select"));
                        count.set(count.get() + 1);
                    });
                    openapp_widget::queue_native_context_menu_request(
                    openapp_widget::NativeContextMenuRequest {
                        at: Point::new(25.0, 25.0),
                        items: vec![
                            openapp_platform_services::windows::context_menu::NativeContextItem {
                                label: "Widget popup 空".into(),
                                shortcut: None,
                                enabled: true,
                                item: MenuItem::item("Widget popup 空", None, "widget-popup.select", selections),
                            },
                        ],
                        fallback: Box::new(|_| {
                            panic!("a live WidgetApp must present the native popup")
                        }),
                    },
                );
                    let select = std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(100));
                        // SAFETY: messages target only this test's known live native owner.
                        unsafe {
                            PostMessageW(
                                Some(HWND(hwnd as *mut _)),
                                WM_KEYDOWN,
                                WPARAM(0x28),
                                LPARAM(0),
                            )
                            .unwrap();
                            PostMessageW(
                                Some(HWND(hwnd as *mut _)),
                                WM_KEYDOWN,
                                WPARAM(0x0d),
                                LPARAM(0),
                            )
                            .unwrap();
                        }
                        std::thread::sleep(Duration::from_millis(350));
                        unsafe {
                            PostMessageW(
                                Some(HWND(hwnd as *mut _)),
                                WM_CANCELMODE,
                                Default::default(),
                                Default::default(),
                            )
                            .unwrap();
                        }
                    });
                    // The genuine app dispatch unwinds its runtime before draining the request.
                    self.inner.on_event(
                        handle.id(),
                        &openapp_platform::input_recipe::MouseMove {
                            pos: Point::new(10.0, 10.0),
                            modifiers: Default::default(),
                        }
                        .build(),
                    );
                    select.join().unwrap();
                    assert_eq!(
                        chosen.get(),
                        0,
                        "native tracking queues the keyed row without invoking app code"
                    );
                    self.inner.on_event(
                        handle.id(),
                        &openapp_platform::input_recipe::MouseMove {
                            pos: Point::new(10.0, 10.0),
                            modifiers: Default::default(),
                        }
                        .build(),
                    );
                    SignalRuntime::flush();
                    assert_eq!(chosen.get(), 1);
                    assert_eq!(openapp_widget::native_context_menu_request_count(), 1);
                    assert!(openapp_platform_services::windows::menu::is_active(
                        handle.id()
                    ));
                    self.completed.set(true);
                    openapp_platform::request_quit();
                }
                self.inner.about_to_wait()
            }
        }
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::text_field(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("Native menu probe"),
                ))
                .build(),
            )
        })
        .menu_bar_presentation(openapp::MenuBarPresentation::Native)
        .with_menu_bar(MenuDef::new(
            "root",
            vec![MenuItem::submenu(MenuDef::new(
                "File",
                vec![MenuItem::predefined(MenuRole::Copy)],
            ))],
        ));
        let config = WindowConfig::default()
            .title("svc-19 owned WidgetApp menu")
            .backend(openapp_platform::Backend::Softbuffer);
        let completed = Rc::new(Cell::new(false));
        openapp_platform::run_app_pumped(
            config,
            Probe {
                inner: app,
                handle: None,
                tested: false,
                painted: false,
                completed: completed.clone(),
            },
            12,
            Duration::from_millis(10),
        )
        .unwrap();
        assert!(
            completed.get(),
            "the genuine WidgetApp must paint and complete native popup selection before exit"
        );
        assert!(
            !openapp_platform_services::windows::menu::is_active(WindowId::MAIN),
            "window teardown must release native ownership"
        );
    });
}
