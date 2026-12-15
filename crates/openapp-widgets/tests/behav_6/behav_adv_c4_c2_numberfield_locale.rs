//! ADVERSARIAL CONFORMANCE witness — Card **W** (NumberField locale swap +
//! value write mid-edit). Condition classes **C4** (environment-churn during
//! interaction: live locale swap) and **C2** (mid-interaction model mutation:
//! external `value_signal` write while editing).
//!
//! Oracle = the DOCUMENTED behavior in `docs/WIDGETS.md §34` + the module
//! rustdoc of `crates/openapp-widgets/src/number/mod.rs`:
//!   * §34 State Model — "Internally hosts a `TextField` bound to a derived
//!     `Signal<String>` formatted from `Signal<T>`. On commit … parses with
//!     locale; on parse failure, reverts to the last valid string."
//!   * module rustdoc — "A `root_effect` bridges external `Signal<T>` writes
//!     back into the derived text signal" (re-format + `last_valid` refresh);
//!     paint reads `value.get().unwrap()` (the controlled-binding subscription).
//!
//! These witnesses drive a REAL `HeadlessHarness<WidgetApp>` (real text-model
//! registry, connected solve, three-phase dispatch, focus, caret) and assert on
//! band-aid-immune observables — the derived text `Signal<String>`
//! (`text_signal_for_test`), the bound `Signal<T>` (`value_signal`), the retained
//! `last_valid` string, plus painted framedumps — never a return-value/trace
//! proxy. No-crash alone is never the oracle.
//!
//! ────────────────────────────────────────────────────────────────────────────
//! ## C4 — live locale swap mid-edit (verdict: SPEC — locale-REACTIVE default)
//!
//! DOCTRINE DECISION (card **nw11-numberfield-locale**, owner-signed-off): the
//! NO_SPEC these arms originally pinned has been RESOLVED. A NumberField left at
//! the DEFAULT locale (no explicit `.locale()` call) is now LOCALE-REACTIVE — it
//! resolves its format/parse locale from the process-global reactive signal
//! `openapp_i18n::format_locale_signal()` (via `CommitEngine::effective_locale`),
//! so a live `LocaleService::set_locale(..)` DOES reach it. This aligns
//! NumberField with the sibling widgets that already resolve this way: DatePicker
//! (`date_picker.rs::active_locale`), FormDialog, FindBar, CorrectionMenu (see
//! `behav_p63_date_picker_hardening::dp2_runtime_locale_switch_repaints_trigger`).
//!
//! Mid-edit semantics (owner-signed-off, revised by card `w5-87`): a locale
//! change re-formats the display AT REST at once; it never clobbers a half-typed
//! entry; an IN-PROGRESS edit is parsed under the COMMIT-TIME locale.
//! An EXPLICIT `.locale(l)` remains a STATIC override (the `on_format`-explicit
//! arm below stays green — the field pins its locale and ignores the signal).
//!
//! These two default-field arms were AUTHORED as the band-aid-immune trip-wire
//! for exactly this flip ("if NumberField is later made locale-reactive … these
//! arms flip RED and force a deliberate doctrine decision"). That flip has now
//! landed, so they are REWRITTEN to assert the decided reactive SPEC (the sharper
//! per-edge coverage lives in the dedicated card witness
//! `apinw_nw11_numberfield_locale_reactive.rs`). They remain band-aid-immune:
//! each drives the REAL harness and asserts the divergent fr-FR-vs-en-US
//! observable (`,` decimal vs `.`-grouping-strip), so a regression back to a
//! frozen static locale re-REDs them.
//!
//! ────────────────────────────────────────────────────────────────────────────
//! ## C2 — external `value_signal` write mid-edit (verdict: GREEN)
//!
//! With an uncommitted in-progress edit in the derived text, an external
//! `value.set(v)` fires the bridge `root_effect`, which re-formats `v` canonically
//! into the text signal (clobbering the in-progress edit — the documented
//! CONTROLLED-binding behavior: "this is a controlled binding — the primary write
//! path is the caller's", mod.rs:924) and refreshes `last_valid`. The field stays
//! coherent (a follow-up edit + Enter still commits correctly — the caret/model
//! survived the clobber).
//!
//! ## DO NOT
//! Do NOT add `#[ignore]`, delete this file, or weaken/invert the assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Locale, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, Point};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, number_field};

use common::on_main;

const WINDOW_SIZE: Size = Size {
    width: 420.0,
    height: 220.0,
};

/// Text region of the single field under test (left of the steppers), inside a
/// 160×48 well at the top of the column.
const FIELD_TEXT: Point = Point::new(40.0, 14.0);

fn select_all_and_type(h: &mut HeadlessHarness<WidgetApp>, s: &str) {
    {
        let __w606_input_0 = &mut *(h);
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
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = s;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        for ch in s.chars() {
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
        }
    };
}

/// Mount ONE substrate `NumberField<f64>` (real text stack) inside a 160×48 well
/// at the top of a column, bound to a fresh `Signal<f64>` seeded with `seed`.
/// `locale` = `None` leaves the field at its DEFAULT locale (no `.locale()`
/// call — the pure-default arm); `Some(l)` pins an explicit locale.
/// Returns (harness, value, derived-text signal).
#[allow(clippy::type_complexity)]
fn mount_f64(
    seed: f64,
    min: f64,
    max: f64,
    precision: u8,
    locale: Option<Locale>,
) -> (
    HeadlessHarness<WidgetApp>,
    Signal<Option<f64>>,
    openapp_signals::ReadSignal<String>,
) {
    install_default_text_model_registry_factory();
    let value: Signal<Option<f64>> = Signal::new(Some(seed));
    let mut nf = number_field(value.clone())
        .min(min)
        .max(max)
        .step(0.25)
        .precision(precision);
    if let Some(l) = locale {
        nf = nf.locale(l);
    }
    let text_sig = nf.text_signal_for_test();
    let well =
        openapp_widget::build_arena::paint_build(|| container().width(160.0).height(48.0).body(nf));
    let root = || WidgetApp::root(column().child(well));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.advance(Duration::from_millis(16));
    (h, value, text_sig)
}

// ════════════════════════════════════════════════════════════════════════════
//  CELL C2 — external value write mid-edit (GREEN)
// ════════════════════════════════════════════════════════════════════════════

/// An external `value.set(v)` DURING an uncommitted edit re-formats the derived
/// text canonically (controlled binding), refreshes `last_valid`, and leaves the
/// field coherent — a follow-up edit + Enter still commits. This is the primary
/// C2 observable: re-formats coherently + caret survives.
#[test]
fn c2_external_value_write_mid_edit_reformats_and_caret_survives() {
    on_main(|| {
        let (mut h, value, text_sig) =
            openapp_widget::build_arena::paint_build(|| mount_f64(2.5, 0.0, 10.0, 2, None));
        assert_eq!(text_sig.peek(), "2.50", "substrate seeds the derived text");
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c2_1_before_edit_shows_2.50",
        )
        .expect("scenario dump");

        // Begin a live edit: select-all + type an UNCOMMITTED "7.25". The derived
        // text advances but the bound value has NOT committed yet.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD_TEXT;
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
        select_all_and_type(&mut h, "7.25");
        assert_eq!(
            text_sig.peek(),
            "7.25",
            "the in-progress typed text reaches the derived text signal"
        );
        assert_eq!(
            value.peek().unwrap(),
            2.5,
            "no commit yet — bound value unchanged"
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c2_2_mid_edit_uncommitted_7.25",
        )
        .expect("scenario dump");

        // ADVERSITY: an external `value.set(9.0)` lands mid-edit. The bridge
        // root_effect must re-format the NEW value canonically into the text.
        value.set(Some(9.0));
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            text_sig.peek(),
            "9.00",
            "an external value.set(9.0) mid-edit must re-format the derived text \
             canonically (the controlled-binding bridge clobbers the in-progress \
             edit) — a stale \"7.25\" here means the bridge did not fire"
        );
        assert_eq!(
            value.peek().unwrap(),
            9.0,
            "the external write is the live value"
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c2_3_after_external_write_shows_9.00",
        )
        .expect("scenario dump");

        // CARET SURVIVES: after the mid-edit clobber, the text model + caret must
        // still be coherent — a fresh select-all + type + Enter commits normally.
        // A corrupt/OOB caret would panic or mis-edit here.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD_TEXT;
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
        select_all_and_type(&mut h, "3.00");
        assert_eq!(
            text_sig.peek(),
            "3.00",
            "the follow-up edit reaches the derived text (caret survived the clobber)"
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
            3.0,
            "Enter parse-commits the follow-up edit — proving the model+caret \
             stayed coherent through the mid-edit external write"
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c2_4_followup_commit_shows_3.00",
        )
        .expect("scenario dump");
    });
}

/// Adversarial C2 sub-arm: an external write of an OUT-OF-RANGE value is a raw
/// programmatic assignment, NOT a commit — so it is displayed un-clamped (§34
/// clamps on COMMIT, not on an external `Signal` write). Characterizes the
/// controlled-binding boundary; the value is the caller's responsibility.
#[test]
fn c2_external_out_of_range_write_is_not_clamped() {
    on_main(|| {
        let (mut h, value, text_sig) =
            openapp_widget::build_arena::paint_build(|| mount_f64(2.5, 0.0, 10.0, 2, None));

        // External write of 50.0 (over max 10.0). No commit trigger fired.
        value.set(Some(50.0));
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            value.peek().unwrap(),
            50.0,
            "an external programmatic write is not a commit — the bound value is \
             left exactly as the caller set it (clamp happens on COMMIT per §34)"
        );
        assert_eq!(
            text_sig.peek(),
            "50.00",
            "the derived text re-formats the un-clamped external value verbatim"
        );

        // A subsequent COMMIT (Enter after re-typing the same over-range text)
        // is what applies the §34 clamp+revert semantics.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD_TEXT;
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
        select_all_and_type(&mut h, "50.00");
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
            10.0,
            "NOW the commit clamps 50.0 → max 10.0 (§34 clamp-on-commit)"
        );
        assert_eq!(
            text_sig.peek(),
            "10.00",
            "clamped value re-formats canonically"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════════
//  CELL C4 — live locale swap mid-edit (SPEC — locale-REACTIVE default, card nw11)
// ════════════════════════════════════════════════════════════════════════════

/// FORMAT side. A DEFAULT-locale field RE-RESOLVES its FORMAT when the
/// process-global locale switches en-US → fr-FR: a value render after the swap
/// (an external value write, which fires the bridge) emits fr-FR's `,` decimal
/// separator, NOT the en-US `.`. This is the card-nw11 reactive-default SPEC
/// (the arm formerly pinned the pre-nw11 static-locale NO_SPEC).
///
/// Proof the swap really happened: `strings_locale_signal().peek() == FR`.
#[test]
fn c4_default_field_follows_live_locale_swap_on_format() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, text_sig) = openapp_widget::build_arena::paint_build(|| {
            // seed 1234.5, precision 1, wide bounds so nothing clamps.
            mount_f64(1234.5, 0.0, 1_000_000.0, 1, None)
        });
        assert_eq!(
            text_sig.peek(),
            "1,234.5",
            "default field seeds the en-US `.` decimal separator"
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c4fmt_1_before_swap_en_us_dot",
        )
        .expect("scenario dump");

        // Begin an edit, THEN swap the app-wide locale to French mid-edit.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD_TEXT;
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
        select_all_and_type(&mut h, "999");
        svc.set_locale(Locale::FR);
        let _ = h.advance(Duration::from_millis(16));

        // The swap is genuinely live process-wide (a sibling DatePicker WOULD
        // re-paint into French here — see dp2_runtime_locale_switch_repaints).
        assert_eq!(
            openapp_i18n::strings_locale_signal()
                .expect("locale service installed")
                .peek(),
            Locale::FR,
            "the process-global locale signal really switched to fr-FR"
        );

        // Force a re-format via an external value write (fires the bridge). The
        // reactive default field honors the LIVE fr-FR locale → `2500,5`.
        value.set(Some(2500.5));
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            text_sig.peek(),
            "2500,5",
            "SPEC (card nw11): the DEFAULT field is locale-REACTIVE — a value \
             render after set_locale(FR) re-formats under the LIVE fr-FR locale \
             (the `,` separator). A stale \"2500.5\" here means NumberField \
             regressed back to a frozen construction-time en-US locale."
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c4fmt_2_after_swap_fr_comma",
        )
        .expect("scenario dump");

        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}

/// PARSE side. A DEFAULT-locale field RE-RESOLVES its PARSE on a live swap:
/// after set_locale(FR), typing the FRENCH decimal `"3,5"` and committing parses
/// under the LIVE fr-FR rules (the `,` is the decimal mark → `3.5`), NOT the
/// en-US reading `35` (`,` stripped as a grouping separator). The two readings
/// DIVERGE, so a stale-locale parse cannot pass by coincidence. Card-nw11 SPEC.
#[test]
fn c4_default_field_follows_live_locale_swap_on_parse() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, text_sig) =
            openapp_widget::build_arena::paint_build(|| mount_f64(0.0, 0.0, 1000.0, 1, None));

        svc.set_locale(Locale::FR);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            openapp_i18n::strings_locale_signal().unwrap().peek(),
            Locale::FR,
            "locale really switched to fr-FR before the parse"
        );

        // Type the French decimal "3,5" and commit.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = FIELD_TEXT;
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
        select_all_and_type(&mut h, "3,5");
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
            3.5,
            "SPEC (card nw11): the DEFAULT field parses under the LIVE fr-FR locale \
             — the `,` is the decimal mark → 3.5 (the en-US reading would strip it \
             as a grouping separator → 35.0). A 35.0 here means NumberField \
             regressed to a frozen static parse locale."
        );
        assert_eq!(
            text_sig.peek(),
            "3,5",
            "committed value re-formats under the live fr-FR locale (`,` decimal)"
        );

        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}

/// EXPLICIT locale is authoritative and STABLE. A field built with an explicit
/// `.locale(FR)` keeps fr-FR formatting even after the app-wide locale switches
/// to en-US — the explicit builder pins the field's locale regardless of the
/// service. This is the coherent, defensible half of the doctrine: an explicit
/// per-field locale should not be silently overridden by the global service.
#[test]
fn c4_explicit_locale_field_is_stable_across_live_swap() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::FR);

        let (mut h, value, text_sig) = openapp_widget::build_arena::paint_build(|| {
            // Explicit fr-FR field.
            mount_f64(1234.5, 0.0, 1_000_000.0, 1, Some(Locale::FR))
        });
        assert_eq!(
            text_sig.peek(),
            "1\u{202F}234,5",
            "explicit .locale(FR) field seeds the fr-FR `,` decimal separator"
        );
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/W/c4exp_1_explicit_fr_comma")
            .expect("scenario dump");

        // Switch the app-wide locale to en-US.
        svc.set_locale(Locale::EN_US);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            openapp_i18n::strings_locale_signal().unwrap().peek(),
            Locale::EN_US,
            "the process-global locale switched to en-US"
        );

        // Force a re-format; the explicit fr-FR locale must survive.
        value.set(Some(2500.5));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            text_sig.peek(),
            "2\u{202F}500,5",
            "the explicit .locale(FR) is authoritative and STABLE — a global \
             set_locale(EN_US) does not override it, so the re-format keeps the \
             fr-FR `,` separator"
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/W/c4exp_2_still_fr_comma_after_en_us_swap",
        )
        .expect("scenario dump");

        drop(h);
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
    });
}
