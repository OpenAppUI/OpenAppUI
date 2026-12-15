//! RDA-7a: real page-stack consumers, mounted geometry, and baseline controls.
#![forbid(unsafe_code)]
use std::{collections::BTreeSet, path::Path};
use syn::visit::Visit;

pub(super) fn source(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}
pub(super) fn calls(source: &str, owner: &str, method: &str) -> BTreeSet<String> {
    #[derive(Default)]
    struct Calls(BTreeSet<String>);
    impl<'a> Visit<'a> for Calls {
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            self.0.insert(call.method.to_string());
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut found = Calls::default();
    for item in syn::parse_file(source).unwrap().items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        let syn::Type::Path(ty) = *item.self_ty else {
            continue;
        };
        if ty.path.segments.last().unwrap().ident != owner {
            continue;
        }
        for item in item.items {
            let syn::ImplItem::Fn(item) = item else {
                continue;
            };
            if item.sig.ident == method {
                found.visit_block(&item.block);
            }
        }
    }
    found.0
}
fn uses_page_stack_for_scroll(text: &str) -> bool {
    let scroll = calls(text, "DocQueryCore", "scroll_to_page");
    scroll.contains("card_top")
        || (scroll.contains("page_view_band")
            && calls(text, "DocQueryCore", "page_view_band").contains("card_top"))
}
#[test]
fn page_scroll_metric_detector_follows_only_its_real_adapter() {
    let direct = "impl DocQueryCore {fn scroll_to_page(&self){self.card_top();}}";
    let adapter="impl DocQueryCore {fn scroll_to_page(&self){self.page_view_band();} fn page_view_band(&self){self.card_top();}}";
    assert!(uses_page_stack_for_scroll(direct));
    assert!(uses_page_stack_for_scroll(adapter));
    assert!(!uses_page_stack_for_scroll(
        &adapter.replace("self.page_view_band()", "self.other()")
    ));
    assert!(!uses_page_stack_for_scroll(
        &adapter.replace("self.card_top()", "self.other()")
    ));
    assert!(!uses_page_stack_for_scroll(
        "impl Other {fn scroll_to_page(&self){self.card_top();}}"
    ));
}
fn uses_engine_placements(text: &str) -> bool {
    let outer = calls(text, "DocQueryCore", "build_paged_geometry");
    outer.contains("placed_slices")
        || (outer.contains("build_paged_geometry_for_inputs")
            && calls(text, "DocQueryCore", "build_paged_geometry_for_inputs")
                .contains("placed_slices"))
}
#[test]
fn geometry_placement_detector_follows_only_the_real_resource_adapter() {
    let direct = "impl DocQueryCore { fn build_paged_geometry(&self) { self.placed_slices(); } }";
    assert!(uses_engine_placements(direct));
    let adapter = "impl DocQueryCore { fn build_paged_geometry(&self) { self.build_paged_geometry_for_inputs(); } fn build_paged_geometry_for_inputs(&self) { self.placed_slices(); } }";
    assert!(uses_engine_placements(adapter));
    assert!(!uses_engine_placements(&adapter.replace(
        "self.build_paged_geometry_for_inputs()",
        "self.other()"
    )));
    assert!(!uses_engine_placements(
        &adapter.replace("self.placed_slices()", "self.other()")
    ));
    assert!(!uses_engine_placements(
        "impl Other { fn build_paged_geometry(&self) { self.placed_slices(); } }"
    ));
}
fn geometry_holds_stack(source: &str) -> bool {
    syn::parse_file(source).unwrap().items.into_iter().any(|item| {
        let syn::Item::Struct(item) = item else { return false; };
        item.ident == "PagedGeometry" && item.fields.iter().any(|field| {
            field.ident.as_ref().is_some_and(|id| id == "stack")
                && matches!(&field.ty, syn::Type::Path(ty) if ty.path.segments.last().unwrap().ident == "PagedStack")
        })
    })
}
#[test]
fn real_geometry_owns_the_shared_stack() {
    assert!(geometry_holds_stack(&source("src/rich_doc_area.rs")),
        "PagedGeometry must hold the real scroll-free PagedStack, replacing its duplicate extent carrier");
}
#[test]
fn query_consumers_use_stack_and_engine_placements() {
    let query = source("src/rich_doc_area/query.rs");
    for (method, shared) in [
        ("current_page", "page_at"),
        ("visible_page_range", "pages_in"),
    ] {
        assert!(
            calls(&query, "DocQueryCore", method).contains(shared),
            "DocQueryCore::{method} must consume {shared}, not replay its arithmetic"
        );
    }
    assert!(
        uses_page_stack_for_scroll(&query),
        "scroll_to_page must reach the shared card_top metric through its native view-band adapter"
    );
    assert!(
        uses_engine_placements(&query),
        "the geometry builder must reach the engine placements through its resource-input adapter"
    );
    assert!(
        calls(&query, "PagedGeometry", "resolve").contains("nearest_page_at_window_y"),
        "fragment resolution must use the shared nearest-card metric"
    );
}
#[test]
fn engine_placement_iterator_reuses_gap_accounting() {
    let engine = source("../openapp-text/src/doc_page_layout.rs");
    assert!(calls(&engine, "PageAssignment", "placed_slices").contains("column_walk"),
        "the real PageAssignment::placed_slices must expose column_walk offsets, not a second accumulator");
}
#[test]
fn stack_detector_rejects_wrong_owners_comments_and_literals() {
    let fake = r#"// struct PagedGeometry { stack: PagedStack }
        struct Other { stack: PagedStack }
        impl Other { fn current_page(&self) { self.page_at(); } }
        impl DocQueryCore { fn current_page(&self) { let _ = "self.page_at()"; } }"#;
    assert!(!geometry_holds_stack(fake));
    assert!(calls(fake, "DocQueryCore", "current_page").is_empty());
    assert!(geometry_holds_stack(
        "struct PagedGeometry { stack: query::PagedStack }"
    ));
    assert_eq!(
        calls(
            "impl DocQueryCore { fn current_page(&self) { self.stack.page_at(y); } }",
            "DocQueryCore",
            "current_page"
        ),
        BTreeSet::from(["page_at".into()])
    );
}

use openapp_geo::space::{Content, Point};
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_text::{PageSetup, RichDocModel, RichStyle};
use openapp_widget::{Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

fn setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(300.0)
        .with_page_height(180.0)
        .with_margin_top(17.0)
        .with_margin_right(19.0)
        .with_margin_bottom(21.0)
        .with_margin_left(23.0)
        .with_column_count(2)
        .with_column_gap(16.0)
}
fn model() -> openapp_text::SharedRichDocModel {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(setup()));
    for i in 0..14 {
        model.push_paragraph(
            &format!(
                "Paragraph {i}: {}",
                "page and fragment geometry stays live. ".repeat(4)
            ),
            RichStyle::plain(),
        );
    }
    openapp_text::SharedRichDocModel::new(model)
}
fn with_area<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&RichDocArea) -> R) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let node = arena.get(runtime.root().unwrap()).unwrap();
    f((node as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .unwrap())
}
#[test]
fn mounted_card_extent_and_query_matrix_keep_authored_metrics() {
    openapp_widgets_testkit::on_main(|| {
        for zoom in [0.5, 1.0, 2.0] {
            for gap in [0.0, 37.0, 420.0] {
                for inset in [0.0, 23.0] {
                    for rtl in [false, true] {
                        let area = rich_doc_area_shared(model())
                            .paged(true)
                            .page_zoom(zoom)
                            .page_gap(gap)
                            .page_inset(inset)
                            .font_size(16.0);
                        let handle = area.handle();
                        let controller = area.controller().clone();
                        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                            width: 440.0,
                            height: 205.0,
                        })
                        .unpainted()
                        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
                        h.app_mut().set_layout_direction(
                            WindowId::MAIN,
                            if rtl {
                                LayoutDirection::Rtl
                            } else {
                                LayoutDirection::Ltr
                            },
                        );
                        for _ in 0..3 {
                            h.tick();
                        }
                        let n = handle.page_count().unwrap();
                        assert!(n >= 3, "real corpus spans several actual pages");
                        for page in 0..n {
                            let rect = handle.page_rect(page).unwrap();
                            let expected = inset * zoom
                                + page as f32 * (setup().page_height * zoom + gap * zoom);
                            assert!(
                                (rect.origin.y - expected).abs() < 0.001,
                                "zoom={zoom} gap={gap} inset={inset} page={page}: {rect:?}"
                            );
                            assert_eq!(rect.size.height, setup().page_height * zoom);
                        }
                        let last = handle.page_rect(n - 1).unwrap();
                        let expected_extent = last.origin.y + last.size.height + inset * zoom;
                        with_area(&h, |area| {
                            assert!(
                                (area.view_content_extent_for_test() - expected_extent).abs()
                                    < 0.002
                            )
                        });
                        assert_eq!(
                            controller.content_size_signal().peek().height,
                            expected_extent
                        );
                        for y in [
                            0.0,
                            (setup().page_height + gap) * zoom * 1.2,
                            expected_extent,
                        ] {
                            controller.scroll_to(Point::<Content>::new(0.0, y));
                            h.tick();
                            let current = handle.current_page().unwrap();
                            let (lo, hi) = handle.visible_page_range().unwrap();
                            assert!(lo <= current && current <= hi && hi < n);
                        }
                        handle.scroll_to_page(1);
                        h.tick();
                        let target = (setup().page_height + gap) * zoom;
                        assert!(
                            (controller.offset_signal().peek().y - target).abs() < 0.002,
                            "scroll_to_page keeps authored leading inset rather than removing it"
                        );
                    }
                }
            }
        }
    });
}
#[test]
fn prelayout_and_continuous_query_contracts_stay_distinct() {
    openapp_widgets_testkit::on_main(|| {
        let area = rich_doc_area_shared(model()).paged(true);
        let handle = area.handle();
        assert_eq!(handle.page_count(), Some(0));
        assert_eq!(handle.current_page(), None);
        assert_eq!(handle.visible_page_range(), None);
        assert!(handle.page_rect(0).is_none());
        assert_eq!(
            handle.with_page_layout(|layout| layout.pages().len()),
            Some(0)
        );
        handle.scroll_to_page(99);
        let continuous = rich_doc_area_shared(model()).paged(false).handle();
        assert_eq!(continuous.page_count(), None);
        assert_eq!(
            continuous.with_page_layout(|layout| layout.pages().len()),
            None
        );
    });
}
#[test]
fn mounted_page_stack_reference_capture() {
    openapp_widgets_testkit::on_main(|| {
        let Some(output) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") else {
            return;
        };
        let output = std::path::PathBuf::from(output);
        for dark in [false, true] {
            for paged in [false, true] {
                for rtl in [false, true] {
                    let _theme = force_system_theme_for_test(if dark {
                        Theme::dark()
                    } else {
                        Theme::light()
                    });
                    let area = rich_doc_area_shared(model())
                        .paged(paged)
                        .page_zoom(1.25)
                        .page_gap(37.0)
                        .page_inset(23.0)
                        .font_size(16.0);
                    let handle = area.handle();
                    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                        width: 540.0,
                        height: 360.0,
                    })
                    .unpainted()
                    .install(
                        WidgetApp::new_once(move || WidgetApp::root(area)).theme(
                            openapp_signals::Signal::new(if dark {
                                Theme::dark()
                            } else {
                                Theme::light()
                            }),
                        ),
                    );
                    h.app_mut().set_layout_direction(
                        WindowId::MAIN,
                        if rtl {
                            LayoutDirection::Rtl
                        } else {
                            LayoutDirection::Ltr
                        },
                    );
                    for _ in 0..3 {
                        h.tick();
                    }
                    let openapp_widget::ThemeIntent::Explicit(actual_theme) =
                        h.app().theme_intent(WindowId::MAIN)
                    else {
                        panic!("reference capture requires an explicit application theme");
                    };
                    assert_eq!(
                        actual_theme.get().is_dark(),
                        dark,
                        "the actual native window must use its named palette"
                    );
                    assert_eq!(
                        h.app()
                            .runtime(WindowId::MAIN)
                            .unwrap()
                            .app_theme_for_test()
                            .is_dark(),
                        dark,
                        "the resolved native runtime must use its named palette"
                    );
                    for (state, page) in [("initial", 0), ("scrolled", 2)] {
                        handle.scroll_to_page(page);
                        for _ in 0..2 {
                            h.tick();
                        }
                        openapp_widgets_testkit::dump::dump_with_traces(
                            &mut h,
                            &output.join(format!(
                                "{}-{}-{}-{state}",
                                if dark { "dark" } else { "light" },
                                if paged { "paged" } else { "continuous" },
                                if rtl { "rtl" } else { "ltr" }
                            )),
                            None,
                        )
                        .unwrap();
                    }
                }
            }
        }
    });
}
