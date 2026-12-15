//! **The trigger-painted editors map model bytes through the display fold.**
//!
//! Combobox and CommandPalette paint their search text themselves (their
//! embedded `TextField` is a headless 0×0 node) and shape it through the
//! cascade's inherited `text_transform`. So their preedit underline and the
//! palette's caret, which the field reports in MODEL bytes, must cross the
//! same [`openapp_text::DisplayMap`] the editors use before they index the
//! shaped DISPLAY paragraph.
//!
//! `ﬁ` (U+FB01, 3 bytes) folds to `FI` (2 bytes) under `Uppercase`, so every
//! model byte after it sits one byte further right than its display byte. Each
//! arm compares framebuffers: the text `ﬁx` under a parent
//! `.text_transform(Uppercase)` must paint exactly what the text `FIX` does
//! without a transform — the same glyphs, the same underline under the marked
//! run, the same caret.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_style::TextTransform;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, command_palette, container, Combobox, Styled};

use crate::common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn mount(
    transform: TextTransform,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> HeadlessHarness<WidgetApp> {
    let build = std::cell::RefCell::new(Some(build));
    let app = WidgetApp::new(move || {
        let child = (build.borrow_mut().take().expect("built once"))();
        WidgetApp::root(column().child(container().text_transform(transform).body(child)))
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
    h
}

/// The Combobox trigger's rows (its input band is 28 px tall at the top).
const TRIGGER_BAND_ROWS: usize = 34;

/// A Combobox whose bound text is `seed`. The text arrives through the bound
/// signal, not typed: a burst of typing into the embedded field can land at a
/// stale caret under load (a separate finding, not this arm's subject).
fn combobox(seed: &'static str) -> impl FnOnce() -> Box<dyn Widget> + 'static {
    move || {
        Box::new(
            Combobox::new(Signal::new(seed.to_string()))
                .options(Signal::new(vec!["apple".to_string()]))
                .option_label(|s: &String| s.clone()),
        )
    }
}

/// An open CommandPalette whose query is `seed` (seeded like [`combobox`]).
fn palette(seed: &'static str) -> impl FnOnce() -> Box<dyn Widget> + 'static {
    move || {
        let p = command_palette::<String>(Signal::new(true)).items(Signal::new(Vec::new()));
        p.set_query_for_test(seed.to_string());
        Box::new(p)
    }
}

/// Open the combobox with a real press on its trigger (its search field
/// auto-focuses).
fn open_combobox(h: &mut HeadlessHarness<WidgetApp>) {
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
        "setup: opening the combobox focuses its search field"
    );
}

/// Put the caret at the end of the seeded text, then mark `marked` as an IME
/// composition there (caret at its end).
fn preedit_frame(
    transform: TextTransform,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
    open: fn(&mut HeadlessHarness<WidgetApp>),
    marked: &str,
) -> Vec<u8> {
    let mut h = mount(transform, build);
    open(&mut h);
    let _ = h.press_key(Key::End);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.compose(marked, Some((marked.len(), marked.len())));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

/// Put the caret at the end of the seeded query, then move it one character
/// left.
fn caret_frame(transform: TextTransform, seed: &'static str) -> Vec<u8> {
    let mut h = mount(transform, palette(seed));
    let _ = h.press_key(Key::End);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::ArrowLeft);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

fn already_open(_: &mut HeadlessHarness<WidgetApp>) {}

/// The physical-pixel box `(x0, y0, x1, y1)` where two frames differ, for the
/// failure message (the window is `WIN` at scale 1).
fn diff_box(a: &[u8], b: &[u8]) -> Option<(usize, usize, usize, usize)> {
    let w = WIN.width as usize;
    let mut out: Option<(usize, usize, usize, usize)> = None;
    for (i, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if pa != pb {
            let (x, y) = (i % w, i / w);
            out = Some(match out {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    }
    out
}

#[test]
fn combobox_preedit_underline_crosses_the_display_map() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        openapp_text::install_default_text_model_registry_factory();
        // The trigger band only: the underline lives in the trigger, and the
        // open popup below it is not what this arm is about.
        let band = TRIGGER_BAND_ROWS * WIN.width as usize * 4;
        let folded = preedit_frame(TextTransform::Uppercase, combobox("ﬁx"), open_combobox, "y");
        let plain = preedit_frame(TextTransform::None, combobox("FIX"), open_combobox, "Y");
        let (folded, plain) = (&folded[..band], &plain[..band]);
        assert!(
            folded == plain,
            "{:?}: {}",
            diff_box(folded, plain),
            "Combobox: under a parent `.text_transform(Uppercase)`, the text \"ﬁx\" plus \
             a composed \"y\" must paint what \"FIX\" + \"Y\" paints — the preedit \
             underline indexes the DISPLAY, not the model bytes"
        );
    });
}

#[test]
fn command_palette_preedit_underline_crosses_the_display_map() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        openapp_text::install_default_text_model_registry_factory();
        let folded = preedit_frame(TextTransform::Uppercase, palette("ﬁx"), already_open, "y");
        let plain = preedit_frame(TextTransform::None, palette("FIX"), already_open, "Y");
        assert!(
            folded == plain,
            "{:?}: {}",
            diff_box(&folded, &plain),
            "CommandPalette: under a parent `.text_transform(Uppercase)`, the text \"ﬁx\" \
             plus a composed \"y\" must paint what \"FIX\" + \"Y\" paints — the preedit \
             underline indexes the DISPLAY, not the model bytes"
        );
    });
}

#[test]
fn command_palette_caret_crosses_the_display_map() {
    on_main(|| {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        openapp_text::install_default_text_model_registry_factory();
        // Control: the caret move is visible at all.
        let end = {
            let mut h = mount(TextTransform::None, palette("FIXY"));
            let _ = h.press_key(Key::End);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.framebuffer_rgba()
        };
        let plain = caret_frame(TextTransform::None, "FIXY");
        assert!(
            end != plain,
            "harness control: ArrowLeft moves the drawn caret"
        );
        let folded = caret_frame(TextTransform::Uppercase, "ﬁxy");
        assert!(
            folded == plain,
            "{:?}: {}",
            diff_box(&folded, &plain),
            "CommandPalette: under a parent `.text_transform(Uppercase)`, the caret \
             between \"ﬁx\" and \"y\" must sit where it sits between \"FIX\" and \"Y\" — \
             the caret's model byte indexes the DISPLAY paragraph through the map"
        );
    });
}
