//! BEHAVIORAL witness — Card **B-numberfield-ime-commit** (P2).
//!
//! WIDGETS.md §34 NumberField hosts a `TextField` substrate for IME-aware
//! numeric entry. A genuine IME commit (compose → commit, the CJK / full-
//! width-digit / dead-key path a real user drives) must reach the bound
//! `Signal<T>` on the commit trigger (Enter / blur) — NOT a STALE value
//! left over from before the composition.
//!
//! ## The defect this pins (band-aid-immune observables)
//!
//! The substrate is `text_field_bound(engine.text)`; the derived
//! `engine.text` signal rides the child `TextField`'s `on_change`
//! (edit → signal). Before Card A that `on_change` never fired for a
//! genuine IME commit, so `engine.text` stayed STALE while the visible
//! model advanced. `CommitEngine::commit_text` (the Enter `on_submit` /
//! blur watcher) then read `engine.text.peek()` — the stale string — and
//! committed the WRONG number, or reverted to `last_valid`, visibly
//! discarding the user's IME entry.
//!
//! These witnesses drive a REAL `HeadlessHarness<WidgetApp>` (real text-
//! model registry, connected solve, three-phase dispatch, focus, caret)
//! the way a user does — click → Cmd+A → `ImeComposition` →
//! `ImeCommit` → Enter — and assert on REAL observables:
//!   * the bound `Signal<T>` value after the commit trigger,
//!   * the derived text signal (`text_signal_for_test`) freshness the
//!     instant the IME commit lands (the direct staleness observable),
//!   * `last_valid_for_test` on the parse-failure revert path.
//! Never a source string / return-value / trace proxy.
//!
//! ## AP#18 revert-replay (verified at execution)
//!
//! B is rooted in Card A's commit-notify hook: neuter
//! `TextField::ime_commit_notify` (or the `widget.ime_commit_notify()`
//! call in `Runtime::dispatch_ime_commit`) and the IME commit no longer
//! republishes → the substrate `on_change` never fires → `engine.text`
//! goes STALE again → `ime_commit_then_enter_commits_typed_number` /
//! `ime_commit_over_max_clamps_not_reverts` re-RED (Enter commits the
//! pre-composition `5` instead of the typed number). The parse-failure
//! revert arms stay GREEN across the revert (a stale-then-revert still
//! lands on `last_valid`).
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the
//! assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point, UiEvent};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, number_field};

use common::on_main;

const WINDOW_SIZE: Size = Size {
    width: 420.0,
    height: 220.0,
};

// The text region of field 1 (left of the steppers) and field 2 (the
// blur-commit focus target). Field 1 sits at y≈0..28, field 2 at
// y≈48..76 inside their 160×48 wells stacked in a column.
const FIELD1_TEXT: Point = Point::new(40.0, 14.0);
const FIELD2_TEXT: Point = Point::new(40.0, 62.0);

/// One `NumberField<i32>` under test (bound to `5`, `[min, max]`,
/// step 1) plus a second field used only as a blur-commit focus target.
/// Returns (harness, value1, text1, value2).
#[allow(clippy::type_complexity)]
fn harness_i32(
    min: i32,
    max: i32,
) -> (
    HeadlessHarness<WidgetApp>,
    Signal<Option<i32>>,
    openapp_signals::ReadSignal<String>,
    Signal<Option<i32>>,
) {
    install_default_text_model_registry_factory();
    let value: Signal<Option<i32>> = Signal::new(Some(5));
    let nf = number_field(value.clone()).min(min).max(max).step(1);
    let text_sig = nf.text_signal_for_test();
    let value2: Signal<Option<i32>> = Signal::new(Some(1));
    let nf2 = number_field(value2.clone()).min(0).max(100).step(1);
    let well =
        openapp_widget::build_arena::paint_build(|| container().width(160.0).height(48.0).body(nf));
    let well2 = container().width(160.0).height(48.0).body(nf2);
    let root = || WidgetApp::root(column().child(well).child(well2));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value, text_sig, value2)
}

/// The core defect pin: a composed → committed number, then Enter, must
/// commit the TYPED number through the bound `Signal<i32>` — NOT the stale
/// pre-composition value.
// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-ime-commit-enter-commits-typed-number
#[test]
fn ime_commit_then_enter_commits_typed_number() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) =
            openapp_widget::build_arena::paint_build(|| harness_i32(0, 100));
        assert_eq!(text_sig.peek(), "5", "substrate seeds the derived text");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "23";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };

        // DIRECT staleness observable: the instant the IME commit lands, the
        // derived text signal the commit engine PARSES must already carry the
        // committed digits — not the pre-composition "5". This is exactly the
        // edge Card A restores; without it `engine.text` is stale here.
        assert_eq!(
            text_sig.peek(),
            "23",
            "the IME commit must republish the substrate text into engine.text \
             (a \"5\" here means the substrate on_change never fired for the \
             IME commit → engine.text is STALE)"
        );
        assert_eq!(value.peek().unwrap(), 5, "no value commit before Enter");

        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek().unwrap(),
            23,
            "Enter must parse-commit the IME-typed 23 (a 5 here means \
             commit_text parsed a STALE engine.text and discarded the IME entry)"
        );
        assert_eq!(
            text_sig.peek(),
            "23",
            "the committed value re-formats canonically"
        );
    });
}

/// Over-max IME entry clamps to `max` on commit — it must NOT silently
/// revert to the pre-composition value (the stale-parse failure mode also
/// manifested as a revert when the stale string happened to parse).
// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-ime-commit-over-max-clamps
#[test]
fn ime_commit_over_max_clamps_not_reverts() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) =
            openapp_widget::build_arena::paint_build(|| harness_i32(0, 100));

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "999";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };
        assert_eq!(
            text_sig.peek(),
            "999",
            "the over-max IME digits reach engine.text before commit"
        );

        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek().unwrap(),
            100,
            "999 must CLAMP to max on commit — not silently revert to 5"
        );
        assert_eq!(
            text_sig.peek(),
            "100",
            "the clamped value re-formats canonically (no revert to 5)"
        );
    });
}

/// Under-min IME entry clamps UP to `min` on commit.
// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-ime-commit-under-min-clamps
#[test]
fn ime_commit_under_min_clamps() {
    on_main(|| {
        // min = 2 so the STALE bound value (5) is IN-range (it would commit
        // 5 unchanged), while the FRESH under-min entry (1) clamps to 2 —
        // the two results DIVERGE, so a stale-engine.text read cannot pass
        // this witness by coincidence (band-aid-immune to the staleness bug).
        let (mut h, value, text_sig, _v2) =
            openapp_widget::build_arena::paint_build(|| harness_i32(2, 100));
        // The seed is the raw bound value (5); the clamp only applies on commit.
        assert_eq!(text_sig.peek(), "5", "seed is the raw bound value");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "1";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek().unwrap(),
            2,
            "fresh under-min 1 must clamp UP to min=2 (a 5 here means \
             commit_text parsed the STALE engine.text)"
        );
        assert_eq!(text_sig.peek(), "2", "the clamped value re-formats");
    });
}

/// Adversarial: an IME commit of a NON-NUMERIC astral emoji (surrogate
/// pair) parses to nothing → the field reverts to `last_valid` and the
/// bound value is untouched. Proves the FRESH text is what fails to parse
/// (a stale "5" would have parsed and committed a spurious value).
// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=adversarial-witness; mechanism=s34-ime-commit-non-numeric-reverts
#[test]
fn ime_commit_non_numeric_astral_reverts() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) =
            openapp_widget::build_arena::paint_build(|| harness_i32(0, 100));

        // First establish a real last-valid via a good commit.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "42";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(value.peek().unwrap(), 42, "baseline good commit");
        assert_eq!(text_sig.peek(), "42");

        // Now IME-commit an astral emoji (U+1F600, a UTF-16 surrogate pair).
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "😀";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };
        assert_eq!(
            text_sig.peek(),
            "😀",
            "the fresh (non-numeric) text reaches engine.text"
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek().unwrap(),
            42,
            "a non-numeric IME commit must not move the bound value"
        );
        assert_eq!(
            text_sig.peek(),
            "42",
            "parse failure reverts to the last valid string, not the emoji"
        );
    });
}

/// Adversarial: a NON-NUMERIC CJK word IME commit likewise reverts.
// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=adversarial-witness; mechanism=s34-ime-commit-cjk-word-reverts
#[test]
fn ime_commit_cjk_word_reverts() {
    on_main(|| {
        let (mut h, value, text_sig, _v2) =
            openapp_widget::build_arena::paint_build(|| harness_i32(0, 100));

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "日本語";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };
        assert_eq!(
            text_sig.peek(),
            "日本語",
            "fresh CJK text reaches engine.text"
        );
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Enter,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek().unwrap(),
            5,
            "non-numeric CJK must not move the value"
        );
        assert_eq!(text_sig.peek(), "5", "reverts to last valid");
    });
}

/// The OTHER commit trigger: a focus-move BLUR must commit the IME-typed
/// number just like Enter does (the blur watcher runs the same
/// `commit_text`, which must read the FRESH engine.text).
// SEAM-TEST-TAXONOMY: cell=D2×L8; kind=mechanism-witness; mechanism=s34-ime-commit-blur-commits-typed-number
#[test]
fn ime_commit_blur_commits_typed_number() {
    on_main(|| {
        let (mut h, value, text_sig, value2) =
            openapp_widget::build_arena::paint_build(|| harness_i32(0, 100));

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD1_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        // A frame between focus-gain and blur so the has_focus true→false
        // edge is not coalesced into a single flush (the sibling substrate
        // witness documents this).
        let _ = h.advance(Duration::from_millis(16));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "37";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;
            h.dispatch_event(&UiEvent::ImeComposition {
                preedit: text.to_string(),
                cursor: Some((text.len(), text.len())),
            });
            h.dispatch_event(&UiEvent::ImeCommit {
                text: text.to_string(),
            });
        };
        assert_eq!(value.peek().unwrap(), 5, "no commit while still editing");

        // Move focus into field 2 — field 1 blurs and its watcher commits.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD2_TEXT;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            value.peek().unwrap(),
            37,
            "focus-move blur must commit the IME-typed 37"
        );
        assert_eq!(text_sig.peek(), "37", "blur commit re-formats canonically");
        assert_eq!(
            value2.peek().unwrap(),
            1,
            "field 2 is merely focused, not edited"
        );
    });
}
