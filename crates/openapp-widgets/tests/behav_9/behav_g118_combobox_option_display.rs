//! **Consumer gap G118 (Combobox arm) — a row's DISPLAY string may differ from
//! the value a select STORES.**
//!
//! CoWriter needs a font row that reads `"Calibri (Carlito)"` (a family being
//! substituted) while a select still writes `"Calibri"` into the document model
//! — otherwise the annotation rides out through `w:rFonts` and corrupts the
//! `.docx`. Before G118 the ONLY per-row string was `option_label`, which is
//! ALSO the value a select writes back (`combobox.rs` `self.text.set((option_label)(&opt))`),
//! so a decorated label was a decorated write. This pins the new
//! [`Combobox::option_display`] projection: the row DRAWS + NAMES itself with
//! `option_display`, but a select still stores `option_label`.
//!
//! Band-aid-immune observables (never a source string):
//!   * the open dropdown publishes a `ListBoxOption` node NAMED by the DISPLAY
//!     string (`HeadlessHarness::find_by_label`) — the drawn/announced row;
//!   * the caller-owned bound `text` `Signal` holds the `option_label` VALUE
//!     after an Enter select — the model write.
//!
//! AP#18: reverting the `display_of` rewiring (rows back to `option_label`) makes
//! the DISPLAY row un-findable AND — because `option_display` no longer exists —
//! fails to compile the builder; reverting only the AX-name leg re-REDs the
//! `find_by_label(display)` arm.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;

use std::sync::Once;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, Key, Modifiers, MouseButton};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, Combobox};

use common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A combobox over `["Calibri", "Cambria"]` whose STORED value is the family
/// name (`option_label` = identity) but whose row DISPLAY annotates the
/// substituted family (`option_display`).
fn make_harness(
    text: Signal<String>,
) -> HeadlessHarness<impl openapp_platform::query::QueryableApp + use<>> {
    let options: Signal<Vec<String>> =
        Signal::new(vec!["Calibri".to_string(), "Cambria".to_string()]);
    let app = WidgetApp::new(move || {
        let combo = Combobox::new(text.clone())
            .options(options.clone())
            // STORED value / matched value = the family name.
            .option_label(|s: &String| s.clone())
            // DRAWN + announced row = the annotated display; the substitution
            // shows without ever reaching the write-back.
            .option_display(|s: &String| {
                if s == "Calibri" {
                    "Calibri (Carlito)".to_string()
                } else {
                    s.clone()
                }
            })
            .accessibility_role(AxRole::ComboBox);
        WidgetApp::root(column().child(combo))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

fn open<A: App>(h: &mut HeadlessHarness<A>) {
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.dispatch_event(&{
        let __w606_input_0 = Point::new(30.0, 14.0);
        let pos: Point = __w606_input_0;

        openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(h.has_open_popup(), "the combobox opens its list on click");
}

// ── the DISPLAY string names the row; the VALUE is what a select stores ──────
#[test]
fn option_display_names_the_row_but_select_stores_option_label() {
    on_main(|| {
        install_defaults();
        let text: Signal<String> = Signal::new(String::new());
        let mut h = make_harness(text.clone());
        open(&mut h);

        // The DRAWN / announced row carries the DISPLAY string...
        assert!(
            h.find(openapp_platform::query::Query::label("Calibri (Carlito)"))
                .unique_ax()
                .is_some(),
            "the open row must be NAMED by option_display (\"Calibri (Carlito)\")"
        );
        // ...and NOT the bare stored value.
        assert!(
            h.find(openapp_platform::query::Query::label("Calibri"))
                .unique_ax()
                .is_none(),
            "no row is named by the bare option_label value when a display is set \
             (the decorated string is what the row shows)"
        );

        // Select row 0 (Calibri) via ArrowDown + Enter.
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        SignalRuntime::flush();

        assert_eq!(
            text.peek(),
            "Calibri",
            "the select must store the option_label VALUE (\"Calibri\"), never the \
             decorated option_display — the annotation must not reach the model"
        );
    });
}
