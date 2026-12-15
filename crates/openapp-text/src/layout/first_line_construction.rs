//! Native first-line layout, with source identities for tabs and embedded objects.
#![forbid(unsafe_code)]
use super::*;
use crate::native_emission::EmissionPlan;
use crate::source_projection::{ProjectionError, SlotRole, SourceProjection};
mod custom_tabs;

/// Styled items already contain the original provider's measured objects.
/// Rebuilds never call an application measurement/provider callback.
#[derive(Clone, Copy)]
pub(super) enum MeasuredInput<'a> {
    Plain(&'a str),
    Styled(&'a [StyledLayoutItem]),
}
impl MeasuredInput<'_> {
    fn matches_source(self, source: &str) -> bool {
        match self {
            Self::Plain(text) => text == source,
            Self::Styled(items) => styled_items_retained_text(items) == source,
        }
    }
    fn tab_width(self, opts: &ParagraphOptions) -> Option<f32> {
        let has_tabs = match self {
            Self::Plain(text) => text.contains('\t'),
            Self::Styled(items) => items
                .iter()
                .any(|item| matches!(item,StyledLayoutItem::Text{text,..} if text.contains('\t'))),
        };
        finite_positive_tab_width(opts.tab_width).filter(|_| has_tabs)
    }
    pub(super) fn min_content(self, engine: &TextLayoutEngine, base: &TextStyle) -> f32 {
        match self {
            Self::Plain(text) => css_min_content_width(&engine.font_collection, text, base),
            Self::Styled(items) => engine.styled_min_content(items, base),
        }
    }
}
pub(super) struct MappedBuild {
    pub(super) paragraph: skia_safe::textlayout::Paragraph,
    pub(super) source: SourceProjection,
    gaps: Vec<f32>,
    leaders: Vec<crate::TabLeader>,
}
fn build(
    engine: &TextLayoutEngine,
    input: MeasuredInput<'_>,
    base: &TextStyle,
    opts: &ParagraphOptions,
    _width: f32,
    gaps: Option<&[f32]>,
    settle: bool,
) -> Result<MappedBuild, ProjectionError> {
    let plan = EmissionPlan::Original;
    let (paragraph, source, gaps) = match (input, input.tab_width(opts)) {
        (MeasuredInput::Plain(text), None) => {
            let (paragraph, map) =
                build_skia_paragraph_core(&engine.font_collection, text, base, opts, settle, plan)?;
            (paragraph, map, Vec::new())
        }
        (MeasuredInput::Styled(items), None) => {
            let (paragraph, map) = build_styled_skia_paragraph_core(
                &engine.font_collection,
                items,
                base,
                opts,
                settle,
                plan,
            )?;
            (paragraph, map, Vec::new())
        }
        (MeasuredInput::Plain(text), Some(tw)) => {
            let TabbedParagraphBuild {
                paragraph,
                map: legacy,
                gaps,
                projection: map,
            } = build_tabbed_skia_paragraph_core(
                &engine.font_collection,
                text,
                base,
                TabBuildSettings {
                    opts,
                    tw,
                    gap_overrides: gaps,
                    settle,
                    plan,
                },
            )?;
            if legacy.is_some() {
                return Err(ProjectionError::SourceMismatch);
            }
            (paragraph, map, gaps)
        }
        (MeasuredInput::Styled(items), Some(tw)) => {
            let TabbedParagraphBuild {
                paragraph,
                map: legacy,
                gaps,
                projection: map,
            } = build_tabbed_styled_skia_paragraph_core(
                &engine.font_collection,
                items,
                base,
                TabBuildSettings {
                    opts,
                    tw,
                    gap_overrides: gaps,
                    settle,
                    plan,
                },
            )?;
            if legacy.is_some() {
                return Err(ProjectionError::SourceMismatch);
            }
            (paragraph, map, gaps)
        }
    };
    Ok(MappedBuild {
        paragraph,
        source: source.ok_or(ProjectionError::IncompleteSource)?,
        leaders: vec![crate::TabLeader::None; gaps.len()],
        gaps,
    })
}

/// Derive tab gaps from the actual native row and rectangle. Direction is
/// paragraph-level, so embedded bidi runs do not reverse the paragraph grid.
fn desired_gaps(
    built: &MappedBuild,
    tw: f32,
    rtl: bool,
    custom: Option<&custom_tabs::CustomTabs<'_>>,
) -> Result<(Vec<f32>, Vec<crate::TabLeader>), ProjectionError> {
    let slots = built
        .paragraph
        .placeholder_slots()
        .map_err(ProjectionError::NativeSlots)?;
    if slots.len() != built.source.slots().count() {
        return Err(ProjectionError::NativeSlotCountMismatch);
    }
    let lines = built.paragraph.get_line_metrics();
    let mut desired = built.gaps.clone();
    let mut leaders = vec![crate::TabLeader::None; desired.len()];
    let mut tab = 0;
    for (ordinal, _, byte, role) in built.source.slots() {
        let slot = &slots[ordinal.0];
        if slot.native_byte != byte.0 {
            return Err(ProjectionError::NativeSlotIdentityMismatch);
        }
        if role != SlotRole::TabGap {
            continue;
        }
        let gap = desired
            .get_mut(tab)
            .ok_or(ProjectionError::NativeSlotCountMismatch)?;
        tab += 1;
        // A source tab clipped by max_lines retains its original position and
        // construction gap; it has no published geometry to use as an oracle.
        let Some(placed) = slot.geometry else {
            continue;
        };
        let line = lines
            .get(placed.row)
            .ok_or(ProjectionError::NativeRowMissing)?;
        let start = if rtl {
            (line.left + line.width) as f32
        } else {
            line.left as f32
        };
        let pen = if rtl {
            start - placed.rect.right
        } else {
            placed.rect.left - start
        };
        if !pen.is_finite() {
            return Err(ProjectionError::NonFinitePlacement);
        }
        let pen = pen.max(0.0);
        if let Some(custom) = custom {
            let field = custom
                .fields
                .get(tab - 1)
                .ok_or(ProjectionError::NativeSlotCountMismatch)?;
            let (width, leader) = custom
                .ruler
                .resolve(pen, |alignment| field.anchor(alignment));
            *gap = width;
            leaders[tab - 1] = leader;
        } else {
            *gap = (next_tab_stop(pen, tw) - pen).max(0.0);
        }
        if !gap.is_finite() {
            return Err(ProjectionError::InvalidNativeWidth);
        }
    }
    if tab != desired.len() {
        return Err(ProjectionError::NativeSlotCountMismatch);
    }
    Ok((desired, leaders))
}

fn layout_candidate(
    engine: &TextLayoutEngine,
    input: MeasuredInput<'_>,
    base: &TextStyle,
    opts: &ParagraphOptions,
    width: f32,
    rtl: bool,
    custom: Option<&custom_tabs::CustomTabs<'_>>,
) -> Result<MappedBuild, ProjectionError> {
    let settle = crate::paragraph::settles_at_infinite_width(rtl, width);
    let mut candidate = build(engine, input, base, opts, width, None, settle)?;
    candidate.paragraph.layout_with_first_line_indent(
        width,
        crate::layout_types::normalized_first_line(opts.first_line),
    );
    crate::paragraph::settle_right_to_left_with_indent(
        &mut candidate.paragraph,
        settle,
        crate::layout_types::normalized_first_line(opts.first_line),
    );
    if let Some(tw) = input.tab_width(opts) {
        // Indentation changes the native row origin, while tab stops remain
        // relative to that row's logical leading edge.
        for attempt in 0..=TAB_WRAP_MAX_REBUILDS {
            let (next, leaders) = desired_gaps(&candidate, tw, rtl, custom)?;
            if next.len() == candidate.gaps.len()
                && next
                    .iter()
                    .zip(&candidate.gaps)
                    .all(|(next, current)| (next - current).abs() <= TAB_WRAP_GAP_EPSILON)
            {
                candidate.leaders = leaders;
                break;
            }
            if attempt == TAB_WRAP_MAX_REBUILDS {
                break;
            }
            candidate = build(engine, input, base, opts, width, Some(&next), settle)?;
            candidate.leaders = leaders;
            candidate.paragraph.layout_with_first_line_indent(
                width,
                crate::layout_types::normalized_first_line(opts.first_line),
            );
            crate::paragraph::settle_right_to_left_with_indent(
                &mut candidate.paragraph,
                settle,
                crate::layout_types::normalized_first_line(opts.first_line),
            );
        }
    }
    Ok(candidate)
}

/// Prepare one native owner and its original-source identities before any
/// query or recording cache exists. Rebuilds reuse already measured objects.
/// Tabs retain the existing bounded, last-layout iteration policy.
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare_candidate(
    engine: &TextLayoutEngine,
    input: MeasuredInput<'_>,
    source: String,
    base: &TextStyle,
    opts: &ParagraphOptions,
    width: f32,
    rtl: bool,
    cache_key: Option<openapp_paint::PaintCacheKey>,
    tabs: Option<&crate::ParagraphTabs>,
) -> Result<LaidOutParagraph, ProjectionError> {
    if !input.matches_source(&source) {
        return Err(ProjectionError::SourceMismatch);
    }
    let requested = width.max(0.0);
    // A capped ellipsis and explicit grapheme wrapping honor the caller's
    // budget. Only normal word overflow raises it to the min-content floor,
    // matching the plain/styled paths without native source projection.
    let keep_words_whole = requested.is_finite()
        && opts.overflow_wrap == crate::OverflowWrap::Normal
        && !(opts.ellipsis && opts.max_lines.is_some());
    let min_content = if keep_words_whole {
        input.min_content(engine, base)
    } else {
        0.0
    };
    let ordinary = if keep_words_whole {
        let floor = min_content * 1.001 + 1.0;
        if !floor.is_finite() || floor < 0.0 {
            return Err(ProjectionError::InvalidNativeWidth);
        }
        requested.max(floor)
    } else {
        requested
    };
    let empty = source.is_empty();
    let custom = tabs
        .map(|tabs| custom_tabs::CustomTabs::measure(engine, input, base, opts, &source, tabs, rtl))
        .transpose()?;
    let built = layout_candidate(engine, input, base, opts, ordinary, rtl, custom.as_ref())?;
    let leaders = custom
        .as_ref()
        .map(|tabs| tabs.leaders(&built))
        .transpose()?
        .unwrap_or_default();
    let MappedBuild {
        paragraph: native,
        source: mapping,
        ..
    } = built;
    let mut projection =
        crate::native_projection_geometry::capture_projection(&native, &source, mapping)?;
    crate::native_projection_geometry::install_tab_leaders(&mut projection, leaders);
    // These existing constructors initialize all query/recording caches empty.
    // The original source String is moved once into its existing native owner.
    let laid = match cache_key {
        Some(key) => LaidOutParagraph::__p2_3_from_skia_parts_with_cache_key(native, source, key),
        None => LaidOutParagraph::__p2_3_from_skia_parts(native, source),
    };
    laid.set_rtl_base(rtl);
    if empty {
        laid.set_empty_line_start(rtl, base.align, ordinary);
    }
    let laid = laid.with_native_projection(projection)?;
    Ok(laid)
}
