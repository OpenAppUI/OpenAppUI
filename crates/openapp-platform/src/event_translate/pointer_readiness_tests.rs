//! Position-validity gates using the actual translator. No native window is opened.
use super::*;
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};

struct Fixture {
    modifiers: ModifierCell,
    drops: PendingDrops,
    cursor: CursorPosCache,
    clicks: ClickCounter,
}
impl Fixture {
    fn new() -> Self {
        Self {
            modifiers: ModifierCell::new(),
            drops: PendingDrops::new(),
            cursor: CursorPosCache::new(),
            clicks: ClickCounter::new(),
        }
    }
    fn event(&self, e: WindowEvent, window: WindowId, scale: f32) -> Vec<UiEvent> {
        translate(
            &e,
            window,
            &self.modifiers,
            &self.drops,
            &self.cursor,
            &self.clicks,
            scale,
        )
        .iter()
        .cloned()
        .collect()
    }
    fn moved(&self, window: WindowId, x: f64, y: f64, scale: f32) {
        self.event(
            WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(x, y),
            },
            window,
            scale,
        );
    }
    fn press(&self, window: WindowId) -> Vec<UiEvent> {
        self.event(
            WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state: ElementState::Pressed,
                button: MouseButton::Left,
            },
            window,
            1.0,
        )
    }
}
fn down_position(events: &[UiEvent]) -> Option<Point> {
    events.iter().find_map(|e| match e {
        UiEvent::MouseDown { pos, .. } => Some(*pos),
        _ => None,
    })
}
#[test]
fn real_origin_is_valid_and_window_coordinates_are_independent() {
    let f = Fixture::new();
    let b = WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap());
    f.moved(WindowId::MAIN, 0.0, 0.0, 1.0);
    f.moved(b, 80.0, 120.0, 2.0);
    assert_eq!(
        down_position(&f.press(WindowId::MAIN)),
        Some(Point::new(0.0, 0.0))
    );
    assert_eq!(down_position(&f.press(b)), Some(Point::new(40.0, 60.0)));
}
#[test]
fn fresh_move_after_reentry_replaces_old_position() {
    let f = Fixture::new();
    f.moved(WindowId::MAIN, 70.0, 90.0, 1.0);
    f.event(
        WindowEvent::CursorLeft {
            device_id: DeviceId::dummy(),
        },
        WindowId::MAIN,
        1.0,
    );
    f.event(
        WindowEvent::CursorEntered {
            device_id: DeviceId::dummy(),
        },
        WindowId::MAIN,
        1.0,
    );
    f.moved(WindowId::MAIN, 24.0, 36.0, 2.0);
    assert_eq!(
        down_position(&f.press(WindowId::MAIN)),
        Some(Point::new(12.0, 18.0))
    );
}
#[test]
fn unknown_entry_does_not_emit_a_fabricated_spatial_press() {
    let f = Fixture::new();
    f.event(
        WindowEvent::CursorEntered {
            device_id: DeviceId::dummy(),
        },
        WindowId::MAIN,
        1.0,
    );
    assert_eq!(
        down_position(&f.press(WindowId::MAIN)),
        None,
        "no trusted position was supplied; do not invent (0,0)"
    );
}
#[test]
fn reentry_without_position_does_not_reuse_a_stale_press_location() {
    let f = Fixture::new();
    f.moved(WindowId::MAIN, 70.0, 90.0, 1.0);
    f.event(
        WindowEvent::CursorLeft {
            device_id: DeviceId::dummy(),
        },
        WindowId::MAIN,
        1.0,
    );
    f.event(
        WindowEvent::CursorEntered {
            device_id: DeviceId::dummy(),
        },
        WindowId::MAIN,
        1.0,
    );
    assert_eq!(
        down_position(&f.press(WindowId::MAIN)),
        None,
        "old coordinates are not fresh native evidence"
    );
}

#[test]
fn moved_window_invalidates_logical_position_without_granting_focus_authority() {
    let f = Fixture::new();
    f.moved(WindowId::MAIN, 50.0, 80.0, 1.0);
    let previous = f.cursor.facts(WindowId::MAIN);
    f.event(
        WindowEvent::Moved(winit::dpi::PhysicalPosition::new(100, 200)),
        WindowId::MAIN,
        1.0,
    );
    assert_eq!(f.cursor.facts(WindowId::MAIN).position, None);
    assert!(!f.cursor.facts(WindowId::MAIN).authority);
    assert!(f.cursor.facts(WindowId::MAIN).generation > previous.generation);
    assert!(f.press(WindowId::MAIN).is_empty());
}

#[test]
fn authority_generation_changes_on_reacquisition_but_not_ordinary_motion() {
    let f = Fixture::new();
    f.moved(WindowId::MAIN, 1.0, 2.0, 1.0);
    let entered = f.cursor.facts(WindowId::MAIN).generation;
    f.moved(WindowId::MAIN, 3.0, 4.0, 1.0);
    assert_eq!(f.cursor.facts(WindowId::MAIN).generation, entered);
    f.event(
        WindowEvent::CursorLeft {
            device_id: DeviceId::dummy(),
        },
        WindowId::MAIN,
        1.0,
    );
    f.moved(WindowId::MAIN, 3.0, 4.0, 1.0);
    assert!(f.cursor.facts(WindowId::MAIN).generation > entered);
}

#[test]
fn unknown_release_is_not_a_fabricated_spatial_event() {
    let f = Fixture::new();
    let events = f.event(
        WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Released,
            button: MouseButton::Left,
        },
        WindowId::MAIN,
        1.0,
    );
    assert!(events.is_empty());
    // Native handler forwards this separately through
    // App::pointer_released_without_position to terminate gesture bookkeeping.
}

#[test]
fn unknown_release_uses_nonspatial_termination_but_unknown_press_does_not() {
    let release = WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state: ElementState::Released,
        button: MouseButton::Left,
    };
    assert_eq!(
        release_without_position(&release, crate::PointerFacts::default()),
        Some(crate::event::MouseButton::Left)
    );
    let press = WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        state: ElementState::Pressed,
        button: MouseButton::Left,
    };
    assert_eq!(
        release_without_position(&press, crate::PointerFacts::default()),
        None
    );
    assert_eq!(
        release_without_position(
            &release,
            crate::PointerFacts {
                position: Some(Point::new(0.0, 0.0)),
                ..Default::default()
            }
        ),
        None
    );
}

#[test]
fn focus_alone_cannot_grant_pointer_authority() {
    let f = Fixture::new();
    f.event(WindowEvent::Focused(true), WindowId::MAIN, 1.0);
    assert_eq!(f.cursor.facts(WindowId::MAIN).position, None);
    assert!(!f.cursor.facts(WindowId::MAIN).authority);
    assert!(f.press(WindowId::MAIN).is_empty());
}
