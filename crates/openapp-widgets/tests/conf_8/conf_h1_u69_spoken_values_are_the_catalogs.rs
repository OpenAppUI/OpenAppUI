//! **Heat 1 / U6-9 — every word a widget SPEAKS is the catalog's.**
//!
//! The w5-155 census (`spec_1/spec_w5155_every_widget_string_is_the_catalogs`)
//! now reads the AX positions too; this is its behavioural absence arm. Under a
//! non-Latin bundled locale (`ja`, and the RTL `ar`), the published name and
//! value of a Slider, RangeSlider, Dial, NumberField, an indeterminate
//! ProgressBar and the Toolbar's overflow chip carry none of the English words
//! the source used to hard-code: "min", "max", "busy", "More". The words come
//! from the catalog; the bounds stay (owner ruling: ranged controls keep the
//! "(min, max)" readout, rendered through one catalog message).
//!
//! Invariant only: the arm never pins the readout text, just the absence of
//! the English words.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use crate::common::on_main;

use openapp_geo::{Locale, Size};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{AccessibilityNode, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    button, dial, number_field, progress_bar, range_slider, slider, toolbar, Progress,
};

/// The English words the AX positions used to hard-code.
const ENGLISH: &[&str] = &["min", "max", "busy", "more"];

fn english_in(node: &AccessibilityNode) -> Vec<String> {
    let mut out = Vec::new();
    for (slot, text) in [
        ("name", node.name.as_deref()),
        ("value", node.value.as_deref()),
    ] {
        let Some(text) = text else { continue };
        let lower = text.to_lowercase();
        for w in ENGLISH {
            if lower.contains(w) {
                out.push(format!("{slot} {text:?} carries {w:?}"));
            }
        }
    }
    out
}

fn reset_locale() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
        .expect("register locale owner");
    registry
        .reset_selected(&["openapp_i18n::locale_service::signals"])
        .expect("reset locale after teardown");
}

/// The unmounted spoken nodes of the five value controls under `locale`.
fn value_controls(locale: Locale) -> Vec<(&'static str, AccessibilityNode)> {
    openapp_widgets::install_bundled_widget_catalog();
    let _svc = openapp_i18n::install_locale_service(locale);
    let scope = SignalScope::new();
    let nodes = scope.run(|| {
        fn node(w: &dyn Widget) -> AccessibilityNode {
            w.accessibility().expect("a value control publishes")
        }
        vec![
            ("Slider", node(&slider(Signal::new(0.4)))),
            ("RangeSlider", node(&range_slider(Signal::new((0.2, 0.7))))),
            ("Dial", node(&dial(Signal::new(0.5)))),
            ("NumberField", node(&number_field(Signal::new(Some(12i32))))),
            (
                "ProgressBar (indeterminate)",
                node(&progress_bar(Signal::new(Progress::Indeterminate))),
            ),
        ]
    });
    drop(scope);
    reset_locale();
    nodes
}

/// The Toolbar overflow chip's spoken node under `locale` (mounted: the chip
/// is a private part that appears when the bar overflows).
fn overflow_chip(locale: Locale) -> Option<AccessibilityNode> {
    openapp_widgets::install_bundled_widget_catalog();
    let _svc = openapp_i18n::install_locale_service(locale);
    let app = WidgetApp::new(|| {
        let mut bar = toolbar().width(160.0);
        for label in ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot"] {
            bar = bar.child_with_popup_builder(button(label), move || Box::new(button(label)));
        }
        WidgetApp::root(bar)
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 400.0,
        height: 120.0,
    })
    .install(app);
    let _ = h.tick();
    let hits = h.ax_hits();
    let found = {
        let rt = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("main runtime");
        let arena = rt.arena();
        hits.into_iter().find_map(|hit| {
            let id = hit.widget_id()?;
            (arena.get(id)?.type_name() == "ToolbarOverflowChip").then_some(hit.node)
        })
    };
    drop(h);
    reset_locale();
    found
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=under ja and ar the published name/value of Slider, RangeSlider, Dial, NumberField, an indeterminate ProgressBar and the Toolbar overflow chip carry none of the English words min / max / busy / More — every spoken word is the catalog's
#[test]
fn no_english_word_is_spoken_under_a_non_latin_locale() {
    on_main(|| {
        let mut findings = Vec::new();
        for (tag, locale) in [("ja", Locale::JA), ("ar", Locale::AR)] {
            for (widget, node) in value_controls(locale.clone()) {
                for f in english_in(&node) {
                    findings.push(format!("{tag} {widget}: {f}"));
                }
            }
            match overflow_chip(locale) {
                Some(node) => {
                    assert!(
                        node.name.is_some(),
                        "[U6-9] the overflow chip is named under {tag}"
                    );
                    for f in english_in(&node) {
                        findings.push(format!("{tag} Toolbar overflow chip: {f}"));
                    }
                }
                None => findings.push(format!(
                    "{tag}: the 160 px toolbar of six buttons published no overflow chip (fixture)"
                )),
            }
        }
        assert!(
            findings.is_empty(),
            "[U6-9] English words spoken under a non-Latin locale:\n{}",
            findings.join("\n")
        );
    });
}
