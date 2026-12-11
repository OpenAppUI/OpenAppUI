//! **RichTextField spell-check gates — `spellcheck(false)` opt-out + `read_only`.**
//!
//! The feature-needing arms of the field-cap builders (the feature-free
//! `read_only` + `max_length` input arms live in
//! `behav_rich_text_field_field_caps.rs`), mirroring `TextField`'s
//! `behav_text_field_field_caps_spellcheck.rs` onto the single-line styled field.
//! `spellcheck` defaults to `true` (a field respects an installed provider);
//! `spellcheck(false)` joins the existing password gate and suppresses the
//! squiggle pass, so an opted-out field produces ZERO misspelled spans.
//!
//! A `read_only` field is different: its text is real + readable, so it STILL
//! runs the squiggle pass (squiggles are informational), but the right-click
//! spell-correction rows — which MUTATE the model on apply — are suppressed,
//! because `read_only` blocks edit-producing input. Those arms live at the
//! bottom of this file.
//!
//! The band-aid-immune observable is the squiggle `Signal`: the SAME provider
//! (flags `TARGET`), the SAME one-pass + drain + apply drive, on two fields that
//! differ ONLY in `.spellcheck(..)`. The default field lands the flagged span;
//! the opted-out field lands nothing.
//!
//! # AP#18 revert-replay
//!
//! Restore the `run_spellcheck_pass` gate to `if self.password` (drop the
//! `|| !self.spellcheck`) in `rich_text_field.rs` →
//! `spellcheck_false_yields_zero_squiggle_spans` flips RED (the opted-out field
//! now spawns a pass and lands the flagged span). The control arm
//! `spellcheck_default_yields_squiggle_spans` proves the harness really flags the
//! word, so the RED is the gate and not a dead provider.
//!
//! Run: `cargo test -p openapp-widgets --features __test-support,spellcheck \
//!   --test behav_rich_text_field_field_caps_spellcheck`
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
use openapp_text::{RichStyle, SpellCheckProvider, StyledString, WordVerdict};
use openapp_widget::{Runtime, WidgetApp};
use openapp_widgets::{rich_text_field, RichTextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

type Model = StyledString;

const CONTENT: &str = "hello wrld";
const TARGET: &str = "wrld";

const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};

const WARMUP_FRAMES: u64 = 3;

/// Flags exactly `TARGET`, so a landed span is unambiguously the opt-in path.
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

/// Mount a `WidgetApp` rooted on a `RichTextField` over `CONTENT`, with
/// `spellcheck` set to `spellcheck`. Warm it up so it lays out + paints.
fn mount_field(spellcheck: bool) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    openapp_text::install_default_text_model_registry_factory();

    let app = WidgetApp::new(move || {
        let model = StyledString::with_text(CONTENT, RichStyle::default());
        let b = rich_text_field(model).spellcheck(spellcheck);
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
        .expect("root set to the RichTextField id");
    (harness, root)
}

fn with_field<R>(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichTextField<Model>) -> R,
) -> R {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let field = (arena.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<RichTextField<Model>>()
        .expect("root is a RichTextField<StyledString>");
    f(field)
}

/// Install the flagging provider, drive ONE pass + drain + apply, and return the
/// squiggle spans the field ended up with.
fn spans_after_one_pass(spellcheck: bool) -> Vec<openapp_text::MisspelledSpan> {
    install_spawner(noop_spawner());
    let (harness, root) = mount_field(spellcheck);
    with_field(&harness, root, |field| {
        field.install_spell_provider(FlagProvider);
        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
        field.squiggle_spans_for_test()
    })
}

#[test]
fn spellcheck_default_yields_squiggle_spans() {
    on_main(|| {
        // Control: a default field (spellcheck ON) flags TARGET.
        let spans = spans_after_one_pass(true);
        let start = CONTENT.find(TARGET).expect("TARGET present");
        let end = start + TARGET.len();
        assert!(
            spans.iter().any(|s| s.start == start && s.end == end),
            "a default (spellcheck-on) field must flag {TARGET:?} at {start}..{end}; \
             spans = {spans:?}"
        );
    });
}

#[test]
fn spellcheck_false_yields_zero_squiggle_spans() {
    on_main(|| {
        // The opt-out: the SAME provider + drive on a `.spellcheck(false)` field
        // lands NO spans — the pass never runs.
        let spans = spans_after_one_pass(false);
        assert!(
            spans.is_empty(),
            "a spellcheck(false) field must produce zero squiggle spans, got {spans:?}"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// read_only — the spell-correction menu is an EDIT path, so read_only gates it.
//
// A `read_only` field displays real, readable text, so it STILL runs the
// squiggle pass (squiggles are informational — unlike a password field's
// bullets, which can't be spell-checked). But applying a correction from the
// right-click menu MUTATES the model (`replace_styled`), which is exactly the
// edit-producing USER input `read_only` blocks. So `read_only` joins the
// existing password / `spellcheck(false)` suppression at the correction-menu
// gate: a read_only field's right-click shows only the default (non-editing)
// rows, never a suggestion / Add / Ignore row.
//
// The band-aid-immune observable is the REAL mounted `Popup<Menu>`'s row labels
// (same rig as `spec_red_p6_correction_menu_mounts.rs`): the flagging provider
// suggests "world" for "wrld", so a "world" row present == corrections offered.
// The CONTROL arm (`read_only=false`) proves the harness actually resolves the
// word + mounts the suggestion (so the read_only arm's absence is the gate, not
// a missed click); the WITNESS arm (`read_only=true`) proves the gate suppresses
// it.
//
// # AP#18 revert-replay
//
// Delete `|| self.read_only` from the correction-menu gate in
// `RichTextField::handle_right_click` (`rich_text_field.rs`, the
// `if self.password || !self.spellcheck || self.read_only` condition) →
// `read_only_suppresses_the_correction_menu` flips RED (the read_only field's
// menu now offers the "world" correction, mutating a field that blocks edits).
// The control arm `read_only_field_control_still_offers_corrections` keeps
// passing on both sides, proving the harness resolves the word.
// ──────────────────────────────────────────────────────────────────────────

/// The one text line's y (the field paints its text inset by `PADDING.top` = 4).
const SCAN_Y: f32 = 4.0 + 8.0;

/// Mount a `WidgetApp` rooted on a `read_only`-configured `RichTextField` over
/// `CONTENT` (spellcheck left at its default `true`), warmed up so it paints
/// (which populates the paragraph cache the hit-test reads).
fn mount_ro_field(read_only: bool) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    openapp_text::install_default_text_model_registry_factory();

    let app = WidgetApp::new(move || {
        let model = StyledString::with_text(CONTENT, RichStyle::default());
        let b = rich_text_field(model).read_only(read_only);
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
        .expect("root set to the RichTextField id");
    (harness, root)
}

/// Install the flagging provider + drive ONE pass, so the squiggle `Signal`
/// carries the `TARGET` span the correction menu gates on. Asserts the span
/// really landed (a read_only field does NOT gate the pass, so it must).
fn seed_ro_spellcheck(harness: &HeadlessHarness<WidgetApp>, root: WidgetId) {
    with_field(harness, root, |field| {
        field.install_spell_provider(FlagProvider);
        field.run_spellcheck_pass_for_test(FlagProvider, Locale::EN_US);
        let start = CONTENT.find(TARGET).expect("TARGET present");
        let end = start + TARGET.len();
        let spans = field.squiggle_spans_for_test();
        assert!(
            spans.iter().any(|s| s.start == start && s.end == end),
            "precondition: {TARGET:?} must be flagged at {start}..{end}; spans = {spans:?}"
        );
    });
}

/// The laid-out field's window rect (the largest rect — the root RichTextField).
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

/// Left-click at `pos` (a caret placement — allowed even on a read_only field)
/// and read back the caret's byte offset. `CONTENT` is ASCII, so USV == byte.
fn caret_byte_after_click(
    harness: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    pos: Point,
) -> Option<usize> {
    {
        let __w606_input_0 = &mut *(harness);
        let __w606_input_1 = pos;
        let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Default::default(),
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Default::default(),
            }
            .build(),
        );
    };
    with_field(harness, root, |field| {
        field.probe().caret().map(|c| c.position_signal().get().0)
    })
}

/// Scan the text line left→right and return the median x whose click resolves
/// STRICTLY inside `TARGET` — the visual centre of the painted misspelled word.
fn median_x_over_target(
    harness: &mut HeadlessHarness<WidgetApp>,
    root: WidgetId,
    rect: Rect,
    y: f32,
) -> f32 {
    debug_assert!(CONTENT.is_ascii());
    let start = CONTENT.find(TARGET).expect("TARGET present");
    let end = start + TARGET.len();
    let mut xs = Vec::new();
    let mut x = rect.origin.x;
    let x1 = rect.origin.x + rect.size.width;
    while x < x1 {
        if let Some(byte) =
            caret_byte_after_click(harness, root, openapp_geo::space::Point::new(x, y))
        {
            if byte > start && byte < end {
                xs.push(x);
            }
        }
        x += 1.0;
    }
    assert!(
        !xs.is_empty(),
        "harness precondition: no x on the painted line resolves strictly inside \
         {TARGET:?}; rect = {rect:?}"
    );
    xs[xs.len() / 2]
}

/// Drive the whole rig for a `read_only`-configured field: mount, seed the
/// squiggles, discover the painted centre of `TARGET`, right-click it, and
/// return the mounted context menu's row labels.
fn right_click_menu_over_target(read_only: bool) -> Vec<String> {
    let (mut harness, root) = mount_ro_field(read_only);
    seed_ro_spellcheck(&harness, root);

    let rect = {
        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        field_rect(rt)
    };
    let y = rect.origin.y + SCAN_Y;
    let x = median_x_over_target(&mut harness, root, rect, y);

    let _ = harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(x, y),
            button: MouseButton::Right,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build(),
    );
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

#[test]
fn read_only_field_control_still_offers_corrections() {
    on_main(|| {
        install_spawner(noop_spawner());
        // Control: an EDITABLE field with the same provider + drive resolves the
        // clicked word and offers the "world" correction. Proves the rig
        // (scan → median x → right-click → menu labels) genuinely reaches the
        // suggestion, so the read_only arm's absence is the gate, not a miss.
        let labels = right_click_menu_over_target(false);
        assert!(
            labels.iter().any(|l| l == "world"),
            "an editable field must offer the 'world' correction for {TARGET:?}; \
             menu = {labels:?}"
        );
    });
}

#[test]
fn read_only_suppresses_the_correction_menu() {
    on_main(|| {
        install_spawner(noop_spawner());
        // The witness: the SAME drive on a `read_only` field must NOT offer the
        // correction — applying it would mutate a field that blocks edits.
        let labels = right_click_menu_over_target(true);
        assert!(
            !labels.iter().any(|l| l == "world"),
            "a read_only field must suppress the spell-correction rows (applying a \
             correction mutates the model, which read_only blocks); the menu \
             offered 'world': {labels:?}"
        );
    });
}
