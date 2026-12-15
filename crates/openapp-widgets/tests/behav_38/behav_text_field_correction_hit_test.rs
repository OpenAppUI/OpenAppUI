//! **TextField correction-menu hit-test rides the SAME geometry paint drew.**
//!
//! The single-line sibling of `behav_text_area_correction_hit_test.rs`, and the
//! fourth and last of the family. The typography card moved `TextField::paint`
//! off the hardcoded `DEFAULT_FONT_SIZE` (14.0) onto the §8-cascade-resolved
//! `resolved_font_size`, but left a SECOND consumer of the field's own text
//! geometry behind: `misspelled_rows_at` re-shaped the model text at
//! `Self::DEFAULT_FONT_SIZE` via `correction_menu::simple_para` and hit-tested
//! the right-click against THAT paragraph. The two then disagreed by exactly the
//! ratio the cascade resolves (`text_scale` / `.font_size(..)` / the cascaded
//! `ComputedStyle::font_size`), so a right-click on the visual centre of a
//! squiggled word resolved to a byte somewhere else in the string — and the user
//! got corrections for the wrong word, or none at all.
//!
//! `place_caret_at` was already correct: it routes through
//! `caret_edit::place_at`, which reads `paragraph_cache.peek()` — the EXACT
//! paragraph the painter drew. This witness pins that BOTH consumers of a click
//! agree, and the fix makes `misspelled_rows_at` peek the same cache.
//!
//! # The band-aid-immune observable — and why it needs no golden coordinates
//!
//! The arms never shape a paragraph of their own and never hardcode an x. They
//! DISCOVER the click point through production geometry: left-click scan across
//! the laid-out field, keeping the x's whose caret lands strictly INSIDE the
//! misspelled word. `place_at` peeks the painter's cache — and threads the SAME
//! `PADDING.left` / `PADDING.top` text origin `misspelled_rows_at` passes to
//! `hit_test_byte_in` — so "the caret landed in `foxx`" means "this x is over the
//! painted `foxx` ink" by construction, at whatever size paint actually resolved,
//! on whatever font stack the host has, with the field's 6/4 padding already
//! accounted for by production rather than re-derived here. Then the RIGHT-click
//! goes to the median such x and the arm reads the REAL mounted `Popup<Menu>`'s
//! row labels out of the arena.
//!
//! The provider ECHOES the word it was asked about (`PICKED:<word>`), so the
//! menu's own rows name which word the hit-test chose. A wrong-word hit reads
//! back `PICKED:jumped` (both words are flagged, so the failure is a positive
//! mis-selection, not a silent miss) and a missed hit reads back the default
//! editable rows with no `PICKED:` at all. Neither can be confused with GREEN.
//!
//! # No password arm, by design
//!
//! `misspelled_rows_at` is never called for a `password(true)` field — the
//! caller gates it (`if self.password { None } else { self.misspelled_rows_at(pos) }`),
//! because the cached paragraph there is the BULLET string, a different byte
//! scale from the model text. That guard is pinned by its own witness
//! (`p6_08_password_disables_spellcheck`); duplicating it here would pin the
//! caller's gate, not this hit-test.
//!
//! # AP#18 revert-replay
//!
//! Restore the pre-fix body of `TextField::misspelled_rows_at`, i.e. swap the
//! `self.paragraph_cache.peek()?` read back to a re-shape at the constant
//! (`LaidOutParagraph::from_simple_string(&text, Self::DEFAULT_FONT_SIZE, ..)`,
//! what the now-deleted `correction_menu::simple_para` did) →
//! `right_click_on_a_font_sized_field_corrects_the_clicked_word` and
//! `right_click_on_a_text_scaled_field_corrects_the_clicked_word` flip RED, and
//! only they (observed 2 fail / 1 pass). The `default_size` control keeps passing
//! because at the default cascade `resolved_font_size == DEFAULT_FONT_SIZE ==
//! 14.0`, so the re-shape and the paint AGREE — which is exactly why no
//! pre-existing spell test caught this (none sets a font size or a scale; they
//! all agree vacuously at 14.0), and exactly why the control arm is here: it
//! proves the harness resolves the right word when the two geometries match, so
//! the RED at 21pt is the size divergence and not a broken scan.
//!
//! Run: `cargo test -p openapp-widgets --features __test-support,spellcheck \
//!   --test behav_text_field_correction_hit_test`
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
use openapp_style::AccessibilityPreferences;
use openapp_text::{EditHistory, SpellCheckProvider, WordVerdict};
use openapp_widget::{Runtime, WidgetApp};
use openapp_widgets::Styled;
use openapp_widgets::{text_field, TextField}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// ASCII-only by construction, so a `CaretPos` (a USV index) IS the byte offset
/// and the arms can compare the scan's caret readings against `str::find`
/// byte positions without a model round-trip. Short enough that the SINGLE-LINE
/// field never runs its ink past the window, even at 21pt.
const CONTENT: &str = "the quick brown foxx jumped";

/// The squiggled word the right-click targets.
const TARGET: &str = "foxx";

/// A SECOND flagged word, so a hit-test that lands off `TARGET` reports a
/// positive wrong-word pick (`PICKED:jumped`) rather than a silent miss.
const DECOY: &str = "jumped";

/// Wide enough that `CONTENT` fits on the field's one line at 21pt (and at
/// `text_scale` 1.5), so the scan always has the whole word to walk.
const WINDOW: Size = Size {
    width: 600.0,
    height: 120.0,
};

const WARMUP_FRAMES: u64 = 3;

/// The override the divergence arm resolves to — 1.5x the 14.0 default, the
/// same ratio the macOS `text_scale` a11y pref produces at "larger text".
const OVERRIDE_FONT_SIZE: f32 = 21.0;

/// The a11y arm's scale — the "larger text" pref a user reaches with ZERO code
/// changes, which is the whole reason the divergence is a bug and not a
/// curiosity.
const OVERRIDE_TEXT_SCALE: f32 = 1.5;

/// Mirror of the private `TextField::PADDING.top` (4 px; `TextArea`'s own inset
/// is 8 px a side). The field insets its text by `PADDING`, so the scan's y must
/// clear the top inset to land on the one text line. The x's are
/// DISCOVERED (never derived from this), so this is the only place the arms
/// name the field's padding at all; `PADDING.left` is threaded entirely by
/// production, through both `place_at` and `hit_test_byte_in`.
const PAD_TOP: f32 = 4.0;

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

// ──────────────────────────────────────────────────────────────────────────
// Harness
// ──────────────────────────────────────────────────────────────────────────

type Model = EditHistory<openapp_text::GapBuffer>;

/// Mount a `WidgetApp` whose root is a `TextField` over `CONTENT`, optionally
/// with a `.font_size(..)` override, warm it up so it lays out + paints (which
/// is what populates the paragraph cache the hit-test must read), and return
/// `(harness, root id)`.
fn mount_field(font_size: Option<f32>) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    // The production caret is installed by the `__register_text_model` hook
    // during `insert_dyn`; that needs the default text-model registry factory.
    openapp_text::install_default_text_model_registry_factory();

    let app = WidgetApp::new(move || {
        let mut b = text_field(Model::new(openapp_text::GapBuffer::from(CONTENT)));
        if let Some(size) = font_size {
            b = b.font_size(size);
        }
        WidgetApp::root(b.build())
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
        .expect("root set to the TextField id");
    (harness, root)
}

fn with_field<R>(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&TextField<Model>) -> R,
) -> R {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let field = (arena.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<TextField<Model>>()
        .expect("root is a TextField<EditHistory<openapp_text::GapBuffer>>");
    f(field)
}

/// Install the echoing provider and drive ONE spell-check pass + apply, so the
/// squiggle `Signal` carries the TARGET + DECOY spans the correction menu gates
/// on. Asserts the spans really landed (no vacuous pass).
fn seed_spellcheck(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) {
    with_field(harness, root, |field| {
        field.install_spell_provider(EchoProvider);
        field.run_spellcheck_pass_for_test(EchoProvider, Locale::EN_US);
        // The noop spawner runs the scan synchronously but the worker→main
        // deposit is queued — drain it before applying to the squiggle Signal.
        let spans = field.squiggle_spans_for_test();
        let target = word_range(TARGET);
        assert!(
            spans
                .iter()
                .any(|s| s.start == target.0 && s.end == target.1),
            "precondition: {TARGET:?} must be flagged at {target:?}; spans = {spans:?}"
        );
    });
}

/// The `(start, end)` byte range of `word` in `CONTENT` (ASCII → byte == USV).
fn word_range(word: &str) -> (usize, usize) {
    let start = CONTENT.find(word).expect("word present in CONTENT");
    (start, start + word.len())
}

/// The laid-out field's window rect — the largest rect in the bounds snapshot
/// (the root TextField is the only laid-out widget).
fn field_rect(runtime: &Runtime) -> Rect {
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
        .expect("field rect present after warmup")
}

// w5-198: the local `left_click` (down + up, click_count 1) is gone — the harness's `click_at` is the same fresh press, plus one frame.

/// Left-click at `pos` through the PRODUCTION dispatch path and read back the
/// caret's byte offset. `place_at` hit-tests against `paragraph_cache.peek()`
/// — the paragraph the painter drew, at the field's `PADDING`-inset text origin
/// — so this answers "which byte of the PAINTED ink is under `pos`".
fn caret_byte_after_click(
    harness: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    pos: Point,
) -> Option<usize> {
    debug_assert!(CONTENT.is_ascii());
    let _ = harness.click_at(pos);
    with_field(harness, root, |field| {
        // `CaretPos` is a USV (char) index, NOT a byte offset — the two are only
        // interconvertible through `TextModel::caret_pos_to_byte`. `TextField`
        // exposes no model-`Rc` test hook to run that conversion through, so
        // `CONTENT` is ASCII BY CONSTRUCTION (asserted above), where the USV
        // index and the byte offset are the same number by definition. The
        // `word_range` byte positions this is compared against come from
        // `str::find` on the same ASCII string.
        field.probe().caret().map(|c| c.position_signal().get().0)
    })
}

/// Scan the field's text line left→right and return the x's whose click
/// resolves STRICTLY inside `word` (a boundary hit — caret == start or == end —
/// is excluded, so the returned x's are solidly over the word's glyphs).
fn xs_over_word(
    harness: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    word: &str,
    y: f32,
    x0: f32,
    x1: f32,
) -> Vec<f32> {
    let (start, end) = word_range(word);
    let mut out = Vec::new();
    let mut x = x0;
    while x < x1 {
        if let Some(byte) =
            caret_byte_after_click(harness, root, openapp_geo::space::Point::new(x, y))
        {
            if byte > start && byte < end {
                out.push(x);
            }
        }
        x += 1.0;
    }
    out
}

/// Drive the whole thing: mount at `font_size`, seed the squiggles, discover a
/// point over the painted TARGET via production geometry, right-click it, and
/// return the mounted menu's row labels.
fn labels_from_right_click_on_target(font_size: Option<f32>) -> Vec<String> {
    let (mut harness, root) = mount_field(font_size);
    seed_spellcheck(&harness, root);

    let rect = {
        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        field_rect(rt)
    };
    // The field paints its text at `bounds.origin + PADDING`, so the scan's y
    // must clear the 4px top inset. `PAD_TOP + 8` is inside the one line box at
    // 14pt (19.6), at 21pt (29.4), and at text_scale 1.5 (29.4).
    let y = rect.origin.y + PAD_TOP + 8.0;
    let xs = xs_over_word(
        &mut harness,
        root,
        TARGET,
        y,
        rect.origin.x,
        rect.origin.x + rect.size.width,
    );
    assert!(
        !xs.is_empty(),
        "harness precondition: no x on the painted line resolves strictly inside \
         {TARGET:?} — the scan found no ink to click. font_size={font_size:?}, \
         rect={rect:?}"
    );
    // The median such x — the visual centre of the painted word.
    let x = xs[xs.len() / 2];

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
        "a right-click inside the field must mount exactly one context-menu popup"
    );
    common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
}

/// Run `render` with the accessibility `text_scale` pref set to `scale`, then
/// restore the default. Mirrors `at_scale` in `behav_rich_text_typography.rs`.
fn at_scale<R>(scale: f32, render: impl FnOnce() -> R) -> R {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let out = render();
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    out
}

/// The assertion every arm shares: the menu must LEAD with the echoed
/// suggestion for the word the click was visually over.
fn assert_picked_target(labels: &[String], what: &str) {
    assert_eq!(
        labels.first().map(String::as_str),
        Some(format!("PICKED:{TARGET}").as_str()),
        "{what}: the correction menu must LEAD with the suggestion for the word the \
         click was visually over ({TARGET:?}). `PICKED:{DECOY}` means the hit-test \
         resolved the WRONG word (it is shaping at DEFAULT_FONT_SIZE=14.0 while paint \
         shapes at the cascade-resolved size); no `PICKED:` row at all means it \
         resolved off every squiggled span. Got: {labels:?}"
    );
}

// ──────────────────────────────────────────────────────────────────────────
// THE WITNESS — the correction hit-test must follow the resolved size.
// ──────────────────────────────────────────────────────────────────────────

/// **A right-click on the painted centre of a squiggled word offers THAT word's
/// corrections, at a cascade-resolved (non-default) font size.**
///
/// Pre-fix: `misspelled_rows_at` re-shaped at the hardcoded 14.0 while paint
/// shaped at 21.0, so the click mapped ~1.5 words to the right — the menu came
/// back with `PICKED:jumped` (or no spell rows at all), never `PICKED:foxx`.
#[test]
fn right_click_on_a_font_sized_field_corrects_the_clicked_word() {
    on_main(|| {
        install_spawner(noop_spawner());
        let labels = labels_from_right_click_on_target(Some(OVERRIDE_FONT_SIZE));
        eprintln!("[TF-correction @{OVERRIDE_FONT_SIZE}] labels = {labels:?}");
        assert_picked_target(&labels, &format!("at font_size={OVERRIDE_FONT_SIZE}"));
    });
}

/// **The accessibility path: the same drive under a `text_scale` pref.**
///
/// The headline user story — a low-vision user who raises the macOS "larger
/// text" preference changes NO code, sets no `.font_size(..)`, and yet every
/// right-click on a squiggled word starts correcting a different word. The
/// scaled cascade reaches paint through `resolved_font_size`, so a hit-test
/// pinned to the constant diverges by exactly `text_scale`.
#[test]
fn right_click_on_a_text_scaled_field_corrects_the_clicked_word() {
    on_main(|| {
        install_spawner(noop_spawner());
        let labels = at_scale(OVERRIDE_TEXT_SCALE, || {
            labels_from_right_click_on_target(None)
        });
        eprintln!("[TF-correction @scale {OVERRIDE_TEXT_SCALE}] labels = {labels:?}");
        assert_picked_target(&labels, &format!("at text_scale={OVERRIDE_TEXT_SCALE}"));
    });
}

/// **Control: the same drive at the DEFAULT cascade resolves the clicked word.**
///
/// At the default `ComputedStyle::font_size` (14.0 == `DEFAULT_FONT_SIZE`) and
/// `text_scale` 1.0 the old re-shape and the paint agreed, so this arm passes on
/// BOTH sides of the fix. It is here to prove the harness (scan → median x →
/// right-click → menu labels) genuinely resolves the clicked word, so the
/// sibling arms' RED is the size divergence and not a broken scan — and to pin
/// that the fix does not regress the default path.
#[test]
fn right_click_on_a_default_size_field_corrects_the_clicked_word() {
    on_main(|| {
        install_spawner(noop_spawner());
        let labels = labels_from_right_click_on_target(None);
        eprintln!("[TF-correction @default] labels = {labels:?}");
        assert_picked_target(&labels, "at the default cascade");
    });
}
