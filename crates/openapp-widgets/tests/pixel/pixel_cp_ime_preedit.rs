//! VISUAL (framedump) witness — Card **CP-command-palette-embed-textfield** (P1).
//!
//! The bug is ON SCREEN: `command_palette` backs its query with a bare
//! `Signal<String>` and no focusable field, so an IME composition into an open
//! ⌘K/⌘P palette reaches NO model — no marked preedit ever renders in the query
//! row. After the fix the palette embeds a real auto-focused `TextField` whose
//! own `paint_subtree` descent renders the marked preedit (glyphs + the native
//! composition underline).
//!
//! This drives the REAL `HeadlessHarness` partial-repaint lifecycle: open the
//! palette (its body mounts on the popup stack + the field auto-focuses),
//! capture the baseline framebuffer, dispatch `UiEvent::ImeComposition`, tick ONE
//! partial frame, and count physical pixels in the query row that CHANGED. The
//! 4-ideograph preedit paints a wide ink swath, so a genuine repaint changes
//! hundreds of pixels; the pre-fix (no field / dropped IME) changes ~none. The
//! post-composition PNG is dumped for review (LOOK at the glyphs + underline).
//!
//! DO NOT widen to a forced full clear — that would mask the idle-skip / no-field
//! defect. Do NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, command_palette};

use common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// 4 CJK ideographs — a wide, high-coverage marked composition. Its glyphs paint
/// a broad ink swath, so a genuine repaint changes hundreds of pixels.
const PREEDIT: &str = "ファイル";

/// Minimum changed-pixel count the 4-glyph preedit produces in the query band.
const INK_MIN: u32 = 100;

/// Per-channel delta above which a pixel counts as "changed".
const DELTA: u8 = 40;

#[derive(Clone)]
struct Cmd {
    name: String,
}
impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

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
fn command_palette_preedit_paints_under_partial_repaint() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        install_defaults();

        let visible = Signal::new(true);
        let items: Signal<Vec<Cmd>> = Signal::new(vec![
            Cmd {
                name: "ファイルを開く".to_string(),
            },
            Cmd {
                name: "編集".to_string(),
            },
            Cmd {
                name: "表示".to_string(),
            },
        ]);
        let palette = command_palette(visible).items(items);
        let query = palette.query_signal();
        let app = WidgetApp::new_once(move || WidgetApp::root(column().child(palette)));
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

        // Baseline: the open palette with an empty, focused search field.
        let fb_before = h.framebuffer_rgba();

        // Dispatch the marked composition + ONE partial-repaint tick.
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: PREEDIT.to_string(),
            cursor: Some((PREEDIT.len(), PREEDIT.len())),
        });
        h.tick();
        let fb_after = h.framebuffer_rgba();

        // Dump the post-composition frame for review.
        let path = openapp_widgets_testkit::dump(&mut h, "ime-pixel/cp_ime_preedit")
            .expect("scenario dump")
            .directory
            .join("frame.png");

        // The palette is window-centered: PALETTE_WIDTH=600, anchor y≈80. The
        // query row sits in the panel's top band. Scan a generous band covering
        // the panel's upper ~120px so the field's rendered preedit is captured
        // wherever taffy positioned it inside the panel.
        let (pw, ph) = h.physical_size();
        let px0 = 90u32.min(pw);
        let px1 = 710u32.min(pw);
        let py0 = 70u32.min(ph);
        let py1 = 210u32.min(ph);
        let changed = changed_in_band(&fb_before, &fb_after, pw, px0, px1, py0, py1);
        assert!(
            changed >= INK_MIN,
            "IME preedit produced only {changed} changed pixels in the palette \
             query band (need >= {INK_MIN}). Under partial repaint the marked \
             preedit '{PREEDIT}' must repaint the embedded field with the marked \
             glyphs + composition underline. ~0 = the IME reached no model (the \
             bug). PNG dumped to {path:?}."
        );

        // The commit lands the composed text in the bound query.
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: PREEDIT.to_string(),
        });
        h.tick();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            query.peek(),
            PREEDIT,
            "the IME commit must land the composed text in the palette's query"
        );
    });
}
