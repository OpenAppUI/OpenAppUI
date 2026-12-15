//! **INTENTIONAL RED — p6-09 behavioral acceptance witness: right-click over a
//! misspelled word mounts a REAL correction menu.**
//!
//! EXPECTED TO FAIL until the p6-09 correction-menu un-stub lands (the
//! `TextField` / `TextArea` and `RichTextField` / `RichTextArea` right-click
//! handlers compose a spell-aware entry vec and mount it via
//! `ContextMenuWidget::open_at` → `EventCtx::mount_popup`). Authored AT EXECUTION
//! (a behavioral RED that drives this path compiles today — every type it names
//! already exists — but is authored with the wiring per the GREENFIELD doctrine),
//! so it lands GREEN on the same commit as the production un-stub.
//!
//! # Band-aid immunity (AP#15)
//!
//! Every observable is REAL runtime / model / counter state, NEVER a return value
//! / trace / `NextWake` proxy:
//!
//! 1. **Popup mounts** — pre `runtime.popup_stack_depth() == 0`; dispatch a
//!    synthetic `MouseDown { Right, pos: <inside the misspelled word's rect> }`;
//!    post `runtime.popup_stack_depth() == 1` (identical mechanism + observable to
//!    the shipped P4.8-fix2 precedent
//!    `crates/openapp/tests/misc_4/seam_p4_8_fix2_context_menu_right_click_mounts_popup.rs`).
//! 2. **Item set** — the mounted `Popup<Menu>`'s item labels == the test-double's
//!    suggestions (≤ `MAX_SUGGESTIONS`) + "Add to Dictionary" + "Ignore" + the
//!    `DefaultTextContextMenu` rows. Catches a "mount an empty menu" band-aid.
//! 3. **Suggestion replaces via `replace_styled`** — firing the first suggestion
//!    row's action replaces the misspelled word in the model AND the replaced
//!    span's run list carries the ORIGINAL span's style (asserted via `style_at`
//!    through the shared `RichTextFieldHandle`). Catches a "mount but don't wire
//!    the action" band-aid.
//! 4. **Add invokes the OS-delegate** — firing "Add to Dictionary" increments the
//!    counting test-double store's `add` count by EXACTLY 1 (and `ignore` stays
//!    0). Band-aid-immune proxy for `learnWord:` (the live Cocoa call is exercised
//!    only on macOS via the real provider; the routing is asserted cross-platform
//!    via the counter).
//! 5. **Negative arm** — a right-click over a CORRECTLY-spelled word mounts a
//!    popup whose item set is EXACTLY the `DefaultTextContextMenu` output (no
//!    suggestion / Add / Ignore rows), proving the spell rows are gated on the
//!    misspelled-range hit, not unconditionally injected.
//!
//! # AP#18 revert-replay
//!
//! Restoring the stub handler (`EventResult::Handled` with NO mount) → the
//! right-click mounts nothing → `popup_stack_depth()` stays 0 → observable 1
//! re-REDs (and 2/3/4 re-RED, no popup to read/fire). GREEN ⇔ the compose-and-mount
//! wiring is present.
//!
//! # i18n note
//!
//! This harness installs no locale bundle of its own, and it used to therefore
//! read back raw message KEYS (`"context-menu-select-all"`, …) rather than
//! human labels — the empty-translator-slot fallback. That is no longer the
//! case: every `tr!` site in `openapp-widgets` routes through the crate-local
//! `bundled_i18n::tr!`, which ensures the compiled-in catalog default before
//! resolving, so a built-in row reads `"Select All"` no matter when (or
//! whether) the umbrella bootstrap ran. The row assertions below are the
//! catalog strings for that reason. See
//! `spec_1/spec_built_in_strings_resolve_before_bootstrap.rs` for the witness
//! that pins the construction-order independence directly.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.
//!
//! Gated `#[cfg(feature = "spellcheck")]` (the counting provider crosses the
//! worker boundary; the squiggle round-trip needs the feature). Run:
//! `cargo test -p openapp-widgets --features spellcheck --test spec_red_p6_correction_menu_mounts`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_async::{install_spawner, noop_spawner};
use openapp_geo::{Locale, Point, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WindowId};
use openapp_text::{
    BytePos, LaidOutParagraph, RichStyle, SpellCheckProvider, SpellCheckStore, StyledString,
    StyledTextModel, WordVerdict,
};
use openapp_widget::{Popup, Runtime, WidgetApp};
use openapp_widgets::{rich_text_field, Menu, RichTextField, RichTextFieldHandle};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ──────────────────────────────────────────────────────────────────────────
// Counting test-double: a SpellCheckProvider (suggestions) + SpellCheckStore
// (add/ignore) whose every entry point records into shared atomics so the
// witness can assert routing without the live NSSpellChecker.
// ──────────────────────────────────────────────────────────────────────────

const MISSPELLED: &str = "teh";
const FIRST_SUGGESTION: &str = "the";

/// The fixed suggestion list the double returns for `MISSPELLED` (length 3, so
/// it is well under MAX_SUGGESTIONS=5 — the truncation bound is separately
/// observed by item-set count).
fn fixed_suggestions() -> Vec<String> {
    vec![
        FIRST_SUGGESTION.to_string(),
        "tech".to_string(),
        "ten".to_string(),
    ]
}

#[derive(Clone, Default)]
struct Counters {
    add: Arc<AtomicUsize>,
    ignore: Arc<AtomicUsize>,
}

/// The provider half — `Send + 'static` so it crosses to the (synchronous noop)
/// worker for the squiggle round-trip.
struct CountingProvider;

impl SpellCheckProvider for CountingProvider {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        if word == MISSPELLED {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, word: &str, _locale: &Locale, max: usize) -> Vec<String> {
        if word == MISSPELLED {
            fixed_suggestions().into_iter().take(max).collect()
        } else {
            Vec::new()
        }
    }
    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

/// The store half — records `add` / `ignore_in_session` calls (D6 routing).
struct CountingStore {
    counters: Counters,
}

impl SpellCheckStore for CountingStore {
    fn add(&mut self, _word: &str, _locale: &Locale) {
        self.counters.add.fetch_add(1, Ordering::Relaxed);
    }
    fn ignore_in_session(&mut self, _word: &str, _locale: &Locale) {
        self.counters.ignore.fetch_add(1, Ordering::Relaxed);
    }
    fn contains(&self, _word: &str, _locale: &Locale) -> bool {
        false
    }
    fn ignored_in_session(&self, _word: &str, _locale: &Locale) -> bool {
        false
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Harness helpers
// ──────────────────────────────────────────────────────────────────────────

/// The window must be TALLER than the tallest menu this suite mounts (7 rows ×
/// `MENU_ITEM_ROW_HEIGHT` = 168px), because a `Popup` that does not fit is
/// viewport-clamped: its painted rect is truncated to the window, and
/// `Menu::row_at`'s bounds-contains guard then resolves any row below the window
/// edge to `None` — the fire silently no-ops. At the historical 60px height the
/// Add/Ignore rows (y = 84 / 108) were physically unreachable.
const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const WARMUP_FRAMES: u64 = 3;

/// Fire row `row` of the mounted topmost popup's `Menu`.
///
/// Card `w6-05b1` RE-POINT (not a weakening): the menu's rows are its ITEMS —
/// the RUNTIME resolves the row under a press — so the fire goes through the
/// runtime: the pointer moves onto row `row`'s band (`Menu::row_anchor_rect`,
/// the menu's one row geometry, at its committed origin) and presses and
/// releases there.
fn fire_menu_row(h: &mut HeadlessHarness<WidgetApp>, row: usize) {
    let (pos, bounds) = {
        let runtime = h
            .app()
            .runtime(h.window_id())
            .expect("the harness's runtime");
        let id = runtime
            .popup_stack_topmost_id()
            .expect("a popup must be mounted to fire a row")
            .widget_id();
        let arena = runtime.arena();
        let popup = (arena.get(id).expect("mounted popup present in arena") as &dyn std::any::Any)
            .downcast_ref::<Popup>()
            .expect("topmost popup is a Popup");
        let mut kids = Vec::new();
        openapp_widget::Widget::children(popup, &mut kids);
        let menu_id = *kids.first().expect("popup has a content child");
        let menu = (arena.get(menu_id).expect("menu content present in arena")
            as &dyn std::any::Any)
            .downcast_ref::<Menu>()
            .expect("popup content is a Menu");
        let bounds = runtime
            .bounds_snapshot_for_test()
            .iter()
            .find(|(w, _)| *w == menu_id)
            .map(|(_, r)| *r)
            .expect("the mounted menu has committed bounds");
        let band = menu
            .row_anchor_rect(row)
            .unwrap_or_else(|| panic!("the menu has no row {row}"));
        let pos = openapp_geo::space::Point::new(
            bounds.origin.x + band.origin.x + 10.0,
            bounds.origin.y + band.origin.y + band.size.height / 2.0,
        );
        (pos, bounds)
    };
    // Fail LOUDLY if the target row lies outside the committed rect (e.g. the
    // menu was viewport-clamped): the press would resolve no row and fire
    // nothing, turning a real routing regression into a green test.
    assert!(
        pos.y < bounds.origin.y + bounds.size.height,
        "row {row} (y = {}) is OUTSIDE the menu's committed rect {bounds:?} — widen \
         the window rather than weakening this assertion",
        pos.y
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Default::default(),
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
        }
        .build(),
    );
}

/// Discover a window-local point inside the laid-out field's leading word. The
/// field is single-line; text starts at `bounds.origin + (PADDING.left,
/// PADDING.top)`, and the misspelled word leads the string, so a click a few
/// logical pixels past the left padding lands inside it.
// The harness mounts the field directly as the untransformed, unscrolled root.
// Native click coordinates below therefore equal its committed coordinates.
fn point_in_first_word(runtime: &Runtime) -> Point {
    let snapshot = runtime.bounds_snapshot_for_test();
    let rect: openapp_geo::space::Rect<openapp_geo::space::Committed> = snapshot
        .iter()
        .map(|(_, r)| *r)
        .filter(|r| r.size.width > 1.0 && r.size.height > 1.0)
        .max_by(|a, b| {
            let aa = a.size.width * a.size.height;
            let bb = b.size.width * b.size.height;
            aa.partial_cmp(&bb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("field rect present after warmup");
    // Text is painted at `origin + (PADDING.left=6, PADDING.top=4)`; the first
    // line is ~14px tall. Target a point a few px past the left padding and
    // mid-first-line (NOT the rect's vertical center — the root fills the whole
    // window, so its center is well below the single line of text).
    openapp_geo::space::Point::new(rect.origin.x + 10.0, rect.origin.y + 4.0 + 7.0)
}

/// Build a `WidgetApp` hosting a single `RichTextField` over `model`, run
/// `WARMUP_FRAMES` ticks so it lays out + paints (populating its bounds), and
/// return `(harness, root WidgetId, handle)`. The handle shares the model `Rc`
/// so the witness reads the post-replace text + run styles through it.
fn mount_field_app(
    model: StyledString,
) -> (
    HeadlessHarness<WidgetApp>,
    WidgetId,
    RichTextFieldHandle<StyledString>,
) {
    // The production caret is installed by the `__register_text_model` hook
    // during `insert_dyn`; that needs the default text-model registry factory.
    openapp_text::install_default_text_model_registry_factory();

    let builder = rich_text_field(model);
    let handle = builder.handle();
    let field = || WidgetApp::root(builder.build());
    let app = WidgetApp::new_once(field);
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
    (harness, root, handle)
}

/// Borrow the mounted `RichTextField<StyledString>` out of the arena.
fn with_field<R>(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichTextField<StyledString>) -> R,
) -> R {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let field = (arena.get(root).expect("root widget present") as &dyn std::any::Any)
        .downcast_ref::<RichTextField<StyledString>>()
        .expect("root is a RichTextField<StyledString>");
    f(field)
}

/// Install the counting provider + store on the mounted field, then drive ONE
/// spell-check pass + apply it so the squiggle `Signal` is populated (the noop
/// spawner runs the pass synchronously). `expect_misspelled` asserts whether the
/// squiggle set ends up non-empty.
fn seed_spellcheck(
    harness: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    counters: &Counters,
    expect_misspelled: bool,
) {
    with_field(harness, root, |field| {
        field.install_spell_provider(CountingProvider);
        common::EditorProbe::of(field).install_spell_store_for_test(Rc::new(RefCell::new(
            CountingStore {
                counters: counters.clone(),
            },
        )));
        field.run_spellcheck_pass_for_test(CountingProvider, Locale::EN_US);
        // The noop spawner runs `scan_misspellings` synchronously but the
        // worker→main `main_thread_post` deposit is queued — drain it before
        // applying it to the squiggle Signal (the §13.3 channel-poll round-trip).
        let spans = field.squiggle_spans_for_test();
        assert_eq!(
            !spans.is_empty(),
            expect_misspelled,
            "squiggle set non-empty == {expect_misspelled}; spans = {spans:?}"
        );
    });
}

fn popup_depth(harness: &HeadlessHarness<WidgetApp>) -> usize {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

fn first_word_point(harness: &HeadlessHarness<WidgetApp>) -> Point {
    point_in_first_word(harness.app().runtime(WindowId::MAIN).expect("rt"))
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 + 2 — right-click over a misspelled word mounts a popup whose
// item set is suggestions(≤max) + Add + Ignore + the default rows.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn right_click_on_misspelled_word_mounts_spell_aware_menu() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, _handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, true);

        // Observable 1 (pre): no popups.
        assert_eq!(popup_depth(&harness), 0, "no popup before the right-click");

        let pos = first_word_point(&harness);
        let right = openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Right,
            modifiers: Default::default(),
            click_count: 1,
        }
        .build();
        let _ = harness.dispatch_event(&right);
        // The mount queue drains inside dispatch_event; one extra tick confirms
        // survival through the paint pass (mirrors the P4.8-fix2 precedent).
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Observable 1 (post): exactly one popup mounted.
        assert_eq!(
            popup_depth(&harness),
            1,
            "right-click over a misspelled word MUST mount exactly one popup \
             (popup_stack_depth 0 -> 1). If 0, the handler still mounts nothing \
             (the pre-p6-09 stub)."
        );

        // Observable 2: the item set LEADS with the suggestions, then Add +
        // Ignore, then the default editable-text rows.
        let labels = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
        };

        let expected = fixed_suggestions();
        assert!(
            labels.len() >= expected.len() + 2,
            "menu must carry suggestions + Add + Ignore (+ default rows): {labels:?}"
        );
        assert_eq!(
            &labels[..expected.len()],
            &expected[..],
            "the menu must LEAD with the provider's suggestions in order: {labels:?}"
        );
        assert_eq!(
            labels[expected.len()],
            "Add to Dictionary",
            "the 'Add to Dictionary' row must follow the suggestions: {labels:?}"
        );
        assert_eq!(
            labels[expected.len() + 1],
            "Ignore",
            "the 'Ignore' row must follow 'Add to Dictionary': {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Select All"),
            "the default editable-text rows must be appended below the spell rows: {labels:?}"
        );
        // Suggestion rows are bounded by MAX_SUGGESTIONS=5 (the rows BEFORE the
        // Add row).
        let suggestion_rows = labels
            .iter()
            .take_while(|l| l.as_str() != "Add to Dictionary")
            .count();
        assert!(
            suggestion_rows <= 5,
            "suggestion rows must be bounded by MAX_SUGGESTIONS=5: {suggestion_rows}"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — firing the first suggestion replaces the word via
// replace_styled, preserving the original span's style.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn firing_a_suggestion_replaces_word_preserving_style() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();

        // Seed "teh cat" with the misspelled "teh" run BOLD (and " cat" plain) so
        // the style-preservation contract (CRATES.md:1124) is observable: after
        // the replacement, the run over the replacement must still be bold.
        let mut model = StyledString::new();
        model.replace_styled(
            BytePos(0)..BytePos(0),
            "teh",
            RichStyle::default().with_bold(true),
        );
        model.replace_styled(BytePos(3)..BytePos(3), " cat", RichStyle::default());

        let (mut harness, root, handle) = mount_field_app(model);
        seed_spellcheck(&harness, root, &counters, true);

        // Pre: the leading run is bold "teh".
        assert!(
            handle.style_at_for_test(0).bold,
            "pre-condition: the misspelled 'teh' run is bold"
        );

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        // Fire row 0 — the first suggestion ("the").
        fire_menu_row(&mut harness, 0);

        // Observable 3: the model now contains the replacement, and the replaced
        // span still carries the original bold style (replace_styled inherited
        // style_at(word_start)).
        let text = handle.text().with(str::to_owned);
        assert!(
            text.starts_with(FIRST_SUGGESTION),
            "the misspelled 'teh' must be replaced by '{FIRST_SUGGESTION}': got {text:?}"
        );
        assert!(
            !text.contains(MISSPELLED),
            "the misspelled word must be gone after the replacement: {text:?}"
        );
        assert!(
            handle.style_at_for_test(0).bold,
            "the replacement must inherit the original span's bold style \
             (replace_styled with style_at(word_start)); style_at(0) = {:?}",
            handle.style_at_for_test(0)
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — firing "Add to Dictionary" increments the store's add count
// by exactly 1 (ignore unchanged).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn firing_add_increments_store_add_count_only() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, _handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, true);

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        let add_before = counters.add.load(Ordering::Relaxed);
        let ignore_before = counters.ignore.load(Ordering::Relaxed);

        // The "Add to Dictionary" row is at index = suggestions.len() (3).
        let add_row = fixed_suggestions().len();
        fire_menu_row(&mut harness, add_row);

        assert_eq!(
            counters.add.load(Ordering::Relaxed),
            add_before + 1,
            "firing 'Add to Dictionary' must route to SpellCheckStore::add EXACTLY once (D6)"
        );
        assert_eq!(
            counters.ignore.load(Ordering::Relaxed),
            ignore_before,
            "firing 'Add' must NOT touch the ignore path"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 5 (NEGATIVE) — right-click over a CORRECTLY-spelled word mounts a
// popup whose item set is EXACTLY the default editable-text menu (no spell rows).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn right_click_on_correct_word_mounts_default_menu_only() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        // "the cat" — every word is correct per the counting double.
        let (mut harness, root, _handle) =
            mount_field_app(StyledString::with_text("the cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, false);

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(
            popup_depth(&harness),
            1,
            "a right-click over a correct word still mounts the DEFAULT menu"
        );

        let labels = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
        };
        assert!(
            !labels.iter().any(|l| l == "Add to Dictionary"),
            "the default-only menu must NOT carry an 'Add to Dictionary' row: {labels:?}"
        );
        assert!(
            !labels.iter().any(|l| l == "Ignore"),
            "the default-only menu must NOT carry an 'Ignore' row: {labels:?}"
        );
        assert!(
            !labels.iter().any(|l| l == FIRST_SUGGESTION),
            "the default-only menu must NOT carry any suggestion row: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Select All"),
            "the default-only menu must carry the default editable-text rows: {labels:?}"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Phase 6 hardening — additional behavioral witnesses (menu_squiggle).
// ──────────────────────────────────────────────────────────────────────────

const FIELD_PAD_LEFT: f32 = 6.0; // RichTextField::PADDING.left
const FIELD_PAD_TOP: f32 = 4.0; // RichTextField::PADDING.top
const FIELD_FONT_SIZE: f32 = 14.0; // RichTextField::DEFAULT_FONT_SIZE

/// The largest committed rect = the field's bounds (mirrors `point_in_first_word`).
/// The native click callers all share that identity-root fixture premise.
fn field_rect(runtime: &Runtime) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let snapshot = runtime.bounds_snapshot_for_test();
    snapshot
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

/// A window-local point on the TRAILING half of the misspelled word's LAST glyph
/// (bug #1). Lays out the same single-line paragraph the field paint/hit-test
/// path uses, reads the word's `selection_rects` right edge, and targets a point
/// ~1px INSIDE that edge so Skia's `get_glyph_position_at_coordinate` snaps to
/// `byte == word_end` (the right half of the last glyph). `text` is the field
/// content; `word_byte_range` is the misspelled word's byte range within it.
fn trailing_edge_point(
    runtime: &Runtime,
    text: &str,
    word_byte_range: std::ops::Range<usize>,
) -> Point {
    let rect = field_rect(runtime);
    let para = LaidOutParagraph::from_simple_string(
        text,
        FIELD_FONT_SIZE,
        Color::rgb(0, 0, 0),
        openapp_geo::LayoutDirection::Ltr,
    );
    let rects = para.selection_rects(word_byte_range);
    let word_right = rects
        .iter()
        .map(|r| r.origin.x + r.size.width)
        .fold(f32::NEG_INFINITY, f32::max);
    let word_top = rects
        .iter()
        .map(|r| r.origin.y)
        .fold(f32::INFINITY, f32::min);
    openapp_geo::space::Point::new(
        // Anchor x = bounds.x + PADDING.left, plus the word's right edge minus a
        // hair so the click lands in the last glyph's right half (snaps to end).
        rect.origin.x + FIELD_PAD_LEFT + word_right - 1.0,
        rect.origin.y + FIELD_PAD_TOP + word_top + 7.0,
    )
}

// ── Bug #1 (BEHAVIORAL) — a right-click on the TRAILING half of the misspelled
//    word's LAST glyph still mounts the spell-aware menu. The existing
//    `right_click_on_misspelled_word_mounts_spell_aware_menu` clicks well inside
//    the word (+10px); this pins the trailing-edge click that maps to
//    `byte == span.end`. AP#18: reverting the two-pass `misspelled_word_at` →
//    this click maps to None → only the default menu mounts → the Add/Ignore
//    assertions re-RED. ──
#[test]
fn right_click_on_word_trailing_edge_mounts_spell_aware_menu_bug1() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, _handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, true);

        // "teh" occupies bytes 0..3; click on the right half of the last glyph.
        let pos = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            trailing_edge_point(rt, "teh cat", 0..3)
        };
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "a popup must mount");

        let labels = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
        };
        // The spell rows MUST be present — the trailing-edge click is ON the word.
        assert!(
            labels.iter().any(|l| l == FIRST_SUGGESTION),
            "trailing-edge right-click must surface the suggestion rows (bug #1): {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Add to Dictionary"),
            "trailing-edge right-click must surface 'Add to Dictionary' (bug #1): {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Ignore"),
            "trailing-edge right-click must surface 'Ignore' (bug #1): {labels:?}"
        );
    });
}

// ── Bug #2 (BEHAVIORAL) — a right-click on an EMPTY field with an empty
//    clipboard + no selection mounts NO popup (an empty zero-row context menu is
//    a UX defect). `with_mock_backend` installs a fresh empty clipboard so
//    `system_clipboard_has_text() == false`; the empty field has no selection +
//    no content, so `DefaultTextContextMenu::entries` returns `[]` and the
//    empty-menu suppression guard must keep `popup_depth == 0`. AP#18:
//    removing the `if entries.is_empty() { return; }` guard → an empty 1-row
//    popup mounts → `popup_depth == 1` → this re-REDs. ──
#[test]
fn right_click_empty_field_empty_clipboard_mounts_no_popup_bug2() {
    on_main(|| {
        with_mock_backend(|| {
            install_spawner(noop_spawner());
            // Empty field, NO provider installed (no spell hit possible).
            let (mut harness, _root, _handle) = mount_field_app(StyledString::new());

            assert_eq!(popup_depth(&harness), 0, "no popup before the right-click");

            // Click in the middle of the (empty) field.
            let pos = {
                let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
                let rect = field_rect(rt);
                openapp_geo::space::Point::new(
                    rect.origin.x + FIELD_PAD_LEFT + 4.0,
                    rect.origin.y + FIELD_PAD_TOP + 7.0,
                )
            };
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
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

            assert_eq!(
                popup_depth(&harness),
                0,
                "a right-click on an empty field with an empty clipboard + no \
                 selection must mount NO popup (empty-menu suppression, bug #2)"
            );
        });
    });
}

// ── Bug #3 (BEHAVIORAL) — firing a suggestion AFTER the shared model shrank
//    below the captured range degrades to a NO-OP (no clamped wrong-position
//    insert). Mirror of the plain-path safety. The model is mutated through the
//    shared `Rc` (the same handle the witness reads), simulating the app-driven
//    edit the bug report describes. AP#18: reverting the stale-range re-validate
//    in `rich_text_field`'s `make_replace` → the clamped `replace_styled`
//    inserts "the" at byte 8 of the shrunk text → the model is corrupted → the
//    "model unchanged" assertion re-REDs. ──
#[test]
fn firing_suggestion_after_model_shrank_is_a_noop_bug3() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        // "teh cat and dog" — "teh" misspelled at 0..3, captured into the menu.
        let (mut harness, root, handle) = mount_field_app(StyledString::with_text(
            "teh cat and dog",
            RichStyle::default(),
        ));
        seed_spellcheck(&harness, root, &counters, true);

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        // Before firing the suggestion, SHRINK the shared model so the captured
        // range 0..3 is now stale (text shorter than 3 bytes → range.end > len
        // would clamp; also the bytes at 0..3 no longer equal "teh").
        handle.set_text("x");
        assert_eq!(
            handle.text().with(str::to_owned),
            "x",
            "pre-condition: model shrank to \"x\""
        );

        // Fire row 0 (the first suggestion). With the fix it must NO-OP.
        fire_menu_row(&mut harness, 0);

        // Observable: the model is EXACTLY "x" — NOT corrupted by a clamped
        // insertion of "the" at a stale offset.
        assert_eq!(
            handle.text().with(str::to_owned),
            "x",
            "firing a suggestion against a model that shrank below the captured \
             range MUST degrade to a no-op (bug #3); the model must not be \
             corrupted by a clamped wrong-position insert"
        );
        assert!(
            !handle.text().with(str::to_owned).contains(FIRST_SUGGESTION),
            "the stale suggestion must NOT have been inserted: {:?}",
            handle.text().with(str::to_owned)
        );
    });
}

// ── Bug #3c (BEHAVIORAL) — the CONTENT half of the stale-range re-validation.
//    Bug #3 shrank the model so the BOUNDS guard (`range.end > len`) fired; this
//    keeps the length IDENTICAL but rewrites the captured bytes so ONLY the
//    `live != original_word` content guard can catch it. Capture range 0..3 for
//    "teh", then `set_text("XYZ cat")` (same 7-byte length, bytes 0..3 now "XYZ"
//    ≠ "teh"). Firing the suggestion must NO-OP — it must NOT overwrite "XYZ"
//    with "the". AP#18: dropping the `live != original_word` check → "the" is
//    written over "XYZ" → the "model unchanged" assertion re-REDs. (The bounds
//    guard alone passes here: 3 <= 7.) ──
#[test]
fn firing_suggestion_after_word_replaced_same_length_is_a_noop_bug3c() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, true);

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        // SAME length (7 bytes), but the captured bytes 0..3 are now "XYZ" ≠ "teh".
        // The bounds guard cannot catch this (3 <= 7); only the content guard can.
        handle.set_text("XYZ cat");
        assert_eq!(
            handle.text().with(str::to_owned),
            "XYZ cat",
            "pre-condition: same-length content drift"
        );

        fire_menu_row(&mut harness, 0);

        assert_eq!(
            handle.text().with(str::to_owned),
            "XYZ cat",
            "firing a suggestion after the captured word's bytes changed (same \
             length) MUST degrade to a no-op via the content guard (bug #3c); the \
             model must not have 'XYZ' overwritten by 'the'"
        );
        assert!(
            !handle.text().with(str::to_owned).contains(FIRST_SUGGESTION),
            "the stale suggestion must NOT have been inserted over the drifted \
             content: {:?}",
            handle.text().with(str::to_owned)
        );
    });
}

// ── Bug #3b (BEHAVIORAL, complement) — when the model did NOT change, firing a
//    suggestion still works (the re-validate must not break the happy path).
//    This pins that the stale-range guard is a SAFETY net, not a regression of
//    the normal replace. ──
#[test]
fn firing_suggestion_on_unchanged_model_still_replaces_bug3_complement() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, true);

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");
        fire_menu_row(&mut harness, 0);
        assert!(
            handle
                .text()
                .with(str::to_owned)
                .starts_with(FIRST_SUGGESTION),
            "an UNCHANGED model must still replace the word with the suggestion: {:?}",
            handle.text().with(str::to_owned)
        );
        assert!(
            !handle.text().with(str::to_owned).contains(MISSPELLED),
            "the misspelled word must be gone: {:?}",
            handle.text().with(str::to_owned)
        );
    });
}

// ── Bug #4 (BEHAVIORAL) — a provider that returns empty / whitespace-only
//    suggestions must NOT produce blank clickable rows (which would silently
//    delete the word). The mounted menu's suggestion rows must be exactly the
//    non-blank ones. AP#18: removing the `.filter(|s| !s.trim().is_empty())` in
//    `build_and_mount` → a "" row + a "   " row appear before the real "the"
//    row → the "no blank rows" assertion re-REDs. ──
struct BlankSuggestionProvider;
impl SpellCheckProvider for BlankSuggestionProvider {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        if word == MISSPELLED {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, word: &str, _locale: &Locale, max: usize) -> Vec<String> {
        if word == MISSPELLED {
            // A malformed provider: empty + whitespace-only + a real suggestion.
            vec![
                String::new(),
                "   ".to_string(),
                FIRST_SUGGESTION.to_string(),
                "\t".to_string(),
            ]
            .into_iter()
            .take(max)
            .collect()
        } else {
            Vec::new()
        }
    }
    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

#[test]
fn empty_and_whitespace_suggestions_are_filtered_out_bug4() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));

        // Install the malformed provider + drive the squiggle pass with it.
        with_field(&harness, root, |field| {
            field.install_spell_provider(BlankSuggestionProvider);
            common::EditorProbe::of(field).install_spell_store_for_test(Rc::new(RefCell::new(
                CountingStore {
                    counters: counters.clone(),
                },
            )));
            field.run_spellcheck_pass_for_test(BlankSuggestionProvider, Locale::EN_US);
            assert!(!field.squiggle_spans_for_test().is_empty());
        });

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        let labels = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
        };

        // The ONLY suggestion row (before Add) must be the non-blank "the".
        let suggestion_rows: Vec<&String> = labels
            .iter()
            .take_while(|l| l.as_str() != "Add to Dictionary")
            .collect();
        assert_eq!(
            suggestion_rows,
            vec![&FIRST_SUGGESTION.to_string()],
            "only the non-blank suggestion must become a row (bug #4): {labels:?}"
        );
        // No row label is empty or whitespace-only.
        for l in &labels {
            assert!(
                !l.trim().is_empty(),
                "no menu row may have a blank / whitespace-only label (bug #4): {labels:?}"
            );
        }

        // Belt-and-braces: firing the (only) suggestion replaces with "the",
        // never deleting the word via a blank row.
        fire_menu_row(&mut harness, 0);
        assert!(
            handle
                .text()
                .with(str::to_owned)
                .starts_with(FIRST_SUGGESTION),
            "firing the surviving suggestion must replace with '{FIRST_SUGGESTION}': {:?}",
            handle.text().with(str::to_owned)
        );
    });
}

// ── Mutation-kill (MAX_SUGGESTIONS cap) — a malformed/adversarial provider that
//    IGNORES the `max` argument and returns MORE than MAX_SUGGESTIONS=5
//    suggestions must STILL produce at most 5 suggestion rows, because
//    `build_and_mount` applies its OWN defensive `.take(MAX_SUGGESTIONS)`. The
//    existing `right_click_..._mounts_spell_aware_menu` provider returns only 3
//    items, so the cap is never exercised; this drives 8 to pin it. AP#18:
//    widening / dropping the builder's `.take(MAX_SUGGESTIONS)` → 8 suggestion
//    rows mount → the `== 5` assertion re-REDs. ──
struct OverflowingProvider;
impl SpellCheckProvider for OverflowingProvider {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        if word == MISSPELLED {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, word: &str, _locale: &Locale, _max: usize) -> Vec<String> {
        if word == MISSPELLED {
            // EIGHT non-blank suggestions, deliberately IGNORING `_max`.
            (0..8).map(|i| format!("sug{i}")).collect()
        } else {
            Vec::new()
        }
    }
    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

#[test]
fn provider_ignoring_max_is_capped_at_max_suggestions_rows() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, _handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));

        with_field(&harness, root, |field| {
            field.install_spell_provider(OverflowingProvider);
            common::EditorProbe::of(field).install_spell_store_for_test(Rc::new(RefCell::new(
                CountingStore {
                    counters: counters.clone(),
                },
            )));
            field.run_spellcheck_pass_for_test(OverflowingProvider, Locale::EN_US);
            assert!(!field.squiggle_spans_for_test().is_empty());
        });

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        let labels = {
            let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
            common::popup_menu_labels(rt).expect("a Popup<Menu> must be mounted")
        };
        // Suggestion rows = everything before the "Add to Dictionary" row.
        let suggestion_rows = labels
            .iter()
            .take_while(|l| l.as_str() != "Add to Dictionary")
            .count();
        assert_eq!(
            suggestion_rows, 5,
            "a provider returning 8 suggestions (ignoring max) must be capped to \
             exactly MAX_SUGGESTIONS=5 rows by the builder's defensive take: {labels:?}"
        );
    });
}

// ── Gap — firing 'Ignore' increments the store's ignore count by exactly 1 and
//    leaves add at 0 (mirror of `firing_add_increments_store_add_count_only`;
//    the existing suite covered Add routing but NOT Ignore routing). ──
#[test]
fn firing_ignore_increments_store_ignore_count_only() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, _handle) =
            mount_field_app(StyledString::with_text("teh cat", RichStyle::default()));
        seed_spellcheck(&harness, root, &counters, true);

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(popup_depth(&harness), 1, "popup mounted");

        let add_before = counters.add.load(Ordering::Relaxed);
        let ignore_before = counters.ignore.load(Ordering::Relaxed);

        // "Ignore" is at index = suggestions.len() + 1 (after Add).
        let ignore_row = fixed_suggestions().len() + 1;
        fire_menu_row(&mut harness, ignore_row);

        assert_eq!(
            counters.ignore.load(Ordering::Relaxed),
            ignore_before + 1,
            "firing 'Ignore' must route to SpellCheckStore::ignore_in_session EXACTLY once (D6)"
        );
        assert_eq!(
            counters.add.load(Ordering::Relaxed),
            add_before,
            "firing 'Ignore' must NOT touch the add path"
        );
    });
}

// ── Gap — a misspelled word containing MULTI-BYTE chars: right-click resolves
//    the cluster and mounts the spell menu with no panic, and firing the
//    suggestion replaces the multi-byte word cleanly. Pins the char-boundary
//    safety of the hit→word mapping for non-ASCII content. ──
struct UnicodeProvider;
impl SpellCheckProvider for UnicodeProvider {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        // Flag the accented word.
        if word == "café" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, word: &str, _locale: &Locale, max: usize) -> Vec<String> {
        if word == "café" {
            vec!["cafe".to_string()].into_iter().take(max).collect()
        } else {
            Vec::new()
        }
    }
    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

#[test]
fn right_click_multibyte_word_mounts_menu_and_replaces_cleanly() {
    on_main(|| {
        install_spawner(noop_spawner());
        let counters = Counters::default();
        let (mut harness, root, handle) =
            mount_field_app(StyledString::with_text("café ok", RichStyle::default()));

        with_field(&harness, root, |field| {
            field.install_spell_provider(UnicodeProvider);
            common::EditorProbe::of(field).install_spell_store_for_test(Rc::new(RefCell::new(
                CountingStore {
                    counters: counters.clone(),
                },
            )));
            field.run_spellcheck_pass_for_test(UnicodeProvider, Locale::EN_US);
            assert!(
                !field.squiggle_spans_for_test().is_empty(),
                "the accented word must be flagged"
            );
        });

        let pos = first_word_point(&harness);
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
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
        assert_eq!(
            popup_depth(&harness),
            1,
            "a right-click on a multi-byte misspelled word must mount the menu"
        );

        fire_menu_row(&mut harness, 0);
        assert!(
            handle.text().with(str::to_owned).starts_with("cafe "),
            "the multi-byte word must be replaced cleanly: {:?}",
            handle.text().with(str::to_owned)
        );
        assert!(
            !handle.text().with(str::to_owned).contains("café"),
            "the misspelled accented word must be gone: {:?}",
            handle.text().with(str::to_owned)
        );
    });
}
