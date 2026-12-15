//! **RichDocArea spell-check ship-gate — the doc-tier squiggle pipeline +
//! right-click correction menu (sibling parity with `RichTextArea`).**
//!
//! The document tier scans the FLATTENED document (`RichDocModel::full_text`'s
//! `\n`-join — the Findable/a11y offset convention), so spans land in flat
//! offsets that cross block boundaries; paint maps them back per block. The
//! band-aid-immune observables mirror
//! `behav_rich_text_area_field_caps_spellcheck.rs`: the squiggle `Signal` for
//! the pass/opt-out arms, painted-pixel deltas for the overlay, the model text
//! for the correction-apply arm.
//!
//! # AP#18 revert-replay
//!
//! - Delete the `enabled` gate in `SpellRunner::provider` (the one
//!   `spellcheck(false)` sets) → `spellcheck_false_yields_zero_spans` flips RED
//!   (the control arm proves the harness flags the word).
//! - Revert the per-block squiggle paint → `squiggle_overlay_paints_bristles`
//!   flips RED (frame identical with and without applied spans).
//! - Delete the `self.spell.invalidate()` from `RichDocArea::commit_edit` →
//!   `edit_relands_spans_at_the_new_offsets_never_stale` flips RED (the overlay
//!   keeps the PRE-edit offsets, so the flagged-word assertion fails).
//! - Revert the right-click correction arm → `right_click_correction_replaces_word`
//!   flips RED (no "world" row mounts).
//!
//! Run: `cargo test -p openapp-widgets --features __test-support,spellcheck \
//!   --test rich_doc_area_spellcheck_shipgate`
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Locale, Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{RichDocModel, RichStyle, SpellCheckProvider, WordVerdict};
use openapp_widget::WidgetApp;
use openapp_widgets::Styled;
use openapp_widgets::{rich_doc_area_shared, RichDocArea}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Block 1 + block 2 each carry one flagged word; the second block's span must
/// land PAST the first block's text + the `\n` join (the flat-offset crux).
const PARA_1: &str = "hello wrld one";
const PARA_2: &str = "second wrld here";
const TARGET: &str = "wrld";

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// Content padding (rich_doc_area::PAD).
const PAD: f32 = 16.0;
const WARMUP_FRAMES: u64 = 3;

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

fn seeded_model() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(PARA_1, RichStyle::plain());
    m.push_paragraph(PARA_2, RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

fn mount(
    model: openapp_text::SharedRichDocModel,
    spellcheck: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new_once(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .spellcheck(spellcheck);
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
        let __w606_frame_count: u64 = WARMUP_FRAMES;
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

/// Drive ONE pass + drain + apply on an already-mounted area.
fn drive_pass(h: &HeadlessHarness<WidgetApp>, root: WidgetId) {
    with_area(h, root, |area| {
        // Synchronous by construction: `run_spellcheck_pass_for_test` scans
        // inline and lands the spans before it returns.
        area.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
    });
}

fn flat_text() -> String {
    format!("{PARA_1}\n{PARA_2}")
}

/// Pixel BAND over the first paragraph's row (glyph ink + the bristle
/// zone under the word rects) — a band, not one row, so the assertion
/// is robust to exact line-height/baseline placement.
fn strip(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for y in ((PAD as u32)..(PAD as u32 + 30)).step_by(2) {
        for x in (0..(WIN.width as u32 - 14)).step_by(2) {
            out.push(h.pixel_at(x, y));
        }
    }
    out
}

#[test]
fn spans_land_in_flat_offsets_across_blocks() {
    on_main(|| {
        install_spawner(noop_spawner());
        let model = seeded_model();
        let (h, root) = mount(model, true);
        drive_pass(&h, root);
        let spans = with_area(&h, root, |a| a.squiggle_spans_for_test());

        let flat = flat_text();
        let first = flat.find(TARGET).expect("target in block 1");
        let second = flat.rfind(TARGET).expect("target in block 2");
        assert!(second > PARA_1.len(), "second hit sits past the join");
        for start in [first, second] {
            let end = start + TARGET.len();
            assert!(
                spans.iter().any(|s| s.start == start && s.end == end),
                "pass must flag {TARGET:?} at flat {start}..{end}; spans = {spans:?}"
            );
        }
    });
}

#[test]
fn spellcheck_false_yields_zero_spans() {
    on_main(|| {
        install_spawner(noop_spawner());
        let (h, root) = mount(seeded_model(), false);
        drive_pass(&h, root);
        let spans = with_area(&h, root, |a| a.squiggle_spans_for_test());
        assert!(
            spans.is_empty(),
            "a spellcheck(false) doc area must produce zero spans, got {spans:?}"
        );
    });
}

#[test]
fn squiggle_overlay_paints_bristles() {
    on_main(|| {
        install_spawner(noop_spawner());
        // Initial mount now scans automatically. Pin a squiggle-free baseline
        // and use the same live configuration path applications use to enable.
        let (mut h, root) = mount(seeded_model(), false);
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
            "applied squiggle spans must change painted pixels in the word band"
        );
    });
}

#[test]
fn edit_relands_spans_at_the_new_offsets_never_stale() {
    on_main(|| {
        install_spawner(noop_spawner());
        let model = seeded_model();
        let (mut h, root) = mount(model.clone(), true);
        // Install the deterministic dictionary as the widget's OWN provider —
        // the edit-driven re-scan runs against whatever is installed, so a test
        // that only injects a provider into a manual pass would be scored by
        // the host's system dictionary instead.
        with_area(&h, root, |a| a.install_spell_provider(FlagProvider));
        drive_pass(&h, root);
        assert!(
            with_area(&h, root, |a| !a.squiggle_spans_for_test().is_empty()),
            "setup: spans landed"
        );

        // Type one char at the document start: every byte after it shifts, so
        // every span the overlay holds is stale. The widget drops the overlay
        // AND re-scans by itself — nothing here runs a pass.
        h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The anti-staleness invariant, read against the LIVE text: whatever the
        // overlay holds must actually spell the flagged word. A stale span set
        // (the pre-edit offsets, one byte short) reads "hell"/"wrld one" here.
        let text = model.borrow().full_text();
        let spans = with_area(&h, root, |a| a.squiggle_spans_for_test());
        for s in &spans {
            assert_eq!(
                &text[s.start..s.end],
                TARGET,
                "span {s:?} does not cover the flagged word in the post-edit \
                 text {text:?} — the overlay went stale"
            );
        }
        assert_eq!(
            spans.len(),
            2,
            "both flagged words must be re-flagged at their NEW offsets \
             (text = {text:?}, spans = {spans:?})"
        );
    });
}

/// Right-click at `pos` and return the mounted context menu's row labels.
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

#[test]
fn right_click_over_flagged_word_offers_the_suggestion() {
    on_main(|| {
        install_spawner(noop_spawner());
        let model = seeded_model();
        let (mut h, root) = mount(model, true);
        with_area(&h, root, |a| {
            a.install_spell_provider(FlagProvider);
        });
        drive_pass(&h, root);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Right-click INSIDE block 1's flagged word ("hello " precedes it;
        // ~8px/char at 16px puts 7 chars ≈ mid-"wrld").
        let pos = Point::new(PAD + 8.0 * 7.0, PAD + 8.0);
        let labels = right_click_menu_at(&mut h, pos);
        assert!(
            labels.iter().any(|l| l == "world"),
            "the correction menu must offer the provider's suggestion; rows = {labels:?}"
        );
    });
}

#[test]
fn right_click_outside_flagged_word_mounts_default_menu_only() {
    on_main(|| {
        install_spawner(noop_spawner());
        let model = seeded_model();
        let (mut h, root) = mount(model, true);
        with_area(&h, root, |a| {
            a.install_spell_provider(FlagProvider);
        });
        drive_pass(&h, root);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Right-click over "hello" (correctly spelled): the menu mounts (the
        // default text rows) but offers NO correction row.
        let pos = Point::new(PAD + 8.0, PAD + 8.0);
        let labels = right_click_menu_at(&mut h, pos);
        assert!(
            !labels.iter().any(|l| l == "world"),
            "no correction row over a correctly-spelled word; rows = {labels:?}"
        );
    });
}

#[test]
fn dictionary_actions_rescan_unchanged_document() {
    use openapp_platform::Key;
    use openapp_text::SpellCheckStore;
    use std::sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    };
    #[derive(Clone)]
    struct Dictionary {
        accepted: Arc<AtomicBool>,
        checks: Arc<AtomicUsize>,
    }
    impl SpellCheckProvider for Dictionary {
        fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
            self.checks.fetch_add(1, Ordering::SeqCst);
            if word == TARGET && !self.accepted.load(Ordering::SeqCst) {
                WordVerdict::MisSpelled
            } else {
                WordVerdict::Correct
            }
        }
        fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
            vec![]
        }
        fn supports_locale(&self, _: &Locale) -> bool {
            true
        }
    }
    impl SpellCheckStore for Dictionary {
        fn add(&mut self, word: &str, _: &Locale) {
            assert_eq!(word, TARGET);
            self.accepted.store(true, Ordering::SeqCst);
        }
        fn ignore_in_session(&mut self, word: &str, locale: &Locale) {
            self.add(word, locale);
        }
        fn contains(&self, _: &str, _: &Locale) -> bool {
            self.accepted.load(Ordering::SeqCst)
        }
        fn ignored_in_session(&self, word: &str, locale: &Locale) -> bool {
            self.contains(word, locale)
        }
    }
    on_main(|| {
        install_spawner(noop_spawner());
        for label in ["Add to Dictionary", "Ignore"] {
            let dictionary = Dictionary {
                accepted: Arc::new(AtomicBool::new(false)),
                checks: Arc::new(AtomicUsize::new(0)),
            };
            let model = seeded_model();
            let (m, d) = (model.clone(), dictionary.clone());
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    rich_doc_area_shared(m)
                        .font_size(16.0)
                        .spell_provider(d.clone())
                        .spell_store(d),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .unpainted()
                .install(app);
            for _ in 0..WARMUP_FRAMES {
                let _ = h.tick();
            }
            let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
            assert_eq!(
                with_area(&h, root, |a| openapp_widgets_testkit::EditorProbe::of(a)
                    .spell_spans())
                .len(),
                2
            );
            let checks = dictionary.checks.load(Ordering::SeqCst);
            let labels = right_click_menu_at(&mut h, Point::new(PAD + 8.0 * 7.0, PAD + 8.0));
            assert!(
                labels.iter().any(|l| l == label),
                "missing dictionary action {label}"
            );
            let highlighted = |h: &HeadlessHarness<WidgetApp>| {
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let popup = rt
                    .widget::<openapp_widget::Popup>(
                        rt.popup_stack_topmost_id().unwrap().widget_id(),
                    )
                    .unwrap();
                let mut children = vec![];
                openapp_widget::Widget::children(&*popup, &mut children);
                drop(popup);
                let menu = rt.widget::<openapp_widgets::Menu>(children[0]).unwrap();
                menu.highlighted_for_test()
                    .and_then(|i| match &menu.items()[i] {
                        openapp_platform_services::MenuItem::Action { label, .. } => {
                            Some(label.peek())
                        }
                        _ => None,
                    })
            };
            for _ in 0..8 {
                if highlighted(&h).as_deref() == Some(label) {
                    break;
                }
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowDown,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.tick();
            }
            assert_eq!(highlighted(&h).as_deref(), Some(label));
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            for _ in 0..3 {
                let _ = h.tick();
            }
            assert!(
                dictionary.accepted.load(Ordering::SeqCst),
                "the actual menu action must reach the store"
            );
            assert_eq!(
                model.borrow_untracked().full_text(),
                flat_text(),
                "dictionary actions preserve text"
            );
            assert!(
                dictionary.checks.load(Ordering::SeqCst) > checks,
                "{label} must rescan even when document bytes are unchanged"
            );
            assert!(
                with_area(&h, root, |a| openapp_widgets_testkit::EditorProbe::of(a)
                    .spell_spans())
                .is_empty(),
                "{label} must retire the old dictionary-dependent squiggles"
            );
        }
    });
}
