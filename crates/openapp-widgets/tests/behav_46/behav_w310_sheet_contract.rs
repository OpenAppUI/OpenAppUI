//! w3-10: bounded runtime paint and spreadsheet-data typography.
//! The operation guard fires during painting, before an unbounded frame can
//! allocate millions of records. Runtime witnesses cover live viewport and clip changes.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_style::{FontWeight, TextTransform, Theme};
use openapp_widget::{Runtime, Sizable, Styled, Widget};
use openapp_widgets::{column, container, SheetView};
use std::time::{Duration, Instant};
const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
const LIMIT: usize = 200_000;
struct BoundedPainter {
    inner: MockPainter,
    count: usize,
}
impl BoundedPainter {
    fn new() -> Self {
        Self {
            inner: MockPainter::new(),
            count: 0,
        }
    }
    fn bump(&mut self) {
        self.count += 1;
        assert!(self.count <= LIMIT, "SheetView exceeded {LIMIT} paint operations in a 400x300 viewport; paint must be bounded by visibility");
    }
}
impl openapp_paint::PainterSealForTest for BoundedPainter {}
impl Painter for BoundedPainter {
    fn save(&mut self) {
        self.bump();
        self.inner.save();
    }
    fn restore(&mut self) {
        self.bump();
        self.inner.restore();
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.bump();
        self.inner.translate(dx, dy);
    }
    fn scale(&mut self, sx: f32, sy: f32) {
        self.bump();
        self.inner.scale(sx, sy);
    }
    fn rotate(&mut self, r: f32) {
        self.bump();
        self.inner.rotate(r);
    }
    fn clip_rect(&mut self, rect: openapp_geo::space::Rect<openapp_geo::space::Committed>) {
        self.bump();
        self.inner.clip_rect(rect);
    }
    fn clip_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
    ) {
        self.bump();
        self.inner.clip_rrect(rect, radius);
    }
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        self.bump();
        self.inner.fill_rect(rect, paint);
    }
    fn fill_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.bump();
        self.inner.fill_rrect(rect, radius, paint);
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.bump();
        self.inner.stroke_rect(rect, paint, stroke);
    }
    fn stroke_rrect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
        stroke: &Stroke,
    ) {
        self.bump();
        self.inner.stroke_rrect(rect, radius, paint, stroke);
    }
    fn fill_path(&mut self, path: &Path, paint: &Paint) {
        self.bump();
        self.inner.fill_path(path, paint);
    }
    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.bump();
        self.inner.stroke_path(path, paint, stroke);
    }
    fn fill_circle(
        &mut self,
        center: openapp_geo::space::Point<openapp_geo::space::Committed>,
        radius: f32,
        paint: &Paint,
    ) {
        self.bump();
        self.inner.fill_circle(center, radius, paint);
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_paragraph(paragraph, origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.bump();
        self.inner.draw_image(image, dst);
    }
    fn push_layer(&mut self, opacity: f32) {
        self.bump();
        self.inner.push_layer(opacity);
    }
    fn pop_layer(&mut self) {
        self.bump();
        self.inner.pop_layer();
    }
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow) {
        self.bump();
        self.inner.draw_shadow(path, shadow);
    }
}
fn runtime(sized: bool, variant: u8) -> Runtime {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        let model = SparseGridModel::new();
        model.set_cell(
            CellAddr::new(0, 0),
            CellContent::Value(CellValue::Text("ovcell".into())),
        );
        let sheet = SheetView::new(model);
        let sheet = if sized {
            sheet.width(VIEW.width).height(VIEW.height)
        } else {
            sheet
        };
        let sheet = if variant >= 6 {
            sheet.height(10_000_000.0).min_height(10_000_000.0)
        } else {
            sheet
        };
        let parent = container().body(column().child(sheet));
        let parent = if variant == 7 {
            parent.width(200.0).height(120.0).clip_content()
        } else {
            parent
        };
        Box::new(match variant {
            1 => parent.font_family("Georgia"),
            2 => parent.font_weight(FontWeight::Bold),
            3 => parent.letter_spacing(4.0),
            4 => parent.text_transform(TextTransform::Uppercase),
            5 => parent.color(openapp_paint::Color::rgb(230, 25, 200)),
            _ => parent,
        })
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt
}
fn tick(rt: &mut Runtime, events: &[UiEvent], height: f32) -> BoundedPainter {
    let mut p = BoundedPainter::new();
    rt.tick(events, Size { height, ..VIEW }, &mut p);
    p
}
#[test]
fn unsized_sheet_in_a_column_has_viewport_bounded_paint_and_tick_time() {
    on_main(|| {
        let mut rt = runtime(false, 0);
        let start = Instant::now();
        let p = tick(&mut rt, &[], VIEW.height);
        assert!(p.count > 0, "control: sheet must paint");
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "SheetView 400x300 tick exceeded a generous two-second bound: {:?}",
            start.elapsed()
        );
    });
}
#[test]
fn sized_sheet_is_a_positive_control_for_the_operation_guard() {
    on_main(|| {
        let mut rt = runtime(true, 0);
        let p = tick(&mut rt, &[], VIEW.height);
        assert!(p.count > 0 && p.count < LIMIT);
    });
}
fn cell_key(variant: u8, editing: bool) -> PaintCacheKey {
    let mut rt = runtime(true, variant);
    tick(&mut rt, &[], VIEW.height);
    if editing {
        let pos = openapp_geo::space::Point::new(70.0, 32.0);
        assert!(
            rt.hit_chain(pos).iter().any(|e| e.type_name == "SheetView"),
            "control: click must target SheetView"
        );
        tick(
            &mut rt,
            &[
                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ],
            VIEW.height,
        );
        tick(
            &mut rt,
            &[openapp_platform::input_recipe::KeyDown {
                key: Key::F2,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()],
            VIEW.height,
        );
        assert_eq!(
            rt.grid_editor_mount_count(),
            1,
            "control: real cell editor must be mounted"
        );
    }
    let p = tick(&mut rt, &[], VIEW.height + 1.0);
    let keys: Vec<_> = p
        .inner
        .paragraph_records
        .iter()
        .filter_map(|r| r.cache_key.clone())
        .filter(|k| {
            let (t, ..) = k.paragraph_inputs_for_test();
            t == "ovcell" || t == "OVCELL"
        })
        .collect();
    assert_eq!(
        keys.len(),
        1,
        "expected exactly one committed cell or editor paragraph, editing={editing}"
    );
    keys[0].clone()
}
#[test]
fn committed_cell_inherits_font_family() {
    on_main(|| {
        let k = cell_key(1, false);
        assert_eq!(
            k.paragraph_inputs_for_test().1,
            "Georgia",
            "SheetView committed data drops inherited family"
        );
    });
}
#[test]
fn committed_cell_inherits_font_weight() {
    on_main(|| {
        assert_ne!(
            cell_key(0, false),
            cell_key(2, false),
            "SheetView committed data drops inherited weight"
        );
    });
}
#[test]
fn committed_cell_inherits_letter_spacing() {
    on_main(|| {
        assert_ne!(
            cell_key(0, false),
            cell_key(3, false),
            "SheetView committed data drops inherited letter spacing"
        );
    });
}
#[test]
fn committed_cell_is_data_and_never_transforms() {
    on_main(|| {
        assert_eq!(cell_key(4, false).paragraph_inputs_for_test().0, "ovcell");
    });
}
#[test]
fn live_cell_editor_is_data_and_never_transforms() {
    on_main(|| {
        assert_eq!(
            cell_key(4, true).paragraph_inputs_for_test().0,
            "ovcell",
            "the editor must show the same untransformed data as the committed cell"
        );
    });
}
#[test]
fn live_cell_editor_inherits_font_family() {
    on_main(|| {
        assert_eq!(cell_key(1, true).paragraph_inputs_for_test().1, "Georgia");
    });
}

#[test]
fn live_cell_editor_inherits_weight_and_spacing() {
    on_main(|| {
        assert_ne!(
            cell_key(0, true),
            cell_key(2, true),
            "editor must inherit weight"
        );
        assert_ne!(
            cell_key(0, true),
            cell_key(3, true),
            "editor must inherit letter spacing"
        );
    });
}
#[test]
fn gridlines_do_not_follow_inherited_text_ink() {
    on_main(|| {
        let lines = |variant| {
            let mut rt = runtime(true, variant);
            let p = tick(&mut rt, &[], VIEW.height);
            p.inner
                .calls
                .into_iter()
                .filter_map(|call| match call {
                    openapp_paint::test_support::PaintCall::FillRect { rect, paint }
                        if rect.size.width.min(rect.size.height) <= 1.5
                            && rect.size.width.max(rect.size.height) > 4.0 =>
                    {
                        Some((rect, format!("{paint:?}")))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let base = lines(0);
        assert!(!base.is_empty(), "control: grid must emit line primitives");
        assert_eq!(
            base,
            lines(5),
            "SheetView gridlines must read rule ink, not inherited text ink"
        );
    });
}

#[test]
fn explicitly_oversized_sheet_still_paints_only_the_visible_viewport() {
    on_main(|| {
        let mut rt = runtime(true, 6);
        let p = tick(&mut rt, &[], VIEW.height);
        assert!(
            p.count > 0 && p.count <= LIMIT,
            "explicit sizing does not permit unbounded paint"
        );
    });
}
#[test]
fn ancestor_clipping_bounds_oversized_sheet_paint() {
    on_main(|| {
        let mut rt = runtime(true, 7);
        let p = tick(&mut rt, &[], VIEW.height);
        assert!(
            p.count > 0 && p.count <= LIMIT,
            "ancestor clipping must bound SheetView work"
        );
    });
}

// Boundary perturbations identify the live six-column/ten-row viewport without
// hardcoding header-band pixels or confusing viewport with content extent.
#[test]
fn preferred_viewport_uses_exactly_six_live_columns_and_ten_live_rows() {
    on_main(|| {
        let sheet = SheetView::new(SparseGridModel::new());
        let style = openapp_style::ComputedStyle::root_default();
        let size = || {
            sheet
                .measure_context(&openapp_widget::MeasureCtx::new(
                    &style,
                    openapp_geo::LayoutDirection::Ltr,
                    1.0,
                ))
                .expect("sheet is measurable")(openapp_widget::MeasureInput::new(
                None, None,
            ))
            .size
        };
        let before = size();
        sheet.model().set_col_width(5, 180.0);
        sheet.model().set_row_height(9, 70.0);
        let resized = size();
        assert_eq!(
            resized.width - before.width,
            100.0,
            "sixth column belongs to preferred viewport"
        );
        // The default row is the stock sheet row (the cells' content size ×
        // the density).
        assert_eq!(
            resized.height - before.height,
            70.0 - openapp_widgets_testkit::stock_small_row(),
            "tenth row belongs to preferred viewport"
        );
        sheet.model().set_col_width(6, 480.0);
        sheet.model().set_row_height(10, 420.0);
        assert_eq!(
            size(),
            resized,
            "later tracks change content extent, not preferred viewport"
        );
    });
}

struct ChangingSheetClip {
    clip: Signal<Option<openapp_widget::ChildClip>>,
    child: Option<Box<dyn Widget>>,
    child_id: Option<openapp_geo::WidgetId>,
}
impl openapp_widget::Renderable for ChangingSheetClip {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ChangingSheetClip {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ChangingSheetClip"
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().clip(self.clip.clone())
    }
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        out.extend(self.child_id);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if let Some(child) = self.child.take() {
            self.child_id = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        Some(openapp_widget::StructuralPlacement::new(
            self.child_id
                .into_iter()
                .map(|id| {
                    openapp_widget::StructuralChildPlacement::new(
                        id,
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            0.0, 0.0, VIEW.width, 1000.0,
                        ),
                    )
                })
                .collect(),
        ))
    }
}
#[test]
fn changing_ancestor_clip_rewindows_a_sheet_with_unchanged_bounds() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let narrow = Some(openapp_widget::ChildClip::square(
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 70.0),
        ));
        let wide = Some(openapp_widget::ChildClip::square(
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 250.0),
        ));
        let clip = Signal::new(narrow);
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| -> Box<dyn Widget> {
            let model = SparseGridModel::new();
            for (row, text) in [(0, "near"), (8, "far")] {
                model.set_cell(
                    CellAddr::new(row, 0),
                    CellContent::Value(CellValue::Text(text.into())),
                );
            }
            Box::new(ChangingSheetClip {
                clip: clip.clone(),
                child: Some(Box::new(SheetView::new(model))),
                child_id: None,
            })
        });
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        let texts = |p: &BoundedPainter| {
            p.inner
                .paragraph_records
                .iter()
                .filter_map(|r| r.cache_key.as_ref())
                .map(|k| k.paragraph_inputs_for_test().0.to_string())
                .collect::<Vec<_>>()
        };
        let first = texts(&tick(&mut rt, &[], VIEW.height));
        assert!(
            first.iter().any(|s| s == "near"),
            "control: visible data paints"
        );
        assert!(
            !first.iter().any(|s| s == "far"),
            "clipped cells must not be shaped or painted"
        );
        let snapshot = |rt: &Runtime| {
            let mut bounds = rt.bounds_snapshot_for_test();
            bounds.sort_by_key(|(id, _)| id.raw().get());
            bounds
        };
        let bounds = snapshot(&rt);
        clip.set(wide);
        let expanded = texts(&tick(&mut rt, &[], VIEW.height));
        assert!(
            expanded.iter().any(|s| s == "far"),
            "clip expansion must reprepare even when sheet bounds stay fixed"
        );
        assert_eq!(snapshot(&rt), bounds);
        clip.set(narrow);
        let shrunk = texts(&tick(&mut rt, &[], VIEW.height));
        assert!(shrunk.iter().any(|s| s == "near"));
        assert!(
            !shrunk.iter().any(|s| s == "far"),
            "clip shrink must discard formerly visible rows"
        );
        assert_eq!(snapshot(&rt), bounds);
    });
}
