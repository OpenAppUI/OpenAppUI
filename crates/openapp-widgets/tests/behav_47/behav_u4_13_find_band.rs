//! U4-13: the real mounted FindBar paints its current match in four editors.
#![forbid(unsafe_code)]
use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::Paragraph as _;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::query::Query;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{EditHistory, GapBuffer, LaidOutParagraph, RichStyle, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, EditorProbeExt, MockPainter, MountSpec};
use std::sync::Arc;
const LABEL: &str = "Find band owner";
#[derive(Clone, Copy, Debug)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
}
fn widget(kind: Kind, seed: &str) -> Box<dyn Widget> {
    match kind {
        Kind::Field => Box::new(
            text_field(EditHistory::new(GapBuffer::from(seed)))
                .accessibility_label(LABEL)
                .build(),
        ),
        Kind::Area => Box::new(
            text_area(EditHistory::new(GapBuffer::from(seed)))
                .max_rows(Some(3))
                .accessibility_label(LABEL)
                .build(),
        ),
        Kind::RichField => Box::new(
            rich_text_field(StyledString::with_text(seed, RichStyle::plain()))
                .accessibility_label(LABEL)
                .build(),
        ),
        Kind::RichArea => Box::new(
            rich_text_area(StyledString::with_text(seed, RichStyle::plain()))
                .max_rows(Some(3))
                .accessibility_label(LABEL)
                .build(),
        ),
    }
}
fn owner(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    h.find(Query::label(LABEL))
        .unique_ax()
        .unwrap()
        .widget_id()
        .unwrap()
}
fn paragraph(h: &HeadlessHarness<WidgetApp>, kind: Kind, id: WidgetId) -> Arc<LaidOutParagraph> {
    let arena = h.app().runtime(WindowId::MAIN).unwrap().arena();
    let w = arena.get(id).unwrap();
    let w = w as &dyn std::any::Any;
    match kind {
        Kind::Field => w
            .downcast_ref::<TextField<EditHistory<GapBuffer>>>()
            .unwrap()
            .probe()
            .paragraph(),
        Kind::Area => w
            .downcast_ref::<TextArea<EditHistory<GapBuffer>>>()
            .unwrap()
            .probe()
            .paragraph(),
        Kind::RichField => w
            .downcast_ref::<RichTextField<StyledString>>()
            .unwrap()
            .probe()
            .paragraph(),
        Kind::RichArea => w
            .downcast_ref::<RichTextArea<StyledString>>()
            .unwrap()
            .probe()
            .paragraph(),
    }
    .expect("the owner's prepared paragraph")
}
fn paint(h: &mut HeadlessHarness<WidgetApp>) -> MockPainter {
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    rt.mark_root_paint_dirty_window_scoped();
    let mut painter = MockPainter::new();
    rt.paint(&mut painter);
    painter
}
fn set_query(h: &mut HeadlessHarness<WidgetApp>, query: &str) {
    let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    rt.find_bar_view()
        .expect("real mounted FindBar")
        .set_search_query(query);
    SignalRuntime::flush();
    rt.apply_pending_signal_dirty();
}
fn dirty(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .arena()
        .dirty_bits_for(id)
        .unwrap()
        .paint_dirty()
}
fn fills(
    p: &MockPainter,
    theme: &openapp_style::Theme,
    bounds: Rect,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let color = openapp_style::defaults::find_highlight(theme);
    p.rect_fill_calls()
        .filter_map(|(r, paint)| {
            (matches!(paint, openapp_paint::Paint::Solid(c) if *c == color)
                && r.origin.y >= bounds.origin.y)
                .then_some(r)
        })
        .collect()
}
fn exercise(kind: Kind, seed: &str, needle: &str) {
    exercise_variant(
        kind,
        seed,
        needle,
        openapp_style::TextTransform::None,
        openapp_geo::LayoutDirection::Ltr,
        false,
    );
}
fn exercise_variant(
    kind: Kind,
    seed: &str,
    needle: &str,
    fold: openapp_style::TextTransform,
    direction: openapp_geo::LayoutDirection,
    scrolled: bool,
) {
    install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    for theme in [openapp_style::Theme::light(), openapp_style::Theme::dark()] {
        let editor = widget(kind, seed);
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column()
                    .child(spacer_of(70.0))
                    .child(editor)
                    .text_transform(fold),
            )
        })
        .theme(openapp_signals::Signal::new(theme.clone()));
        let mut h = MountSpec::new(Size {
            width: 260.0,
            height: 200.0,
        })
        .unpainted()
        .install(app);
        h.app_mut().set_layout_direction(WindowId::MAIN, direction);
        h.tick_until_idle();
        let id = owner(&h);
        assert!(h.ax_focus(LABEL));
        h.tick_until_idle();
        if scrolled {
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .scroll_viewport_scroll_to_for_test(id, openapp_geo::space::Point::new(100.0, 0.0));
            h.tick_until_idle();
            assert!(
                h.app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .scroll_viewport_offset_for_test(id)
                    .unwrap()
                    .x
                    > 0.0,
                "real nonzero horizontal viewport state"
            );
        }
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .set_find_bar(find_bar_surface);
        h.raw_key(
            Key::Character("f".into()),
            true,
            Modifiers::ACCELERATOR,
            None,
        );
        h.tick_until_idle();
        h.app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .set_find_target_id_for_test(Some(id));
        let bounds = h.widget_bounds(id).unwrap();
        assert!(fills(&paint(&mut h), &theme, bounds).is_empty());
        h.tick_until_idle();
        set_query(&mut h, needle);
        assert!(
            dirty(&h, id),
            "{kind:?}: the receiving editor owes paint BEFORE any tick"
        );
        h.tick_until_idle();
        assert_eq!(owner(&h), id);
        let para = paragraph(&h, kind, id);
        let p = paint(&mut h);
        let origin = p
            .paragraph_calls()
            .filter(|(_, size)| *size == para.intrinsic_size())
            .last()
            .expect("owner glyph origin")
            .0;
        let start = seed.find(needle).unwrap();
        let map = openapp_text::DisplayMap::new(seed, openapp_text::DisplayFold::Case(fold));
        let expected: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = para
            .selection_rects(map.to_display(start)..map.to_display(start + needle.len()))
            .into_iter()
            .map(|r| openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    origin.x + r.origin.x,
                    origin.y + r.origin.y,
                ),
                size: r.size,
            })
            .collect();
        assert_eq!(
            fills(&p, &theme, bounds),
            expected,
            "{kind:?}: exact prepared selection geometry at the glyph origin"
        );
        h.tick_until_idle();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .find_bar_view()
            .unwrap()
            .find_next();
        SignalRuntime::flush();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .apply_pending_signal_dirty();
        assert!(
            !dirty(&h, id),
            "{kind:?}: repeating a current match has no editor paint debt"
        );
        h.tick_until_idle();
        set_query(&mut h, "alpha");
        assert!(
            dirty(&h, id),
            "{kind:?}: changing the match damages the owner"
        );
        h.tick_until_idle();
        set_query(&mut h, "");
        assert!(
            dirty(&h, id),
            "{kind:?}: clearing the band damages the owner"
        );
        h.tick_until_idle();
        assert!(
            fills(&paint(&mut h), &theme, bounds).is_empty(),
            "{kind:?}: cleared band disappears"
        );
    }
}
// SEAM-TEST-TAXONOMY: cell=FIND × L3; kind=mounted-behaviour; mechanism=the real bar's live-owner resolution creates subscribed editor damage and prepared-paragraph selection fills
#[test]
fn text_field_current_match() {
    on_main(|| exercise(Kind::Field, "alpha beta alphabet", "beta"));
}

#[test]
fn repeating_a_sole_match_reveals_it_without_reapplying_its_highlight() {
    use openapp_widget::{FindMatch, Findable};
    use std::{cell::Cell, rc::Rc};
    #[derive(Default)]
    struct Target {
        visible: Cell<bool>,
        highlight_changes: Cell<usize>,
    }
    impl Findable for Target {
        fn find(&self, query: &str, _: FindOptions) -> Vec<FindMatch> {
            if query == "needle" {
                vec![FindMatch::bytes(0..6)]
            } else {
                Vec::new()
            }
        }
        fn find_revision(&self) -> Option<u64> {
            Some(0)
        }
        fn highlight_match(&self, _: FindMatch) {
            self.highlight_changes.set(self.highlight_changes.get() + 1);
        }
        fn clear_find_highlights(&self) {
            self.highlight_changes.set(self.highlight_changes.get() + 1);
        }
        fn scroll_to(&self, anchor: FindMatch) {
            assert_eq!(anchor.byte_range(), Some(0..6));
            self.visible.set(true);
        }
    }
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let target = Rc::new(Target::default());
        let mut bar = find_bar().build();
        bar.install_target_for_test(target.clone());
        bar.set_search_query_for_test("needle");
        assert!(target.visible.get());
        let changes = target.highlight_changes.get();
        for previous in [false, true] {
            target.visible.set(false); // The user scrolls away; content is unchanged.
            if previous {
                bar.find_previous_for_test();
            } else {
                bar.find_next_for_test();
            }
            assert!(
                target.visible.get(),
                "navigation must reveal the sole match again"
            );
            assert_eq!(
                target.highlight_changes.get(),
                changes,
                "the current highlight is unchanged"
            );
        }
    });
}
#[test]
fn text_area_current_match() {
    on_main(|| exercise(Kind::Area, "alpha\nbeta\nalphabet", "beta"));
}
#[test]
fn rich_text_field_current_match() {
    on_main(|| exercise(Kind::RichField, "alpha beta alphabet", "beta"));
}
#[test]
fn rich_text_area_current_match() {
    on_main(|| exercise(Kind::RichArea, "alpha\nbeta\nalphabet", "beta"));
}
#[test]
fn four_editors_rtl_current_match() {
    on_main(|| {
        for kind in [Kind::Field, Kind::Area, Kind::RichField, Kind::RichArea] {
            exercise(kind, "alpha שלום alphabet", "שלום");
        }
    });
}

#[test]
fn four_editors_map_a_length_changing_fold_under_rtl_placement() {
    on_main(|| {
        for kind in [Kind::Field, Kind::Area, Kind::RichField, Kind::RichArea] {
            exercise_variant(
                kind,
                "alpha ﬀ beta",
                "ﬀ",
                openapp_style::TextTransform::Uppercase,
                openapp_geo::LayoutDirection::Rtl,
                false,
            );
        }
    });
}
#[test]
fn both_areas_paint_the_scrolled_current_match() {
    on_main(|| {
        for kind in [Kind::Area, Kind::RichArea] {
            exercise(kind, "alpha\none\ntwo\nthree\nfour\nfive\nbeta", "beta");
        }
    });
}
#[test]
fn capture_find_band_light_dark_and_exact_repeats() {
    on_main(|| {
        install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let checkout = openapp_widgets_testkit::dump::hash(env!("CARGO_MANIFEST_DIR").as_bytes());
        let root = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
                    .parent()
                    .unwrap()
                    .join("style-axes-evidence/u4-13")
                    .join(format!("checkout-{}", &checkout[..12]))
            });
        let mut manifest = Vec::new();
        for repeat in ["G1", "G2"] {
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                let mut rows = Vec::new();
                for kind in [Kind::Field, Kind::Area, Kind::RichField, Kind::RichArea] {
                    let editor = widget(kind, "alpha beta alphabet");
                    let app = WidgetApp::new_once(move || {
                        WidgetApp::root(column().child(spacer_of(70.0)).child(editor))
                    })
                    .theme(openapp_signals::Signal::new(theme.clone()));
                    let mut h = MountSpec::new(Size {
                        width: 260.0,
                        height: 200.0,
                    })
                    .unpainted()
                    .install(app);
                    h.tick_until_idle();
                    let id = owner(&h);
                    assert!(h.ax_focus(LABEL));
                    h.tick_until_idle();
                    h.app_mut()
                        .runtime_mut(WindowId::MAIN)
                        .unwrap()
                        .set_find_bar(find_bar_surface);
                    h.raw_key(
                        Key::Character("f".into()),
                        true,
                        Modifiers::ACCELERATOR,
                        None,
                    );
                    h.tick_until_idle();
                    let folder = root.join(repeat).join(mode).join(format!("{kind:?}"));
                    let before = h.snapshot();
                    let before_dump = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("before"),
                        None,
                    )
                    .unwrap();
                    set_query(&mut h, "beta");
                    h.tick_until_idle();
                    assert_eq!(owner(&h), id);
                    let after = h.snapshot();
                    let after_dump = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("match"),
                        None,
                    )
                    .unwrap();

                    let metrics = openapp_widgets_testkit::sheet::compare(
                        frame_image("before", &before),
                        frame_image("match", &after),
                        &folder.join("comparison.png"),
                        4,
                    )
                    .unwrap();
                    assert!(metrics.changed_pixels > 0);
                    set_query(&mut h, "");
                    h.tick_until_idle();
                    let clear = openapp_widgets_testkit::dump::dump_with_traces(
                        &mut h,
                        &folder.join("clear"),
                        None,
                    )
                    .unwrap();
                    manifest.push(serde_json::json!({"repeat":repeat,"mode":mode,"editor":format!("{kind:?}"),"before":before_dump.hashes["frame.png"],"match":after_dump.hashes["frame.png"],"clear":clear.hashes["frame.png"],"changed_pixels":metrics.changed_pixels}));
                    let mut pixels = Vec::new();
                    for y in 0..before.height() as usize {
                        let start = y * before.width() as usize * 4;
                        let end = start + before.width() as usize * 4;
                        pixels.extend_from_slice(&before.rgba()[start..end]);
                        pixels.extend_from_slice(&after.rgba()[start..end]);
                        for (old, new) in before.rgba()[start..end]
                            .chunks_exact(4)
                            .zip(after.rgba()[start..end].chunks_exact(4))
                        {
                            pixels.extend_from_slice(&[
                                old[0].abs_diff(new[0]).saturating_mul(4),
                                old[1].abs_diff(new[1]).saturating_mul(4),
                                old[2].abs_diff(new[2]).saturating_mul(4),
                                255,
                            ]);
                        }
                    }
                    rows.push(pixels);
                }
                openapp_paint::test_support::golden::write_png(
                    &root.join(repeat).join(format!("{mode}.png")),
                    780,
                    800,
                    &rows.concat(),
                )
                .unwrap();
            }
        }
        for mode in ["light", "dark"] {
            for kind in [Kind::Field, Kind::Area, Kind::RichField, Kind::RichArea] {
                let a = manifest
                    .iter()
                    .find(|r| {
                        r["repeat"] == "G1"
                            && r["mode"] == mode
                            && r["editor"] == format!("{kind:?}")
                    })
                    .unwrap();
                let b = manifest
                    .iter()
                    .find(|r| {
                        r["repeat"] == "G2"
                            && r["mode"] == mode
                            && r["editor"] == format!("{kind:?}")
                    })
                    .unwrap();
                for state in ["before", "match", "clear"] {
                    assert_eq!(
                        a[state], b[state],
                        "{mode}/{kind:?}/{state}: exact repeat bytes"
                    );
                }
            }
        }
        std::fs::write(
            root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        println!("U4_13_FRAME_ROOT {}", root.display());
    });
}

fn frame_image<'a>(
    name: &'a str,
    frame: &'a openapp_platform::headless::Frame,
) -> openapp_widgets_testkit::sheet::Image<'a> {
    openapp_widgets_testkit::sheet::Image {
        name,
        kind: openapp_widgets_testkit::sheet::ImageKind::Runtime,
        width: frame.width(),
        height: frame.height(),
        rgba: frame.rgba(),
    }
}

#[test]
fn both_fields_paint_at_the_horizontally_scrolled_glyph_origin() {
    on_main(|| {
        for kind in [Kind::Field, Kind::RichField] {
            let seed = format!("alpha {} beta {}", "x".repeat(18), "y".repeat(80));
            exercise_variant(
                kind,
                &seed,
                "beta",
                openapp_style::TextTransform::None,
                openapp_geo::LayoutDirection::Ltr,
                true,
            );
        }
    });
}
