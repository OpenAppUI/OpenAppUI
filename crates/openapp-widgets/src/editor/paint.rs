//! Prepared model-editor content in its established layer order.
use openapp_geo::space::{Committed, Point, Rect};
use openapp_text::TextModel;
use openapp_widget::PaintCtx;
use std::sync::Arc;

pub(crate) struct Content<'a> {
    pub(crate) paragraph: &'a Arc<openapp_text::LaidOutParagraph>,
    pub(crate) origin: Point<Committed>,
    pub(crate) empty: bool,
    pub(crate) find: Option<std::ops::Range<usize>>,
    pub(crate) spell: &'a crate::spell_runner::SpellRunner,
    pub(crate) ink: openapp_paint::Color,
}
pub(crate) fn paint_content<M: TextModel + 'static>(
    ctx: &mut PaintCtx<'_>,
    core: &impl super::EditorCore<M>,
    content: Content<'_>,
    decorations: impl FnOnce(&mut PaintCtx<'_>),
) {
    let Content {
        paragraph: para,
        origin,
        empty,
        find,
        spell,
        ink,
    } = content;
    let map = core.editor_cache().display_map(core.editor_model());
    if !empty {
        let range = core.editor_caret().peek().as_ref().and_then(|caret| {
            crate::selection_paint::selection_paint_range(
                &*core.editor_model().borrow_untracked(),
                caret,
                &map,
                para,
            )
        });
        if let Some(range) = range {
            // The editor-ink part's selection, else the theme's selection ink.
            let color = core.editor_ink().resolve_selection(
                openapp_style::defaults::text_selection(ctx.app_theme()),
                ctx.app_theme(),
            );
            super::paint_editing_layers(
                ctx,
                super::EditingLayer::Selection(para, range, origin, color),
            );
        }
    }
    // The editor-ink part's find band, else the theme's find ink.
    let find_ink = core.editor_ink().resolve_find_highlight(
        openapp_style::defaults::find_highlight(ctx.app_theme()),
        ctx.app_theme(),
    );
    super::paint_find_highlight(ctx, para, find, &map, origin, find_ink);
    ctx.painter.draw_paragraph_cached(
        Arc::clone(para) as Arc<dyn openapp_paint::Paragraph>,
        origin,
    );
    decorations(ctx);
    let misspelled = super::spell::display_ranges(spell.spans(), &map, para.text_byte_len());
    let error = openapp_style::defaults::error_graphic(ctx.app_theme(), ctx.app_theme().surface);
    super::paint_editing_layers(
        ctx,
        super::EditingLayer::Spelling(para, origin, &misspelled, error),
    );
    if !empty {
        let preedit = crate::preedit_underline::preedit_display_range(
            &*core.editor_model().borrow_untracked(),
            &map,
        );
        if let Some(range) = preedit {
            super::paint_editing_layers(
                ctx,
                super::EditingLayer::Preedit(para, origin, range, ink),
            );
        }
    }
}
/// Fallback uses the canonical document resolver, the same source as damage and
/// IME geometry. No local paragraph/caret reconstruction belongs in paint.
pub(crate) fn paint_caret(
    ctx: &mut PaintCtx<'_>,
    bounds: Rect<Committed>,
    caret: Option<&openapp_text::Caret>,
    focused: bool,
    ink: openapp_paint::Color,
    fallback: impl FnOnce(&PaintCtx<'_>) -> Option<Rect<Committed>>,
) {
    let Some(caret) = caret else {
        return;
    };
    if !super::caret::paints_caret(
        focused,
        caret.visible_signal().peek(),
        caret
            .peek_selection()
            .is_some_and(|range| range.start != range.end),
    ) {
        return;
    }
    if super::paint_editing_layers(
        ctx,
        super::EditingLayer::PublishedCaret(Some(ctx.widget_id()), bounds, ink),
    ) {
        return;
    }
    if let Some(rect) = fallback(ctx) {
        ctx.painter
            .fill_rect(rect, &openapp_paint::Paint::Solid(ink));
    }
}

pub(crate) fn paint_prepared_caret<M: TextModel + 'static>(
    ctx: &mut PaintCtx<'_>,
    core: &impl super::EditorCore<M>,
    bounds: Rect<Committed>,
    prepared: &super::PreparedEditor,
    owner: &openapp_widget::GeometryBounds,
    shape: crate::typography::EditorShape,
) {
    let guard = core.editor_caret().peek();
    paint_caret(
        ctx,
        bounds,
        guard.as_ref(),
        prepared.focused,
        // The editor-ink part's caret, else the text ink.
        core.editor_ink()
            .resolve_caret(prepared.computed.ink(ctx.app_theme()), ctx.app_theme()),
        |ctx| {
            let rect = super::caret::prepared_rect(
                core.editor_cache(),
                core.editor_model(),
                guard.as_ref()?,
                prepared,
                shape,
            )?;
            Some(Rect {
                origin: crate::prepared_paint::point(ctx, owner, owner.is_bound(), rect.origin),
                size: rect.size,
            })
        },
    );
}
