//! U4-17: behavior-neutral direction cleanup, observed through mounted frames.
#![forbid(unsafe_code)]
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_text::{DocCaret, EditHistory, GapBuffer, RichDocModel, RichStyle, StyledString};
use openapp_widget::WidgetApp;
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};
#[test]
fn neutral_strong_and_direction_switch_frames_repeat_exactly() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let phase = std::env::var("OPENAPP_U4_17_PHASE").unwrap_or_else(|_| "after".into());
        let checkout = openapp_widgets_testkit::dump::hash(env!("CARGO_MANIFEST_DIR").as_bytes());
        let root = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
                    .parent()
                    .unwrap()
                    .join("style-axes-evidence/u4-17")
                    .join(format!("checkout-{}", &checkout[..12]))
            })
            .join(phase);
        let mut manifest = Vec::new();
        for repeat in ["G1", "G2"] {
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                let mut model = RichDocModel::new();
                model.insert_text(DocCaret::start(), "12:30 – 13:45\nLatin strong\nשלום");
                let app = WidgetApp::new_once(move || {
                    WidgetApp::root(
                        column()
                            .child(text("12:30 – 13:45"))
                            .child(button("1 – 2"))
                            .child(text("Latin strong / שלום"))
                            .child(
                                text_area(EditHistory::new(GapBuffer::from(
                                    "12:30 – 13:45\nLatin strong\nשלום",
                                )))
                                .build(),
                            )
                            .child(
                                rich_text_area(StyledString::with_text(
                                    "12:30 – 13:45\nLatin strong\nשלום",
                                    RichStyle::plain(),
                                ))
                                .build(),
                            )
                            .child(rich_doc_area_shared(openapp_text::SharedRichDocModel::new(
                                model,
                            ))),
                    )
                })
                .theme(Signal::new(theme.clone()));
                let mut h = MountSpec::new(Size {
                    width: 320.0,
                    height: 420.0,
                })
                .unpainted()
                .install(app);
                let mut frames = Vec::new();
                for (state, direction) in [
                    ("ltr", LayoutDirection::Ltr),
                    ("rtl", LayoutDirection::Rtl),
                    ("ltr-return", LayoutDirection::Ltr),
                ] {
                    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                    h.tick_until_idle();
                    let frame = h.snapshot();
                    let folder = root.join(repeat).join(mode).join(state);
                    let dump =
                        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &folder, None)
                            .unwrap();
                    manifest.push(serde_json::json!({"repeat":repeat,"mode":mode,"state":state,"frame":dump.hashes["frame.png"]}));
                    frames.push(frame);
                }
                assert_eq!(
                    frames[0].rgba(),
                    frames[2].rgba(),
                    "direction switch returns exactly to the original cache world"
                );
                let mut pixels = Vec::new();
                for y in 0..420usize {
                    for frame in &frames {
                        pixels.extend_from_slice(&frame.rgba()[y * 320 * 4..(y + 1) * 320 * 4]);
                    }
                }
                openapp_paint::test_support::golden::write_png(
                    &root.join(repeat).join(format!("{mode}.png")),
                    960,
                    420,
                    &pixels,
                )
                .unwrap();
            }
        }
        for mode in ["light", "dark"] {
            for state in ["ltr", "rtl", "ltr-return"] {
                let a = manifest
                    .iter()
                    .find(|r| r["repeat"] == "G1" && r["mode"] == mode && r["state"] == state)
                    .unwrap();
                let b = manifest
                    .iter()
                    .find(|r| r["repeat"] == "G2" && r["mode"] == mode && r["state"] == state)
                    .unwrap();
                assert_eq!(a["frame"], b["frame"], "{mode}/{state}: exact repeat bytes");
            }
        }
        std::fs::write(
            root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        println!("U4_17_FRAME_ROOT {}", root.display());
    });
}

#[test]
fn neutral_only_areas_follow_the_window_and_rebuild_the_direction_cache() {
    on_main(|| {
        use openapp_widgets_testkit::EditorProbeExt as _;
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        const VALUE: &str = "12:30 – 13:45";
        for rich in [false, true] {
            let editor: Box<dyn openapp_widget::Widget> = if rich {
                Box::new(
                    rich_text_area(StyledString::with_text(VALUE, RichStyle::plain()))
                        .accessibility_label("Neutral area")
                        .build(),
                )
            } else {
                Box::new(
                    text_area(EditHistory::new(GapBuffer::from(VALUE)))
                        .accessibility_label("Neutral area")
                        .build(),
                )
            };
            let app = WidgetApp::new_once(move || WidgetApp::root(editor));
            let mut h = MountSpec::new(Size {
                width: 320.0,
                height: 120.0,
            })
            .unpainted()
            .install(app);
            let mut shaped = Vec::new();
            for direction in [
                LayoutDirection::Ltr,
                LayoutDirection::Rtl,
                LayoutDirection::Ltr,
            ] {
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                h.tick_until_idle();
                let id = h
                    .find(openapp_platform::query::Query::label("Neutral area"))
                    .unique_ax()
                    .unwrap()
                    .widget_id()
                    .unwrap();
                let arena = h.app().runtime(WindowId::MAIN).unwrap().arena();
                let w = arena.get(id).unwrap() as &dyn std::any::Any;
                let p = if rich {
                    w.downcast_ref::<RichTextArea<StyledString>>()
                        .unwrap()
                        .probe()
                        .paragraph()
                } else {
                    w.downcast_ref::<TextArea<EditHistory<GapBuffer>>>()
                        .unwrap()
                        .probe()
                        .paragraph()
                }
                .unwrap();
                let first = p.glyph_boxes_for_test(0, 5);
                let last = p.glyph_boxes_for_test(VALUE.len() - 5, VALUE.len());
                assert!(!first.is_empty() && !last.is_empty());
                let left = |boxes: &[(f32, f32, f32, f32)]| {
                    boxes.iter().map(|b| b.0).fold(f32::INFINITY, f32::min)
                };
                let right = |boxes: &[(f32, f32, f32, f32)]| {
                    boxes.iter().map(|b| b.2).fold(f32::NEG_INFINITY, f32::max)
                };
                assert!(
                    if direction.is_rtl() {
                        left(&first) >= right(&last)
                    } else {
                        right(&first) <= left(&last)
                    },
                    "rich={rich}, {direction:?}: neutral number groups follow the window"
                );
                shaped.push((p, first, last));
            }
            assert!(
                !std::sync::Arc::ptr_eq(&shaped[0].0, &shaped[1].0),
                "direction is a shaping-cache input"
            );
            assert_eq!(
                (&shaped[0].1, &shaped[0].2),
                (&shaped[2].1, &shaped[2].2),
                "returning direction restores exact glyph geometry"
            );
        }
    });
}
