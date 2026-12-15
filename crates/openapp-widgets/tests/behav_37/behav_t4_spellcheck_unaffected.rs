//! **T4 word-processor parity — a style op leaves spell-check squiggles alone.**
//!
//! Applying a RUN-level style op (color / highlight / family / run-size / link /
//! superscript) mutates run attributes, never text, so the spell-check squiggle
//! spans (byte offsets over the flattened doc) must be INVARIANT — the handle
//! `commit()` deliberately does NOT clear the squiggle overlay the way a text
//! `commit_edit()` does. This is the spell-check half of card T4's fidelity
//! gate (the find half lives in `behav_t4_fidelity_gates.rs`).
//!
//! Same driver as `rich_doc_area_spellcheck_shipgate.rs`.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Locale, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{
    RichDocModel, RichStyle, RunFormat, SpellCheckProvider, StyledTextModel, WordVerdict,
};
use openapp_widget::WidgetApp;
use openapp_widgets::Styled;
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const PARA_1: &str = "hello wrld one";
const PARA_2: &str = "second wrld here";
const TARGET: &str = "wrld";
const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

struct FlagProvider;
impl SpellCheckProvider for FlagProvider {
    fn check_word(&self, w: &str, _l: &Locale) -> WordVerdict {
        if w == TARGET {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _w: &str, _l: &Locale, _m: usize) -> Vec<String> {
        vec!["world".to_string()]
    }
    fn supports_locale(&self, _l: &Locale) -> bool {
        true
    }
}

fn seeded_model() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(PARA_1, RichStyle::plain());
    m.push_paragraph(PARA_2, RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0).spellcheck(true);
    let handle = area.handle();
    let app = WidgetApp::new({
        let cell = RefCell::new(Some(area));
        move || WidgetApp::root(cell.borrow_mut().take().expect("built once"))
    });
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
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
    (h, handle, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn drive_pass(h: &HeadlessHarness<WidgetApp>, root: WidgetId) {
    with_area(h, root, |area| {
        // Synchronous by construction: `run_spellcheck_pass_for_test` scans
        // inline and lands the spans before it returns.
        area.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
    });
}

fn spans(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Vec<(usize, usize)> {
    with_area(h, root, |a| {
        a.squiggle_spans_for_test()
            .into_iter()
            .map(|s| (s.start, s.end))
            .collect()
    })
}

#[test]
fn style_ops_do_not_disturb_spellcheck_squiggles() {
    on_main(|| {
        install_spawner(noop_spawner());
        let model = seeded_model();
        let (mut h, handle, root) = mount(model.clone());
        drive_pass(&h, root);

        let baseline = spans(&h, root);
        assert_eq!(
            baseline.len(),
            2,
            "two flagged words squiggled, got {baseline:?}"
        );

        // Apply EVERY new run-level style op over the whole document.
        handle.select_all();
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        handle.set_color(Some(Color::rgb(0x20, 0x90, 0x40)));
        handle.set_highlight(Some(Color::rgb(0xFF, 0xF0, 0x80)));
        handle.set_font_family(Some("Menlo".to_string()));
        handle.set_run_font_size(Some(19.0));
        handle.set_link(Some("https://example.test".to_string()));
        handle.toggle_format(RunFormat::Superscript);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The squiggle overlay is UNTOUCHED — no re-pass ran, yet the spans
        // survive (a style commit must not clear them the way an edit does).
        let after = spans(&h, root);
        assert_eq!(
            after, baseline,
            "run-level style ops must not change the spell-check squiggle spans"
        );
        // And the style actually landed (guard against a silent no-op).
        assert_eq!(
            model
                .borrow()
                .paragraph(0)
                .text()
                .style_at(openapp_text::BytePos(0))
                .font_family
                .as_deref(),
            Some("Menlo"),
        );
    });
}
