//! VISUAL (framedump) witness — Card **CB-combobox-embed-textfield** (P1).
//!
//! The bug is ON SCREEN: `Combobox` backs its input with a bare `Signal<String>`
//! and no focusable field, so an IME composition into an open combobox reaches NO
//! model — no marked preedit ever renders in the trigger. After the fix the
//! combobox embeds an auto-focused `TextField` in its dropdown body (inside the
//! popup's trapping focus scope) and the trigger draws the field's in-flight
//! composition (glyphs + the composition underline) read from the shared handle.
//!
//! This drives the REAL `HeadlessHarness` partial-repaint lifecycle: mount a
//! combobox, open it with a real MouseDown on the trigger (its dropdown mounts +
//! the embedded field auto-focuses — the IME/model target), capture the baseline
//! framebuffer, dispatch `UiEvent::ImeComposition`, tick ONE partial frame, and
//! count physical pixels in the TRIGGER band that CHANGED. The 2-ideograph preedit
//! paints a wide ink swath + an underline, so a genuine repaint changes many
//! pixels; the pre-fix (no field / dropped IME) changes ~none. The
//! post-composition PNG is dumped for review (LOOK at the glyphs + underline).
//!
//! DO NOT widen to a forced full clear — that would mask the idle-skip / no-field
//! defect. Do NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, Combobox};

use common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 400.0,
};

/// 2 CJK ideographs — a wide, high-coverage marked composition.
const PREEDIT: &str = "数据";

/// Minimum changed-pixel count the 2-glyph preedit + underline produces in the
/// trigger band.
const INK_MIN: u32 = 40;

/// Per-channel delta above which a pixel counts as "changed".
const DELTA: u8 = 40;

fn install_defaults() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

fn changed_in_band(
    fb_a: &[u8],
    fb_b: &[u8],
    pw: u32,
    px0: u32,
    px1: u32,
    py0: u32,
    py1: u32,
) -> u32 {
    let row = (pw as usize) * 4;
    let mut n = 0u32;
    for y in py0..py1 {
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let d = (0..3)
                .map(|c| (fb_a[o + c] as i32 - fb_b[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > DELTA as i32 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn combobox_preedit_paints_under_partial_repaint() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        install_defaults();

        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new(vec![
            "数据库".to_string(),
            "编辑".to_string(),
            "显示".to_string(),
        ]);
        let value = text.clone();
        let app = WidgetApp::new_once(move || {
            let combo = Combobox::new(value.clone())
                .options(options)
                .option_label(|s: &String| s.clone());
            WidgetApp::root(column().child(combo))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert!(
            openapp_paint::partial_repaint_engaged(),
            "partial repaint must be engaged for the idle-skip defect to be meaningful"
        );

        // Open the combobox with a real MouseDown on the trigger — the dropdown
        // mounts + its embedded search field auto-focuses (the IME/model target).
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(30.0, 14.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            h.focused_widget().is_some(),
            "opening the combobox must auto-focus the embedded search field (the \
             IME/model target) — without focus the IME composition reaches no model"
        );

        // Baseline: the open combobox with an empty, focused search field.
        let fb_before = h.framebuffer_rgba();

        // Dispatch the marked composition + ONE partial-repaint tick.
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: PREEDIT.to_string(),
            cursor: Some((PREEDIT.len(), PREEDIT.len())),
        });
        h.tick();
        let fb_after = h.framebuffer_rgba();

        // Dump the post-composition frame for review.
        let path = openapp_widgets_testkit::dump(&mut h, "ime-pixel/combobox_ime_preedit")
            .expect("scenario dump")
            .directory
            .join("frame.png");

        // The trigger sits at the top-left (column root, INPUT_HEIGHT = 28); scan
        // its band. The dropdown popup is anchored BELOW (y >= 28), so this band
        // captures only the trigger's rendered preedit + underline.
        let (pw, ph) = h.physical_size();
        let px0 = 4u32.min(pw);
        let px1 = 180u32.min(pw);
        let py0 = 0u32;
        let py1 = 28u32.min(ph);
        let changed = changed_in_band(&fb_before, &fb_after, pw, px0, px1, py0, py1);
        assert!(
            changed >= INK_MIN,
            "IME preedit produced only {changed} changed pixels in the combobox \
             trigger band (need >= {INK_MIN}). Under partial repaint the marked \
             preedit '{PREEDIT}' must repaint the trigger with the marked glyphs + \
             composition underline. ~0 = the IME reached no model (the bug). PNG \
             dumped to {path:?}."
        );

        // The commit lands the composed text in the bound `text`.
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: PREEDIT.to_string(),
        });
        h.tick();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            text.peek(),
            PREEDIT,
            "the IME commit must land the composed text in the combobox's bound `text`"
        );
    });
}
