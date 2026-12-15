//! **A spell-check completion is painted through the live redraw gate.**
//!
//! The content-damage door's reference consumer: a spell pass runs on the
//! async worker and its completion is posted to the main thread
//! (`main_thread_post`). The event loop's quiescence step drains it
//! frameless; the delivery writes no paint-subscribed signal (the squiggle
//! spans live in the spell session) and arms no deadline — it requests the
//! changed blocks' bands through `MountedNode::damage_rect`. That owed repaint
//! must be painted: before the wake-path fix the no-deadline arm of
//! `about_to_wait` answered `Idle`, so a landed pass's squiggles stayed
//! unpainted in the live loop until an unrelated repaint (headless never
//! showed it: it paints every tick). Pinned through `advance_live`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{NextWake, WindowId};
use openapp_text::{EditHistory, SpellCheckProvider, WordVerdict};
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, TextArea};

use crate::common::on_main;

type Model = EditHistory<openapp_text::GapBuffer>;

const CONTENT: &str = "hello wrld";
const TARGET: &str = "wrld";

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

fn spans(h: &HeadlessHarness<WidgetApp>) -> usize {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let arena = rt.arena();
    (arena.get(root).expect("the area") as &dyn std::any::Any)
        .downcast_ref::<TextArea<Model>>()
        .expect("root is the TextArea")
        .squiggle_spans_for_test()
        .len()
}

// SEAM-TEST-TAXONOMY: cell=WAKE × L6; kind=mechanism-witness; mechanism=a spell-check completion (posted from the async worker, drained frameless, no signal, no deadline — only `MountedNode::damage_rect`) is painted through the live redraw gate, then the loop idles
#[test]
fn a_spell_check_completion_is_painted_through_the_live_gate() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        // The noop spawner runs the pass inline on `spawn_blocking` and QUEUES
        // its worker→main delivery (`main_thread_post`) — the async completion
        // the event loop drains at quiescence.
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let app = WidgetApp::new(|| {
            WidgetApp::root(text_area(Model::new(openapp_text::GapBuffer::from(CONTENT))).build())
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 200.0,
            };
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
        for _ in 0..8 {
            if !h.advance_live(Duration::from_millis(1)).painted {
                break;
            }
        }
        // Installing a provider on the MOUNTED area kicks one async pass.
        {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let root = rt.root().expect("root");
            let arena = rt.arena();
            (arena.get(root).expect("the area") as &dyn std::any::Any)
                .downcast_ref::<TextArea<Model>>()
                .expect("root is the TextArea")
                .install_spell_provider(FlagProvider);
        }
        assert!(
            openapp_async::has_queued_main_thread_work(),
            "precondition: the completion is queued for the main thread"
        );
        assert_eq!(spans(&h), 0, "precondition: nothing has landed yet");
        // One live step: its quiescence drains the completion (no signal, no
        // deadline — only the bands' content damage), and the frame is painted.
        let f = h.advance_live(Duration::from_millis(1));
        assert!(
            spans(&h) > 0,
            "precondition: the completion landed in this step"
        );
        assert!(
            f.painted,
            "the landed spell pass's squiggle bands must be painted through the live gate; wake {:?}",
            f.wake
        );
        let settled = h.advance_live(Duration::from_millis(16));
        assert!(
            !settled.painted && matches!(settled.wake, NextWake::Idle),
            "after the completion is served the loop idles: painted {} wake {:?}",
            settled.painted,
            settled.wake
        );
    });
}
