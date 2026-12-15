//! W5-106: one runtime row-placement indicator and cursor, through the typed drag door.
use super::behav_w607a_tree_row_drop::Recording;
use openapp_geo::{LayoutDirection, Point, Size};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::Tree;
use openapp_widgets_testkit::{on_main, Capture, MountSpec};
use std::{cell::RefCell, rc::Rc};

// SEAM-TEST-TAXONOMY: cell=DRAG×Tree; kind=ship-gate; mechanism=real held row drag paints before/into/after role ink at published target geometry, refusal has no indicator, with accepted/refused cursor and light/dark LTR/RTL captures
#[test]
fn row_drag_publishes_placement_pixels_and_cursor_for_each_verdict() {
    on_main(|| {
        openapp_text::test_font::install_test_font();
        let output = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/style-axes-evidence/codex-batch11/w5106-current")
            });
        let mut failures = Vec::new();
        let mut observations = Vec::new();
        for (name, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                for (zone, fraction, refuse) in [
                    ("before", 0.1, false),
                    ("into", 0.5, false),
                    ("after", 0.9, false),
                    ("refused", 0.5, true),
                ] {
                    let model =
                        Recording::refusing(Rc::new(RefCell::new(Vec::new())), refuse.then_some(1));
                    let app = WidgetApp::new_once(move || {
                        let tree = Tree::new(model, openapp_widgets::TreeCell::display)
                            .reorderable()
                            .row_height(30.0)
                            .height(240.0);
                        tree.expand(0);
                        tree.expand(1);
                        WidgetApp::root(tree)
                    })
                    .theme(Signal::new(theme.clone()));
                    let mut h = MountSpec::new(Size {
                        width: 240.0,
                        height: 240.0,
                    })
                    .capture(Capture::Unpainted)
                    .configure(move |app: &mut WidgetApp| {
                        app.set_layout_direction(app.primary_window(), direction)
                    })
                    .install(app);
                    h.tick();
                    let hosts = h.find(openapp_platform::query::Query::type_name("Tree"));
                    assert_eq!(hosts.len(), 1);
                    let id = hosts[0].owner;
                    let host = h.widget_bounds(id).unwrap();
                    let bands = {
                        let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
                        let tree = rt.widget::<Tree<Recording>>(id).unwrap();
                        tree.accessibility_items().unwrap()
                    };
                    let source = bands
                        .items
                        .iter()
                        .find(|i| i.node.name.as_deref() == Some("B"))
                        .unwrap()
                        .rect
                        .unwrap();
                    let target = bands
                        .items
                        .iter()
                        .find(|i| i.node.name.as_deref() == Some("A"))
                        .unwrap()
                        .rect
                        .unwrap();
                    let press = Point::new(
                        host.origin.x + source[0] + source[2] * 0.75,
                        host.origin.y + source[1] + source[3] * 0.5,
                    );
                    let cursor = Point::new(
                        host.origin.x + target[0] + target[2] * 0.75,
                        host.origin.y + target[1] + target[3] * fraction,
                    );
                    h.mouse_down(press);
                    h.mouse_move(cursor);
                    h.tick();
                    let frame = h.snapshot();
                    let stem = format!("{name}-{direction:?}-{zone}");
                    frame.write_png(&output.join(format!("{stem}.png")));
                    if let Some(before) = std::env::var_os("OPENAPP_REFERENCE_BEFORE") {
                        let (width, height, rgba) = openapp_paint::test_support::golden::read_png(
                            &std::path::PathBuf::from(before).join(format!("{stem}.png")),
                        )
                        .unwrap();
                        openapp_widgets_testkit::sheet::compare(
                            openapp_widgets_testkit::sheet::Image {
                                name: &stem,
                                kind: openapp_widgets_testkit::sheet::ImageKind::Runtime,
                                width,
                                height,
                                rgba: &rgba,
                            },
                            openapp_widgets_testkit::sheet::Image {
                                name: &stem,
                                kind: openapp_widgets_testkit::sheet::ImageKind::Runtime,
                                width: frame.width(),
                                height: frame.height(),
                                rgba: frame.rgba(),
                            },
                            &output.join("review").join(format!("{stem}.png")),
                            4,
                        )
                        .unwrap();
                    }
                    let ink = openapp_style::defaults::focus_outline(&theme)
                        .resolve(&theme)
                        .color;
                    let wanted = [ink.r(), ink.g(), ink.b(), ink.a()];
                    let scale = frame.scale_factor();
                    let l = ((host.origin.x + target[0]) * scale).round().max(0.0) as u32;
                    let t = ((host.origin.y + target[1]) * scale).round().max(0.0) as u32;
                    let r = ((host.origin.x + target[0] + target[2]) * scale)
                        .round()
                        .min(frame.width() as f32) as u32;
                    let b = ((host.origin.y + target[1] + target[3]) * scale)
                        .round()
                        .min(frame.height() as f32) as u32;
                    let count = (t..b)
                        .flat_map(|y| (l..r).map(move |x| (x, y)))
                        .filter(|&(x, y)| frame.pixel(x, y) == wanted)
                        .count();
                    let icon = h.last_resolved_cursor();
                    let expected = if refuse {
                        openapp_geo::CursorIcon::NotAllowed
                    } else {
                        openapp_geo::CursorIcon::Move
                    };
                    observations.push(serde_json::json!({"case":stem,"target_rect":target,"role_rgba":wanted,"indicator_pixels":count,"cursor":format!("{icon:?}"),"expected_cursor":format!("{expected:?}")}));
                    if (count > 0) == refuse {
                        failures.push(format!("{stem}: {count} indicator role pixels at the actual target band, refused={refuse}"));
                    }
                    if icon != expected {
                        failures.push(format!("{stem}: cursor {icon:?}, expected {expected:?}"));
                    }
                    if !refuse {
                        let other = Point::new(
                            cursor.x,
                            host.origin.y
                                + target[1]
                                + target[3] * if fraction < 0.5 { 0.9 } else { 0.1 },
                        );
                        h.mouse_move(other);
                        h.tick();
                        let moved = h.snapshot();
                        let old_rows: Vec<_> = (t..b)
                            .filter(|&y| (l..r).any(|x| frame.pixel(x, y) == wanted))
                            .collect();
                        let new_rows: Vec<_> = (t..b)
                            .filter(|&y| (l..r).any(|x| moved.pixel(x, y) == wanted))
                            .collect();
                        if old_rows == new_rows {
                            failures.push(format!(
                                "{stem}: placement ink did not move within the same target"
                            ));
                        }
                    }
                    h.dispatch_event(&openapp_platform::UiEvent::FocusLost);
                    h.tick();
                    let ended = h.snapshot();
                    let remaining = (t..b)
                        .flat_map(|y| (l..r).map(move |x| (x, y)))
                        .filter(|&(x, y)| ended.pixel(x, y) == wanted)
                        .count();
                    if remaining != 0 {
                        failures.push(format!(
                            "{stem}: {remaining} placement pixels survived focus-loss cancellation"
                        ));
                    }
                }
            }
        }
        std::fs::write(
            output.join("observations.json"),
            serde_json::to_vec_pretty(&observations).unwrap(),
        )
        .unwrap();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
// SEAM-TEST-TAXONOMY: cell=DRAG×runtime; kind=structural; mechanism=AST pins one runtime indicator painter and rejects per-widget painters; comment decoys do not create the mechanism
#[test]
fn placement_indicator_has_one_runtime_painter() {
    let runtime = syn::parse_file(include_str!("../../../openapp-widget/src/runtime.rs")).unwrap();
    let painters = runtime
        .items
        .iter()
        .filter_map(|i| {
            if let syn::Item::Impl(i) = i {
                Some(i)
            } else {
                None
            }
        })
        .flat_map(|i| &i.items)
        .filter(|i| matches!(i,syn::ImplItem::Fn(f) if f.sig.ident=="paint_drop_indicator"))
        .count();
    assert_eq!(
        painters, 1,
        "the one runtime painter consumes resolver placement; widgets cannot own feedback painters"
    );
    for source in [
        include_str!("../../src/tree/widget.rs"),
        include_str!("../../src/reorderable_column.rs"),
    ] {
        let tree = syn::parse_file(source).unwrap();
        assert!(
            !tree
                .items
                .iter()
                .filter_map(|i| if let syn::Item::Impl(i) = i {
                    Some(i)
                } else {
                    None
                })
                .flat_map(|i| &i.items)
                .any(|i| matches!(i,syn::ImplItem::Fn(f) if f.sig.ident=="paint_drop_indicator")),
            "a second widget-specific painter appeared"
        );
    }
}
