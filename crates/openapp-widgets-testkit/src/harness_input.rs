//! **The harness-input door**: the keyboard
//! gestures a fixture needs that the harness does not name, composed from the
//! harness's own doors (`press_key` / `chord` — never a raw event). A test or
//! fixture calls these instead of wrapping the harness itself.

use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_widget::WidgetApp;

/// Focus the first field (Tab), select its text (the accelerator + A chord)
/// and delete it (Backspace), with the frames a field needs to settle between.
/// The accelerator follows the explicitly supplied platform —
/// the virtual bit paired with its concrete key (Cmd on macOS, Ctrl elsewhere)
/// — so the gesture is the same on every host.
pub fn clear_focused_text(h: &mut HeadlessHarness<WidgetApp>, platform: openapp_geo::Platform) {
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let accelerator = Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(platform);
    let _ = h.chord(accelerator, Key::Character("a".into()));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Backspace);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}
