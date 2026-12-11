//! P1.8.6 visual smoke — PNG dumps of all 5 demo bodies, exercising
//! the full Phase-1.8 surface.
//!
//! Companion to `tests/phase1_8_demo_apps_ship_gate.rs`: that test asserts
//! the structural surface; this test paints each demo body once into a
//! real `SkiaPainter` test surface and writes the resulting PNG to
//! `/tmp/p1_8_6_<name>_post.png` per the P1.8.6 card §"Verification —
//! Visual smoke (mandatory)".
//!
//! Five PNG dumps:
//! - `/tmp/p1_8_6_widget_showcase_post.png` — widget-showcase main body.
//! - `/tmp/p1_8_6_text_playground_post.png` — text-playground main body.
//! - `/tmp/p1_8_6_text_typography_post.png` — bare typography demo.
//! - `/tmp/p1_8_6_scroll_area_post.png` — bare ScrollArea demo.
//! - `/tmp/p1_8_6_findbar_toggle_post.png` — bare FindBar toggle demo.

// CARD A7/A8 (land-rebase) — the typography + container style-PROPERTY
// builders are now `Styled` trait methods, so the trait must be in scope.
use openapp::Styled as _;

use openapp::{
    button, column, derived, find_bar, ime_state_for, install_default_text_model_registry_factory,
    scroll_area, text, text_area, text_field, EditHistory, FindBarController, FontStyle,
    FontWeight, ImeState, Insets, Paint, Signal, Size, TextAlign, TextAreaHandle, TextFieldHandle,
    Widget, WidgetApp, WindowId,
};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::App;
use skia_safe::{surfaces, EncodedImageFormat, ImageInfo};

// Per SA88 / card P3.15: every `#[test]` body that constructs
// `WidgetApp::new` / `Signal::*` / `text_field` / `text_area` /
// `derived(...)` must route through `on_main()` so the
// process-wide `static MAIN: OnceLock<ThreadId>`
// (`crates/openapp-signals/src/runtime.rs:44`, asserted at lines 45-52;
// ARCH §4.3 "Thread affinity" line 1499) sees the same `ThreadId` for
// every test. See `docs/build/test-template.md` for the recipe.
#[allow(unused_imports)]
use crate::common;

use common::on_main::on_main;

const SIZE: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn insets(v: f32) -> Insets {
    Insets {
        top: v,
        right: v,
        bottom: v,
        left: v,
    }
}

fn paint_body_to_png(body: Box<dyn Widget>, out_path: &str) {
    // SA49 — install the openapp-text registry factory so any
    // TextField / TextArea in `body` receives a non-zero
    // [`TextModelToken`] from `__register_text_model` (post-SA49 the
    // production caret install panics on a 0 token; pre-SA49 token=0
    // was harmless because nothing dereferenced it). Idempotent —
    // first installer wins per `OnceLock`.
    install_default_text_model_registry_factory();

    let mut app = WidgetApp::new_once(move || WidgetApp::root(body));

    // Warmup paint to populate layout bounds.
    let warmup_surface = surfaces::raster(
        &ImageInfo::new_n32_premul((SIZE.width as i32, SIZE.height as i32), None),
        None,
        None,
    )
    .expect("raster surface allocation");
    let mut warmup_painter = build_test_painter(warmup_surface);
    app.draw(WindowId::MAIN, &mut warmup_painter, SIZE);
    let _ = drain_test_painter(warmup_painter);

    // Real paint into a fresh surface.
    let post_surface = surfaces::raster(
        &ImageInfo::new_n32_premul((SIZE.width as i32, SIZE.height as i32), None),
        None,
        None,
    )
    .expect("raster surface allocation");
    let mut post_painter = build_test_painter(post_surface);
    app.draw(WindowId::MAIN, &mut post_painter, SIZE);

    let mut painted = drain_test_painter(post_painter)
        .expect("test-mode painter must return its surface for readback");
    let snapshot = painted.image_snapshot();
    let encoded = snapshot
        .encode(
            None::<&mut skia_safe::gpu::DirectContext>,
            EncodedImageFormat::PNG,
            None,
        )
        .expect("PNG encode of demo frame");
    if let Some(dir) = std::path::Path::new(out_path).parent() {
        std::fs::create_dir_all(dir).expect("create the dump dir");
    }
    std::fs::write(out_path, encoded.as_bytes()).expect("write PNG");

    // Coarse pixel-presence smoke: at least one non-near-white pixel.
    let info = painted.image_info();
    let row_bytes = info.min_row_bytes();
    let pixel_count = (info.width() * info.height()) as usize;
    let mut buf = vec![0u8; pixel_count * 4];
    let read_ok = painted.read_pixels(&info, &mut buf, row_bytes, skia_safe::IPoint::new(0, 0));
    assert!(read_ok, "read pixels back from {}", out_path);
    let any_nonbackground = buf.chunks_exact(4).any(|px| {
        let (r, g, b) = (px[0], px[1], px[2]);
        !(r >= 0xF0 && g >= 0xF0 && b >= 0xF0)
    });
    assert!(
        any_nonbackground,
        "{}: no non-background pixel — paint did not emit anything",
        out_path
    );
}

#[test]
fn p1_8_6_text_typography_post_visual_smoke() {
    on_main(|| {
        with_mock_backend(|| {
            let body: Box<dyn Widget> =
                openapp_widget::build_arena::paint_build(|| -> Box<dyn Widget> {
                    Box::new(
                        column()
                            .gap(8.0)
                            .padding(insets(16.0))
                            .child(text("Text typography demo").font_size(20.0))
                            .child(text("Regular weight").font_weight(FontWeight::Regular))
                            .child(text("Bold").font_weight(FontWeight::Bold))
                            .child(text("Italic").font_style(FontStyle::Italic))
                            .child(
                                text("Bold + Italic")
                                    .font_weight(FontWeight::Bold)
                                    .font_style(FontStyle::Italic),
                            )
                            .child(text("Helvetica family").font_family("Helvetica"))
                            .child(text("Centered").text_align(TextAlign::Center)),
                    )
                });
            paint_body_to_png(
                body,
                &openapp_platform::headless::dump_dir("p1_8_6_visual_smoke")
                    .join("p1_8_6_text_typography_post.png")
                    .to_string_lossy(),
            );
        });
    });
}

#[test]
fn p1_8_6_scroll_area_post_visual_smoke() {
    on_main(|| {
        with_mock_backend(|| {
            let list = openapp_widget::build_arena::paint_build(|| {
                let mut list = column().gap(2.0);
                for i in 1..=100_i32 {
                    list = list.child(text(format!("Item {i}")));
                }
                list
            });
            let body: Box<dyn Widget> =
                openapp_widget::build_arena::paint_build(|| -> Box<dyn Widget> {
                    Box::new(
                        column()
                            .gap(8.0)
                            .padding(insets(16.0))
                            .child(text("ScrollArea (100 items)").font_size(20.0))
                            .child(scroll_area(list)),
                    )
                });
            paint_body_to_png(
                body,
                &openapp_platform::headless::dump_dir("p1_8_6_visual_smoke")
                    .join("p1_8_6_scroll_area_post.png")
                    .to_string_lossy(),
            );
        });
    });
}

#[test]
fn p1_8_6_findbar_toggle_post_visual_smoke() {
    on_main(|| {
        with_mock_backend(|| {
            let model = EditHistory::new(openapp::GapBuffer::from("hello world"));
            let visible = FindBarController::for_window(WindowId::MAIN).visible_signal();
            let summary = derived(move || {
                // PEEK-IN-SCOPE-OK: one-shot label in a visual smoke test that paints to PNG once; resubscribe is not needed
                let v = visible.peek();
                format!("FindBar visible: {v} (toggle below)")
            });
            let body: Box<dyn Widget> =
                openapp_widget::build_arena::paint_build(|| -> Box<dyn Widget> {
                    Box::new(
                        column()
                            .gap(8.0)
                            .padding(insets(16.0))
                            .child(text("FindBar toggle demo").font_size(20.0))
                            .child(text_field(model).placeholder("Search target").build())
                            .child({
                                let __w = button("Toggle Find Bar");
                                __w.clicked().listen(|_| {
                                    FindBarController::for_window(WindowId::MAIN).toggle();
                                });
                                __w
                            })
                            .child(text(summary))
                            .child(find_bar().build()),
                    )
                });
            paint_body_to_png(
                body,
                &openapp_platform::headless::dump_dir("p1_8_6_visual_smoke")
                    .join("p1_8_6_findbar_toggle_post.png")
                    .to_string_lossy(),
            );
        });
    });
}

/// Mirror of widget-showcase's main body shape.
#[test]
fn p1_8_6_widget_showcase_post_visual_smoke() {
    on_main(|| {
        with_mock_backend(|| {
            let count = Signal::new(0_i32);
            let count_text = derived({
                let count = count.clone();
                move || format!("Count: {}", count.get())
            });
            let scroll_list = openapp_widget::build_arena::paint_build(|| {
                let mut scroll_list = column().gap(2.0);
                for i in 1..=100_i32 {
                    scroll_list = scroll_list.child(text(format!("Item {i}")));
                }
                scroll_list
            });
            let body: Box<dyn Widget> =
                openapp_widget::build_arena::paint_build(|| -> Box<dyn Widget> {
                    Box::new(
                        column()
                            .gap(12.0)
                            .padding(insets(16.0))
                            // Section 1 — header + counter.
                            .child(text("Widget Showcase").font_size(28.0))
                            .child(text(count_text))
                            .child({
                                let __w = button("+1");
                                __w.clicked().listen(move |_| count.update(|c| *c += 1));
                                __w
                            })
                            // Section 3 — typography (P1.8.1).
                            .child(text("Bold").font_weight(FontWeight::Bold))
                            .child(text("Italic").font_style(FontStyle::Italic))
                            .child(
                                text("Bold + Italic")
                                    .font_weight(FontWeight::Bold)
                                    .font_style(FontStyle::Italic),
                            )
                            .child(text("Helvetica").font_family("Helvetica"))
                            // Section 5 — ScrollArea (P1.8.2).
                            .child(scroll_area(scroll_list)),
                    )
                });
            paint_body_to_png(
                body,
                &openapp_platform::headless::dump_dir("p1_8_6_visual_smoke")
                    .join("p1_8_6_widget_showcase_post.png")
                    .to_string_lossy(),
            );
        });
    });
}

/// Mirror of text-playground's main body shape.
#[test]
fn p1_8_6_text_playground_post_visual_smoke() {
    on_main(|| {
        with_mock_backend(|| {
            let model_field = EditHistory::new(openapp::GapBuffer::from("Type here…"));
            let field_builder = text_field(model_field);
            let field_handle: TextFieldHandle<EditHistory<openapp::GapBuffer>> =
                field_builder.handle();
            let field = field_builder.build();

            let model_area = EditHistory::new(openapp::GapBuffer::from(
                "English: hello\n中文: 你好\n日本語: こんにちは",
            ));
            let area_builder = text_area(model_area);
            let area_handle: TextAreaHandle<EditHistory<openapp::GapBuffer>> =
                area_builder.handle();
            let area = area_builder.build();

            let length_signal = field_handle.length_signal();
            let length_label = derived(move || {
                // PEEK-IN-SCOPE-OK: one-shot label in a visual smoke test that paints to PNG once; resubscribe is not needed
                let n = length_signal.peek();
                format!("Length: {n}")
            });

            let area_length_signal = area_handle.length_signal();
            let area_length_label = derived(move || {
                // PEEK-IN-SCOPE-OK: one-shot label in a visual smoke test that paints to PNG once; resubscribe is not needed
                let n = area_length_signal.peek();
                format!("Area length: {n}")
            });

            let ime_signal = ime_state_for(WindowId::MAIN);
            let ime_label = derived(move || {
                // PEEK-IN-SCOPE-OK: one-shot label in a visual smoke test that paints to PNG once; resubscribe is not needed
                match ime_signal.peek() {
                    ImeState::Idle => "IME: idle".to_string(),
                    ImeState::Composing { preedit_text, .. } => format!("IME: {preedit_text}"),
                }
            });

            let body: Box<dyn Widget> =
                openapp_widget::build_arena::paint_build(|| -> Box<dyn Widget> {
                    Box::new(
                        column()
                            .gap(8.0)
                            .padding(insets(16.0))
                            // P1.8.1 header.
                            .child(
                                text("OpenApp Text Playground")
                                    .font_size(28.0)
                                    .font_weight(FontWeight::Bold),
                            )
                            .child(
                                text("Phase 2 + 1.8 smoke target")
                                    .font_size(14.0)
                                    .font_style(FontStyle::Italic),
                            )
                            // Sections 2 / 3 with live observers.
                            .child(text("Single-line input:").font_size(16.0))
                            .child(field)
                            .child(text(length_label))
                            .child(text("Multi-line input:").font_size(16.0))
                            .child(area)
                            .child(text(area_length_label))
                            .child(text(ime_label))
                            // Section 4 — FindBar toggle.
                            .child({
                                let __w = button("Toggle Find Bar");
                                __w.clicked().listen(|_| {
                                    FindBarController::for_window(WindowId::MAIN).toggle();
                                });
                                __w
                            })
                            .child(find_bar().build()),
                    )
                });

            // Use Paint here to keep the import live.
            let _: Paint = Paint::Solid(openapp::Color::rgb(0xFA, 0xFA, 0xFA));

            paint_body_to_png(
                body,
                &openapp_platform::headless::dump_dir("p1_8_6_visual_smoke")
                    .join("p1_8_6_text_playground_post.png")
                    .to_string_lossy(),
            );
        });
    });
}
