//! Card `w7-01c` — the control arm of the event-arm census.
//!
//! The census runs over a small synthetic workspace (written under
//! `target/style-axes-evidence/w7-01c/control/`): a platform crate whose winit
//! entry translates keys to `Enter` / `Escape` and buttons to `Left` only,
//! builds a `Touch` event on Linux alone, and re-builds a matched `Ghost` (a
//! projection, which produces nothing); a runtime and a widget with arms over
//! them. Dead: a variant nothing builds (`Ghost`), a key the table never yields
//! (`F13`, in a field pattern and as a bare value), a guard on a button the
//! table never yields (`Middle`). Reached: `Enter`, `Escape`, the Linux-only
//! `Touch` (the producer set is the union over the hosts), and an or-pattern
//! with one live case.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use super::w701c_event_arm_census as census;

const PLATFORM_LIB: &str = r#"
pub enum UiEvent {
    KeyDown { key: Key, repeat: bool },
    MouseDown { button: MouseButton },
    Rotate { delta: f32 },
    Touch { pos: f32 },
    Ghost,
}
pub enum Key { Enter, Escape, F13 }
pub enum MouseButton { Left, Middle }
pub struct Handler { app: App }
impl ApplicationHandler for Handler {
    fn window_event(&mut self, code: u32) {
        let event = translate(code);
        let event = project(&event);
        #[cfg(target_os = "linux")]
        let _ = touch();
        self.app.on_event(&event);
    }
}
fn translate(code: u32) -> UiEvent {
    match code {
        0 => UiEvent::KeyDown { key: translate_key(code), repeat: false },
        1 => mouse(MouseButton::Left),
        _ => UiEvent::Rotate { delta: 1.0 },
    }
}
fn translate_key(code: u32) -> Key {
    match code {
        0 => Key::Enter,
        _ => Key::Escape,
    }
}
fn mouse(button: MouseButton) -> UiEvent {
    UiEvent::MouseDown { button }
}
#[cfg(target_os = "linux")]
fn touch() -> UiEvent {
    UiEvent::Touch { pos: 0.0 }
}
fn project(event: &UiEvent) -> UiEvent {
    match event {
        UiEvent::Ghost => UiEvent::Ghost,
        _ => UiEvent::Rotate { delta: 0.0 },
    }
}
#[cfg(test)]
mod tests {
    fn fake() -> super::UiEvent { super::UiEvent::Ghost }
}
"#;

const WIDGET_LIB: &str = r#"
pub struct Runtime;
impl Runtime {
    pub fn dispatch_event(&mut self, event: &UiEvent) {
        match event {
            UiEvent::KeyDown { key: Key::Enter, .. } => {}
            UiEvent::KeyDown { key: Key::F13, .. } => {}
            UiEvent::Ghost => {}
            UiEvent::Touch { .. } => {}
            UiEvent::MouseDown { button } if *button == MouseButton::Middle => {}
            UiEvent::Rotate { .. } | UiEvent::Ghost => {}
            _ => {}
        }
    }
}
"#;

const WIDGETS_LIB: &str = r#"
pub struct Field;
impl Widget for Field {
    fn handle(&mut self, event: &UiEvent, key: &Key) {
        if let UiEvent::KeyDown { key: Key::Escape, .. } = event {}
        match key {
            Key::F13 => {}
            Key::Escape => {}
            _ => {}
        }
    }
}
"#;

// SEAM-TEST-TAXONOMY: cell=D9 × L6; kind=guard; mechanism=w7-01c — the event-arm census reports exactly the dead arms of a synthetic workspace: a variant nothing builds, a key the translation never yields (field pattern and bare value), a guard on a button it never yields; a Linux-only producer, an or-pattern with a live case and the reachable arms stay green, and a projection of a matched event produces nothing
#[test]
fn the_census_finds_the_arms_no_producer_reaches() {
    let root = census::root().join("target/style-axes-evidence/w7-01c/control");
    for (dir, lib) in [
        ("crates/openapp-platform/src", PLATFORM_LIB),
        ("crates/openapp-widget/src", WIDGET_LIB),
        ("crates/openapp-widgets/src", WIDGETS_LIB),
    ] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
        std::fs::write(root.join(dir).join("lib.rs"), lib).unwrap();
    }

    let run = census::run_at(&root);
    assert!(
        run.produced.contains("Touch"),
        "the Linux-only producer counts: {:?}",
        run.produced
    );
    assert!(
        !run.produced.contains("Ghost"),
        "a projection or a cfg(test) build produces nothing: {:?}",
        run.produced
    );
    let mut dead: Vec<String> = run
        .findings
        .iter()
        .map(|f| format!("{}: {} — {}", f.owner, f.arm, f.rule))
        .collect();
    dead.sort();
    assert_eq!(dead, [
        "Field::handle: Key::F13 — no producer yields `Key::F13` in any event field",
        "Runtime::dispatch_event: UiEvent::Ghost — no production path constructs `UiEvent::Ghost`",
        "Runtime::dispatch_event: UiEvent::KeyDown { key: Key::F13, .. } — no producer of `UiEvent::KeyDown` puts `Key::F13` into `key`",
        "Runtime::dispatch_event: UiEvent::MouseDown { button } if *button == MouseButton::Middle — no producer of `UiEvent::MouseDown` puts `MouseButton::Middle` into `button`",
    ], "the census's dead arms of the control workspace");
}
