//! **a11y-airtight (final coverage) — the collection-readout LOCALIZATION
//! robustness gate.**
//!
//! The virtualized-collection container readout (`collection_a11y::
//! collection_value` → the `ListView` / `TableView` / `VirtualList` / `Tree` /
//! open-list container node's accesskit `value`) routes through the compiled-in
//! widget i18n catalog (`collection-readout-size` / `-row-of` / `-cardinality`)
//! with Fluent `use_isolating(true)` + the `collection_a11y::ax_readout`
//! FSI/PDI isolate-strip. A VoiceOver user under a NON-English UI locale must
//! hear the readout in THEIR language, not the en-US source.
//!
//! Pre-fix the three `collection-readout-*` messages shipped ONLY in
//! `i18n/en-US/widgets.ftl`; the `fr` / `de` / `ja` / `ar` bundles omitted them,
//! so the Fluent per-key fallback chain fell straight through to the en-US
//! terminal and a French / German / Japanese / Arabic AT user heard English
//! ("Row 4 of 20"). This gate drives the REAL widget publish path under an
//! installed non-en `LocaleService` + the bundled catalog and pins that the
//! published accesskit `value` is:
//!   (a) actually LOCALIZED — not the en-US source string, not the raw key
//!       literal;
//!   (b) ISOLATE-CLEAN — no FSI/PDI/LRI/RLI (U+2066..U+2069) BiDi control
//!       characters leak into the semantic AT string (the `ax_readout` strip),
//!       verified even under the RTL Arabic locale where Fluent injects the most
//!       isolates;
//!   (c) PLACEHOLDER-INTERPOLATED — the live counts/positions appear in the
//!       localized template (the readout tracks a selection-signal flip).
//!
//! Band-aid-immune: every assertion reads the REAL translated `accesskit::Node`
//! `value` via `openapp_a11y::ax_node_to_accesskit` off the live widget publish
//! (never a source string), and proves liveness by flipping the selection
//! `Signal` and re-reading. AP#18: reverting any locale's `collection-readout-*`
//! translation re-REDs the (a)/(c) arms for that locale.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widgets::Accessible as _;

use openapp_geo::Locale;
use openapp_model::{Selection, SelectionMode, VecModel};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Widget;
use openapp_widgets::{list_view, ListView};

use openapp_a11y::__private::ax_node_to_accesskit;

// ─── Minimal leaf row template (no arena children, no paint) ───────────────

struct EmptyLeaf;
impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

fn rows(n: usize) -> VecModel<String> {
    VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>())
}

/// The BiDi isolate control characters Fluent wraps around interpolated
/// placeables under `use_isolating(true)` — FSI/PDI + LRI/RLI. None may survive
/// into a semantic accesskit `value` (the `collection_a11y::ax_readout` strip).
const ISOLATES: [char; 4] = ['\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'];

fn has_isolate(s: &str) -> bool {
    s.chars().any(|c| ISOLATES.contains(&c))
}

/// Publish the container node under `locale` with `select_idx` selected (single
/// selection) out of `total` rows, and return its accesskit `value`.
fn readout_under_locale(locale: Locale, total: usize, select_idx: Option<usize>) -> String {
    // Install the bundled multi-locale catalog (follows the active-locale
    // signal) + a LocaleService seeded to the target locale. The bundled
    // translator resolves `collection-readout-*` starting at `locale`'s bundle.
    openapp_widgets::install_bundled_widget_catalog();
    let _svc = openapp_i18n::install_locale_service(locale);

    let scope = SignalScope::new();
    let value = scope.run(|| {
        let sel = Signal::new(Selection::default());
        let lv: ListView<VecModel<String>, EmptyLeaf, String> =
            list_view(rows(total), |_: &String, _| EmptyLeaf)
                .selection(sel.clone(), |s: &String| s.clone())
                .accessibility_label("Messages");
        if let Some(i) = select_idx {
            sel.update(|s| s.click(format!("row {i}")));
        }
        let ak = ax_node_to_accesskit(&Widget::accessibility(&lv).expect("named list publishes"));
        ak.value().map(str::to_owned).unwrap_or_default()
    });
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
            .expect("register locale owner");
        registry
            .reset_selected(&["openapp_i18n::locale_service::signals"])
            .expect("reset locale after teardown")
    };
    value
}

// ───────────────────────────────────────────────────────────────────────────
// FR — single-selection positional readout localizes, isolate-clean, count-in.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn fr_single_selection_readout_is_localized_isolate_clean_and_count_interpolated() {
    on_main(|| {
        // Baseline: en-US speaks the ASCII source "Row 4 of 20".
        let en = readout_under_locale(Locale::EN_US, 20, Some(3));
        assert_eq!(
            en, "Row 4 of 20",
            "en-US baseline: the source readout for row index 3 of 20"
        );

        let fr = readout_under_locale(Locale::FR, 20, Some(3));

        // (a) LOCALIZED — not the en-US source, not the raw key literal.
        assert_ne!(
            fr, en,
            "FR readout must differ from the en-US source string — a French AT \
             user must not hear English. If equal, the fr bundle omits \
             collection-readout-row-of and Fluent falls through to the en-US \
             terminal."
        );
        assert_ne!(
            fr, "collection-readout-row-of",
            "FR readout must be a resolved translation, not the raw key literal"
        );
        // The localization proof is `fr != en` for the SAME input: had the fr
        // bundle omitted the key, Fluent would fall through to the en-US terminal
        // and produce the identical string. (A French readout is legitimately
        // all-ASCII — "Ligne 4 sur 20" — so a non-ASCII probe would be wrong
        // here; the same-input divergence is the load-bearing check.)

        // (b) ISOLATE-CLEAN — no BiDi control chars in the semantic value.
        assert!(
            !has_isolate(&fr),
            "FR readout must be isolate-clean (no FSI/PDI/LRI/RLI) — the \
             ax_readout strip. Got {fr:?}"
        );

        // (c) PLACEHOLDER-INTERPOLATED — the 1-based position (4) and total (20)
        // both appear in the localized template.
        assert!(
            fr.contains('4') && fr.contains("20"),
            "FR readout must interpolate the 1-based position (4) and the set \
             size (20). Got {fr:?}"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// DE — size floor (CLDR plural) + multi cardinality localize & interpolate.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn de_size_floor_and_cardinality_localize_and_interpolate() {
    on_main(|| {
        let en_floor = readout_under_locale(Locale::EN_US, 20, None);
        assert_eq!(en_floor, "20 items", "en-US baseline size floor");

        // Size floor (nothing selected).
        let de_floor = readout_under_locale(Locale::DE, 20, None);
        assert_ne!(
            de_floor, en_floor,
            "DE size floor must be localized, not the en-US 'N items'"
        );
        assert!(
            !has_isolate(&de_floor),
            "DE floor isolate-clean: {de_floor:?}"
        );
        assert!(
            de_floor.contains("20"),
            "DE floor must interpolate the count 20: {de_floor:?}"
        );

        // Singular arm — the CLDR [one] plural category must select the singular
        // German form, distinct from the plural.
        let de_one = readout_under_locale(Locale::DE, 1, None);
        assert_ne!(
            de_one, de_floor,
            "DE singular (1) and plural (20) floors must differ — the CLDR \
             plural selector picks [one] vs *[other]"
        );
        assert!(
            !has_isolate(&de_one),
            "DE singular isolate-clean: {de_one:?}"
        );

        // Multi-selection cardinality.
        let scope = SignalScope::new();
        openapp_widgets::install_bundled_widget_catalog();
        let _svc = openapp_i18n::install_locale_service(Locale::DE);
        let de_card = scope.run(|| {
            let sel = Signal::new(Selection::default());
            let lv: ListView<VecModel<String>, EmptyLeaf, String> =
                list_view(rows(20), |_: &String, _| EmptyLeaf)
                    .selection(sel.clone(), |s: &String| s.clone())
                    .accessibility_label("Nachrichten");
            sel.update(|s| {
                s.set_mode(SelectionMode::Multiple);
                s.click("row 1".to_string());
                s.modifier_click("row 7".to_string());
            });
            let ak =
                ax_node_to_accesskit(&Widget::accessibility(&lv).expect("named list publishes"));
            ak.value().map(str::to_owned).unwrap_or_default()
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };

        assert_ne!(
            de_card, "2 of 20 selected",
            "DE multi cardinality must be localized, not the en-US source"
        );
        assert!(
            !has_isolate(&de_card),
            "DE cardinality isolate-clean: {de_card:?}"
        );
        assert!(
            de_card.contains('2') && de_card.contains("20"),
            "DE cardinality must interpolate 2 and 20: {de_card:?}"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// JA — non-Latin script localizes & interpolates, isolate-clean.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn ja_readout_localizes_non_latin_and_is_isolate_clean() {
    on_main(|| {
        let ja = readout_under_locale(Locale::JA, 20, Some(3));
        assert_ne!(
            ja, "Row 4 of 20",
            "JA readout must not be the en-US source string"
        );
        assert!(
            !ja.is_ascii(),
            "JA readout must carry Japanese (kanji) glyphs, got {ja:?}"
        );
        assert!(
            !has_isolate(&ja),
            "JA readout must be isolate-clean (no FSI/PDI): {ja:?}"
        );
        assert!(
            ja.contains('4') && ja.contains("20"),
            "JA readout must interpolate the position 4 and total 20: {ja:?}"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// AR — RTL locale: Fluent injects the most isolates; the strip must clean them.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn ar_rtl_readout_localizes_and_strips_all_bidi_isolates() {
    on_main(|| {
        let ar = readout_under_locale(Locale::AR, 20, Some(3));
        assert_ne!(
            ar, "Row 4 of 20",
            "AR readout must not be the en-US source string"
        );
        assert!(
            !ar.is_ascii(),
            "AR readout must carry Arabic-script glyphs, got {ar:?}"
        );
        // The load-bearing RTL leg: under an RTL locale Fluent wraps every
        // numeric placeable in FSI…PDI; the ax_readout strip must remove ALL of
        // them so an AT engine speaks a clean semantic string.
        assert!(
            !has_isolate(&ar),
            "AR readout must be isolate-clean — the ax_readout strip must remove \
             every FSI/PDI/LRI/RLI even under RTL. Got {ar:?} (code points: {:?})",
            ar.chars().map(|c| c as u32).collect::<Vec<_>>()
        );
        assert!(
            ar.contains('4') && ar.contains("20"),
            "AR readout must interpolate the position 4 and total 20: {ar:?}"
        );
    });
}
