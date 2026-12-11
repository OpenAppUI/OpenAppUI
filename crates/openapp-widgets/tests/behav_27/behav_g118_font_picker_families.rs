//! **Consumer gap G118 (FontPicker arm) — a curated family list + the lazy
//! host default.**
//!
//! CoWriter wants Word's ~20 curated families, not the machine's whole font
//! folder, and it wants that WITHOUT dropping a tier and rebuilding the picker
//! over a bare `Combobox`. G118 adds:
//!   * [`FontPicker::families`] — an opt-in override (a `Vec` or a reactive
//!     `Signal`) that replaces the host enumeration and cancels the lazy
//!     default;
//!   * a LAZY default: [`FontPicker::new`] no longer enumerates the host in
//!     `new`; it installs `available_font_families()` as a one-shot run on FIRST
//!     OPEN (or the first accessor read).
//!
//! Band-aid-immune observables (never a source string):
//!   * the open dropdown publishes exactly the curated rows as `ListBoxOption`
//!     nodes (`HeadlessHarness::find_by_label`) and NOT a host-only face;
//!   * the mounted picker announces its `AxRole::ComboBox` with the
//!     `.accessibility_label` name;
//!   * a call-counting lazy source (installed via `#[doc(hidden)]`
//!     `families_lazy`, the same mechanism `new` uses for the host default) is
//!     NOT invoked at mount, is invoked EXACTLY ONCE on first open, and is not
//!     recomputed on a second open (memoized).
//!
//! AP#18: reverting `.families(..)` (rows back to the host enumeration) re-REDs
//! the curated-rows arm; reverting the lazy default (enumerate eagerly in `new`)
//! re-REDs the counter arm (the source runs at construction, not first open).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Once;

use openapp_a11y::AxRole;
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, font_picker};

use common::on_main;

const WIN: Size = Size {
    width: 420.0,
    height: 320.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Open the mounted picker's dropdown by clicking its published ComboBox node.
fn open_picker(h: &mut HeadlessHarness<WidgetApp>) {
    let cb = h
        .find(openapp_platform::query::Query::role(AxRole::ComboBox, None))
        .unique_ax()
        .expect("the mounted FontPicker publishes a ComboBox node");
    h.click_hit(&cb);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        h.has_open_popup(),
        "the font picker opens its list on click"
    );
}

// ── three curated families → three rows, and the host folder does NOT leak ───
#[test]
fn families_override_offers_exactly_the_curated_rows() {
    on_main(|| {
        install_defaults();
        let selected: Signal<String> = Signal::new(String::new());
        let curated = vec![
            "Calibri".to_string(),
            "Cambria".to_string(),
            "Arial".to_string(),
        ];
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column().child(
                    font_picker(selected.clone())
                        .families(curated.clone())
                        .accessibility_label("Font family"),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 5;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        open_picker(&mut h);

        for family in ["Calibri", "Cambria", "Arial"] {
            assert!(
                h.find(openapp_platform::query::Query::label(family))
                    .unique_ax()
                    .is_some(),
                "the curated list must offer {family:?}"
            );
        }
        // A face this Mac has that is NOT in the curated list must NOT appear —
        // the override replaced the host enumeration, it did not merge with it.
        assert!(
            h.find(openapp_platform::query::Query::label("Menlo"))
                .unique_ax()
                .is_none(),
            "a host-only face (Menlo) must NOT leak into a curated FontPicker"
        );
    });
}

// ── the accessibility NAME publishes after mount ─────────────────────────────
#[test]
fn accessibility_label_publishes_after_mount() {
    on_main(|| {
        install_defaults();
        let selected: Signal<String> = Signal::new(String::new());
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column().child(
                    font_picker(selected.clone())
                        .families(vec!["Calibri".to_string(), "Arial".to_string()])
                        .accessibility_label("Font family"),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 5;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert!(
            h.find(openapp_platform::query::Query::role(
                AxRole::ComboBox,
                Some("Font family")
            ))
            .unique_ax()
            .is_some(),
            "after mount the picker must announce its ComboBox node named \
             \"Font family\""
        );
    });
}

// ── the lazy default is NOT computed until the first open ATTEMPT (counter
//    witness). Card `w3-33`: the combobox's open gate needs a row to show (no
//    empty list, ever), so the source runs at the attempt — just before the
//    gate, in the same gesture that then opens the list — not after it. ────────
#[test]
fn lazy_default_is_not_computed_until_first_open() {
    on_main(|| {
        install_defaults();
        let selected: Signal<String> = Signal::new(String::new());
        let calls = Rc::new(Cell::new(0u32));
        let source = {
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                vec![
                    "Calibri".to_string(),
                    "Cambria".to_string(),
                    "Arial".to_string(),
                ]
            }
        };
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column().child(
                    font_picker(selected.clone())
                        .families_lazy(source.clone())
                        .accessibility_label("Font family"),
                ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Mount + several frames: layout, paint, a11y publish — but NO open.
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            calls.get(),
            0,
            "the lazy default source must NOT run at construction / mount — only \
             at the first open attempt"
        );

        open_picker(&mut h);

        assert_eq!(
            calls.get(),
            1,
            "the first open attempt must run the lazy default source EXACTLY once \
             (and the list it fills opens in that same gesture)"
        );
        // The realized rows are the ones the source produced.
        for family in ["Calibri", "Cambria", "Arial"] {
            assert!(
                h.find(openapp_platform::query::Query::label(family))
                    .unique_ax()
                    .is_some(),
                "after first open the lazily-computed list must offer {family:?}"
            );
        }

        // Re-open: the memoized source is NOT called again.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        open_picker(&mut h);
        assert_eq!(
            calls.get(),
            1,
            "the lazy default is memoized — a second open must NOT recompute it"
        );
    });
}
