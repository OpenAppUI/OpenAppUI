//! ldev-05 / lplat-22: read the exact alpha-free slice sent to softbuffer.
use openapp_geo::Size;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{App, EventResult, NextWake, UiEvent, WindowConfig, WindowId};
use std::time::Duration;

fn send_xdnd(target: u32) {
    use x11rb::connection::Connection;
    use x11rb::protocol::{xproto::*, Event};
    use x11rb::wrapper::ConnectionExt as _;
    let (connection, screen) = x11rb::connect(None).unwrap();
    let source = connection.generate_id().unwrap();
    connection
        .create_window(
            0,
            source,
            connection.setup().roots[screen].root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap()
        .check()
        .unwrap();
    let atom = |name: &str| {
        connection
            .intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    };
    let selection = atom("XdndSelection");
    let uri_list = atom("text/uri-list");
    let action = atom("XdndActionCopy");
    connection
        .set_selection_owner(source, selection, x11rb::CURRENT_TIME)
        .unwrap()
        .check()
        .unwrap();
    let send = |name: &str, data: [u32; 5]| {
        connection
            .send_event(
                false,
                target,
                EventMask::NO_EVENT,
                ClientMessageEvent::new(32, target, atom(name), data),
            )
            .unwrap()
            .check()
            .unwrap();
        connection.flush().unwrap();
    };
    send("XdndEnter", [source, 5 << 24, uri_list, 0, 0]);
    send("XdndPosition", [source, 0, 0, x11rb::CURRENT_TIME, action]);
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(Event::SelectionRequest(request)) = connection.poll_for_event().unwrap() {
            assert_eq!(request.selection, selection);
            let property = if request.property == x11rb::NONE {
                request.target
            } else {
                request.property
            };
            let uri =
                url::Url::from_file_path(std::env::var_os("OPENAPP_XDND_FILE").unwrap()).unwrap();
            let payload = format!("{uri}\r\n");
            connection
                .change_property8(
                    PropMode::REPLACE,
                    request.requestor,
                    property,
                    uri_list,
                    payload.as_bytes(),
                )
                .unwrap()
                .check()
                .unwrap();
            connection
                .send_event(
                    false,
                    request.requestor,
                    EventMask::NO_EVENT,
                    SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: request.time,
                        requestor: request.requestor,
                        selection,
                        target: request.target,
                        property,
                    },
                )
                .unwrap()
                .check()
                .unwrap();
            connection.flush().unwrap();
            // Allow the receiver to read the selection before ending the gesture.
            std::thread::sleep(Duration::from_millis(100));
            send("XdndDrop", [source, 0, x11rb::CURRENT_TIME, 0, 0]);
            std::thread::sleep(Duration::from_millis(100));
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "XDND selection request timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct PixelProbe {
    painted: bool,
    x11_window: Option<u64>,
    painted_at: Option<std::time::Instant>,
    phase: u8,
    phase_at: Option<std::time::Instant>,
    size: Size,
    scale: f32,
    pointer: Option<openapp_platform::PointerFacts>,
    handle: Option<openapp_platform::WindowHandle>,
    dropped: bool,
    altgr_text: bool,
    physical_copy: bool,
    logical_copy_seen: bool,
}

impl App for PixelProbe {
    fn window_created(
        &mut self,
        _: WindowId,
        _: &WindowConfig,
        handle: &openapp_platform::WindowHandle,
    ) {
        self.x11_window = handle.x11_window();
        assert_eq!(handle.file_drop_supported(), self.x11_window.is_some());
        self.scale = handle.scale_factor();
        self.handle = Some(handle.clone());
        assert!(!openapp_env::configured("XDG_ACTIVATION_TOKEN"));
        assert!(!openapp_env::configured("DESKTOP_STARTUP_ID"));
        if let Some(window) = self.x11_window {
            let output = std::process::Command::new("xprop")
                .args(["-id", &window.to_string(), "WM_CLASS"])
                .output()
                .unwrap();
            let property = String::from_utf8_lossy(&output.stdout);
            assert!(
                property.contains("\"com.openapp.PixelProbe\", \"com.openapp.PixelProbe\""),
                "WM_CLASS: {property}"
            );
        }
    }
    fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
        eprintln!("native input: {event:?}");
        if let UiEvent::TextInput { text } = event {
            if text == "@" {
                self.altgr_text = true;
            }
        }
        if let UiEvent::KeyDown {
            key: openapp_platform::Key::Character(key),
            modifiers,
            ..
        } = event
        {
            if modifiers.ctrl && key == "с" {
                self.logical_copy_seen = true;
            }
            if modifiers.ctrl && key == "c" {
                assert!(
                    self.logical_copy_seen,
                    "logical non-Latin binding is offered first"
                );
                self.physical_copy = true;
                return EventResult::Handled;
            }
        }
        if let UiEvent::FileDrop { paths, .. } = event {
            assert!(!self.dropped, "one XDND gesture must deliver once");
            assert_eq!(
                paths,
                &vec![std::path::PathBuf::from(
                    std::env::var_os("OPENAPP_XDND_FILE").unwrap()
                )]
            );
            self.dropped = true;
        }
        EventResult::Ignored
    }

    fn clear_color(&self, _: WindowId) -> Color {
        Color::rgb(0, 0, 255)
    }

    fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: Size) {
        painter.fill_rect(
            openapp_geo::space::Rect::new(0.0, 0.0, size.width * 0.5, size.height),
            &Paint::Solid(Color::rgb(255, 0, 0)),
        );
        painter.fill_rect(
            openapp_geo::space::Rect::new(size.width * 0.5, 10.0, 20.0, 1.0),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
        self.painted = true;
        if self.size != size {
            self.size = size;
            self.painted_at = Some(std::time::Instant::now());
        }
        self.painted_at.get_or_insert_with(std::time::Instant::now);
    }

    fn pointer_facts_changed(&mut self, _: WindowId, facts: openapp_platform::PointerFacts) {
        self.pointer = Some(facts);
    }

    fn about_to_wait(&mut self) -> NextWake {
        if !self.painted || self.painted_at.unwrap().elapsed() < Duration::from_millis(100) {
            return NextWake::Soon;
        }
        if self.phase == 0 {
            openapp_platform::request_window_op(
                WindowId::MAIN,
                openapp_platform::WindowOp::Resize {
                    width: 144,
                    height: 100,
                },
            );
            self.phase = 1;
            return NextWake::Soon;
        }
        if self.phase == 1 {
            self.scale = self.handle.as_ref().unwrap().scale_factor();
            if let Ok(expected) = std::env::var("OPENAPP_EXPECT_SCALE") {
                assert!(
                    (self.scale - expected.parse::<f32>().unwrap()).abs() < 0.01,
                    "negotiated scale: {}",
                    self.scale
                );
            }
            if (self.size.width - 144.0).abs() > 1.0 || (self.size.height - 100.0).abs() > 1.0 {
                return NextWake::Soon;
            }
            if let Some(window) = self.x11_window {
                let path =
                    std::path::PathBuf::from(std::env::var_os("OPENAPP_DUMP_PRESENT").unwrap())
                        .with_extension("xwd");
                assert!(std::process::Command::new("xwd")
                    .args(["-silent", "-id", &window.to_string(), "-out"])
                    .arg(path)
                    .status()
                    .unwrap()
                    .success());
                let x = (72.0 * self.scale).round().to_string();
                let y = (50.0 * self.scale).round().to_string();
                assert!(std::process::Command::new("xdotool")
                    .args(["mousemove", "--window", &window.to_string(), &x, &y])
                    .status()
                    .unwrap()
                    .success());
                std::thread::spawn(move || send_xdnd(window as u32));
                self.phase = 2;
                self.phase_at = Some(std::time::Instant::now());
            } else {
                if openapp_env::env_flag("OPENAPP_WESTON_CAPTURE", openapp_env::Default::Off) {
                    assert!(
                        std::process::Command::new("weston-screenshooter")
                            .status()
                            .unwrap()
                            .success(),
                        "compositor capture"
                    );
                }
                eprintln!("LNX-POINTER (lplat-10): Wayland has no global pointer sampler");
                openapp_platform::request_quit();
            }
        } else if self.phase_at.unwrap().elapsed() >= Duration::from_millis(50) {
            let facts = self.pointer.expect("native pointer facts");
            if self.phase == 2 {
                assert!(
                    facts.present && facts.authority,
                    "centre pointer facts: {facts:?}"
                );
                let position = facts.position.unwrap();
                assert!(
                    (position.x - 72.0).abs() <= 1.0 && (position.y - 50.0).abs() <= 1.0,
                    "logical pointer: {position:?}"
                );
                assert!(std::process::Command::new("xdotool")
                    .args(["mousemove", "0", "0"])
                    .status()
                    .unwrap()
                    .success());
                assert!(std::process::Command::new("setxkbmap")
                    .arg("de")
                    .status()
                    .unwrap()
                    .success());
                assert!(std::process::Command::new("xdotool")
                    .args([
                        "windowfocus",
                        "--sync",
                        &self.x11_window.unwrap().to_string()
                    ])
                    .status()
                    .unwrap()
                    .success());
                assert!(std::process::Command::new("xdotool")
                    .args(["key", "ISO_Level3_Shift+q"])
                    .status()
                    .unwrap()
                    .success());
                eprintln!(
                    "native phase: German AltGr queued; XDND received={}",
                    self.dropped
                );
                self.phase = 3;
                self.phase_at = Some(std::time::Instant::now());
            } else if self.phase == 3 {
                if self.altgr_text {
                    assert!(std::process::Command::new("setxkbmap")
                        .arg("ru")
                        .status()
                        .unwrap()
                        .success());
                    assert!(std::process::Command::new("xdotool")
                        .args(["key", "ctrl+Cyrillic_es"])
                        .status()
                        .unwrap()
                        .success());
                    eprintln!(
                        "native phase: Russian Ctrl+C queued; XDND received={}",
                        self.dropped
                    );
                    self.phase = 4;
                    self.phase_at = Some(std::time::Instant::now());
                }
            } else {
                assert!(
                    !facts.present && !facts.authority,
                    "outside pointer facts: {facts:?}"
                );
                if self.dropped && self.physical_copy {
                    openapp_platform::request_quit();
                }
            }
        }
        NextWake::Soon
    }
}

// SEAM-WITNESS-DIAGNOSTIC: Native integration reads the X server/compositor's pixels; it has no runtime mechanism-revert switch.
// SEAM-TEST-TAXONOMY: cell=linux-present; kind=mechanism-witness; mechanism=real-softbuffer-source-exact-xrgb-colors
#[test]
#[ignore = "LNX-PRESENT (ldev-05, lplat-22): requires Xvfb or headless Weston"]
fn native_softbuffer_present_contains_exact_xrgb_pixels() {
    const CHILD: &str = "OPENAPP_NATIVE_PRESENT_CHILD";
    if openapp_env::env_flag(CHILD, openapp_env::Default::Off) {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(10));
            eprintln!("native presented-pixel probe timed out");
            std::process::exit(124);
        });
        openapp_platform::allow_event_loop_off_main_thread_for_test();
        openapp_platform::run_app(
            WindowConfig::default()
                .title("Linux pixel probe")
                .app_id("com.openapp.PixelProbe")
                .size(Size {
                    width: 96.0,
                    height: 64.0,
                }),
            PixelProbe {
                painted: false,
                x11_window: None,
                painted_at: None,
                phase: 0,
                phase_at: None,
                size: Size::default(),
                scale: 1.0,
                pointer: None,
                handle: None,
                dropped: false,
                altgr_text: false,
                physical_copy: false,
                logical_copy_seen: false,
            },
        )
        .expect("run the real native window");
        return;
    }
    let dir = std::env::temp_dir().join(format!("openapp-present-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("frame.bin");
    let dropped_file = dir.join("drop file.txt");
    std::fs::write(&dropped_file, "XDND fixture").unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "seam_linux_presented_pixels::native_softbuffer_present_contains_exact_xrgb_pixels",
            "--exact",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(&dir)
        .env(CHILD, "1")
        .env("XDG_ACTIVATION_TOKEN", "openapp-test-token")
        .env("DESKTOP_STARTUP_ID", "openapp-test_TIME0")
        .env("OPENAPP_DUMP_PRESENT", &path)
        .env("OPENAPP_XDND_FILE", &dropped_file)
        .output()
        .unwrap();
    let bytes = std::fs::read(&path);
    let server_pixels = std::fs::read(path.with_extension("xwd"));
    let capture = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
        .map(|entry| std::fs::read(entry.path()).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        output.status.success(),
        "native child failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    if openapp_env::configured("WAYLAND_DISPLAY") && openapp_env::configured("WAYLAND_DEBUG") {
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("set_app_id(\"com.openapp.PixelProbe\")"),
            "Wayland app identity must reach xdg_toplevel"
        );
    }
    let bytes = bytes.expect("the native presenter must capture its actual source slice");
    let word = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    let width = word(0) as usize;
    let height = word(4) as usize;
    assert!(width >= 144 && height >= 100);
    if let Ok(expected) = std::env::var("OPENAPP_EXPECT_SCALE") {
        let scale = expected.parse::<usize>().unwrap();
        assert_eq!((width, height), (144 * scale, 100 * scale));
    }
    assert_eq!(bytes.len(), 8 + width * height * 4);
    let pixel = |x, y| word(8 + (y * width + x) * 4);
    assert_eq!(pixel(width / 4, height / 2), 0x00ff_0000);
    assert_eq!(pixel(3 * width / 4, height / 2), 0x0000_00ff);
    assert_logical_hairline(&pixel, width);
    if let Some(capture) = capture {
        assert_wayland_capture(&capture, width, height);
    } else if openapp_env::env_flag("OPENAPP_WESTON_CAPTURE", openapp_env::Default::Off) {
        panic!("Weston must produce a compositor capture");
    }
    if let Ok(xwd) = server_pixels {
        // XWD's fixed header and color records are network-endian; pixels use
        // the byte order and scanline stride reported by the X server.
        let field =
            |index: usize| u32::from_be_bytes(xwd[index * 4..index * 4 + 4].try_into().unwrap());
        assert_eq!(field(1), 7);
        assert_eq!(field(11), 32);
        assert_eq!((field(14), field(15), field(16)), (0xff0000, 0xff00, 0xff));
        assert_eq!((field(4) as usize, field(5) as usize), (width, height));
        let start = field(0) as usize + field(19) as usize * 12;
        let server_pixel = |x, y| {
            let offset = start + y * field(12) as usize + x * 4;
            let raw = xwd[offset..offset + 4].try_into().unwrap();
            let value = if field(7) == 0 {
                u32::from_le_bytes(raw)
            } else {
                u32::from_be_bytes(raw)
            };
            value & 0x00ff_ffff
        };
        assert_eq!(server_pixel(width / 4, height / 2), 0x00ff_0000);
        assert_eq!(server_pixel(3 * width / 4, height / 2), 0x0000_00ff);
        assert_logical_hairline(&server_pixel, width);
    } else {
        assert!(
            openapp_env::configured("WAYLAND_DISPLAY"),
            "X11 requires a server capture"
        );
    }
}

fn assert_logical_hairline(pixel: &impl Fn(usize, usize) -> u32, width: usize) {
    let scale = width / 144;
    let x = width / 2 + 4 * scale;
    let top = 10 * scale;
    assert_eq!(pixel(x, top - 1), 0x0000_00ff);
    for y in top..top + scale {
        assert_eq!(pixel(x, y), 0x00ff_ffff);
    }
    assert_eq!(pixel(x, top + scale), 0x0000_00ff);
}

fn assert_wayland_capture(bytes: &[u8], width: usize, height: usize) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).unwrap();
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => panic!("unexpected compositor format: {other:?}"),
    };
    let mut matching_rows = 0;
    let mut hairline_rows = 0;
    let scale = width / 144;
    for row in pixels[..info.buffer_size()].chunks_exact(info.width as usize * channels) {
        let colors = row
            .chunks_exact(channels)
            .map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>();
        if colors.windows(width).any(|run| {
            run[..width / 2].iter().all(|p| *p == [255, 0, 0])
                && run[width / 2..].iter().all(|p| *p == [0, 0, 255])
        }) {
            matching_rows += 1;
        }
        if colors.windows(width).any(|run| {
            run[..width / 2].iter().all(|p| *p == [255, 0, 0])
                && run[width / 2..width / 2 + 20 * scale]
                    .iter()
                    .all(|p| *p == [255, 255, 255])
                && run[width / 2 + 20 * scale..]
                    .iter()
                    .all(|p| *p == [0, 0, 255])
        }) {
            hairline_rows += 1;
        }
    }
    assert!(
        matching_rows >= height / 2,
        "compositor rendered only {matching_rows} matching rows of {height}"
    );
    assert_eq!(
        hairline_rows, scale,
        "one logical pixel must scale physically"
    );
}
