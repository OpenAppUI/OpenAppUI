//! **Card nw11-numberfield-locale** — NumberField locale-REACTIVE default.
//!
//! TARGET behavior (owner-signed-off, this card):
//!   * When NO explicit `.locale()` override is set, a NumberField resolves its
//!     format + parse locale from the process-global reactive locale signal
//!     (`openapp_i18n::format_locale_signal()`), NOT a frozen construction-time
//!     `Locale::EN_US`. A live `LocaleService::set_locale(..)` therefore reaches a
//!     default-locale field.
//!   * An EXPLICIT `.locale(l)` call is a STATIC override — it pins the field's
//!     locale and does NOT track the signal.
//!   * MID-EDIT doctrine (revised by card `w5-87`): a locale change re-formats
//!     the display AT REST at once, but a locale switch does NOT clobber an
//!     in-progress edit; an IN-PROGRESS edit is parsed under the COMMIT-TIME
//!     locale (the locale active when the edit commits, not when the edit began).
//!   * With no `LocaleService` installed the field degrades to the frozen en-US
//!     default (the correct behavior when i18n is not wired).
//!
//! These witnesses drive a REAL `HeadlessHarness<WidgetApp>` (real text-model
//! registry, connected solve, three-phase dispatch, focus, caret) and assert on
//! band-aid-immune public observables: the derived text `Signal<String>`
//! (`text_signal_for_test`) and the bound `Signal<T>` (`value_signal`) — the
//! divergent en-US-vs-fr-FR readings (`.` grouping-strip → `35` vs `,` decimal →
//! `3.5`) make a stale-locale resolution structurally unable to pass by accident.
//! No internal flag is inspected.
//!
//! Test hygiene: `strings_locale_signal` is process-global. Every arm that
//! installs a `LocaleService` calls `__reset_current_locale_signal_for_test()`
//! before returning; the no-i18n arm resets at ENTRY so a shared-worker
//! (`cargo test`) run cannot see a leaked service.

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
/// `locale = None` leaves the field at its DEFAULT (reactive) locale (no
/// `.locale()` call); `Some(l)` pins an EXPLICIT (static) locale.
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
//  DEFAULT FIELD — FOLLOWS the live locale signal (the core card behavior)
// ════════════════════════════════════════════════════════════════════════════

/// FORMAT side. A DEFAULT-locale field RE-RESOLVES its format when the
/// process-global locale switches en-US → fr-FR: a value render after the swap
/// (an external `value.set`, which fires the bridge) emits fr-FR's `,` decimal
/// separator, NOT the en-US `.`. This is the reactive-default contract.
#[test]
fn default_field_format_follows_live_locale_at_value_render() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, text_sig) = openapp_widget::build_arena::paint_build(|| {
            mount_f64(1234.5, 0.0, 1_000_000.0, 1, None)
        });
        assert_eq!(
            text_sig.peek(),
            "1,234.5",
            "under the installed en-US service the default field seeds the `.` separator"
        );
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/nw11/fmt_1_en_us_dot")
            .expect("scenario dump");

        // Live app-wide switch to French.
        svc.set_locale(Locale::FR);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            openapp_i18n::strings_locale_signal().unwrap().peek(),
            Locale::FR,
            "the process-global locale really switched to fr-FR"
        );

        // A value render after the swap must re-resolve to the LIVE locale.
        value.set(Some(2500.5));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            text_sig.peek(),
            "2\u{202F}500,5",
            "REACTIVE DEFAULT: a value render after set_locale(FR) re-formats under \
             the LIVE fr-FR locale (the `,` separator) — a stale \"2500.5\" here means \
             the default field is still frozen at construction-time en-US"
        );
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/nw11/fmt_2_fr_comma")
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

/// PARSE side. A DEFAULT-locale field parses committed text under the LIVE
/// locale: after `set_locale(FR)`, typing the French decimal `"3,5"` and
/// committing yields `3.5` (fr-FR reading), NOT `35.0` (the en-US reading where
/// `,` is a stripped grouping separator). The two readings DIVERGE, so a
/// stale-locale parse cannot pass by coincidence.
#[test]
fn default_field_parse_uses_live_locale() {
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
            "REACTIVE DEFAULT: the field parses under the LIVE fr-FR locale — `3,5` \
             reads as 3.5. A 35.0 here means the parse is still frozen at en-US (`,` \
             stripped as a grouping separator)"
        );
        assert_eq!(
            text_sig.peek(),
            "3,5",
            "the committed value re-formats canonically under the live fr-FR locale"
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

// ════════════════════════════════════════════════════════════════════════════
//  MID-EDIT doctrine — commit-time parse locale + no eager reformat
// ════════════════════════════════════════════════════════════════════════════

/// The IN-PROGRESS edit is parsed under the COMMIT-TIME locale, NOT the
/// edit-START locale. Begin typing `"3,5"` while en-US is live (an en-US commit
/// would read 35.0), THEN switch to fr-FR, THEN commit: the parse uses the
/// fr-FR locale active AT COMMIT → 3.5. This is the sharp mid-edit arm — the
/// edit-start and commit-time locales give DIVERGENT readings.
#[test]
fn parse_uses_commit_time_locale_not_edit_start_locale() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, text_sig) =
            openapp_widget::build_arena::paint_build(|| mount_f64(0.0, 0.0, 1000.0, 1, None));

        // Begin the edit UNDER en-US. The uncommitted derived text is "3,5".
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
        assert_eq!(
            text_sig.peek(),
            "3,5",
            "the in-progress edit reaches the text signal"
        );
        assert_eq!(value.peek().unwrap(), 0.0, "no commit yet");

        // Switch locale MID-EDIT, then commit.
        svc.set_locale(Locale::FR);
        let _ = h.advance(Duration::from_millis(16));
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
            "COMMIT-TIME LOCALE: the edit commits under the fr-FR locale live at \
             Enter (→ 3.5), NOT the en-US locale active when the edit began (which \
             would strip the `,` → 35.0)"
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

/// A locale switch ALONE does NOT eagerly reformat / clobber an in-progress
/// edit. An eager subscription in the value→text bridge would overwrite the
/// user's half-typed entry the instant the app locale flips; the owner-signed-off
/// doctrine forbids that. (Card `w5-87`: at REST the display does follow the
/// switch at once; this leg pins the edit-in-progress half.)
#[test]
fn mid_edit_locale_switch_does_not_clobber_in_progress_edit() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, text_sig) = openapp_widget::build_arena::paint_build(|| {
            mount_f64(1234.5, 0.0, 1_000_000.0, 1, None)
        });
        assert_eq!(text_sig.peek(), "1,234.5", "en-US seed");

        // Start an edit; the derived text now holds the uncommitted "999".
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
        assert_eq!(
            text_sig.peek(),
            "999",
            "the in-progress edit is live in the text signal"
        );

        // Flip the app locale. No value render happens.
        svc.set_locale(Locale::FR);
        let _ = h.advance(Duration::from_millis(16));

        assert_eq!(
            text_sig.peek(),
            "999",
            "NO REFORMAT MID-EDIT: a locale switch must not clobber the in-progress \
             edit — the display re-formats at rest only (card w5-87), and the edit \
             commits under the commit-time locale. A reformatted text here means a \
             locale-driven re-format ran while the field was being edited and overwrote \
             the user's half-typed entry"
        );
        assert_eq!(
            value.peek().unwrap(),
            1234.5,
            "the bound value has not committed"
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

// ════════════════════════════════════════════════════════════════════════════
//  EXPLICIT .locale() — STATIC override, does NOT track the signal
// ════════════════════════════════════════════════════════════════════════════

/// An explicit `.locale(FR)` field FORMATS under fr-FR even while the live
/// service is en-US — the explicit builder pins the locale and ignores the
/// signal. (If the field wrongly followed the signal it would emit en-US `.`.)
#[test]
fn explicit_locale_ignores_live_signal_on_format() {
    on_main(|| {
        let svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, text_sig) = openapp_widget::build_arena::paint_build(|| {
            mount_f64(1234.5, 0.0, 1_000_000.0, 1, Some(Locale::FR))
        });
        assert_eq!(
            text_sig.peek(),
            "1\u{202F}234,5",
            "explicit .locale(FR) seeds the fr-FR `,` separator even under a live en-US service"
        );
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/nw11/explicit_1_fr_comma_under_en_us_service",
        )
        .expect("scenario dump");

        // Even an explicit re-affirmation of en-US on the service must not move it.
        svc.set_locale(Locale::EN_US);
        let _ = h.advance(Duration::from_millis(16));
        value.set(Some(2500.5));
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            text_sig.peek(),
            "2\u{202F}500,5",
            "STATIC OVERRIDE: the explicit .locale(FR) is authoritative — the value \
             render keeps the fr-FR `,` separator regardless of the en-US service"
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

/// An explicit `.locale(FR)` field PARSES under fr-FR even while the live
/// service is en-US: typing `"3,5"` and committing yields 3.5 (fr-FR), not 35.0
/// (en-US). The explicit override governs parse too.
#[test]
fn explicit_locale_ignores_live_signal_on_parse() {
    on_main(|| {
        let _svc = openapp_i18n::install_locale_service(Locale::EN_US);

        let (mut h, value, _text_sig) = openapp_widget::build_arena::paint_build(|| {
            mount_f64(0.0, 0.0, 1000.0, 1, Some(Locale::FR))
        });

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
            "STATIC OVERRIDE: the explicit .locale(FR) parses `3,5` as 3.5 even under \
             a live en-US service (an en-US parse would give 35.0)"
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

// ════════════════════════════════════════════════════════════════════════════
//  NO i18n installed — degrade to the frozen en-US default
// ════════════════════════════════════════════════════════════════════════════

/// With NO `LocaleService` installed a default field degrades to the frozen
/// en-US default: it seeds the `.` separator and parses `"3,5"` as 35.0 (`,`
/// stripped as a grouping separator). Reactivity requires an installed service;
/// its absence is the correct degraded (en-US) resolution.
#[test]
fn no_i18n_installed_falls_back_to_default_en_us() {
    on_main(|| {
        // Defensive: ensure no service leaked from a prior same-worker test
        // (cargo-test shared-thread run) before this no-i18n arm.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };

        let (mut h, value, text_sig) =
            openapp_widget::build_arena::paint_build(|| mount_f64(1234.5, 0.0, 1000.0, 1, None));
        assert!(
            openapp_i18n::strings_locale_signal().is_none(),
            "no LocaleService installed for this arm"
        );
        assert_eq!(
            text_sig.peek(),
            "1,234.5",
            "no i18n → the default field falls back to the frozen en-US `.` separator"
        );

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
            35.0,
            "no i18n → en-US parse: the `,` is stripped as a grouping separator → 35.0"
        );
    });
}
