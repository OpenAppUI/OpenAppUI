//! S3 original native caret-count witnesses, prepared before painter retirement.
use super::rda_wave_a_story_session::mounted_cell_with_seed;
use openapp_geo::space::{Committed, Rect};
use openapp_geo::WidgetId;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_text::{RichStyle, SharedRichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{RichDocArea, RichDocAreaHandle};

type Harness = HeadlessHarness<WidgetApp>;
fn live_cell() -> (Harness, SharedRichDocModel, RichDocAreaHandle, WidgetId) {
    let (mut h, model, handle, root) =
        mounted_cell_with_seed(Some(("cell text", RichStyle::plain())), "");
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_focus(Some(root));
    h.tick_until_idle();
    assert!(
        handle.active_cell().is_some(),
        "native TEXT session is live"
    );
    assert_eq!(
        h.app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .focused_caret_visible_for_test(),
        Some(true),
        "the actual native caret blink is visible"
    );
    (h, model, handle, root)
}
fn bars(h: &mut Harness, root: WidgetId) -> Vec<Rect<Committed>> {
    let (cell, color, width) = {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .unwrap();
        let theme = rt.app_theme_for_test();
        (
            area.table_cell_rect_for_test(1, 0, 0).unwrap(),
            openapp_style::defaults::rich_doc_area(&theme).caret,
            openapp_style::defaults::caret_width(&theme),
        )
    };
    let mut painter = MockPainter::new();
    openapp_widgets_testkit::paint_frame_into(h, &mut painter);
    painter
        .calls
        .iter()
        .filter_map(|call| match call {
            PaintCall::FillRect { rect, paint }
                if paint_solid_color(paint) == Some(color)
                    && (rect.size.width - width).abs() < 0.01
                    && rect.size.height > 4.0
                    && rect.origin.x > cell.origin.x
                    && rect.origin.x < cell.origin.x + cell.size.width
                    && rect.origin.y >= cell.origin.y
                    && rect.origin.y < cell.origin.y + cell.size.height =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}
#[test]
fn collapsed_live_cell_paints_exactly_one_native_caret() {
    let (mut h, _model, _handle, root) = live_cell();
    let bars = bars(&mut h, root);
    assert_eq!(bars.len(), 1, "one prepared cell placement has one caret draw, not overlapping content and chrome draws: {bars:?}");
    let before = bars[0];
    openapp_widgets_testkit::dump(&mut h, "rda-s3-cell-collapsed").unwrap();
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::ArrowLeft,
            modifiers: Default::default(),
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
    let after = self::bars(&mut h, root);
    assert_eq!(
        after.len(),
        1,
        "native movement preserves one caret painter"
    );
    assert!(
        after[0].origin.x < before.origin.x,
        "the prepared caret follows the native cell byte, not the parked body projection"
    );
    openapp_widgets_testkit::dump(&mut h, "rda-s3-cell-left").unwrap();
}
#[test]
fn blurred_live_cell_paints_no_native_caret() {
    let (mut h, _model, handle, root) = live_cell();
    assert!(
        !bars(&mut h, root).is_empty(),
        "precondition: actual cell caret painted while focused"
    );
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_focus(None);
    h.tick_until_idle();
    assert_eq!(
        h.app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .focused_caret_visible_for_test(),
        None
    );
    assert!(
        handle.active_cell().is_some(),
        "focus loss preserves the cell editing session"
    );
    assert!(
        bars(&mut h, root).is_empty(),
        "a live but blurred cell cannot bypass the common focus rule"
    );
    openapp_widgets_testkit::dump(&mut h, "rda-s3-cell-blurred").unwrap();
}
#[test]
fn selected_live_cell_paints_no_native_caret() {
    let (mut h, _model, handle, root) = live_cell();
    handle.select_all();
    h.tick_until_idle();
    let selection = {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .unwrap();
        area.cell_text_selection_for_test()
    };
    assert_eq!(
        selection,
        Some((0, 9)),
        "precondition: the actual native cell text selection covers the story"
    );
    assert!(
        bars(&mut h, root).is_empty(),
        "a noncollapsed cell selection uses the common caret suppression rule"
    );
    assert!(
        handle.caret_rect_signal().get().is_none(),
        "the native prepared cache agrees with the suppressed bar"
    );
    openapp_widgets_testkit::dump(&mut h, "rda-s3-cell-selected").unwrap();
}
use super::rda_source;
fn cell_caret_painters(source: &str) -> usize {
    syn::parse_file(source)
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| {
            let syn::Item::Impl(item) = item else {
                return None;
            };
            let syn::Type::Path(owner) = item.self_ty.as_ref() else {
                return None;
            };
            owner.path.is_ident("RichDocArea").then_some(item.items)
        })
        .flatten()
        .filter(|item| matches!(item, syn::ImplItem::Fn(f) if f.sig.ident == "paint_cell_caret"))
        .count()
}
#[test]
fn cell_caret_content_painter_is_retired() {
    let source =
        rda_source::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/rich_doc_area.rs"))
            .unwrap();
    assert_eq!(
        cell_caret_painters(&source),
        0,
        "cell text uses the final shared editing caret layer"
    );
}
#[test]
fn caret_retirement_checks_the_actual_widget_owner() {
    assert_eq!(
        cell_caret_painters("impl RichDocArea { fn paint_cell_caret() {} }"),
        1
    );
    assert_eq!(cell_caret_painters("impl Foreign { fn paint_cell_caret() {} } // fn paint_cell_caret() {}\nconst S:&str=\"fn paint_cell_caret() {}\";"), 0);
}
