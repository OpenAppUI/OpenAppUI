use openapp_geo::Size;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless_session::SessionHarness;
use openapp_platform::input_session::{InputSession, SessionRecorder};
use openapp_platform::{App, NextWake, UiEvent, WindowId};
use std::{collections::HashMap, time::Duration};

#[derive(Default)]
struct SharedApp {
    pending: u8,
    value: u8,
    updates: usize,
    draws: HashMap<WindowId, usize>,
    calls: Vec<String>,
}
impl App for SharedApp {
    fn on_event(&mut self, id: WindowId, event: &UiEvent) -> openapp_platform::EventResult {
        if let UiEvent::TextInput { text } = event {
            self.pending += text.parse::<u8>().unwrap();
            self.calls.push(format!("input:{}:{text}", id.raw()));
        }
        openapp_platform::EventResult::Handled
    }
    fn about_to_wait(&mut self) -> NextWake {
        self.value += self.pending;
        self.pending = 0;
        self.updates += 1;
        self.calls.push("update".into());
        NextWake::Idle
    }
    fn draw(&mut self, id: WindowId, p: &mut dyn Painter, size: Size) {
        *self.draws.entry(id).or_default() += 1;
        p.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::ZERO,
                size,
            },
            &Paint::Solid(Color::rgb(self.value, 0, 0)),
        );
    }
    fn on_window_close(&mut self, id: WindowId) -> bool {
        self.calls.push(format!("close:{}", id.raw()));
        true
    }
}
// SEAM-TEST-TAXONOMY: cell=InputSession × L8; kind=mechanism-witness; mechanism=interleaved window inputs mutate one shared app and each recorded global update executes once with independent retained frames
#[test]
fn multi_window_session_preserves_shared_updates_and_independent_pixels() {
    let a = WindowId::MAIN;
    let b = WindowId::from_raw(std::num::NonZeroU64::new(42).unwrap());
    let size = Size {
        width: 32.0,
        height: 24.0,
    };
    // The recording's clock (card w6-06a: the one clock owner).
    let clock = openapp_platform::clock_scope::ClockOwner::new();
    let start = clock.now();
    let mut bytes = Vec::new();
    {
        let mut r = SessionRecorder::new(&mut bytes).unwrap();
        r.window(a, size, 1.0).unwrap();
        r.window(b, size, 2.0).unwrap();
        r.record(
            a,
            &openapp_platform::input_recipe::TextInput { text: "1".into() }.build(),
        )
        .unwrap();
        clock.set(start + Duration::from_millis(2));
        r.record(
            b,
            &openapp_platform::input_recipe::TextInput { text: "2".into() }.build(),
        )
        .unwrap();
        r.update().unwrap();
        r.prepare_frame(a).unwrap();
        r.frame(a).unwrap();
        r.prepare_frame(b).unwrap();
        r.frame(b).unwrap();
        clock.set(start + Duration::from_millis(5));
        r.record(
            a,
            &openapp_platform::input_recipe::TextInput { text: "4".into() }.build(),
        )
        .unwrap();
        r.update().unwrap();
        r.record(
            b,
            &UiEvent::Resize {
                new_size: Size {
                    width: 40.0,
                    height: 30.0,
                },
            },
        )
        .unwrap();
        r.window(
            b,
            Size {
                width: 40.0,
                height: 30.0,
            },
            1.5,
        )
        .unwrap();
        r.prepare_frame(b).unwrap();
        r.frame(b).unwrap();
    }
    drop(clock);
    let session = InputSession::parse(&String::from_utf8(bytes).unwrap()).unwrap();
    assert_eq!(InputSession::parse(&session.to_string()).unwrap(), session);
    let mut h = SessionHarness::new(SharedApp::default());
    let start = h.now();
    h.replay(&session, |_| openapp_platform::WindowConfig::default())
        .unwrap();
    assert_eq!(h.app().updates, 2);
    assert_eq!(h.app().value, 7);
    assert_eq!(
        h.app().calls,
        vec!["input:1:1", "input:42:2", "update", "input:1:4", "update"]
    );
    assert_eq!(h.pixel_at(a, 10, 10), Some([3, 0, 0, 255]));
    assert_eq!(h.pixel_at(b, 10, 10), Some([7, 0, 0, 255]));
    assert_eq!(h.physical_size(b), Some((60, 45)));
    assert_eq!(h.now().duration_since(start), Duration::from_millis(5));
    assert_eq!(h.app().draws[&a], 1);
    assert_eq!(h.app().draws[&b], 2);
}
// SEAM-TEST-TAXONOMY: cell=InputSession × L8; kind=mechanism-witness; mechanism=closed windows stop receiving events and invalid session routing fails before touching app state
#[test]
fn session_lifecycle_and_invalid_routing_are_checked() {
    let trace = InputSession::parse(
        "input-session 1\n+0 open 1 32 24 scale 1\n+0 close-request 1\n+0 closed 1\n",
    )
    .unwrap();
    let mut h = SessionHarness::new(SharedApp::default());
    h.replay(&trace, |_| openapp_platform::WindowConfig::default())
        .unwrap();
    assert_eq!(h.app().calls, vec!["close:1"]);
    assert_eq!(h.physical_size(WindowId::MAIN), None);
    for body in [
        "+0 window 2 text \"1\"",
        "+0 window 1 frame",
        "+0 closed 1\n+0 window 1 text \"1\"",
        "+0 open 1 10 10 scale 1",
        "+0 window 1 update",
    ] {
        assert!(
            InputSession::parse(&format!(
                "input-session 1\n+0 open 1 32 24 scale 1\n{body}\n"
            ))
            .is_err(),
            "{body}"
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=InputSession × L8; kind=mechanism-witness; mechanism=focus bookkeeping matches native ordering and closed windows cannot remain globally focused
#[test]
fn session_focus_handoff_is_visible_inside_callbacks_and_restored_on_drop() {
    struct FocusProbe {
        seen: Vec<Option<WindowId>>,
    }
    impl App for FocusProbe {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> openapp_platform::EventResult {
            self.seen.push(openapp_platform::window::focused_window());
            openapp_platform::EventResult::Handled
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
    }
    let saved = openapp_platform::window::focused_window();
    let b = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
    let trace=InputSession::parse("input-session 1\n+0 open 1 32 24 scale 1\n+0 open 2 32 24 scale 1\n+0 window 1 focus-gained\n+0 window 2 focus-gained\n+0 window 1 focus-lost\n+0 closed 2\n").unwrap();
    let mut h = SessionHarness::new(FocusProbe { seen: Vec::new() });
    h.replay(&trace, |_| openapp_platform::WindowConfig::default())
        .unwrap();
    assert_eq!(h.app().seen, vec![Some(WindowId::MAIN), Some(b), Some(b)]);
    assert_eq!(openapp_platform::window::focused_window(), None);
    drop(h);
    assert_eq!(openapp_platform::window::focused_window(), saved);
}

// SEAM-TEST-TAXONOMY: cell=InputSession × L8; kind=mechanism-witness; mechanism=DPI/native geometry changes without a Resize UiEvent still resize the correct retained surface without inventing input
#[test]
fn session_native_geometry_without_resize_input_is_preserved() {
    let id = WindowId::MAIN;
    let mut bytes = Vec::new();
    {
        let mut r = SessionRecorder::new(&mut bytes).unwrap();
        r.window(
            id,
            Size {
                width: 32.0,
                height: 24.0,
            },
            1.0,
        )
        .unwrap();
        r.prepare_frame(id).unwrap();
        r.frame(id).unwrap();
        r.window(
            id,
            Size {
                width: 20.0,
                height: 15.0,
            },
            2.0,
        )
        .unwrap();
        r.prepare_frame(id).unwrap();
        r.frame(id).unwrap();
    }
    let trace = InputSession::parse(&String::from_utf8(bytes).unwrap()).unwrap();
    let mut h = SessionHarness::new(SharedApp::default());
    h.replay(&trace, |_| openapp_platform::WindowConfig::default())
        .unwrap();
    assert_eq!(h.physical_size(id), Some((40, 30)));
    assert!(
        h.app().calls.is_empty(),
        "geometry bookkeeping must not invent input/update callbacks"
    );
}
