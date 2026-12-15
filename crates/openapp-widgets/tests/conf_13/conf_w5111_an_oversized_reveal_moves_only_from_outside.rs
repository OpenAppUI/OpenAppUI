//! **w5-111 — a reveal moves an oversized node only when it lies outside.**
//!
//! Found by 65 on the Train-1 tree: a Tree of 61 rows in a 200 px ScrollArea;
//! a click on `row 2`, visible, moved the ScrollArea's offset from 0 to 1264.
//! The click focuses the collection, the focus reveal hands the focused NODE's
//! whole rect to `ScrollController::ensure_visible`, and that aligned the
//! rect's END whenever its end lay past the viewport's — for a node taller
//! than the viewport that starts at the offset, a jump to its end. Every
//! collection that takes focus as one node inside a scroll area did it.
//!
//! The rule (per axis, logical, for both doors and every caller): a rect that
//! fits moves the offset minimally; one that does not fit moves nothing while
//! it intersects the viewport, and aligns its START when it lies wholly
//! outside.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::MapTreeModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Sizable, Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{column, scroll_area, spacer_of, text, ScrollController, Tree};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
const ROW: f32 = 24.0;
const VIEW_H: f32 = 200.0;

/// A tree of `n` leaf rows under an expanded root.
fn long_tree(n: u32) -> MapTreeModel<u32, String> {
    let mut model = MapTreeModel::new(0u32, "root".to_owned());
    for id in 1..=n {
        model.insert_child(0, id, format!("row {id}")).unwrap();
    }
    model
}

/// A two-column table of 200 rows.
struct Rows {
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl openapp_model::TableModel for Rows {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        200
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        static COLS: std::sync::OnceLock<Vec<openapp_model::ColumnSpec<u8>>> =
            std::sync::OnceLock::new();
        COLS.get_or_init(|| {
            vec![openapp_model::ColumnSpec::new(
                0,
                "Name".to_string(),
                openapp_model::ColumnWidth::Fixed(120.0),
            )]
        })
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        Some(format!("row {row}"))
    }
}

impl openapp_model::ModelPublisher for Rows {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

type Collection = fn() -> Box<dyn Widget>;

/// Collections that take focus as ONE node, each far taller than the view.
fn long_collections() -> Vec<(&'static str, Collection)> {
    vec![
        ("Tree", || {
            Box::new(
                Tree::new(long_tree(60), openapp_widgets::TreeCell::display)
                    .row_height(ROW)
                    .expanded(Signal::new(HashSet::from([0u32]))),
            )
        }),
        ("ListView", || {
            Box::new(openapp_widgets::list_view(
                openapp_model::VecModel::from(
                    (0..200).map(|i| format!("row {i}")).collect::<Vec<_>>(),
                ),
                |s: &String, _| text(s.clone()),
            ))
        }),
        ("TableView", || {
            Box::new(
                openapp_widgets::table_view(Rows {
                    notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
                })
                .cell_template(|_, _, item: &String| text(item.clone())),
            )
        }),
    ]
}

/// `build` in a 200 px ScrollArea whose controller is returned.
fn in_a_scroll_area(build: Collection) -> (HeadlessHarness<WidgetApp>, ScrollController) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let controller = ScrollController::new();
    let c = controller.clone();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            scroll_area(build())
                .with_controller(c.clone())
                .height(VIEW_H),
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
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, controller)
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L8; kind=mechanism-witness; mechanism=a click on a VISIBLE row of a long collection (taller than its scroll area, one focus node) moves no offset: the focus reveal of an oversized node that intersects the viewport moves nothing — Tree, ListView, TableView
#[test]
fn a_click_on_a_visible_row_of_a_long_collection_moves_no_offset() {
    openapp_widgets_testkit::on_main(|| {
        let mut failures = Vec::new();
        for (name, build) in long_collections() {
            let (mut h, controller) = in_a_scroll_area(build);
            let content = controller.content_size_signal().peek().height;
            if content <= 2.0 * VIEW_H {
                failures.push(format!(
                    "{name}: precondition — the collection is far taller than the view ({content})"
                ));
                continue;
            }
            // A visible row: the third row band, near the left edge.
            let _ = h.click_at(Point::new(20.0, 2.5 * ROW));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let offset = controller.offset_signal().peek();
            if offset.x.abs() > 0.5 || offset.y.abs() > 0.5 {
                failures.push(format!("{name}: a click on a visible row moved the offset 0 → {offset:?} (content {content})"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-111] a visible row's click reveals nothing:\n{}",
            failures.join("\n")
        );
    });
}

/// A `height`-tall focusable node.
struct Tall {
    height: f32,
}
impl Renderable for Tall {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Tall {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Tall"
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L8; kind=mechanism-witness; mechanism=an oversized node (1000 px) wholly BELOW the 200 px viewport, focused, lands with its START at the viewport's start — never its end
#[test]
fn an_oversized_node_below_the_viewport_lands_with_its_start_at_the_top() {
    openapp_widgets_testkit::on_main(|| {
        let controller = ScrollController::new();
        let c = controller.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                scroll_area(
                    column()
                        .child(spacer_of(600.0))
                        .child(Tall { height: 1000.0 }),
                )
                .with_controller(c.clone())
                .height(VIEW_H),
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
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let tall: WidgetId = {
            let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            *rt.find(openapp_platform::query::Query::type_name("Tall"))
                .first()
                .expect("the tall node is mounted")
        };
        let focused = Rc::new(Cell::new(false));
        {
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            rt.focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(tall));
            focused.set(true);
        }
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let y = controller.offset_signal().peek().y;
        assert!(focused.get(), "precondition: the tall node is focused");
        assert!(
            (y - 600.0).abs() <= 0.5,
            "[w5-111] the oversized node (600..1600) must land with its start at the viewport's start (offset 600); offset.y = {y}"
        );
    });
}
