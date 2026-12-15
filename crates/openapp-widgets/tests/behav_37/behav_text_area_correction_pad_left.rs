//! **`TextArea`'s correction-menu hit-test folds the SAME horizontal content
//! inset the painter drew at.**
//!
//! The sibling of `behav_text_area_correction_hit_test.rs`, which pinned that a
//! right-click reads THE painted paragraph (not a re-shape at a constant size).
//! This one pins the other half of the same geometry: the ORIGIN that paragraph
//! is measured from.
//!
//! The bare `TextArea` grew an internal content inset (`PADDING`, 8 px a side) so
//! the standalone widget stops needing a bespoke padded wrapper. Paint folds it
//! at one anchor (`content_origin = bounds.origin + (PADDING.left, PADDING.top)`)
//! and the caret path folds it through `EditTarget::pad_left` / `pad_top`. The
//! right-click correction path folded only the VERTICAL half: it passed a literal
//! `0.0` for `pad_left`, carrying a comment from the zero-inset era ("the base
//! TextArea draws at `bounds.origin` with no horizontal padding"). Its three
//! sibling widgets — `TextField`, `RichTextField`, `RichTextArea` — all pass
//! their own `PADDING.left`.
//!
//! The user-visible effect: with the inset left out of the subtraction, the
//! paragraph-local x comes out one inset too LARGE, so a right-click resolves the
//! word 8 px to the RIGHT of where the pointer is. Over a wide word that is
//! invisible; near a word's trailing edge — which is where a user lands whenever
//! the word is short — the menu offers corrections for the NEXT word, or none at
//! all.
//!
//! # Why the existing sibling witness does not catch it
//!
//! That witness right-clicks the MEDIAN x over a 4-glyph word: at 14 pt the word
//! is ~31 px wide, so an 8 px shift stays inside it and the menu still names the
//! right word. A trailing-edge click is what discriminates.
//!
//! # The band-aid-immune observable
//!
//! Nothing here hardcodes an x. The arm SCANS the painted line with production
//! left-clicks (`place_at`, which reads the painter's own paragraph at the
//! painter's own origin) to learn which x's are over the target's ink. It then
//! picks the rightmost such x that satisfies a SENSITIVITY PRECONDITION it checks
//! with the same production path: a click one content-inset to the RIGHT of it
//! must resolve strictly AFTER the target word. Only then is the right-click's
//! answer able to discriminate, and only then does the arm assert. So the test
//! proves its own discriminating power on whatever font stack the host has,
//! instead of assuming a glyph width.
//!
//! The decoy word sits IMMEDIATELY after the target and is flagged too, so a
//! shifted hit reads back as a positive wrong-word pick (`PICKED:quikc`), never
//! as an ambiguous miss.
//!
//! # AP#18 revert-replay
//!
//! Restore the literal `pad_left: 0.0` argument in `TextArea::misspelled_rows_at`
//! (`correction_menu::hit_test_byte_in(pos, .., 0.0, self.content_pad_top(), ..)`)
//! → this arm flips RED with `PICKED:quikc`, and the sibling median-x witness
//! keeps passing (observed).
//!
//! Run: `cargo nextest run -p openapp-widgets --features __test-support,spellcheck \
//!   -E 'test(behav_text_area_correction_pad_left::)'`
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Locale, Point, Size, WidgetId};
use openapp_widgets_testkit::EditorProbeExt as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_text::{EditHistory, SpellCheckProvider, WordVerdict};
use openapp_widget::{Runtime, WidgetApp};
use openapp_widgets::{text_area, TextArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// ASCII-only by construction, so a `CaretPos` (a USV index) IS the byte offset
/// and the arm can compare the scan's caret readings against `str::find` byte
/// positions without a model round-trip. `DECOY` sits IMMEDIATELY before
/// `TARGET`, so a hit shifted left lands on it.
const CONTENT: &str = "the brown foxx quikc jumps";

/// The squiggled word the right-click targets.
const TARGET: &str = "foxx";

/// A SECOND flagged word, immediately AFTER the target — a right-shifted hit
/// reports a positive wrong-word pick (`PICKED:quikc`) rather than a silent miss.
const DECOY: &str = "quikc";

/// Wide enough that the area never soft-wraps `CONTENT`, so the scan walks ONE
/// visual line.
const WINDOW: Size = Size {
    width: 600.0,
    height: 120.0,
};

const WARMUP_FRAMES: u64 = 3;

/// Mirror of the private `TextArea::PADDING` (8 px on every side — see
/// `crates/openapp-widgets/src/text_area.rs`). The arm never DERIVES a click x
/// from this; it uses it only as the size of the shift whose sensitivity it then
/// verifies through production clicks. If the widget's inset changes, update this
/// constant — the assertion stays as it is.
const AREA_PAD: f32 = 8.0;

// ──────────────────────────────────────────────────────────────────────────
// The echoing test-double: flags TARGET + DECOY, and its suggestion NAMES the
// word it was asked about, so the mounted menu's rows identify the hit.
// ──────────────────────────────────────────────────────────────────────────

struct EchoProvider;

impl SpellCheckProvider for EchoProvider {
    fn check_word(&self, w: &str, _l: &Locale) -> WordVerdict {
        if w == TARGET || w == DECOY {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, w: &str, _l: &Locale, _m: usize) -> Vec<String> {
        vec![format!("PICKED:{w}")]
    }
    fn supports_locale(&self, _l: &Locale) -> bool {
        true
    }
}

type Model = EditHistory<openapp_text::GapBuffer>;

fn mount_area() -> (HeadlessHarness<WidgetApp>, WidgetId) {
    // The production caret is installed by the `__register_text_model` hook
    // during `insert_dyn`; that needs the default text-model registry factory.
    openapp_text::install_default_text_model_registry_factory();

    let app = WidgetApp::new(move || {
        WidgetApp::root(text_area(Model::new(openapp_text::GapBuffer::from(CONTENT))).build())
    });
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = WARMUP_FRAMES;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime after WidgetApp::new")
        .root()
        .expect("root set to the TextArea id");
    (harness, root)
}

fn with_area<R>(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&TextArea<Model>) -> R,
) -> R {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<TextArea<Model>>()
        .expect("root is a TextArea<EditHistory<openapp_text::GapBuffer>>");
    f(area)
}

/// Install the echoing provider and drive ONE spell-check pass, so the squiggle
/// `Signal` carries the TARGET + DECOY spans the correction menu gates on.
fn seed_spellcheck(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) {
    with_area(harness, root, |area| {
        area.install_spell_provider(EchoProvider);
        area.run_spellcheck_pass_for_test(EchoProvider, Locale::EN_US);
        let spans = area.squiggle_spans_for_test();
        for word in [TARGET, DECOY] {
            let r = word_range(word);
            assert!(
                spans.iter().any(|s| s.start == r.0 && s.end == r.1),
                "precondition: {word:?} must be flagged at {r:?}; spans = {spans:?}"
            );
        }
    });
}

/// The `(start, end)` byte range of `word` in `CONTENT` (ASCII → byte == USV).
fn word_range(word: &str) -> (usize, usize) {
    let start = CONTENT.find(word).expect("word present in CONTENT");
    (start, start + word.len())
}

/// The laid-out area's window rect — the largest rect in the bounds snapshot
/// (the root TextArea fills the window).
fn area_rect(runtime: &Runtime) -> Rect {
    runtime
        .bounds_snapshot_for_test()
        .iter()
        .map(|(_, r)| *r)
        .filter(|r| r.size.width > 1.0 && r.size.height > 1.0)
        .max_by(|a, b| {
            let aa = a.size.width * a.size.height;
            let bb = b.size.width * b.size.height;
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("area rect present after warmup")
}

// w5-198: the local `left_click` (down + up, click_count 1) is gone — the harness's `click_at` is the same fresh press, plus one frame.

/// Left-click at `pos` through the PRODUCTION dispatch path and read back the
/// caret's byte offset — "which byte of the PAINTED ink is under `pos`".
fn caret_byte_after_click(
    harness: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    pos: Point,
) -> Option<usize> {
    debug_assert!(CONTENT.is_ascii());
    let _ = harness.click_at(pos);
    with_area(harness, root, |area| {
        area.probe().caret().map(|c| c.position_signal().get().0)
    })
}

// ──────────────────────────────────────────────────────────────────────────
// THE WITNESS
// ──────────────────────────────────────────────────────────────────────────

/// **A right-click near the TRAILING edge of a squiggled word offers THAT word's
/// corrections.**
///
/// Pre-fix `TextArea::misspelled_rows_at` passed `pad_left: 0.0` while paint drew
/// the glyphs at `bounds.origin.x + PADDING.left`, so the paragraph-local x came
/// out one inset too large, the resolved word sat one content inset to the RIGHT
/// of the pointer, and the menu came back with `PICKED:quikc`.
#[test]
fn right_click_near_a_words_trailing_edge_corrects_that_word() {
    on_main(|| {
        install_spawner(noop_spawner());
        let (mut harness, root) = mount_area();
        seed_spellcheck(&harness, root);

        let rect = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            area_rect(rt)
        };
        // The area paints its text at `bounds.origin + PADDING`; a y a few px
        // below the top inset is inside visual line 1 (line box 19.6 at 14 pt).
        let y = rect.origin.y + AREA_PAD + 8.0;
        let (start, end) = word_range(TARGET);
        let right_edge = rect.origin.x + rect.size.width - AREA_PAD;

        // Walk the painted line left→right. Keep the LAST x that is (a) solidly
        // over the target's ink and (b) SENSITIVE: a click one content inset to
        // its RIGHT resolves strictly AFTER the target. Both facts are read
        // through the production click path, never derived from a glyph width.
        let mut probe: Option<(f32, usize)> = None;
        let mut x = rect.origin.x;
        while x < right_edge {
            if let Some(byte) =
                caret_byte_after_click(&mut harness, root, openapp_geo::space::Point::new(x, y))
            {
                if byte > start && byte < end {
                    let shifted = caret_byte_after_click(
                        &mut harness,
                        root,
                        openapp_geo::space::Point::new(x + AREA_PAD, y),
                    );
                    if let Some(sb) = shifted {
                        if sb > end {
                            probe = Some((x, sb));
                        }
                    }
                }
            }
            x += 1.0;
        }

        let (x, shifted_byte) = probe.expect(
            "harness precondition: no x over the painted target is sensitive to a \
             one-inset right shift — the scan cannot discriminate on this host, so the \
             arm would pass vacuously",
        );
        eprintln!(
            "[TA-correction pad_left] probe x={x:.1}; a click {AREA_PAD} px right of it \
             resolves to byte {shifted_byte} (target span {start}..{end})"
        );

        assert_eq!(
            harness
                .app()
                .runtime(WindowId::MAIN)
                .expect("rt")
                .popup_stack_depth(),
            0,
            "no popup before the right-click"
        );

        let right = openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(x, y),
            button: MouseButton::Right,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build();
        let _ = harness.dispatch_event(&right);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        assert_eq!(
            rt.popup_stack_depth(),
            1,
            "a right-click inside the area must mount exactly one context-menu popup"
        );
        let labels = common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted");

        assert_eq!(
            labels.first().map(String::as_str),
            Some(format!("PICKED:{TARGET}").as_str()),
            "the correction menu must LEAD with the suggestion for the word the \
             right-click was visually over ({TARGET:?}). `PICKED:{DECOY}` means the \
             correction hit-test resolved one content inset to the RIGHT of the pointer \
             — it is not folding `TextArea::PADDING.left` the way paint and the caret \
             path do; no `PICKED:` row at all means it resolved off every squiggled \
             span. Got: {labels:?}"
        );
    });
}
