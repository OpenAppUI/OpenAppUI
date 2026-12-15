//! Compiled-in widget-catalog default — the out-of-the-box i18n fix.
//!
//! Regression witness for the reported gap: a stock app that never installs a
//! translator showed RAW FLUENT KEYS ("form-dialog-apply" on the FormDialog
//! button instead of "Apply"), because nothing installed a translator over the
//! shipped `crates/openapp-widgets/i18n/<locale>/widgets.ftl` catalogs and the
//! empty-slot `translate` fallback returns the key literal.
//!
//! The fix (`bundled_i18n.rs`) `include_str!`-embeds those catalogs and
//! installs a `FluentTranslator` over them. This file pins:
//!
//!   * **A** — `install_bundled_widget_catalog` makes the built-in widget keys
//!     resolve to their English source strings (string-level).
//!   * **B** — the GUARDED `install_bundled_widget_catalog_if_absent` does NOT
//!     clobber an app-supplied translator.
//!   * **C** — the guard DOES install (and reports it) when the slot is empty,
//!     and is idempotent.
//!   * **D** — the acceptance test: a headless render through the EXACT
//!     production FormDialog Apply-label channel (`derived` reading the active
//!     locale + `tr!("form-dialog-apply")` → `button(...)`) paints "Apply",
//!     NOT the raw key, once the bundled default is installed.
//!   * **E** — the single compiled-in instance FOLLOWS the active locale
//!     (`set_locale(fr/de)` relabels the built-in strings with no re-install).
//!
//! A–C are signal-free (no `LocaleService`) and run on their own test threads;
//! D–E drive the signals runtime + skia paint through the shared `common::on_main`
//! worker (mirroring `p5i18n_c8_context_menu_form_dialog_localized.rs`).
//!
//! Run: `cargo test -p openapp-widgets --test spec_bundled_widget_catalog_default`

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{new_skia_surface, on_main, render_one_frame};

use openapp_i18n::{
    install_locale_service, install_translator, is_translator_installed, translate,
    FluentTranslator, TranslationArgs,
};
use openapp_signals::{derived, ReadSignal, SignalScope};
use openapp_widgets::{
    button, install_bundled_widget_catalog, install_bundled_widget_catalog_if_absent,
};

/// Resolve `key` (no args) through the installed translator.
fn t(key: &str) -> String {
    translate(key, &TranslationArgs::new()).into_owned()
}

// ─── A — bundled default resolves the built-in widget keys to English ──────

/// After installing the bundled default, the representative built-in widget
/// keys (one per `tr!` consumer: FormDialog, context menu, find bar) resolve to
/// their en-US source strings — NOT the raw fluent key. Emptying/renaming a
/// catalog entry, or a broken `include_str!`/`from_static_roots`, REDs this.
#[test]
fn bundled_default_resolves_builtin_widget_keys_to_english() {
    install_bundled_widget_catalog();

    // FormDialog action row (the reported bug).
    assert_eq!(
        t("form-dialog-apply"),
        "Apply",
        "the FormDialog Apply label must resolve to \"Apply\" — the reported \
         bug showed the raw key \"form-dialog-apply\""
    );
    assert_eq!(t("form-dialog-cancel"), "Cancel");
    // DefaultTextContextMenu + FindBar — the other `tr!` consumers.
    assert_eq!(t("context-menu-cut"), "Cut");
    assert_eq!(t("find-bar-placeholder"), "Find");
}

// ─── B — the guard does NOT clobber an app-supplied translator ─────────────

/// An app that installed its OWN translator BEFORE the bootstrap runs must keep
/// it: `install_bundled_widget_catalog_if_absent` sees the filled slot, returns
/// `false`, and installs nothing. Dropping the `is_translator_installed` guard
/// (unconditional install) REDs this — the app's string would be overwritten.
#[test]
fn guard_does_not_clobber_a_preinstalled_translator() {
    // App's own translator: redefines the widget key to a sentinel.
    install_translator(std::rc::Rc::new(FluentTranslator::from_static_roots(&[&[
        ("en-US", "form-dialog-apply = APP-CUSTOM-APPLY\n"),
    ]])));

    let installed_default = install_bundled_widget_catalog_if_absent();

    assert!(
        !installed_default,
        "the guard must report it installed NOTHING when a translator is already \
         present (first-install-wins default under the replaceable contract)"
    );
    assert_eq!(
        t("form-dialog-apply"),
        "APP-CUSTOM-APPLY",
        "the app's pre-installed translator must survive the bootstrap — the \
         guarded auto-install must not clobber it"
    );
}

// ─── C — the guard DOES install when the slot is empty, and is idempotent ──

/// On a fresh slot the guard installs the bundled default, reports `true`, and
/// a second call is a no-op (`false`) because the slot is now filled.
#[test]
fn guard_installs_when_absent_and_is_idempotent() {
    assert!(
        !is_translator_installed(),
        "precondition: fresh test thread has no translator installed"
    );

    let first = install_bundled_widget_catalog_if_absent();
    assert!(
        first,
        "first guarded call on an empty slot must install (return true)"
    );
    assert!(
        is_translator_installed(),
        "slot is filled after the guarded install"
    );
    assert_eq!(
        t("form-dialog-apply"),
        "Apply",
        "the guarded install resolved the widget key to English out of the box"
    );

    let second = install_bundled_widget_catalog_if_absent();
    assert!(
        !second,
        "a second guarded call must be a no-op (return false) — idempotent across \
         repeated bootstrap invocations"
    );
}

// ─── Pixel helpers (verbatim shape from p4_14_painted_pixels.rs) ───────────

fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[2], buf[1], buf[0], buf[3])
}

fn is_white(p: (u8, u8, u8, u8)) -> bool {
    p.0 > 240 && p.1 > 240 && p.2 > 240
}

/// Non-white (glyph/chrome) pixel coordinates + color in a region — a text's
/// painted "ink signature". Two different label strings paint different sets.
fn ink_signature(
    surface: &mut skia_safe::Surface,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> Vec<(i32, i32, u8, u8, u8)> {
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let p = read_pixel(surface, x, y);
            if !is_white(p) {
                out.push((x, y, p.0, p.1, p.2));
            }
        }
    }
    out
}

const BTN_W: u32 = 200;
const BTN_H: u32 = 60;

/// Render one `button(Signal<String>)` through the production `Button::paint`
/// path inside `scope` and return the label-region ink signature.
fn render_button_ink(
    scope: &SignalScope,
    label: ReadSignal<String>,
) -> Vec<(i32, i32, u8, u8, u8)> {
    let btn = scope.run(|| button(label));
    let mut slot = Some(new_skia_surface(BTN_W, BTN_H));
    scope.run(|| render_one_frame(&btn, &mut slot));
    let mut surface = slot.unwrap();
    ink_signature(&mut surface, 4, 4, (BTN_W as i32) - 4, (BTN_H as i32) - 4)
}

// ─── D — ACCEPTANCE: a headless render shows "Apply", not the raw key ──────

/// The reported acceptance test, at the pixel level, through the EXACT
/// production FormDialog Apply-label channel (`form_dialog.rs`: a `derived`
/// `Signal<String>` reading the active locale then resolving
/// `tr!("form-dialog-apply")`, fed to `button(...)`).
///
/// With ONLY the framework's bundled default installed (no app-side i18n), the
/// button must paint the glyphs for "Apply" — identical to a literal "Apply"
/// button and DIFFERENT from the raw key "form-dialog-apply". Before the fix
/// (empty slot) this channel painted the raw key; reverting the bundled install
/// (or the `from_static_roots`/`include_str!` wiring) re-REDs it.
#[test]
fn bundled_default_renders_apply_not_the_raw_key() {
    on_main(|| {
        // `Button::paint` reads the thread-local accessibility signal cache; reset
        // it so it re-caches under THIS test's live scope (dropped-scope-read
        // discipline, per the sibling localized test).
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        // Neutralize any locale service a prior on-main test left on this worker —
        // no service ⇒ the bundled default resolves against its en-US head.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };

        let scope = SignalScope::new();

        // (1) Baseline: a literal button painting the RAW KEY string, as the
        // empty-slot fallback would have produced.
        let ink_raw = render_button_ink(&scope, derived(|| "form-dialog-apply".to_string()));

        // NON-VACUITY: a font-less host inks nothing — INCONCLUSIVE-skip.
        if ink_raw.is_empty() {
            eprintln!("INCONCLUSIVE: font-less host (no glyph ink); skipping D");
            return;
        }

        // (2) Install the framework default and render the PRODUCTION label
        // channel: derived(active-locale + tr!) → button.
        install_bundled_widget_catalog();
        let ink_bundled = render_button_ink(
            &scope,
            derived(|| {
                if let Some(loc) = openapp_i18n::strings_locale_signal() {
                    let _ = loc.get();
                }
                openapp_i18n::tr!("form-dialog-apply").into_owned()
            }),
        );

        // (3) Reference: a literal "Apply" button.
        let ink_apply = render_button_ink(&scope, derived(|| "Apply".to_string()));

        assert!(
            !ink_bundled.is_empty(),
            "the bundled-default label painted no ink — the resolved string was \
             empty (a broken catalog/constructor) or the button stopped painting"
        );

        // The bundled render paints the SAME glyphs as a literal "Apply".
        assert_eq!(
            ink_bundled, ink_apply,
            "with the bundled default installed, the production FormDialog label \
             channel must paint exactly \"Apply\" — its ink must match a literal \
             \"Apply\" button"
        );

        // …and DIFFERENT glyphs from the raw key. "form-dialog-apply" (16 chars,
        // hyphens) vs "Apply" (5 chars) paints a very different glyph run.
        let raw: std::collections::HashSet<_> = ink_raw.iter().copied().collect();
        let bundled: std::collections::HashSet<_> = ink_bundled.iter().copied().collect();
        let changed = raw.symmetric_difference(&bundled).count();
        const MIN_CHANGED_PX: usize = 40;
        assert!(
            changed >= MIN_CHANGED_PX,
            "the bundled-default render must differ from the raw-key render by \
             >= {MIN_CHANGED_PX} px (got {changed}) — i.e. it must NOT be \
             painting the raw fluent key \"form-dialog-apply\". raw_px={} \
             bundled_px={}",
            ink_raw.len(),
            ink_bundled.len()
        );

        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
    });
}

// ─── E — the single bundled instance follows the active locale ─────────────

/// The compiled-in default carries every shipped locale in ONE instance and
/// `follow_current_locale`s: a `LocaleService::set_locale` switch relabels the
/// built-in strings with NO re-install. This is the property `from_roots`
/// (which re-installs per locale) does not have and the bundled default relies
/// on for live locale switching.
#[test]
fn bundled_default_follows_active_locale_without_reinstall() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Install the bundled default ONCE.
            install_bundled_widget_catalog();

            // Seed the active locale = en-US.
            let service = install_locale_service(openapp_geo::Locale::EN_US);
            assert_eq!(
                t("form-dialog-apply"),
                "Apply",
                "en-US head resolves the English label"
            );

            // Switch to French — the SAME installed instance re-resolves.
            service.set_locale(openapp_geo::Locale::from_bcp47("fr"));
            assert_eq!(
                t("form-dialog-apply"),
                "Appliquer",
                "after set_locale(fr) the bundled instance resolves the French \
                 label WITHOUT a translator re-install (follow_current_locale)"
            );

            // Switch to German — still the same instance.
            service.set_locale(openapp_geo::Locale::from_bcp47("de"));
            assert_eq!(
                t("form-dialog-apply"),
                "Anwenden",
                "after set_locale(de) the same instance resolves the German label"
            );
        });
        // Clean up the worker thread's locale slot for sibling on-main tests.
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
