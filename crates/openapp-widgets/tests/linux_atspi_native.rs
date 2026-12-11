//! Real AT-SPI bus lookup and DoAction against a native widget window.
#[cfg(target_os = "linux")]
fn main() {
    if std::env::var("OPENAPP_LIVE_ATSPI").as_deref() != Ok("1") {
        eprintln!("Linux AT-SPI witness: opt in with OPENAPP_LIVE_ATSPI=1");
        return;
    }
    use openapp_widget::{Accessible, Sizable, WidgetApp};
    use openapp_widgets::button;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    use std::time::{Duration, Instant};
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::OwnedObjectPath;

    fn find_button(connection: &Connection) -> Option<(String, OwnedObjectPath)> {
        let mut queue: std::collections::VecDeque<(String, OwnedObjectPath)> =
            std::collections::VecDeque::from([(
                "org.a11y.atspi.Registry".to_string(),
                "/org/a11y/atspi/accessible/root".try_into().unwrap(),
            )]);
        let mut seen = std::collections::HashSet::new();
        while let Some((service, path)) = queue.pop_front() {
            if !seen.insert((service.clone(), path.clone())) || seen.len() > 1000 {
                continue;
            }
            let proxy = match Proxy::new(
                connection,
                service.as_str(),
                path.as_str(),
                "org.a11y.atspi.Accessible",
            ) {
                Ok(proxy) => proxy,
                Err(_) => continue,
            };
            if proxy.get_property::<String>("Name").as_deref() == Ok("AT-SPI Activate") {
                drop(proxy);
                return Some((service, path));
            }
            if let Ok(children) =
                proxy.call::<_, _, Vec<(String, OwnedObjectPath)>>("GetChildren", &())
            {
                if openapp_env::env_flag("OPENAPP_ATSPI_DEBUG", openapp_env::Default::Off) {
                    eprintln!(
                        "AT-SPI {service}{path}: name={:?}, children={children:?}",
                        proxy.get_property::<String>("Name")
                    );
                }
                queue.extend(
                    children
                        .into_iter()
                        .filter(|(service, _)| !service.is_empty()),
                );
            }
        }
        None
    }

    openapp_widget::install_async_spawner(openapp_async::tokio_spawner());
    let clicks = Arc::new(AtomicUsize::new(0));
    let clicked = clicks.clone();
    let app = WidgetApp::new(move || {
        let clicked = clicked.clone();
        let button = button("AT-SPI Activate")
            .width(200.0)
            .accessibility_role(openapp_widget::AxRole::Button)
            .accessibility_label("AT-SPI Activate");
        button.clicked().listen(move |_| {
            clicked.fetch_add(1, Ordering::Release);
        });
        WidgetApp::root(button)
    });
    let scale = std::env::var("OPENAPP_EXPECT_SCALE")
        .unwrap_or_else(|_| "1".into())
        .parse::<f64>()
        .unwrap();
    let worker_clicks = clicks.clone();
    let worker = std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            let session = Connection::session().unwrap();
            let bus =
                Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus").unwrap();
            let address: String = bus.call("GetAddress", &()).unwrap();
            let status =
                Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Status").unwrap();
            let atspi = zbus::blocking::connection::Builder::address(address.as_str())
                .unwrap()
                .method_timeout(Duration::from_millis(500))
                .build()
                .unwrap();
            std::thread::sleep(Duration::from_millis(200));
            status.set_property("IsEnabled", true).unwrap();
            for expected_clicks in [1, 2] {
                let deadline = Instant::now() + Duration::from_secs(8);
                let (service, path) = loop {
                    if let Some(button) = find_button(&atspi) {
                        break button;
                    }
                    assert!(Instant::now() < deadline, "AT-SPI button not published");
                    std::thread::sleep(Duration::from_millis(25));
                };
                let component = Proxy::new(
                    &atspi,
                    service.as_str(),
                    path.as_str(),
                    "org.a11y.atspi.Component",
                )
                .unwrap();
                // Wayland negotiates its output scale asynchronously. The
                // initial AT tree may precede that transition, so wait for the
                // actual scaled publication within the same bounded deadline.
                let expected_width = (200.0 * scale) as i32;
                let (width, height) = loop {
                    let (_, _, width, height): (i32, i32, i32, i32) =
                        component.call("GetExtents", &(1u32,)).unwrap();
                    if width == expected_width {
                        break (width, height);
                    }
                    assert!(
                        Instant::now() < deadline,
                        "AT-SPI physical bounds did not settle: width={width}, expected={expected_width}"
                    );
                    std::thread::sleep(Duration::from_millis(25));
                };
                assert_eq!(
                    width, expected_width,
                    "AT-SPI bounds must use physical pixels"
                );
                assert!(height > 0);
                let action = Proxy::new(
                    &atspi,
                    service.as_str(),
                    path.as_str(),
                    "org.a11y.atspi.Action",
                )
                .unwrap();
                assert!(action.call::<_, _, bool>("DoAction", &(0i32,)).unwrap());
                while worker_clicks.load(Ordering::Acquire) < expected_clicks {
                    assert!(
                        Instant::now() < deadline,
                        "AT-SPI action did not reach UI callback"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
                if expected_clicks == 1 {
                    status.set_property("IsEnabled", false).unwrap();
                    let deadline = Instant::now() + Duration::from_secs(3);
                    while find_button(&atspi).is_some() {
                        assert!(
                            Instant::now() < deadline,
                            "AT-SPI deactivation did not unpublish tree"
                        );
                        std::thread::sleep(Duration::from_millis(25));
                    }
                    status.set_property("IsEnabled", true).unwrap();
                }
            }
        });
        openapp_async::main_thread_post(|| {
            openapp_platform::request_window_close(openapp_platform::WindowId::MAIN)
        });
        openapp_platform::wake_event_loop();
        result
    });
    openapp_platform::run_app(
        openapp_platform::WindowConfig::default()
            .title("OpenApp AT-SPI probe")
            .size(openapp_geo::Size {
                width: 240.0,
                height: 100.0,
            }),
        app,
    )
    .unwrap();
    worker.join().unwrap().unwrap();
    assert_eq!(clicks.load(Ordering::Acquire), 2);
    println!("PASS native AT-SPI: named button, physical bounds at {scale}x, two DoAction callbacks across deactivation/reactivation");
}

#[cfg(not(target_os = "linux"))]
fn main() {}
