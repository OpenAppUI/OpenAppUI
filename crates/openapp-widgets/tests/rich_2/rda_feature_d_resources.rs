//! PREPARED ONLY. Existing native APIs after checked B helper intake.
use openapp_geo::LayoutDirection;
use openapp_geo::{
    space::{Local, Rect},
    Size,
};
use openapp_model::CellAddr;
use openapp_paint::{Color, Paragraph};
use openapp_text::{
    BlockLayoutKind, BytePos, DocCaret, DocLayoutIndex, DocObjectRenderer, Font, FontCollection,
    ObjectMeasureCtx, RichDocModel, RichStyle, StyledParagraphCell, TextLayoutEngine, TextStyle,
};
use std::{any::Any, cell::Cell, rc::Rc};
const TEXT: &str = "iiiiiiiiiiiiiiiiiiii";
#[derive(Clone)]
struct Provider {
    width: f32,
    calls: Rc<Cell<usize>>,
}
impl Provider {
    fn new(width: f32) -> Self {
        Self {
            width,
            calls: Rc::new(Cell::new(0)),
        }
    }
}
impl DocObjectRenderer for Provider {
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.calls.set(self.calls.get() + 1);
        Size {
            width: self.width,
            height: 22.0,
        }
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
fn style() -> TextStyle {
    TextStyle::plain(24.0, Color::rgb(0, 0, 0))
}
fn model(cell: bool, object: bool) -> RichDocModel {
    let mut model = RichDocModel::new();
    if cell {
        model.push_table(1, 1);
        let mut content = StyledParagraphCell::with_text(TEXT, RichStyle::plain());
        if object {
            content.paras[0]
                .text
                .insert_object(BytePos(0), Rc::new(7u32));
        }
        assert!(model.set_table_cell(0, CellAddr::new(0, 0), content));
    } else {
        model.insert_text(DocCaret::start(), TEXT);
        if object {
            model.insert_object(DocCaret::start(), Rc::new(7u32));
        }
    }
    model
}
fn shape(index: &DocLayoutIndex, cell: bool) -> Rc<openapp_text::LaidOutParagraph> {
    if cell {
        let BlockLayoutKind::Table(rows) = &index.entries()[0].kind else {
            panic!("actual table layout")
        };
        Rc::clone(&rows[0].cells[0].paras[0].shaped)
    } else {
        Rc::clone(index.entries()[0].shaped().unwrap())
    }
}
fn swapped_provider(cell: bool) {
    let model = model(cell, true);
    let version = model.version();
    let mut index = DocLayoutIndex::new();
    let first = Provider::new(20.0);
    let second = Provider::new(90.0);
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&first));
    assert_eq!(shape(&index, cell).placeholder_rects()[0].size.width, 20.0);
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&second));
    assert_eq!(model.version(), version);
    assert_eq!(
        shape(&index, cell).placeholder_rects()[0].size.width,
        90.0,
        "same native source must use the newly supplied actual renderer"
    );
    assert_eq!(second.calls.get(), 1);
}
#[test]
fn body_renderer_swap_reprepares_actual_native_placeholder_without_model_edit() {
    swapped_provider(false);
}
#[test]
fn cell_renderer_swap_reprepares_actual_native_placeholder_without_model_edit() {
    swapped_provider(true);
}
#[test]
fn provisional_renderer_swap_reprepares_actual_native_placeholder_without_committed_sync() {
    let model = model(false, true);
    let source = model.paragraph(0);
    let mut index = DocLayoutIndex::new();
    let first = Provider::new(20.0);
    let second = Provider::new(90.0);
    let a = index.layout_provisional_paragraph_with_objects(
        source.text(),
        source.props(),
        &style(),
        600.0,
        Some(&first),
    );
    assert_eq!(a.placeholder_rects()[0].size.width, 20.0);
    let b = index.layout_provisional_paragraph_with_objects(
        source.text(),
        source.props(),
        &style(),
        600.0,
        Some(&second),
    );
    assert_eq!(
        b.placeholder_rects()[0].size.width,
        90.0,
        "provisional resource refresh is independently public"
    );
    assert_eq!(second.calls.get(), 1);
}
#[test]
fn unchanged_actual_provider_preserves_one_measure_and_original_body_shape_rc() {
    let model = model(false, true);
    let provider = Provider::new(20.0);
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
    let a = shape(&index, false);
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
    assert!(Rc::ptr_eq(&a, &shape(&index, false)));
    assert_eq!(provider.calls.get(), 1);
}
fn install_font(candidates: &[&str]) {
    let bytes = candidates
        .iter()
        .find_map(|family| openapp_paint::test_support::fixtures::host_font_bytes(family))
        .expect("native resource witness requires an installed fixture face");
    let font = Font::from_bytes(&bytes).expect("actual native font decodes");
    let mut collection = FontCollection::new();
    collection.register_font(&font, "DResourceNative");
    assert!(openapp_text::install_font_collection(&collection));
}
fn font_style() -> TextStyle {
    style().with_font_family("DResourceNative".into())
}
fn fresh_width() -> f32 {
    TextLayoutEngine::new()
        .layout(TEXT, &font_style(), 600.0, LayoutDirection::Ltr)
        .intrinsic_size()
        .width
}
fn late_font(cell: bool) {
    install_font(&["Times New Roman", "Georgia", "Times", "Palatino"]);
    let model = model(cell, false);
    let version = model.version();
    let mut index = DocLayoutIndex::new();
    index.relayout(&model, &font_style(), 600.0);
    let before = shape(&index, cell).intrinsic_size().width;
    let generation = openapp_text::font_install_generation();
    install_font(&["Courier New", "Menlo", "Courier", "Consolas"]);
    assert!(openapp_text::font_install_generation() > generation);
    let fresh = fresh_width();
    assert!(
        (fresh - before).abs() > before.abs() * 0.05,
        "actual fresh native face must differ, not a cache oracle"
    );
    index.relayout(&model, &font_style(), 600.0);
    assert_eq!(model.version(), version);
    assert!(
        (shape(&index, cell).intrinsic_size().width - fresh).abs() < 0.001,
        "held document index must refresh the actual installed native face"
    );
}
#[test]
fn late_font_install_refreshes_held_body_shape_without_model_edit() {
    late_font(false);
}
#[test]
fn late_font_install_refreshes_held_cell_shape_without_model_edit() {
    late_font(true);
}
#[test]
fn late_font_install_refreshes_public_provisional_shape_without_committed_sync() {
    install_font(&["Times New Roman", "Georgia", "Times", "Palatino"]);
    let model = model(false, false);
    let source = model.paragraph(0);
    let mut index = DocLayoutIndex::new();
    let before = index
        .layout_provisional_paragraph(source.text(), source.props(), &font_style(), 600.0)
        .intrinsic_size()
        .width;
    install_font(&["Courier New", "Menlo", "Courier", "Consolas"]);
    let fresh = fresh_width();
    assert!(
        (fresh - before).abs() > before.abs() * 0.05,
        "actual distinct fresh face control"
    );
    let after = index
        .layout_provisional_paragraph(source.text(), source.props(), &font_style(), 600.0)
        .intrinsic_size()
        .width;
    assert!(
        (after - fresh).abs() < 0.001,
        "provisional must refresh its held native engine before shaping"
    );
}
struct EmbedProvider {
    height: f32,
    calls: Rc<Cell<usize>>,
}
impl openapp_text::DocEmbedRenderer for EmbedProvider {
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        self.calls.set(self.calls.get() + 1);
        self.height
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
#[test]
fn replacing_provider_inside_same_native_registry_reprepares_embed_without_model_edit() {
    let mut model = model(false, false);
    model.push_embed(Rc::new(7u32));
    let version = model.version();
    let mut registry = openapp_text::EmbedRendererRegistry::new();
    let first = Rc::new(Cell::new(0));
    let second = Rc::new(Cell::new(0));
    registry.set_fallback(EmbedProvider {
        height: 40.0,
        calls: first.clone(),
    });
    let mut index = DocLayoutIndex::new();
    index.relayout_with_embeds(&model, &style(), 600.0, registry.seam());
    assert_eq!(index.entries()[1].height, 40.0);
    assert_eq!(first.get(), 1);
    registry.set_fallback(EmbedProvider {
        height: 100.0,
        calls: second.clone(),
    });
    index.relayout_with_embeds(&model, &style(), 600.0, registry.seam());
    assert_eq!(model.version(), version);
    assert_eq!(
        index.entries()[1].height,
        100.0,
        "same actual registry address now resolves another provider"
    );
    assert_eq!(second.get(), 1);
}
#[test]
fn plain_provisional_call_does_not_forget_actual_committed_embed_provider_context() {
    let mut model = model(false, false);
    model.push_embed(Rc::new(7u32));
    let mut registry = openapp_text::EmbedRendererRegistry::new();
    let calls = Rc::new(Cell::new(0));
    registry.set_fallback(EmbedProvider {
        height: 40.0,
        calls: calls.clone(),
    });
    let mut index = DocLayoutIndex::new();
    index.relayout_with_embeds(&model, &style(), 600.0, registry.seam());
    let before = shape(&index, false);
    let source = model.paragraph(0);
    let provisional =
        index.layout_provisional_paragraph(source.text(), source.props(), &style(), 600.0);
    assert!(provisional.intrinsic_size().width > 0.0);
    index.relayout_with_embeds(&model, &style(), 600.0, registry.seam());
    assert_eq!(calls.get(), 1);
    assert!(Rc::ptr_eq(&before, &shape(&index, false)));
}

// PREPARATION ONLY, add AFTER earned original and approved resource-key API.
// Existing originals remain unchanged. This is not compiled or an originalRED.
#[derive(Clone)]
struct LiveProvider(Rc<Cell<f32>>);
impl DocObjectRenderer for LiveProvider {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (
            std::any::TypeId::of::<Self>(),
            u64::from(self.0.get().to_bits()),
        )
    }
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        Size {
            width: self.0.get(),
            height: 22.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(Color::rgb(20, 160, 90)),
        );
    }
}
#[test]
fn native_provider_key_change_updates_actual_backend_placeholder_without_document_edit() {
    use openapp_widget::{Styled as _, WidgetApp};
    openapp_widgets_testkit::on_main(|| {
        let shared = openapp_text::SharedRichDocModel::new(model(false, true));
        let version = shared.revision();
        let width = Rc::new(Cell::new(20.0));
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(24.0)
            .object_renderer(LiveProvider(width.clone()));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 420.0,
            height: 220.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = openapp_paint::test_support::NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        h.tick_until_idle();
        let last = || {
            probe
                .records()
                .iter()
                .rev()
                .find(|fill| fill.color == Color::rgb(20, 160, 90))
                .and_then(|fill| fill.clipped_rect())
                .expect("actual backend object fill")
        };
        assert!((last().size.width - 20.0).abs() < 0.01);
        let recorded = probe.records().len();
        openapp_widgets_testkit::dump(&mut h, "d-resources-native-provider-before").unwrap();
        width.set(90.0);
        // Height-only native resize requests real layout while text wrap/style
        // and source revision remain identical. Width change would mask staleness.
        h.resize(Size {
            width: 420.0,
            height: 221.0,
        });
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "d-resources-native-provider-after").unwrap();
        assert!(probe.records().len() > recorded);
        assert_eq!(shared.revision(), version);
        assert!(
            (last().size.width - 90.0).abs() < 0.01,
            "actual newly configured renderer must reach native backend bounds"
        );
    });
}
#[test]
fn native_late_font_install_updates_real_glyph_pixels_and_caret_without_document_edit() {
    use openapp_widget::{Styled as _, WidgetApp};
    openapp_widgets_testkit::on_main(|| {
        install_font(&["Times New Roman", "Georgia", "Times", "Palatino"]);
        let mut doc = model(false, false);
        doc.set_run_font_family(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(TEXT.len()),
            },
            Some("DResourceNative".into()),
        );
        let shared = openapp_text::SharedRichDocModel::new(doc);
        let version = shared.revision();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone()).font_size(24.0);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 420.0,
            height: 220.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        handle.set_caret(DocCaret {
            block: 0,
            pos: BytePos(TEXT.len()),
        });
        h.tick_until_idle();
        let before = handle
            .caret_rect_signal()
            .peek()
            .expect("actual native body caret");
        let fresh_before = fresh_width();
        let (physical_width, physical_height) = h.physical_size();
        let crop_bytes = physical_width as usize * physical_height.min(120) as usize * 4;
        let before_pixels = h.framebuffer_rgba()[..crop_bytes].to_vec();
        openapp_widgets_testkit::dump(&mut h, "d-resources-native-font-before").unwrap();
        install_font(&["Courier New", "Menlo", "Courier", "Consolas"]);
        let fresh_after = fresh_width();
        assert!(
            (fresh_after - fresh_before).abs() > fresh_before.abs() * 0.05,
            "actual fresh face must change native width"
        );
        h.resize(Size {
            width: 420.0,
            height: 221.0,
        });
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, "d-resources-native-font-after").unwrap();
        let after = handle
            .caret_rect_signal()
            .peek()
            .expect("actual current native body caret");
        assert_eq!(shared.revision(), version);
        assert!(
            (after.origin.x - before.origin.x - (fresh_after - fresh_before)).abs() < 0.01,
            "actual body caret must follow the newly installed native font"
        );
        assert_ne!(
            &h.framebuffer_rgba()[..crop_bytes],
            before_pixels.as_slice(),
            "same-size native glyph crop must change; resized blank tail cannot satisfy this"
        );
    });
}
#[test]
fn explicit_same_cell_provider_configuration_key_refreshes_the_native_placeholder() {
    let model = model(true, true);
    let revision = model.version();
    let width = Rc::new(Cell::new(20.0));
    let provider = LiveProvider(width.clone());
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
    assert_eq!(shape(&index, true).placeholder_rects()[0].size.width, 20.0);
    width.set(90.0);
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
    assert_eq!(shape(&index, true).placeholder_rects()[0].size.width, 90.0);
    assert_eq!(model.version(), revision);
}
#[test]
fn explicit_same_provisional_provider_configuration_key_refreshes_native_placeholder() {
    let model = model(false, true);
    let source = model.paragraph(0);
    let width = Rc::new(Cell::new(20.0));
    let provider = LiveProvider(width.clone());
    let mut index = DocLayoutIndex::new();
    let a = index.layout_provisional_paragraph_with_objects(
        source.text(),
        source.props(),
        &style(),
        600.0,
        Some(&provider),
    );
    assert_eq!(a.placeholder_rects()[0].size.width, 20.0);
    width.set(90.0);
    let b = index.layout_provisional_paragraph_with_objects(
        source.text(),
        source.props(),
        &style(),
        600.0,
        Some(&provider),
    );
    assert_eq!(b.placeholder_rects()[0].size.width, 90.0);
}
#[test]
fn pure_text_provisional_call_preserves_actual_committed_object_provider_cache() {
    let model = model(false, true);
    let provider = Provider::new(20.0);
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
    let before = shape(&index, false);
    let pure = openapp_text::StyledString::with_text(TEXT, RichStyle::plain());
    let provisional =
        index.layout_provisional_paragraph(&pure, Default::default(), &style(), 600.0);
    assert!(provisional.intrinsic_size().width > 0.0);
    index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
    assert_eq!(provider.calls.get(), 1);
    assert!(Rc::ptr_eq(&before, &shape(&index, false)));
}
#[test]
fn removing_actual_provider_switches_body_and_cell_to_fresh_native_fallback_without_edit() {
    for in_cell in [false, true] {
        let model = model(in_cell, true);
        let revision = model.version();
        let provider = Provider::new(90.0);
        let mut fresh = DocLayoutIndex::new();
        fresh.relayout(&model, &style(), 600.0);
        let fallback = shape(&fresh, in_cell).placeholder_rects()[0].size;
        assert!(
            fallback.width > 0.0 && fallback.width != 90.0,
            "actual fallback differs from configured native metrics"
        );
        let mut index = DocLayoutIndex::new();
        index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
        assert_eq!(
            shape(&index, in_cell).placeholder_rects()[0].size.width,
            90.0
        );
        index.relayout(&model, &style(), 600.0);
        assert_eq!(shape(&index, in_cell).placeholder_rects()[0].size, fallback);
        index.relayout_with_renderers(&model, &style(), 600.0, None, Some(&provider));
        assert_eq!(
            shape(&index, in_cell).placeholder_rects()[0].size.width,
            90.0
        );
        assert_eq!(provider.calls.get(), 2);
        assert_eq!(model.version(), revision);
    }
}
#[test]
fn explicit_provisional_no_renderer_replaces_previous_actual_object_measure_with_native_fallback() {
    let model = model(false, true);
    let source = model.paragraph(0);
    let provider = Provider::new(90.0);
    let mut fresh = DocLayoutIndex::new();
    let fallback = fresh
        .layout_provisional_paragraph(source.text(), source.props(), &style(), 600.0)
        .placeholder_rects()[0]
        .size;
    assert!(fallback.width > 0.0 && fallback.width != 90.0);
    let mut index = DocLayoutIndex::new();
    let a = index.layout_provisional_paragraph_with_objects(
        source.text(),
        source.props(),
        &style(),
        600.0,
        Some(&provider),
    );
    assert_eq!(a.placeholder_rects()[0].size.width, 90.0);
    let b = index.layout_provisional_paragraph_with_objects(
        source.text(),
        source.props(),
        &style(),
        600.0,
        None,
    );
    assert_eq!(b.placeholder_rects()[0].size, fallback);
}

#[derive(Clone)]
struct MutableEmbed(Rc<Cell<f32>>);
fn mutable_embed_fill(ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
    ctx.painter.fill_rect(
        bounds,
        &openapp_paint::Paint::Solid(Color::rgb(150, 30, 180)),
    );
}
impl openapp_text::DocEmbedRenderer for MutableEmbed {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (
            std::any::TypeId::of::<Self>(),
            u64::from(self.0.get().to_bits()),
        )
    }
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        self.0.get()
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        mutable_embed_fill(ctx, bounds);
    }
}
impl openapp_text::TypedDocEmbedRenderer<u32> for MutableEmbed {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (
            std::any::TypeId::of::<Self>(),
            u64::from(self.0.get().to_bits()),
        )
    }
    fn measure(&self, _: &u32, _: f32) -> f32 {
        self.0.get()
    }
    fn paint(&self, _: &u32, ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, bounds: Rect<Local>) {
        mutable_embed_fill(ctx, bounds);
    }
}
fn native_wrapped_embed(typed: bool) {
    use openapp_widget::{Styled as _, WidgetApp};
    openapp_widgets_testkit::on_main(move || {
        let mut doc = model(false, false);
        doc.push_embed(Rc::new(7_u32));
        let shared = openapp_text::SharedRichDocModel::new(doc);
        let revision = shared.revision();
        let height = Rc::new(Cell::new(40.0));
        let provider = MutableEmbed(height.clone());
        let area = openapp_widgets::rich_doc_area_shared(shared.clone()).font_size(24.0);
        let area = if typed {
            area.embed_renderer_for::<u32>(provider)
        } else {
            area.embed_renderer(provider)
        };
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 420.0,
            height: 220.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = openapp_paint::test_support::NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        h.tick_until_idle();
        let last = || {
            probe
                .records()
                .iter()
                .rev()
                .find(|fill| fill.color == Color::rgb(150, 30, 180))
                .and_then(|fill| fill.clipped_rect())
                .expect("actual native registered block fill")
        };
        assert!((last().size.height - 40.0).abs() < 0.01);
        let count = probe.records().len();
        let name = if typed { "typed" } else { "fallback" };
        openapp_widgets_testkit::dump(&mut h, &format!("d-resources-registry-{name}-before"))
            .unwrap();
        height.set(100.0);
        h.resize(Size {
            width: 420.0,
            height: 221.0,
        });
        h.tick_until_idle();
        openapp_widgets_testkit::dump(&mut h, &format!("d-resources-registry-{name}-after"))
            .unwrap();
        assert_eq!(shared.revision(), revision);
        assert!(probe.records().len() > count);
        assert!(
            (last().size.height - 100.0).abs() < 0.01,
            "real widget registry must forward the mutable child configuration"
        );
    });
}
#[test]
fn native_raw_provider_configuration_crosses_the_actual_widget_registry() {
    native_wrapped_embed(false);
}
#[test]
fn native_typed_provider_configuration_crosses_the_actual_widget_registry() {
    native_wrapped_embed(true);
}

fn composing_rig(
    mut doc: RichDocModel,
    address: openapp_text::DocAddress,
    provider: Option<LiveProvider>,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    openapp_text::SharedRichDocModel,
    openapp_widgets::RichDocAreaHandle,
) {
    use openapp_widget::{Styled as _, WidgetApp};
    let target = doc.create_bookmark("compose", address).unwrap();
    let shared = openapp_text::SharedRichDocModel::new(doc);
    let area = openapp_widgets::rich_doc_area_shared(shared.clone()).font_size(24.0);
    let area = if let Some(provider) = provider {
        area.object_renderer(provider)
    } else {
        area
    };
    let handle = area.handle();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 420.0,
        height: 220.0,
    })
    .unpainted()
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    for _ in 0..3 {
        h.tick();
    }
    let runtime = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap();
    let root = runtime.root().unwrap();
    runtime.set_focus(Some(root));
    h.tick();
    handle.go_to_reference(target).unwrap();
    h.tick_until_idle();
    h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
        preedit: "ii".into(),
        cursor: Some((0, 2)),
    });
    h.tick_until_idle();
    (h, shared, handle)
}
fn native_composition_caret(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> openapp_geo::space::Rect<openapp_geo::space::Window> {
    let runtime = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
    assert!(
        matches!(
            runtime.ime_state(),
            openapp_platform::ImeState::Composing { .. }
        ),
        "native composition must remain active"
    );
    runtime
        .focused_caret_window_rect_for_test()
        .expect("actual current composing caret")
}
#[test]
fn native_active_composition_reloads_installed_font_glyphs_and_caret_without_edit() {
    use openapp_text::StyledTextModel as _;
    openapp_widgets_testkit::on_main(|| {
        install_font(&["Times New Roman", "Georgia", "Times", "Palatino"]);
        let mut doc = model(false, false);
        doc.set_run_font_family(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(TEXT.len()),
            },
            Some("DResourceNative".into()),
        );
        let address = doc
            .address_of(openapp_text::ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(TEXT.len()),
                },
                affinity: openapp_text::Affinity::Downstream,
            })
            .unwrap();
        // Match the actual mixed native input: committed alias run plus plain
        // preedit run. RichDocArea's base family is the native default.
        let mut composing_text = doc.paragraph(0).text().clone();
        let insertion = BytePos(TEXT.len());
        composing_text.replace_styled(insertion..insertion, "ii", RichStyle::plain());
        let (mut h, shared, handle) = composing_rig(doc, address, None);
        let revision = shared.revision();
        let state = handle.edit_state();
        let reported_scale = openapp_style::AccessibilityPreferences::signal()
            .get()
            .text_scale;
        let scale = if reported_scale.is_finite() && reported_scale > 0.0 {
            reported_scale
        } else {
            1.0
        };
        let mut base = style();
        let scaled_size = 24.0 * scale;
        base.font_size = if scaled_size.is_finite() && scaled_size > 0.0 {
            scaled_size
        } else {
            24.0
        };
        base.content_scale = scale;
        // Native continuous layout uses its 16px inset on both sides.
        let wrap = (h.size().width - 32.0).max(1.0);
        let fresh_composing_width = || {
            let shaped = TextLayoutEngine::new().layout_styled(
                &composing_text,
                &base,
                wrap,
                LayoutDirection::Ltr,
            );
            assert_eq!(
                shaped.line_count(),
                1,
                "actual mixed-font fixture stays on one native line"
            );
            shaped
                .caret_rect_at(BytePos(TEXT.len() + 2), openapp_text::Affinity::Downstream)
                .origin
                .x
        };
        let before = native_composition_caret(&h);
        let fresh_before = fresh_composing_width();
        let (physical_width, physical_height) = h.physical_size();
        let crop = physical_width as usize * physical_height.min(120) as usize * 4;
        let pixels = h.framebuffer_rgba()[..crop].to_vec();
        openapp_widgets_testkit::dump(&mut h, "d-resources-ime-font-before").unwrap();
        install_font(&["Courier New", "Menlo", "Courier", "Consolas"]);
        let fresh_after = fresh_composing_width();
        assert!(
            (fresh_after - fresh_before).abs() > fresh_before.abs() * 0.05,
            "actual fresh native font must differ"
        );
        h.resize(Size {
            width: 420.0,
            height: 221.0,
        });
        h.tick_until_idle();
        let after = native_composition_caret(&h);
        openapp_widgets_testkit::dump(&mut h, "d-resources-ime-font-after").unwrap();
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(shared.borrow_untracked().paragraph(0).text().as_str(), TEXT);
        assert!(
            (after.origin.x - before.origin.x - (fresh_after - fresh_before)).abs() < 0.01,
            "cached composing native caret must follow the installed source font"
        );
        assert_ne!(
            &h.framebuffer_rgba()[..crop],
            pixels.as_slice(),
            "same-size native composing glyph crop changes"
        );
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "ii".into() });
        h.tick_until_idle();
        assert_eq!(
            shared.borrow_untracked().paragraph(0).text().as_str(),
            format!("{TEXT}ii")
        );
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().paragraph(0).text().as_str(), TEXT);
    });
}
fn native_composing_object(in_cell: bool) {
    openapp_widgets_testkit::on_main(move || {
        let doc = model(in_cell, true);
        let resolved = if in_cell {
            openapp_text::ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(0, 0, 0, BytePos(3)),
                affinity: openapp_text::Affinity::Downstream,
            }
        } else {
            openapp_text::ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(3),
                },
                affinity: openapp_text::Affinity::Downstream,
            }
        };
        let address = doc.address_of(resolved).unwrap();
        let width = Rc::new(Cell::new(20.0));
        let (mut h, shared, handle) =
            composing_rig(doc, address, Some(LiveProvider(width.clone())));
        let revision = shared.revision();
        let state = handle.edit_state();
        let source = shared.borrow_untracked().full_text();
        let before = native_composition_caret(&h);
        let name = if in_cell { "cell" } else { "body" };
        openapp_widgets_testkit::dump(&mut h, &format!("d-resources-ime-object-{name}-before"))
            .unwrap();
        width.set(90.0);
        h.resize(Size {
            width: 420.0,
            height: 221.0,
        });
        h.tick_until_idle();
        let after = native_composition_caret(&h);
        openapp_widgets_testkit::dump(&mut h, &format!("d-resources-ime-object-{name}-after"))
            .unwrap();
        assert_eq!(shared.revision(), revision);
        assert_eq!(handle.edit_state(), state);
        assert_eq!(shared.borrow_untracked().full_text(), source);
        assert!(
            (after.origin.x - before.origin.x - 70.0).abs() < 0.01,
            "cached native composing placeholder must use the current provider width"
        );
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "ii".into() });
        h.tick_until_idle();
        let actual = if in_cell {
            shared
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text()
        } else {
            shared
                .borrow_untracked()
                .paragraph(0)
                .text()
                .as_str()
                .to_owned()
        };
        assert_eq!(actual, format!("\u{fffc}ii{TEXT}"));
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), source);
    });
}
#[test]
fn native_body_composition_refreshes_cached_object_placeholder_without_edit() {
    native_composing_object(false);
}
#[test]
fn native_cell_composition_refreshes_cached_object_placeholder_without_edit() {
    native_composing_object(true);
}

fn paged_setup() -> openapp_text::PageSetup {
    (openapp_text::PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(460.0)
        .with_page_height(240.0)
        .with_margin_top(24.0)
        .with_margin_bottom(24.0)
        .with_margin_left(24.0)
        .with_margin_right(24.0)
        .with_column_count(1)
        .with_column_gap(20.0)
}
fn mark_resource_layout(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) {
    {
        let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
        let root = rt.root().unwrap();
        assert!(rt.arena().mark_layout_dirty_for_test(root));
        rt.mark_window_paint_dirty_for_test();
    }
    h.tick_until_idle();
}
fn focus_resource_root(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) {
    let rt = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap();
    let root = rt.root().unwrap();
    rt.set_focus(Some(root));
}
#[test]
fn paged_late_font_reflow_invalidates_warm_geometry_before_scroll_and_preserves_native_press() {
    use openapp_widget::{Styled as _, WidgetApp};
    openapp_widgets_testkit::on_main(|| {
        install_font(&["Times New Roman", "Georgia", "Times", "Palatino"]);
        let text = vec![TEXT; 60].join(" ");
        let mut doc = RichDocModel::new();
        doc.insert_text(DocCaret::start(), &text);
        doc.set_run_font_family(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(text.len()),
            },
            Some("DResourceNative".into()),
        );
        assert!(doc.set_page_setup(paged_setup()));
        let block = doc.block(0).id();
        let shared = openapp_text::SharedRichDocModel::new(doc);
        let revision = shared.revision();
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(24.0)
            .paged(true);
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 740.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        h.tick_until_idle();
        let size = h.size();
        let before = handle.page_count().unwrap();
        assert!(before > 1);
        assert_eq!(
            handle.block_rects(block).last().unwrap().page,
            Some(before - 1),
            "warm actual old page geometry"
        );
        openapp_widgets_testkit::dump(&mut h, "d-resources-paged-font-before").unwrap();
        install_font(&["Courier New", "Menlo", "Courier", "Consolas"]);
        let after = handle.page_count().unwrap();
        assert!(after > before, "actual native font changes page breaks");
        // No redraw, bounds, scroll, model or style change can mask this key gap.
        assert_eq!(h.size(), size);
        assert_eq!(shared.revision(), revision);
        assert_eq!(
            handle.block_rects(block).last().unwrap().page,
            Some(after - 1),
            "current last-page receipt must precede any new scroll/bounds key"
        );
        mark_resource_layout(&mut h);
        focus_resource_root(&mut h);
        let end = DocCaret {
            block: 0,
            pos: BytePos(text.len()),
        };
        handle.set_caret(end);
        h.tick_until_idle();
        let caret = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .focused_caret_window_rect_for_test()
            .unwrap();
        assert!(
            caret.origin.y >= 0.0 && caret.origin.y + caret.size.height <= h.size().height + 1.0,
            "actual final glyph/caret revealed"
        );
        openapp_widgets_testkit::dump(&mut h, "d-resources-paged-font-after").unwrap();
        h.click_at(openapp_geo::Point::new(
            caret.origin.x - 0.25,
            caret.origin.y + caret.size.height / 2.0,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.caret(),
            end,
            "native press on current final glyph returns its original source endpoint"
        );
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().paragraph(0).text().as_str(), text);
    });
}
#[derive(Clone)]
struct PageEmbed(Rc<Cell<f32>>);
impl openapp_text::DocEmbedRenderer for PageEmbed {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (
            std::any::TypeId::of::<Self>(),
            u64::from(self.0.get().to_bits()),
        )
    }
    fn measure(&self, _: &dyn Any, _: f32) -> f32 {
        self.0.get()
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        let last = *payload.downcast_ref::<u32>().unwrap() == 5;
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(if last {
                Color::rgb(20, 160, 90)
            } else {
                Color::rgb(150, 30, 180)
            }),
        );
    }
}
#[test]
fn paged_nested_provider_reflow_invalidates_warm_geometry_and_keeps_current_paint_press_receipt() {
    use openapp_widget::{Styled as _, WidgetApp};
    openapp_widgets_testkit::on_main(|| {
        let mut doc = model(false, false);
        assert!(doc.set_page_setup(paged_setup()));
        let mut last = None;
        for value in 0..6_u32 {
            last = Some(doc.push_embed(Rc::new(value)));
        }
        let last = last.unwrap();
        let index = doc.blocks().position(|block| block.id() == last).unwrap();
        let shared = openapp_text::SharedRichDocModel::new(doc);
        let revision = shared.revision();
        let height = Rc::new(Cell::new(40.0));
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(24.0)
            .paged(true)
            .embed_renderer(PageEmbed(height.clone()));
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 760.0,
            height: 740.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = openapp_paint::test_support::NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        h.tick_until_idle();
        let size = h.size();
        let before = handle.page_count().unwrap();
        assert!(before > 1);
        assert_eq!(
            handle.block_rects(last).last().unwrap().page,
            Some(before - 1),
            "warm actual old provider/page geometry"
        );
        openapp_widgets_testkit::dump(&mut h, "d-resources-paged-provider-before").unwrap();
        height.set(140.0);
        let after = handle.page_count().unwrap();
        assert!(after > before, "actual nested provider changes page breaks");
        assert_eq!(h.size(), size);
        assert_eq!(shared.revision(), revision);
        assert_eq!(
            handle.block_rects(last).last().unwrap().page,
            Some(after - 1),
            "current provider/page receipt before repaint or scroll"
        );
        mark_resource_layout(&mut h);
        let count = probe.records().len();
        handle.scroll_to_page(after - 1);
        h.tick_until_idle();
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .mark_window_paint_dirty_for_test();
        h.tick_until_idle();
        let rect = probe
            .records()
            .iter()
            .rev()
            .find(|fill| fill.color == Color::rgb(20, 160, 90))
            .and_then(|fill| fill.clipped_rect())
            .expect("actual newly placed last embed ink");
        assert!(probe.records().len() > count);
        assert!(
            (rect.size.height - 140.0).abs() < 0.01,
            "native current placeholder paints at measured height"
        );
        openapp_widgets_testkit::dump(&mut h, "d-resources-paged-provider-after").unwrap();
        h.click_at(openapp_geo::Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.selected_block(),
            Some(index),
            "native press selects the same original last-page embed"
        );
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().block(index).id(), last);
    });
}

// Existing native APIs: same-total-height resource reflow must recarve line fragments.
#[derive(Clone)]
struct HeightSwap(Rc<Cell<bool>>);
impl DocObjectRenderer for HeightSwap {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), u64::from(self.0.get()))
    }
    fn measure(&self, payload: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        let tall = (*payload
            .downcast_ref::<u32>()
            .expect("original object selector")
            == 0)
            == self.0.get();
        Size {
            width: 24.0,
            height: if tall { 80.0 } else { 20.0 },
        }
    }
    fn paint(&self, _: &dyn Any, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
}
#[test]
fn equal_total_height_resource_reflow_recarves_actual_native_line_fragments() {
    let mut model = RichDocModel::new();
    let id = model.push_paragraph_with_breaks(
        "\n",
        RichStyle::plain(),
        openapp_text::DocStoredParagraphBreaks::Preserve,
    );
    let _ = model.insert_object(DocCaret::start(), Rc::new(0_u32));
    let _ = model.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(4),
        },
        Rc::new(1_u32),
    );
    assert_eq!(
        model.block_count(),
        1,
        "both hard lines belong to the same original paragraph"
    );
    assert_eq!(model.paragraph(0).text().as_str(), "\u{fffc}\n\u{fffc}");
    let revision = model.version();
    let paragraph_version = model.paragraph(0).version();
    let setup = (openapp_text::PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(220.0)
        .with_page_height(70.0)
        .with_margin_top(10.0)
        .with_margin_bottom(10.0)
        .with_margin_left(10.0)
        .with_margin_right(10.0)
        .with_column_count(1)
        .with_column_gap(0.0);
    let swapped = Rc::new(Cell::new(false));
    let provider = HeightSwap(swapped.clone());
    let base = TextStyle::plain(12.0, Color::rgb(0, 0, 0));
    let mut index = DocLayoutIndex::new();
    index.relayout_with_renderers(&model, &base, setup.column_width(), None, Some(&provider));
    let before = shape(&index, false);
    assert_eq!(before.line_count(), 2, "actual native hard lines");
    assert_eq!(before.placeholder_rects()[0].size.height, 20.0);
    assert_eq!(before.placeholder_rects()[1].size.height, 80.0);
    let height_bits = index.entries()[0].height.to_bits();
    let retired_shape = Rc::downgrade(&before);
    let lines_before: Vec<_> = (0..before.line_count())
        .map(|line| before.line_box(line))
        .collect();
    let plan = |pages: &openapp_text::DocPageLayout| {
        pages
            .pages()
            .iter()
            .map(|page| {
                page.placed_slices()
                    .map(|(slice, top)| {
                        (
                            slice.block,
                            slice.first_line,
                            slice.line_count,
                            slice.column,
                            slice.height.to_bits(),
                            top.to_bits(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    let mut warm = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &base,
            &mut warm,
            setup.clone(),
            None,
            Some(&provider),
        )
        .unwrap();
    assert_eq!(
        warm.pages().len(),
        2,
        "native first line fits; second oversized line progresses once"
    );
    let old_plan = plan(&warm);
    swapped.set(true);
    index.relayout_with_renderers(&model, &base, setup.column_width(), None, Some(&provider));
    let after = shape(&index, false);
    assert_eq!(after.line_count(), 2);
    assert_eq!(after.placeholder_rects()[0].size.height, 80.0);
    assert_eq!(after.placeholder_rects()[1].size.height, 20.0);
    assert!(
        !Rc::ptr_eq(&before, &after),
        "actual common native resource sync creates the new shape"
    );
    assert_eq!(model.version(), revision);
    assert_eq!(model.block(0).id(), id);
    assert_eq!(model.paragraph(0).version(), paragraph_version);
    assert_eq!(index.entries()[0].para_version, paragraph_version);
    assert_eq!(
        index.entries()[0].height.to_bits(),
        height_bits,
        "actual total height is bit-identical"
    );
    let lines_after: Vec<_> = (0..after.line_count())
        .map(|line| after.line_box(line))
        .collect();
    assert_ne!(
        lines_before, lines_after,
        "actual native per-line geometry changes"
    );
    let mut fresh = openapp_text::DocPageLayout::new();
    index
        .prepare_pages(
            &model,
            &base,
            &mut fresh,
            setup.clone(),
            None,
            Some(&provider),
        )
        .unwrap();
    assert_ne!(
        plan(&fresh),
        old_plan,
        "native fresh carve observes the changed line heights"
    );
    assert_eq!(
        Rc::strong_count(&before),
        1,
        "pagination must not retain a retired native paragraph strongly"
    );
    drop(before);
    assert!(
        retired_shape.upgrade().is_none(),
        "retired native shape resources must release while page receipts remain"
    );
    index
        .prepare_pages(
            &model,
            &base,
            &mut warm,
            setup.clone(),
            None,
            Some(&provider),
        )
        .unwrap();
    assert_eq!(
        plan(&warm),
        plan(&fresh),
        "warm pagination must recarve same-height native resource line changes"
    );
}

// Available-API MAX witnesses for the F1a2 frame/currentness integration.
// Original24 resource cases and their source remain byte-identical above.
#[derive(Clone)]
struct NoReuseProvider(LiveProvider);
impl DocObjectRenderer for NoReuseProvider {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), u64::MAX)
    }
    fn measure(&self, payload: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
        self.0.measure(payload, ctx)
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        self.0.paint(payload, ctx, bounds)
    }
}
fn native_no_reuse_composition(in_cell: bool) {
    use openapp_widget::{Styled as _, WidgetApp};
    openapp_widgets_testkit::on_main(move || {
        let mut doc = model(in_cell, true);
        let resolved = if in_cell {
            openapp_text::ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(0, 0, 0, BytePos(3)),
                affinity: openapp_text::Affinity::Downstream,
            }
        } else {
            openapp_text::ResolvedDocAddress::Document {
                caret: DocCaret {
                    block: 0,
                    pos: BytePos(3),
                },
                affinity: openapp_text::Affinity::Downstream,
            }
        };
        let address = doc.address_of(resolved).unwrap();
        let target = doc.create_bookmark("max-compose", address).unwrap();
        let shared = openapp_text::SharedRichDocModel::new(doc);
        let source = shared.borrow_untracked().full_text();
        let revision = shared.revision();
        let width = Rc::new(Cell::new(20.0));
        let area = openapp_widgets::rich_doc_area_shared(shared.clone())
            .font_size(24.0)
            .paged(true)
            .object_renderer(NoReuseProvider(LiveProvider(width.clone())));
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 420.0,
            height: 220.0,
        })
        .unpainted()
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let probe = openapp_paint::test_support::NativeFillProbe::default();
        h.observe_native_fills(probe.clone());
        for _ in 0..3 {
            h.tick();
        }
        focus_resource_root(&mut h);
        handle.go_to_reference(target).unwrap();
        h.tick_until_idle();
        assert!(
            probe
                .records()
                .iter()
                .any(|fill| fill.color == Color::rgb(20, 160, 90)
                    && fill
                        .clipped_rect()
                        .is_some_and(|rect| (rect.size.width - 20.0).abs() < 0.01)),
            "actual native MAX provider precondition"
        );
        let state = handle.edit_state();
        let name = if in_cell { "cell" } else { "body" };
        eprintln!("F1A2_MAX_GREEN20_PASSED {name}");
        openapp_widgets_testkit::dump(&mut h, &format!("f1a2-max-ime-{name}-before")).unwrap();
        eprintln!("F1A2_MAX_START_IME {name}");
        h.dispatch_event(&openapp_platform::UiEvent::ImeComposition {
            preedit: "ii".into(),
            cursor: Some((0, 2)),
        });
        h.tick_until_idle();
        let before = native_composition_caret(&h);
        width.set(90.0);
        h.resize(Size {
            width: 420.0,
            height: 221.0,
        });
        h.tick_until_idle();
        let after = native_composition_caret(&h);
        assert_eq!(shared.revision(), revision);
        assert_eq!(shared.borrow_untracked().full_text(), source);
        assert_eq!(handle.edit_state(), state);
        openapp_widgets_testkit::dump(
            &mut h,
            if in_cell {
                "f1a2-max-ime-cell-after"
            } else {
                "f1a2-max-ime-body-after"
            },
        )
        .unwrap();
        assert!((after.origin.x-before.origin.x-70.0).abs()<0.01,"MAX no-reuse must preserve actual fresh native composition/caret without a borrow panic or lost committed entries");
        h.dispatch_event(&openapp_platform::UiEvent::ImeCommit { text: "ii".into() });
        h.tick_until_idle();
        let actual = if in_cell {
            shared
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text()
        } else {
            shared
                .borrow_untracked()
                .paragraph(0)
                .text()
                .as_str()
                .to_owned()
        };
        assert_eq!(actual, format!("\u{fffc}ii{TEXT}"));
        assert!(handle.undo());
        assert_eq!(shared.borrow_untracked().full_text(), source);
    });
}
#[test]
fn native_paged_body_composition_with_max_provider_keeps_current_geometry() {
    native_no_reuse_composition(false);
}
#[test]
fn native_paged_cell_composition_with_max_provider_keeps_current_geometry() {
    native_no_reuse_composition(true);
}
