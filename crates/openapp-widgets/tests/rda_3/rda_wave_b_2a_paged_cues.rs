//! RDA-2a: actual mounted paged cue witnesses and continuous controls.
#![forbid(unsafe_code)]
use openapp_geo::{Size, WidgetId};
use openapp_paint::{test_support::NativeFillProbe, Color, Paint};
use openapp_platform::{headless::HeadlessHarness, Key, WindowId};
use openapp_style::{platform_bridge::force_system_theme_for_test, Theme};
use openapp_text::{BytePos, DocCaret, PageSetup, RichDocModel, RichStyle};
use openapp_widget::{HairlineStyle, Styled as _, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};
use std::{any::Any, path::PathBuf, rc::Rc};

// Content never paints these role/part colours. They can only arrive through
// selection, find or the selected-object outline in the actual native frame.
const SELECTION: Color = Color::rgb(7, 239, 121);
const FIND: Color = Color::rgb(249, 12, 187);
const OUTLINE: Color = Color::rgb(9, 37, 242);
const OBJECT: Color = Color::rgb(160, 90, 14);
fn cue_theme() -> Theme {
    let mut theme = Theme::light();
    theme.selection = SELECTION;
    theme.warning = FIND;
    theme
}

const WIN: Size = Size {
    width: 600.0,
    height: 430.0,
};
#[derive(Clone, Copy, Debug)]
enum Cue {
    Atomic,
    Cell,
    Find,
    Object,
}
impl Cue {
    fn name(self) -> &'static str {
        match self {
            Self::Atomic => "atomic",
            Self::Cell => "cell",
            Self::Find => "find",
            Self::Object => "object",
        }
    }
}
struct ProbeObject;
impl openapp_text::DocObjectRenderer for ProbeObject {
    fn measure(&self, payload: &dyn Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
        *payload.downcast_ref::<Size>().unwrap()
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(OBJECT));
    }
}
struct Rig {
    h: HeadlessHarness<WidgetApp>,
    handle: RichDocAreaHandle,
    model: openapp_text::SharedRichDocModel,
    root: WidgetId,
    probe: NativeFillProbe,
}
impl Rig {
    fn area<R>(&self, read: impl FnOnce(&RichDocArea) -> R) -> R {
        let rt = self.h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let node = arena.get(self.root).unwrap();
        read((node as &dyn Any).downcast_ref::<RichDocArea>().unwrap())
    }

    fn dump(&mut self, name: &str) {
        let base = if let Some(path) = openapp_env::var_os("OPENAPP_REFERENCE_OUTPUT") {
            PathBuf::from(path)
        } else {
            let git = std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .output()
                .unwrap();
            assert!(git.status.success());
            std::env::temp_dir()
                .join("openapp-rda-wave-b-cues")
                .join(String::from_utf8(git.stdout).unwrap().trim())
        };
        openapp_widgets_testkit::dump::dump_with_traces(&mut self.h, &base.join(name), None)
            .unwrap();
    }
    fn cell_center(&self, paged: bool) -> openapp_geo::Point {
        self.area(|area| {
            let rect = area
                .table_cell_rect_for_test(1, 0, 0)
                .expect("actual first cell measured");
            let (x, y) = if paged {
                let fragment = area.paged_block_fragments_for_test(1)[0];
                (fragment.paint_origin.x, fragment.clip_top_window)
            } else {
                let view = area.view_transform_probe_for_test(1).unwrap();
                (view.window_origin.x, view.window_origin.y)
            };
            openapp_geo::Point::new(
                x + 1.0 + rect.size.width * 0.5,
                y + 1.0 + rect.size.height * 0.5,
            )
        })
    }
}
fn build(cue: Cue, paged: bool) -> Rig {
    let mut model = RichDocModel::new();
    assert!(model.set_page_setup(
        (PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(460.0)
            .with_page_height(330.0)
            .with_margin_top(24.0)
            .with_margin_right(24.0)
            .with_margin_bottom(24.0)
            .with_margin_left(24.0)
            .with_column_count(1)
            .with_column_gap(20.0)
    ));
    match cue {
        Cue::Atomic => {
            model.push_paragraph("before", RichStyle::plain());
            model.push_rule();
            model.push_paragraph("after", RichStyle::plain());
        }
        Cue::Cell | Cue::Find => {
            model.push_paragraph("before", RichStyle::plain());
            model.insert_table_block(
                DocCaret {
                    block: 0,
                    pos: BytePos(6),
                },
                2,
                2,
            );
        }
        Cue::Object => {
            model.push_paragraph("hello", RichStyle::plain());
            model.insert_object(
                DocCaret {
                    block: 0,
                    pos: BytePos(2),
                },
                Rc::new(Size {
                    width: 44.0,
                    height: 22.0,
                }),
            );
        }
    }
    let model = openapp_text::SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model.clone())
        .paged(paged)
        .font_size(16.0)
        .object_renderer(ProbeObject)
        .block_outline_style(HairlineStyle::default().color(OUTLINE));
    let handle = area.handle();
    let probe = NativeFillProbe::default();
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(
            WidgetApp::new_once(move || WidgetApp::root(area))
                .theme(openapp_signals::Signal::new(cue_theme())),
        );
    h.observe_native_fills(probe.clone());
    for _ in 0..3 {
        h.tick();
    }
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
    Rig {
        h,
        handle,
        model,
        root,
        probe,
    }
}
struct Observation {
    rig: Rig,
    color: Color,
    since: usize,
    before: Vec<u8>,
    sample: Option<(u32, u32, [u8; 4])>,
    required_fill_point: Option<(f32, f32)>,
    caption: String,
}
impl Observation {
    fn assert_visible(mut self) {
        assert!(
            self.before.as_slice() != self.rig.h.framebuffer_rgba(),
            "{} must visibly change the actual frame",
            self.caption
        );
        if let Some((x, y, before)) = self.sample {
            let after = self.rig.h.pixel_at(x, y);
            assert_ne!(
                before, after,
                "{} ring is absent at ({x},{y})",
                self.caption
            );
            assert_eq!(
                after,
                [OUTLINE.r(), OUTLINE.g(), OUTLINE.b(), OUTLINE.a()],
                "only the typed outline part supplies this impossible content colour"
            );
        } else {
            let fills = self.rig.probe.records();
            assert!(
                fills[self.since..]
                    .iter()
                    .any(|fill| fill.color == self.color
                        && fill.clipped_rect().is_some_and(|r| r.size.width > 3.0
                            && r.size.height > 2.0
                            && self.required_fill_point.is_none_or(|(x, y)| x >= r.origin.x
                                && x < r.origin.x + r.size.width
                                && y >= r.origin.y
                                && y < r.origin.y + r.size.height))),
                "{} has no visible backend fill of the cue-only colour {:?}",
                self.caption,
                self.color
            );
        }
    }
}
fn exercise(cue: Cue, paged: bool) -> Observation {
    let mut rig = build(cue, paged);
    let caption = format!(
        "{}-{}",
        cue.name(),
        if paged { "paged" } else { "continuous" }
    );
    if matches!(cue, Cue::Find) {
        let pos = rig.cell_center(paged);
        rig.h.click_at(pos);
        {
            let h = &mut rig.h;
            for _ in 0..2 {
                h.tick();
            }
        }
        assert_eq!(
            rig.handle.active_cell(),
            Some((
                rig.handle.block_id_for_test(1),
                openapp_model::CellAddr { row: 0, col: 0 }
            ))
        );
        rig.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "needle".into(),
            }
            .build(),
        );
        {
            let h = &mut rig.h;
            for _ in 0..2 {
                h.tick();
            }
        }
        assert!(rig.model.borrow_untracked().full_text().contains("needle"));
        assert!(rig.handle.commit_cell_edit());
        {
            let h = &mut rig.h;
            for _ in 0..2 {
                h.tick();
            }
        }
    }
    let color = if matches!(cue, Cue::Find) {
        openapp_style::defaults::find_highlight(&cue_theme())
    } else {
        openapp_style::defaults::text_selection(&cue_theme())
    };
    assert!(
        !rig.probe.records().iter().any(|fill| fill.color == color),
        "fixture must not paint the cue colour before its semantic action"
    );
    let before = rig.h.framebuffer_rgba().to_vec();
    let since = rig.probe.records().len();
    let sample = if matches!(cue, Cue::Object) {
        // The outline frames the natural object box, which may begin above
        // its fragment clip. Sampling from the clipped fill top would choose
        // an antialiased edge rather than the full-width stroke centre.
        let rect = rig
            .probe
            .records()
            .iter()
            .find(|fill| fill.color == OBJECT && fill.clipped_rect().is_some())
            .map(|fill| fill.rect)
            .expect("actual object fill drawn");
        let x = (rect.origin.x + rect.size.width * 0.5) as u32;
        let y = (rect.origin.y - 2.0).max(0.0) as u32;
        Some((x, y, rig.h.pixel_at(x, y)))
    } else {
        None
    };
    // Atomic coverage must reach the actual rule row, not merely either
    // selected neighbouring paragraph. The point avoids the rule hairline.
    let required_fill_point = matches!(cue, Cue::Atomic).then(|| {
        rig.area(|area| {
            let probe = area.view_transform_probe_for_test(1).unwrap();
            (
                probe.window_origin.x + 30.0,
                probe.window_origin.y + probe.entry_height * 0.25,
            )
        })
    });
    rig.dump(&format!("{caption}-before"));
    match cue {
        Cue::Atomic => {
            rig.handle.select(
                DocCaret {
                    block: 0,
                    pos: BytePos(0),
                }..DocCaret {
                    block: 2,
                    pos: BytePos(5),
                },
            );
            assert!(rig.handle.selection().is_some());
        }
        Cue::Cell => {
            let pos = rig.cell_center(paged);
            rig.h.click_at(pos);
            {
                let h = &mut rig.h;
                for _ in 0..2 {
                    h.tick();
                }
            }
            assert_eq!(
                rig.handle.active_cell(),
                Some((
                    rig.handle.block_id_for_test(1),
                    openapp_model::CellAddr { row: 0, col: 0 }
                ))
            );
            rig.h.press_key(Key::Escape);
            {
                let h = &mut rig.h;
                for _ in 0..2 {
                    h.tick();
                }
            }
            assert_eq!(
                rig.handle.active_cell(),
                Some((
                    rig.handle.block_id_for_test(1),
                    openapp_model::CellAddr { row: 0, col: 0 }
                )),
                "Escape keeps CELL-mode target"
            );
            assert!(
                rig.area(|area| area.editing_cell_for_test().peek().is_none()),
                "CELL mode is not live TEXT editing"
            );
            // The click briefly painted a TEXT-mode wash before Escape. The
            // final native framebuffer must still contain the CELL-mode wash;
            // a historical probe fill cannot satisfy this observation.
            rig.dump(&format!("{caption}-settled-cell-mode"));
            let center = rig.cell_center(paged);
            let expected = color.over(Color::rgb(255, 255, 255));
            assert_eq!(
                rig.h.pixel_at_logical(center.x, center.y),
                [expected.r(), expected.g(), expected.b(), expected.a()],
                "the settled CELL-mode frame must show the selection wash"
            );
        }
        Cue::Find => {
            let rt = rig.h.app().runtime(WindowId::MAIN).unwrap();
            let arena = rt.arena();
            let node = arena.get(rig.root).unwrap();
            let find = node.as_findable().unwrap();
            let matches = find.find("needle", openapp_widget::FindOptions::default());
            assert_eq!(matches.len(), 1);
            find.highlight_match(matches[0].clone());
        }
        Cue::Object => {
            let rect = rig
                .probe
                .records()
                .iter()
                .find(|fill| fill.color == OBJECT)
                .and_then(|fill| fill.clipped_rect())
                .unwrap();
            rig.h.click_at(openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width * 0.5,
                rect.origin.y + rect.size.height * 0.5,
            ));
            assert_eq!(
                rig.handle.selection(),
                Some(
                    DocCaret {
                        block: 0,
                        pos: BytePos(2)
                    }..DocCaret {
                        block: 0,
                        pos: BytePos(5)
                    }
                )
            );
        }
    }
    {
        let h = &mut rig.h;
        for _ in 0..2 {
            h.tick();
        }
    }
    if matches!(cue, Cue::Find) {
        assert_eq!(
            rig.area(|area| area.find_cell_band_for_test()),
            Some((1, 0, 0, 0, 6))
        );
    }
    rig.dump(&format!("{caption}-after"));
    Observation {
        rig,
        color,
        since,
        before,
        sample,
        required_fill_point,
        caption,
    }
}
fn check(cue: Cue, paged: bool) {
    openapp_widgets_testkit::on_main(move || {
        let _theme = force_system_theme_for_test(cue_theme());
        exercise(cue, paged).assert_visible();
    });
}
#[test]
fn paged_atomic_selection_cover() {
    check(Cue::Atomic, true)
}
#[test]
fn paged_cell_mode_selection_wash() {
    check(Cue::Cell, true)
}
#[test]
fn paged_find_match_inside_cell() {
    check(Cue::Find, true)
}
#[test]
fn paged_inline_object_select_as_unit_outline() {
    check(Cue::Object, true)
}
#[test]
fn continuous_atomic_selection_control() {
    check(Cue::Atomic, false)
}
#[test]
fn continuous_cell_mode_selection_control() {
    check(Cue::Cell, false)
}
#[test]
fn continuous_find_cell_control() {
    check(Cue::Find, false)
}
#[test]
fn continuous_inline_object_control() {
    check(Cue::Object, false)
}
#[test]
fn actual_cue_reference_capture() {
    if !openapp_env::configured("OPENAPP_REFERENCE_OUTPUT") {
        return;
    }
    openapp_widgets_testkit::on_main(|| {
        let _theme = force_system_theme_for_test(cue_theme());
        for paged in [false, true] {
            for cue in [Cue::Atomic, Cue::Cell, Cue::Find, Cue::Object] {
                let _ = exercise(cue, paged);
            }
        }
    });
}

#[test]
fn paged_selected_object_outline_stays_on_its_owning_fragment() {
    openapp_widgets_testkit::on_main(|| {
        let mut model = RichDocModel::new();
        assert!(model.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(240.0)
                .with_page_height(160.0)
                .with_margin_top(20.0)
                .with_margin_right(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_column_count(2)
                .with_column_gap(16.0)
        ));
        model.push_paragraph(&"word ".repeat(100), RichStyle::plain());
        let byte = 250;
        model.insert_object(
            DocCaret {
                block: 0,
                pos: BytePos(byte),
            },
            Rc::new(Size {
                width: 44.0,
                height: 22.0,
            }),
        );
        let model = openapp_text::SharedRichDocModel::new(model);
        let area = rich_doc_area_shared(model.clone())
            .paged(true)
            .page_gap(37.0)
            .page_inset(23.0)
            .font_size(16.0)
            .object_renderer(ProbeObject)
            .block_outline_style(HairlineStyle::default().color(OUTLINE));
        let handle = area.handle();
        let probe = NativeFillProbe::default();
        let app = WidgetApp::new_once(move || WidgetApp::root(area))
            .theme(openapp_signals::Signal::new(cue_theme()));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 1100.0,
        })
        .unpainted()
        .install(app);
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        let mut rig = Rig {
            h,
            handle,
            model,
            root,
            probe,
        };
        assert!(
            rig.handle.page_count().unwrap() >= 2,
            "real continuation fragments"
        );
        let object = {
            let mut visible = Vec::new();
            for rect in rig
                .probe
                .records()
                .iter()
                .filter(|fill| fill.color == OBJECT)
                .filter_map(|fill| fill.clipped_rect())
            {
                if !visible.contains(&rect) {
                    visible.push(rect);
                }
            }
            assert_eq!(
                visible.len(),
                1,
                "one actual object fill in its owning fragment"
            );
            visible[0]
        };
        let blue = [OUTLINE.r(), OUTLINE.g(), OUTLINE.b(), OUTLINE.a()];
        assert!(!rig
            .h
            .framebuffer_rgba()
            .chunks_exact(4)
            .any(|pixel| pixel == blue.as_slice()));
        rig.dump("object-continuation-before");
        rig.handle.select(
            DocCaret {
                block: 0,
                pos: BytePos(byte),
            }..DocCaret {
                block: 0,
                pos: BytePos(byte + 3),
            },
        );
        {
            let h = &mut rig.h;
            for _ in 0..2 {
                h.tick();
            }
        }
        assert_eq!(
            rig.handle.selection(),
            Some(
                DocCaret {
                    block: 0,
                    pos: BytePos(byte)
                }..DocCaret {
                    block: 0,
                    pos: BytePos(byte + 3)
                }
            )
        );
        let frame = rig.h.framebuffer_rgba();
        assert_eq!(
            frame.len(),
            600 * 1100 * 4,
            "actual fixture raster dimensions"
        );
        let blue_pixels: Vec<_> = frame
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(index, pixel)| {
                (pixel == blue.as_slice())
                    .then_some(((index % 600) as f32 + 0.5, (index / 600) as f32 + 0.5))
            })
            .collect();
        assert!(
            !blue_pixels.is_empty(),
            "selected object has an actual visible outline"
        );
        for (x, y) in blue_pixels {
            assert!(
                x >= object.origin.x - 4.0
                    && x <= object.origin.x + object.size.width + 4.0
                    && y >= object.origin.y - 4.0
                    && y <= object.origin.y + object.size.height + 4.0,
                "ghost outline at ({x}, {y}) outside the actual object's fragment: {object:?}"
            );
        }
        rig.dump("object-continuation-after");
    });
}
