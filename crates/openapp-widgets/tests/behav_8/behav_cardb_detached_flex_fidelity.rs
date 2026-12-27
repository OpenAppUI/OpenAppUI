//! U4-7 b — mounted composite paint preserves fixed/percent/clamped sizing,
//! CSZ-1 and default fill. Distinct child colors expose actual painted boxes.
//! The former detached-flex fixture is retired; production layout and paint
//! now own every node, including the root declared-size clamp.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_widget::{Sizable, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, row, Dimension};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

// Distinct fills so a child's painted box is identifiable in the op stream.
const A: Color = Color::from_rgba_u32(0xFF_11_22_33);
const B: Color = Color::from_rgba_u32(0xFF_44_55_66);

/// The painted `FillRrect` rect for the given solid fill color, if any.
fn fill_rect_for(
    mock: &MockPainter,
    color: Color,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    mock.calls.iter().find_map(|c| match c {
        PaintCall::FillRrect { rect, paint, .. } | PaintCall::FillRect { rect, paint } => {
            match paint {
                Paint::Solid(pc) if *pc == color => Some(*rect),
                _ => None,
            }
        }
        _ => None,
    })
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.6
}

/// Build inside the app's session and record the production runtime frame.
fn build_and_paint(
    build: impl FnOnce() -> Box<dyn Widget>,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> MockPainter {
    let mut harness = if bounds.origin.x == 0.0 && bounds.origin.y == 0.0 {
        common::mount(bounds.size, build)
    } else {
        common::mount(
            Size {
                width: bounds.origin.x + bounds.size.width,
                height: bounds.origin.y + bounds.size.height,
            },
            || {
                container()
                    .padding(openapp_geo::Insets {
                        left: bounds.origin.x,
                        top: bounds.origin.y,
                        right: 0.0,
                        bottom: 0.0,
                    })
                    .body(build())
            },
        )
    };
    let mut painter = MockPainter::new();
    common::paint_frame_into(&mut harness, &mut painter);
    painter
}

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 80.0,
    },
};

/// A `container().width(26).height(26)` avatar inside a mounted `row()` solves
/// to a 26×26 box (currently balloons/collapses because `layout_style` is
/// ignored by the ephemeral solve).
#[test]
fn mounted_flex_child_honors_fixed_width_height() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let mock = build_and_paint(
            || {
                Box::new(
                    row().child(
                        container()
                            .background(Paint::Solid(A))
                            .width(26.0)
                            .height(26.0),
                    ),
                )
            },
            BOUNDS,
        );
        let rect = fill_rect_for(&mock, A).expect("avatar container must paint its fill");
        assert!(
            approx(rect.size.width, 26.0) && approx(rect.size.height, 26.0),
            "a container().width(26).height(26) in a detached row must solve to 26×26, \
             got {:?} (the ephemeral flex solve must honor Widget::layout_style())",
            rect.size,
        );
    });
}

/// A `.fill()` child grows to absorb the row's slack; a fixed-size sibling keeps
/// its declared width.
#[test]
fn mounted_flex_fill_child_grows_sibling_keeps_size() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let mock = build_and_paint(
            || {
                Box::new(
                    row()
                        .gap(0.0)
                        .child(
                            container()
                                .background(Paint::Solid(A))
                                .width(20.0)
                                .height(20.0),
                        )
                        .child(container().background(Paint::Solid(B)).fill()),
                )
            },
            BOUNDS,
        );
        let a = fill_rect_for(&mock, A).expect("fixed sibling paints");
        let b = fill_rect_for(&mock, B).expect("fill child paints");
        assert!(
            approx(a.size.width, 20.0),
            "fixed sibling must stay 20 wide, got {:?}",
            a.size
        );
        assert!(
            approx(b.size.width, 180.0),
            "the .fill() child must grow to absorb the remaining 180px, got {:?}",
            b.size
        );
    });
}

/// A `Dimension::Percent` width resolves against the parent content-box axis.
#[test]
fn mounted_flex_child_resolves_percent_width() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let mock = build_and_paint(
            || {
                Box::new(
                    row().child(
                        container()
                            .background(Paint::Solid(A))
                            .width(Dimension::Percent(0.5))
                            .height(30.0),
                    ),
                )
            },
            BOUNDS,
        );
        let rect = fill_rect_for(&mock, A).expect("percent-width container paints");
        assert!(
            approx(rect.size.width, 100.0),
            "width(Percent(0.5)) of a 200-wide parent must be 100, got {:?}",
            rect.size
        );
    });
}

/// A declared `min_width` floors the resolved width even below the declared
/// `width`; a declared `max_width` caps it.
#[test]
fn mounted_flex_child_honors_min_max_width() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        // min wins: width(20) floored to min_width(50).
        let m1 = build_and_paint(
            || {
                Box::new(
                    row().child(
                        container()
                            .background(Paint::Solid(A))
                            .width(20.0)
                            .min_width(50.0)
                            .height(20.0),
                    ),
                )
            },
            BOUNDS,
        );
        let a = fill_rect_for(&m1, A).expect("min-clamped container paints");
        assert!(
            approx(a.size.width, 50.0),
            "min_width(50) must floor width(20) to 50, got {:?}",
            a.size
        );

        // max wins: width(120) capped to max_width(40).
        let m2 = build_and_paint(
            || {
                Box::new(
                    row().child(
                        container()
                            .background(Paint::Solid(B))
                            .width(120.0)
                            .max_width(40.0)
                            .height(20.0),
                    ),
                )
            },
            BOUNDS,
        );
        let b = fill_rect_for(&m2, B).expect("max-clamped container paints");
        assert!(
            approx(b.size.width, 40.0),
            "max_width(40) must cap width(120) to 40, got {:?}",
            b.size
        );
    });
}

/// CSZ-1: a declared main-axis extent wins over `.fill()` — `.width(30).fill()`
/// in a detached Row stays 30 wide, NOT grown.
#[test]
fn mounted_flex_csz1_declared_width_wins_over_grow() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let mock = build_and_paint(
            || {
                Box::new(
                    row().child(
                        container()
                            .background(Paint::Solid(A))
                            .width(30.0)
                            .height(20.0)
                            .fill(),
                    ),
                )
            },
            BOUNDS,
        );
        let rect = fill_rect_for(&mock, A).expect("csz1 container paints");
        assert!(
            approx(rect.size.width, 30.0),
            "CSZ-1: width(30) must win over .fill() grow in a Row (stay 30, not {:?})",
            rect.size
        );
    });
}

/// CSZ-1 on the Column main axis: `.height(40).fill()` in a detached Column stays
/// 40 tall.
#[test]
fn mounted_flex_csz1_declared_height_wins_in_column() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let mock = build_and_paint(
            || {
                Box::new(
                    column().child(
                        container()
                            .background(Paint::Solid(A))
                            .height(40.0)
                            .width(20.0)
                            .fill(),
                    ),
                )
            },
            BOUNDS,
        );
        let rect = fill_rect_for(&mock, A).expect("csz1 column container paints");
        assert!(
            approx(rect.size.height, 40.0),
            "CSZ-1: height(40) must win over .fill() grow in a Column (stay 40, not {:?})",
            rect.size
        );
    });
}

/// PART 2 — GENERAL root fixed-size clamp at the `paint_detached` seam: a ROOT
/// `container().width(26).height(26)` handed a big rect paints/positions a 26×26
/// box (leading-anchored), NOT the big rect.
#[test]
fn mounted_root_container_clamps_to_declared_size() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let big = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(5.0, 7.0),
            size: Size {
                width: 300.0,
                height: 200.0,
            },
        };
        let mock = build_and_paint(
            || {
                Box::new(
                    container()
                        .background(Paint::Solid(A))
                        .width(26.0)
                        .height(26.0),
                )
            },
            big,
        );
        let rect = fill_rect_for(&mock, A).expect("root container paints its fill");
        assert!(
            approx(rect.size.width, 26.0) && approx(rect.size.height, 26.0),
            "root clamp: a container().width(26).height(26) handed a 300×200 rect must \
             paint a 26×26 box, got {:?}",
            rect.size
        );
        assert!(
            approx(rect.origin.x, 5.0) && approx(rect.origin.y, 7.0),
            "root clamp must leading-anchor the box within the handed rect, got origin {:?}",
            rect.origin
        );
    });
}

// U4-7 b: a composite fixture must exercise registered nodes, not a forged
// detached fixture identity shared by the entire subtree.
#[test]
fn composite_fixture_paints_registered_children() {
    on_main(|| {
        use std::{cell::Cell, rc::Rc};
        struct ArenaChild(Rc<Cell<usize>>);
        impl openapp_widget::Renderable for ArenaChild {
            fn paint(
                &self,
                ctx: &mut openapp_widget::PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                assert!(
                    ctx.arena.get(ctx.widget_id()).is_some(),
                    "a composite fixture child painted without its arena node"
                );
                self.0.set(self.0.get() + 1);
            }
        }
        impl Widget for ArenaChild {
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(openapp_widget::IntrinsicSize::new(Size {
                    width: 20.0,
                    height: 20.0,
                }))
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn type_name(&self) -> &'static str {
                "U4FixtureArenaChild"
            }
        }
        let painted = Rc::new(Cell::new(0));
        let child_painted = painted.clone();
        build_and_paint(
            move || Box::new(row().child(ArenaChild(child_painted))),
            BOUNDS,
        );
        assert!(
            painted.get() > 0,
            "the registered child must actually paint"
        );
    });
}

// U4-7 c: this is the global retirement arm, after the mounted fixture stage.
#[test]
fn recursive_detached_paint_protocol_is_retired() {
    use syn::visit::Visit;
    const RETIRED: [&str; 3] = [
        "paint_detached",
        "in_detached_scope",
        "prepare_detached_geometry",
    ];
    #[derive(Default)]
    struct Retired(Vec<String>);
    impl<'a> Visit<'a> for Retired {
        fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
            if RETIRED.iter().any(|name| f.sig.ident == *name) {
                self.0.push(f.sig.ident.to_string());
            }
            syn::visit::visit_impl_item_fn(self, f);
        }
        fn visit_trait_item_fn(&mut self, f: &'a syn::TraitItemFn) {
            if f.sig.ident == "prepare_detached_geometry" {
                self.0.push(f.sig.ident.to_string());
            }
            syn::visit::visit_trait_item_fn(self, f);
        }
        fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
            if e.method == "paint_detached" || e.method == "in_detached_scope" {
                self.0.push(e.method.to_string());
            }
            syn::visit::visit_expr_method_call(self, e);
        }
    }
    fn walk(dir: &std::path::Path, hits: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, hits);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                // Parsing is slow, and a file without the names has none of them.
                if !RETIRED.iter().any(|name| source.contains(name)) {
                    continue;
                }
                let mut found = Retired::default();
                found.visit_file(&syn::parse_file(&source).unwrap());
                if !found.0.is_empty() {
                    hits.push(format!("{}: {:?}", path.display(), found.0));
                }
            }
        }
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            walk(&src, &mut hits);
        }
    }
    assert!(
        hits.is_empty(),
        "retired composite protocol is still callable: {hits:#?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=source-shape-arm; mechanism=legacy composite paint bodies cannot directly recurse into pending children
#[test]
fn pending_composite_child_paint_is_retired() {
    use syn::visit::Visit;
    #[derive(Default)]
    struct DirectPaint(Vec<String>);
    impl<'a> Visit<'a> for DirectPaint {
        fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
            let syn::Type::Path(owner) = &*item.self_ty else {
                return;
            };
            let owner = owner.path.segments.last().unwrap().ident.to_string();
            if ![
                "ModalDialog",
                "AboutDialog",
                "SelectableRow",
                "FontPicker",
                "InlineFilePicker",
            ]
            .contains(&owner.as_str())
            {
                return;
            }
            for member in &item.items {
                if let syn::ImplItem::Fn(method) = member {
                    if method.sig.ident == "paint" {
                        self.visit_block(&method.block);
                    }
                }
            }
        }
        fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
            if call.method == "paint" {
                self.0.push("paint".to_owned());
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = DirectPaint::default();
    for name in [
        "dialog.rs",
        "about_dialog.rs",
        "selectable_row.rs",
        "font_picker.rs",
        "inline_file_picker.rs",
    ] {
        found.visit_file(
            &syn::parse_file(&std::fs::read_to_string(root.join(name)).unwrap()).unwrap(),
        );
    }
    assert!(
        found.0.is_empty(),
        "composites still paint pending children directly: {:?}",
        found.0
    );
}
