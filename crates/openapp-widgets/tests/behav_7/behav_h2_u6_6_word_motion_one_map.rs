//! Heat 2 lane D — U6-6: caret chords resolve through the ONE pinnable map
//! (`caret_edit::nav_platform`, `word_nav_chord`) in TextArea, CodeArea and
//! RichDocArea, so a word step is the same byte in all three on each platform.
//!
//! - Linux pin: Ctrl+Right (Ctrl with its accelerator twin, as the Linux
//!   translator stamps it) from byte 0 of "alpha beta" lands on one byte in all
//!   three editors.
//! - macOS pin: Option+Right does the same.
//! - Control: off macOS Ctrl+End / Ctrl+Home still jump to the document end /
//!   start in all three.

use crate::common::on_main;
use openapp_geo::{Platform, Size};
use openapp_platform::{Key, Modifiers};
use openapp_text::{BytePos, DocCaret, EditHistory, RichDocModel, RichStyle, SharedRichDocModel};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;

const SEED: &str = "alpha beta";
const LABEL: &str = "Word editor";

#[derive(Clone, Copy, Debug)]
enum Kind {
    Area,
    Code,
    Doc,
}
const THREE: [Kind; 3] = [Kind::Area, Kind::Code, Kind::Doc];

struct Pin;
impl Pin {
    fn new(platform: Platform) -> Self {
        caret_nav_platform_for_test(Some(platform));
        Pin
    }
}
impl Drop for Pin {
    fn drop(&mut self) {
        caret_nav_platform_for_test(None);
    }
}

type Caret = Box<dyn Fn() -> usize>;
type Place = Box<dyn Fn(usize)>;

fn fixture(kind: Kind) -> (Box<dyn Widget>, Caret, Place) {
    match kind {
        Kind::Area => {
            let b = text_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .accessibility_label(LABEL);
            let h = b.handle();
            let w = b.build();
            let p = h.clone();
            (
                Box::new(w),
                Box::new(move || h.caret().expect("mounted caret").position_value().0),
                Box::new(move |at| p.select(at..at)),
            )
        }
        Kind::Code => {
            let w = code_area(EditHistory::new(openapp_text::GapBuffer::from(
                SEED.to_owned(),
            )))
            .accessibility_label(LABEL);
            let h = w.handle();
            let p = h.clone();
            (
                Box::new(w),
                Box::new(move || h.caret()),
                Box::new(move |at| p.select(at..at)),
            )
        }
        Kind::Doc => {
            let mut seed = RichDocModel::new();
            seed.push_paragraph(SEED, RichStyle::plain());
            let w = rich_doc_area_shared(SharedRichDocModel::new(seed)).accessibility_label(LABEL);
            let h = w.handle();
            let p = h.clone();
            (
                Box::new(w),
                Box::new(move || h.caret().pos.0),
                Box::new(move |at| {
                    let c = DocCaret {
                        block: 0,
                        pos: BytePos(at),
                    };
                    p.select(c..c)
                }),
            )
        }
    }
}

/// Mount `kind`, place the caret at `from`, send one chord, return the caret.
fn caret_after(
    kind: Kind,
    platform: Platform,
    from: usize,
    key: Key,
    modifiers: Modifiers,
) -> usize {
    on_main(move || {
        let _pin = Pin::new(platform);
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let (widget, caret, place) = fixture(kind);
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 160.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || {
            WidgetApp::root(column().child(widget))
        }));
        for _ in 0..4 {
            let _ = h.tick();
        }
        assert!(h.ax_focus(LABEL), "{kind:?}: fixture focus");
        place(from);
        let _ = h.tick();
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key,
                modifiers,
                repeat: false,
            }
            .build(),
        );
        let _ = h.tick();
        caret()
    })
}

/// Linux Ctrl as its translator stamps it: physical Ctrl + the accelerator twin.
const LINUX_CTRL: Modifiers = Modifiers::NONE.with_ctrl(true).with_accelerator(true);

fn one_verdict(
    name: &str,
    platform: Platform,
    from: usize,
    key: Key,
    modifiers: Modifiers,
) -> Vec<(Kind, usize)> {
    let landed: Vec<_> = THREE
        .iter()
        .map(|k| (*k, caret_after(*k, platform, from, key.clone(), modifiers)))
        .collect();
    assert!(
        landed.iter().all(|(_, at)| *at == landed[0].1),
        "U6-6 {name} ({platform:?} pinned): one caret byte in TextArea, CodeArea and RichDocArea, got {landed:?}"
    );
    landed
}

#[test]
fn linux_ctrl_right_is_one_word_step_in_all_three() {
    let landed = one_verdict(
        "Ctrl+Right",
        Platform::Linux,
        0,
        Key::ArrowRight,
        LINUX_CTRL,
    );
    assert!(
        landed[0].1 > 0 && landed[0].1 < SEED.len(),
        "a word step, not a line edge: {landed:?}"
    );
}

#[test]
fn macos_option_right_is_one_word_step_in_all_three() {
    let landed = one_verdict(
        "Option+Right",
        Platform::MacOs,
        0,
        Key::ArrowRight,
        Modifiers::ALT,
    );
    assert!(
        landed[0].1 > 0 && landed[0].1 < SEED.len(),
        "a word step, not a line edge: {landed:?}"
    );
}

#[test]
fn off_mac_ctrl_end_and_home_still_jump_to_the_document_bounds() {
    let end = one_verdict("Ctrl+End", Platform::Linux, 0, Key::End, LINUX_CTRL);
    assert_eq!(end[0].1, SEED.len(), "Ctrl+End = document end off macOS");
    let home = one_verdict(
        "Ctrl+Home",
        Platform::Linux,
        SEED.len(),
        Key::Home,
        LINUX_CTRL,
    );
    assert_eq!(home[0].1, 0, "Ctrl+Home = document start off macOS");
}
