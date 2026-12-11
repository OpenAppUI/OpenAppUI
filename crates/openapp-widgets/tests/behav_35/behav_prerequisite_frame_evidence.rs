//! Headless visual witnesses for the prerequisite cards; optional PNG evidence.
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::{Accessible as _, Sizable as _};
use openapp_widgets::{
    code_area, column, container, dropdown, scroll_area, sheet_view, spacer_of, ScrollController,
};

use crate::common;
use common::on_main;

fn dir_out() -> Option<std::path::PathBuf> {
    std::env::var_os("OPENAPP_PREREQUISITE_DUMPS").map(std::path::PathBuf::from)
}

fn name(d: LayoutDirection) -> &'static str {
    if d == LayoutDirection::Ltr {
        "ltr"
    } else {
        "rtl"
    }
}

#[test]
fn scroll_families_change_the_frame_in_both_directions() {
    let out = dir_out();
    if let Some(out) = &out {
        std::fs::create_dir_all(out).unwrap();
    }
    on_main(move || {
        let mut findings = Vec::new();
        for d in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            // A — a scrolled dropdown: open it, walk the highlight far down.
            {
                let opts: Vec<(String, openapp_widget::MaybeSignal<String>)> = (0..40)
                    .map(|i| (format!("option {i:02}"), format!("Option {i:02}").into()))
                    .collect();
                let mut h = common::mount(
                    Size {
                        width: 320.0,
                        height: 360.0,
                    },
                    move || {
                        column().child(
                            dropdown(Signal::new("option 00".to_string()))
                                .options(opts)
                                .accessibility_label("dd")
                                .width(220.0),
                        )
                    },
                );
                let w = h.window_id();
                h.app_mut().set_layout_direction(w, d);
                h.tick_until_idle();
                h.click_label("dd");
                h.tick_until_idle();
                let before = h.snapshot();
                for _ in 0..22 {
                    h.press_key(Key::ArrowDown);
                }
                h.tick();
                let after = h.snapshot();
                if before.rgba() == after.rgba() {
                    findings.push(format!("dropdown {}: driven frame did not change", name(d)));
                }
                if let Some(out) = &out {
                    before.write_png(&out.join(format!("A_dropdown_{}_resting.png", name(d))));
                    after.write_png(&out.join(format!("A_dropdown_{}_driven.png", name(d))));
                }
            }
            // B — an editor in a scrolled-away outer: 40 Enters.
            {
                openapp_text::install_default_text_model_registry_factory();
                let outer = ScrollController::new();
                let oc = outer.clone();
                let mut h =
                    common::mount(
                        Size {
                            width: 320.0,
                            height: 240.0,
                        },
                        move || {
                            scroll_area(
                                column()
                                    .child(container().height(200.0).body(code_area(
                                        openapp_text::GapBuffer::from("fn main() {}"),
                                    )))
                                    .child(spacer_of(2000.0)),
                            )
                            .with_controller(oc)
                        },
                    );
                let w = h.window_id();
                h.app_mut().set_layout_direction(w, d);
                h.tick_until_idle();
                h.click_at(Point::new(100.0, 10.0));
                h.tick_until_idle();
                outer.scroll_to(openapp_geo::space::Point::new(0.0, 1000.0));
                h.tick_until_idle();
                let before = h.snapshot();
                for _ in 0..40 {
                    h.press_key(Key::Enter);
                }
                h.tick();
                let after = h.snapshot();
                if before.rgba() == after.rgba() {
                    findings.push(format!("editor {}: driven frame did not change", name(d)));
                }
                if let Some(out) = &out {
                    before.write_png(&out.join(format!("B_editor_{}_resting.png", name(d))));
                    after.write_png(&out.join(format!("B_editor_{}_driven.png", name(d))));
                }
            }
            // C — SheetView with both bars and the corner, scrolled.
            {
                let mut h = common::mount(
                    Size {
                        width: 360.0,
                        height: 280.0,
                    },
                    || {
                        column().child(
                            container()
                                .width(340.0)
                                .height(260.0)
                                .body(sheet_view(openapp_model::SparseGridModel::new())),
                        )
                    },
                );
                let w = h.window_id();
                h.app_mut().set_layout_direction(w, d);
                h.tick_until_idle();
                let before = h.snapshot();
                let _ =
                    openapp_widgets_testkit::wheel(&mut h, Point::new(170.0, 130.0), 120.0, 300.0);
                h.tick();
                let after = h.snapshot();
                if before.rgba() == after.rgba() {
                    findings.push(format!("sheet {}: driven frame did not change", name(d)));
                }
                if let Some(out) = &out {
                    before.write_png(&out.join(format!("C_sheet_{}_resting.png", name(d))));
                    after.write_png(&out.join(format!("C_sheet_{}_driven.png", name(d))));
                }
            }
        }
        assert!(
            findings.is_empty(),
            "scroll frame witnesses:\n{}",
            findings.join("\n")
        );
    });
}

#[test]
fn reading_scale_changes_editor_ink_in_light_dark_and_paged_mode() {
    on_main(|| {
        let out = dir_out();
        if let Some(out) = &out {
            std::fs::create_dir_all(out).unwrap();
        }
        let mut findings = Vec::new();
        for dark in [false, true] {
            for (kind, paged) in [("code", false), ("document", false), ("document", true)] {
                let mut frames = Vec::new();
                for scale in [1.0, 1.5] {
                    openapp_text::install_default_text_model_registry_factory();
                    let mut h = common::mount(
                        Size {
                            width: 640.0,
                            height: 360.0,
                        },
                        move || {
                            let editor: Box<dyn openapp_widget::Widget> = if kind == "code" {
                                Box::new(code_area(openapp_text::GapBuffer::from(
                                    "fn reading_scale() {\n    let content = 42;\n}",
                                )))
                            } else {
                                let mut model = openapp_text::RichDocModel::new();
                                model.insert_text(
                                    openapp_text::DocCaret::start(),
                                    "Reading scale — content text, sized runs, and a fixed page.",
                                );
                                Box::new(
                                    openapp_widgets::rich_doc_area_shared(
                                        openapp_text::SharedRichDocModel::new(model),
                                    )
                                    .paged(paged),
                                )
                            };
                            editor
                        },
                    );
                    h.env().set_system_theme(if dark {
                        openapp_style::Theme::dark()
                    } else {
                        openapp_style::Theme::light()
                    });
                    let mut prefs = openapp_style::AccessibilityPreferences::default();
                    prefs.text_scale = scale;
                    h.env().set_accessibility_prefs(prefs);
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    let frame = h.snapshot();
                    if let Some(out) = &out {
                        frame.write_png(&out.join(format!(
                            "D_{kind}_{}_{}_{}.png",
                            if paged { "paged" } else { "continuous" },
                            if dark { "dark" } else { "light" },
                            if scale == 1.0 { "100" } else { "150" }
                        )));
                    }
                    frames.push(frame);
                }
                if frames[0].rgba() == frames[1].rgba() {
                    findings.push(format!(
                        "{kind}: reading scale changed no pixels (dark={dark}, paged={paged})"
                    ));
                }
            }
        }
        assert!(
            findings.is_empty(),
            "reading-scale frame witnesses:\n{}",
            findings.join("\n")
        );
    });
}
