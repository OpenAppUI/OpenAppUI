//! **Phase 8 / IE4 (consumer hardening — spellcheck).** The doc-tier
//! spell-check pass scans the FLATTENED document (`full_text`'s `\n`-join),
//! which now contains 3-byte `U+FFFC` inline objects. Word boundaries land
//! correctly around objects (an object is its own UAX-29 segment, so it
//! SPLITS words and never lands inside a word span), a word AFTER an object
//! is flagged at its true flat offset (the object's bytes shift it), the
//! squiggle overlay paints in an object-bearing document without panicking,
//! and the right-click correction menu resolves over the object-bearing
//! flat text. Correction-REPLACE offset math (`doc_caret_at_flat` +
//! `delete_range` + `insert_text`) is the SAME seam the Findable
//! replace-after-an-object leg pins in `ie4_object_offset_consumers.rs`.
//!
//! Band-aid-immune observables (AP#15): the REAL squiggle `Signal` spans
//! (flat byte offsets), painted-pixel deltas, and the mounted correction
//! menu's row labels. Never a return-value or trace proxy.
//!
//! AP#18 — the load-bearing production reverts:
//! - `object_between_two_words_flags_both_at_correct_flat_offsets`: because
//!   the object is a real 3-byte char in `full_text`, the worker's UAX-29
//!   segmentation lands the later word at the shifted offset; a special-case
//!   that skipped/renumbered object bytes would skew the span. RED at the
//!   `flat[start..end] == "wrld"` assertion.
//! - `squiggle_overlay_paints_in_a_doc_with_an_object`: reverting the
//!   per-block squiggle paint → frame identical with/without spans.
//! - `right_click_flagged_word_in_an_object_doc_offers_suggestion`:
//!   reverting the right-click correction arm → no "world" row mounts.

#![forbid(unsafe_code)]

use std::any::Any;
use std::rc::Rc;

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Locale, Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, SpellCheckProvider, WordVerdict};
use openapp_widget::WidgetApp;
use openapp_widgets::Styled;
use openapp_widgets::{rich_doc_area_shared, RichDocArea}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const TARGET: &str = "wrld";
const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;

struct Payload;

#[derive(Clone)]
struct Obj;
impl openapp_text::DocObjectRenderer for Obj {
    fn measure(&self, _p: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        Size {
            width: 28.0,
            height: 18.0,
        }
    }
    fn paint(
        &self,
        _p: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}

/// Flags exactly `TARGET`; suggests "world".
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

fn model_one_para(text: &str, obj_at: Option<usize>) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(text, RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);
    if let Some(at) = obj_at {
        let payload: Rc<dyn Any> = Rc::new(Payload);
        model.borrow_mut().insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(at),
            },
            payload,
        );
    }
    model
}

fn mount(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    mount_with_spellcheck(model, true)
}

fn mount_with_spellcheck(
    model: openapp_text::SharedRichDocModel,
    enabled: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .object_renderer(Obj)
            .spellcheck(enabled);
        WidgetApp::root(area)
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
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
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
        area.install_spell_provider(FlagProvider);
        // Synchronous by construction: `run_spellcheck_pass_for_test` scans
        // inline and lands the spans before it returns.
        area.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
    });
}

#[test]
fn object_between_two_words_flags_both_at_correct_flat_offsets() {
    on_main(|| {
        install_spawner(noop_spawner());
        // "wrld xx wrld", object spliced at byte 4 → "wrld<obj> xx wrld".
        let model = model_one_para("wrld xx wrld", Some(4));
        let flat = model.borrow().full_text();
        assert_eq!(&flat[..4], "wrld");
        // Second "wrld" is at byte 11 (4 + 3 object bytes + " xx ").
        assert_eq!(&flat[11..15], "wrld", "fixture: the after-object word");

        let (h, root) = mount(model);
        drive_pass(&h, root);
        let spans = with_area(&h, root, |a| a.squiggle_spans_for_test());

        for (start, end) in [(0usize, 4usize), (11, 15)] {
            assert!(
                spans.iter().any(|s| s.start == start && s.end == end),
                "must flag {TARGET:?} at flat {start}..{end} (offsets straddle the object); \
                 spans = {spans:?}"
            );
            assert_eq!(&flat[start..end], TARGET);
        }
        // No span ever covers the object's bytes [4,7).
        assert!(
            !spans.iter().any(|s| s.start < 7 && s.end > 4),
            "no squiggle span may cover the object bytes, spans = {spans:?}"
        );
    });
}

#[test]
fn an_object_splitting_a_word_yields_no_full_word_span_no_panic() {
    on_main(|| {
        install_spawner(noop_spawner());
        // "wrld" with an object spliced mid-word → "wr<obj>ld": the object
        // SPLITS it into "wr" and "ld", so the full word "wrld" is never a
        // segment and is not flagged — no panic, no span over object bytes.
        let model = model_one_para("wrld", Some(2));
        assert_eq!(model.borrow().paragraph(0).text().as_str(), "wr\u{FFFC}ld");

        let (h, root) = mount(model);
        drive_pass(&h, root);
        let spans = with_area(&h, root, |a| a.squiggle_spans_for_test());
        assert!(
            spans.is_empty(),
            "an object splitting the word means no full-word match — got {spans:?}"
        );
    });
}

#[test]
fn squiggle_overlay_paints_in_a_doc_with_an_object() {
    on_main(|| {
        install_spawner(noop_spawner());
        let model = model_one_para("wrld tail", Some(9)); // object at end
                                                          // Initial mount now scans automatically. Keep the baseline explicitly
                                                          // disabled so it cannot already contain the same dictionary squiggles.
        let (mut h, root) = mount_with_spellcheck(model, false);
        assert!(with_area(&h, root, |area| area
            .squiggle_spans_for_test()
            .is_empty()));
        let before = strip(&mut h);
        with_area(&h, root, |area| {
            area.install_spell_provider(FlagProvider);
            area.handle().set_spellcheck(true);
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(!with_area(&h, root, |area| area
            .squiggle_spans_for_test()
            .is_empty()));
        let after = strip(&mut h);
        assert_ne!(
            before, after,
            "applied squiggle spans must paint in a document that contains an object"
        );
    });
}

#[test]
fn right_click_flagged_word_in_an_object_doc_offers_suggestion() {
    on_main(|| {
        install_spawner(noop_spawner());
        // Flagged word at the paragraph START (predictable click x), object
        // AFTER it — the pass + menu resolution run over object-bearing flat
        // text. "wrld here<obj>" — object at byte 9 (end).
        let model = model_one_para("wrld here", Some(9));
        let (mut h, root) = mount(model);
        drive_pass(&h, root);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Right-click mid-"wrld" (~2 chars in at 16px ≈ 8px/char).
        let pos = openapp_geo::space::Point::new(PAD + 8.0 * 2.0, PAD + 8.0);
        let labels = right_click_menu_at(&mut h, pos);
        assert!(
            labels.iter().any(|l| l == "world"),
            "the correction menu must offer the suggestion in an object doc; rows = {labels:?}"
        );
    });
}

fn strip(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for y in ((PAD as u32)..(PAD as u32 + 30)).step_by(2) {
        for x in (0..(WIN.width as u32 - 14)).step_by(2) {
            out.push(h.pixel_at(x, y));
        }
    }
    out
}

fn right_click_menu_at(h: &mut HeadlessHarness<WidgetApp>, pos: Point) -> Vec<String> {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Right,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    assert_eq!(
        rt.popup_stack_depth(),
        1,
        "a right-click inside the doc area must mount exactly one context-menu popup"
    );
    common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
}
