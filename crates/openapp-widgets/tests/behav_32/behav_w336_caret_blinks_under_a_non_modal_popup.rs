//! **A focused field keeps blinking while a non-modal popup is open**
//! (card `w3-36`, a GUARD).
//!
//! w3-33 reported a frozen caret under an open Combobox list. Measured in
//! w3-36 it was never real — on the w3-33 tip or since: the w3-33 probe read
//! `last_damage_rects()` after an extra idle tick, whose damage is always
//! empty. The invariant was unpinned anywhere, so this guard pins it on every
//! path the card names, through the LIVE paint gate: the headless harness
//! paints every `tick`, so a blink that forgot to request its frame would stay
//! invisible to a tick-driven test. [`HeadlessHarness::advance_live`] paints
//! only when the production redraw gate (`about_to_wait` +
//! `window_needs_redraw`) asks for a frame.
//!
//! Per blink step, on a field that holds focus behind the popup:
//! 1. the live gate paints a frame (the blink requested its repaint);
//! 2. that frame's damage covers the caret — a sliver inside the field;
//! 3. the field's pixels change (the caret appears or disappears).
//!
//! Legs: a TextField under an `Accessory` popup; the Combobox field with its
//! list open; the command palette's own search field (the palette IS a
//! popup); control: the same TextField with no popup.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Rect, Size};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, PopupFocus, WidgetApp};
use openapp_widgets::{column, command_palette, text, text_field_bound, Combobox};

use crate::common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// A blink step — past the 500 ms blink period.
const BLINK: Duration = Duration::from_millis(530);

/// Mount the tree `build` makes (inside the app's build session).
fn harness<W: openapp_widget::Widget + 'static>(
    build: impl Fn() -> W + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(build())).theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn popup_depth(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// The pixels inside `r` (logical), for a before/after comparison.
fn region(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> Vec<u8> {
    let (pw, ph) = h.physical_size();
    let sf = pw as f32 / WIN.width;
    let rgba = h.framebuffer_rgba();
    let (x0, y0) = ((r.origin.x * sf) as u32, (r.origin.y * sf) as u32);
    let x1 = (((r.origin.x + r.size.width) * sf) as u32).min(pw);
    let y1 = (((r.origin.y + r.size.height) * sf) as u32).min(ph);
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * pw + x) * 4) as usize;
            out.extend_from_slice(&rgba[o..o + 4]);
        }
    }
    out
}

/// Three blink steps through the live gate, each painting, damaging the caret
/// inside `field` and flipping its pixels. One warm-up step first: the first
/// fire after a focus change or an edit keeps the caret SOLID (pause-on-type).
fn assert_blinks(h: &mut HeadlessHarness<WidgetApp>, leg: &str) {
    let focused = h
        .focused_widget()
        .unwrap_or_else(|| panic!("{leg}: premise — a field holds focus"));
    let field = h
        .widget_bounds(focused)
        .unwrap_or_else(|| panic!("{leg}: premise — the focused field is laid out"));
    let _ = h.advance_live(BLINK);
    for step in 0..3 {
        let before = region(h, field);
        let frame = h.advance_live(BLINK);
        assert!(
            frame.painted,
            "{leg}, blink {step}: the live gate painted no frame — the blink toggled the caret \
             without requesting its repaint (wake {:?})",
            frame.wake
        );
        let damage = h.last_damage_rects();
        assert!(
            damage.iter().any(|d| {
                d.size.width <= 6.0
                    && d.origin.x >= field.origin.x - 0.5
                    && d.origin.x + d.size.width <= field.origin.x + field.size.width + 0.5
                    && d.origin.y + d.size.height > field.origin.y
                    && d.origin.y < field.origin.y + field.size.height
            }),
            "{leg}, blink {step}: the frame's damage holds no caret sliver inside the field \
             {field:?}: {damage:?}"
        );
        let after = region(h, field);
        let changed = before
            .chunks(4)
            .zip(after.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 0,
            "{leg}, blink {step}: the field's pixels did not change — a frozen caret"
        );
    }
}

fn focused_text_field(popup: Option<PopupFocus>) -> HeadlessHarness<WidgetApp> {
    let value = Signal::new("one".to_string());
    let mut h = harness(move || column().child(text_field_bound(value.clone()).build()));
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if let Some(role) = popup {
        let p = Popup::new(text("a non-modal popup"))
            .anchor(PopupAnchor::window_center())
            .focus_role(role);
        let _ = h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(p, OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(popup_depth(&h), 1, "premise: the popup is mounted");
    }
    h
}

#[test]
fn a_text_field_blinks_with_no_popup() {
    on_main(|| {
        let mut h = focused_text_field(None);
        assert_blinks(&mut h, "TextField, no popup (control)");
    });
}

#[test]
fn a_text_field_blinks_under_an_accessory_popup() {
    on_main(|| {
        let mut h = focused_text_field(Some(PopupFocus::Accessory));
        assert_blinks(&mut h, "TextField under an Accessory popup");
    });
}

#[test]
fn the_combobox_field_blinks_with_its_list_open() {
    on_main(|| {
        let mut h = harness(|| {
            column().child(text("Fruit")).child(
                Combobox::new(Signal::new("Bravo".to_string()))
                    .options(Signal::new(vec!["Apple".to_string(), "Bravo".to_string()]))
                    .option_label(|s: &String| s.clone()),
            )
        });
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::ArrowDown);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(popup_depth(&h), 1, "premise: the combobox list is open");
        assert_blinks(&mut h, "Combobox field, list open");
    });
}

#[test]
fn the_palette_search_field_blinks_in_its_own_popup() {
    on_main(|| {
        let visible = Signal::new(false);
        let mut h = {
            let visible = visible.clone();
            harness(move || {
                column().child(
                    command_palette::<String>(visible.clone())
                        .items(Signal::new(vec!["Open".to_string(), "Save".to_string()])),
                )
            })
        };
        visible.set(true);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(popup_depth(&h), 1, "premise: the palette is open");
        assert_blinks(&mut h, "command palette search field");
    });
}
