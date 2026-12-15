//! A disposable source-byte projection shared by regional pointer and AX work.
//! This borrows original native content; it owns no edit/session/history/cache.
use super::*;
use openapp_text::{Affinity, DocAddress, DocRegion, DocSelection, RegionId, ResolvedDocAddress};

/// Disposable inputs borrowed from the ONE accepted composition owner. This
/// carries no cache, source identity, revision or preparation behavior.
pub(super) struct RegionAxPreedit {
    pub(super) paragraph: usize,
    byte_map: super::preedit_cache::NativePreeditByteMap,
    inserted: String,
    caret: usize,
    pub(super) shaped: Option<Rc<LaidOutParagraph>>,
}
impl RegionAxPreedit {
    pub(super) fn new(
        model: &RichDocModel,
        selected: DocSelection,
        preedit: &crate::editor::DocumentPreedit,
        publication: &super::preedit_cache::PreeditPublication,
    ) -> Option<Self> {
        if !preedit.composition_is_current() {
            return None;
        }
        let resolved @ ResolvedDocAddress::Region {
            region, paragraph, ..
        } = model.resolve_address(selected.caret)?
        else {
            return None;
        };
        if model.address_of(resolved) != Some(selected.caret) {
            return None;
        }
        let source = model.region(region)?.paragraphs().get(paragraph)?;
        let (inserted, cursor) = preedit.snapshot()?;
        let range = super::preedit_cache::single_paragraph_replacement(model, selected)?;
        let byte_map = super::preedit_cache::NativePreeditByteMap::for_replacement(
            range,
            inserted.len(),
            source.text().as_str().len(),
        )?;
        let caret = byte_map.marked_range().start
            + crate::editor::DocumentPreedit::caret_end(&inserted, cursor);
        let expected_length = byte_map.current_len();
        let accepted = match publication {
            super::preedit_cache::PreeditPublication::Accepted { prepared, caret } => {
                match &prepared.scope {
                    super::preedit_cache::PreparedPreeditScope::Region(scope)
                        if scope.source == region
                            && scope.paragraph == source.id()
                            && prepared.byte_map.original_range() == byte_map.original_range()
                            && prepared.byte_map.marked_range() == byte_map.marked_range()
                            && prepared.shaped.text_byte_len() == expected_length =>
                    {
                        Some((Rc::clone(&prepared.shaped), *caret))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let (shaped, caret) = accepted.map_or((None, caret), |(shape, caret)| (Some(shape), caret));
        Some(Self {
            paragraph,
            byte_map,
            inserted,
            caret,
            shaped,
        })
    }
}

pub(super) struct RegionText<'a> {
    model: &'a RichDocModel,
    source: &'a DocRegion,
    text: String,
    starts: Vec<usize>,
}
impl<'a> RegionText<'a> {
    pub(super) fn new(model: &'a RichDocModel, region: RegionId) -> Option<Self> {
        let source = model.region(region)?;
        let mut text = String::new();
        let mut starts = Vec::new();
        for paragraph in source.paragraphs() {
            if !starts.is_empty() {
                text.push('\n');
            }
            starts.push(text.len());
            text.push_str(paragraph.text().as_str());
        }
        Some(Self {
            model,
            source,
            text,
            starts,
        })
    }
    pub(super) fn text(&self) -> &str {
        &self.text
    }
    pub(super) fn unit(
        &self,
        byte: usize,
        granularity: crate::editor::selection::SelectGranularity,
    ) -> Option<(usize, usize)> {
        let ResolvedDocAddress::Region { paragraph, pos, .. } = self
            .model
            .resolve_address(self.address(byte, Affinity::Downstream)?)?
        else {
            return None;
        };
        let text = self.source.paragraphs().get(paragraph)?.text().as_str();
        let start = *self.starts.get(paragraph)?;
        let range = match granularity {
            crate::editor::selection::SelectGranularity::Word => {
                openapp_text::word_range_for_click(text, pos.0)
            }
            crate::editor::selection::SelectGranularity::Line => 0..text.len(),
            crate::editor::selection::SelectGranularity::Char => pos.0..pos.0,
        };
        Some((start + range.start, start + range.end))
    }

    pub(super) fn position(&self, address: DocAddress) -> Option<(usize, Affinity)> {
        let resolved @ ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            affinity,
        } = self.model.resolve_address(address)?
        else {
            return None;
        };
        if region != self.source.id() || self.model.address_of(resolved) != Some(address) {
            return None;
        }
        Some((self.starts.get(paragraph)? + pos.0, affinity))
    }
    pub(super) fn address(&self, byte: usize, affinity: Affinity) -> Option<DocAddress> {
        let byte = byte.min(self.text.len());
        let paragraph = self
            .starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1);
        self.model.address_of(ResolvedDocAddress::Region {
            region: self.source.id(),
            paragraph,
            pos: BytePos(byte - self.starts.get(paragraph)?),
            affinity,
        })
    }
    pub(super) fn selection(
        &self,
        current: DocSelection,
        focus: usize,
        affinity: Affinity,
        extend: bool,
    ) -> Option<DocSelection> {
        let caret = self.address(focus, affinity)?;
        let anchor = extend
            .then_some(current.anchor.unwrap_or(current.caret))
            .filter(|&at| self.position(at).is_some());
        Some(DocSelection::new(caret).with_anchor(anchor.filter(|&at| Some(at) != Some(caret))))
    }
    /// Native original paragraph ranges for this one source, computed once per
    /// paint preparation; no body-index projection or persistent selection copy.
    pub(super) fn selection_ranges(
        &self,
        selected: DocSelection,
    ) -> Option<Vec<(BlockId, std::ops::Range<usize>)>> {
        let (a, _) = self.position(selected.caret)?;
        let (b, _) = self.position(selected.anchor.unwrap_or(selected.caret))?;
        let (lo, hi) = (a.min(b), a.max(b));
        let mut ranges = Vec::new();
        for (paragraph, &start) in self.source.paragraphs().iter().zip(&self.starts) {
            let end = start + paragraph.text().as_str().len();
            let a = lo.max(start).min(end);
            let b = hi.min(end).max(start);
            if a < b {
                ranges.push((paragraph.id(), a - start..b - start));
            }
        }
        Some(ranges)
    }
    /// Capture only immutable source/selection facts. The caller drops its
    /// model/pages/provider-cell borrows BEFORE asking application metadata.
    #[cfg(test)]
    pub(super) fn ax_snapshot(&self, selected: Option<DocSelection>) -> RegionAxSnapshot {
        self.ax_snapshot_with_fields(selected, None, None)
    }
    pub(super) fn ax_snapshot_with_fields(
        &self,
        selected: Option<DocSelection>,
        fields: Option<&openapp_text::PreparedDocFields>,
        occurrence: Option<openapp_text::DocFieldOccurrence>,
    ) -> RegionAxSnapshot {
        let objects = self
            .source
            .paragraphs()
            .iter()
            .zip(&self.starts)
            .flat_map(|(paragraph, &start)| {
                paragraph
                    .text()
                    .objects()
                    .map(move |(object, pos, payload)| {
                        let address = self.address(start + pos.0, Affinity::Downstream);
                        let field = address.and_then(|address| {
                            super::field_text::FieldTextValue::from_original(
                                self.model, address, object, &payload, fields, occurrence,
                            )
                        });
                        super::field_text::ObjectTextInput {
                            byte: start + pos.0,
                            payload,
                            field,
                        }
                    })
            })
            .collect();
        let selection = selected.and_then(|selected| {
            Some((
                self.position(selected.caret)?,
                self.position(selected.anchor.unwrap_or(selected.caret))?,
            ))
        });
        RegionAxSnapshot {
            source: (*self.source).clone(),
            text: self.text.clone(),
            starts: self.starts.clone(),
            selection,
            objects,
        }
    }
    #[cfg(test)]
    pub(super) fn spans(
        &self,
        entries: Option<&[BlockLayout]>,
        window: openapp_geo::LayoutDirection,
    ) -> Vec<crate::text_ax::AxRunSpan> {
        let snapshot = self.ax_snapshot(None);
        snapshot.projected_spans(&snapshot.text, &snapshot.starts, entries, window, None)
    }
    /// Invert the exact previously published carving; oversized AT character
    /// indices retain the existing packer's clamp. Foreign addresses never
    /// become a parked body anchor.
    pub(super) fn ax_selection(
        &self,
        spans: &[crate::text_ax::AxRunSpan],
        anchor: openapp_a11y::AxTextPosition,
        focus: openapp_a11y::AxTextPosition,
    ) -> Option<DocSelection> {
        if spans.is_empty()
            || !spans.iter().all(|span| {
                span.range.0 <= span.range.1
                    && self.text.is_char_boundary(span.range.0)
                    && self.text.is_char_boundary(span.range.1)
            })
        {
            return None;
        }
        let position = |at| {
            self.address(
                crate::text_ax::byte_of_position_in(&self.text, spans, at),
                crate::text_ax::ax_position_affinity(&self.text, spans, at),
            )
        };
        let caret = position(focus)?;
        let anchor = position(anchor)?;
        Some(DocSelection::new(caret).with_anchor((anchor != caret).then_some(anchor)))
    }
}
/// One disposable AX publication receipt; never a second editable model,
/// source registry, selection owner or layout/cache. Rc payloads/native shapes
/// keep their original identity while app callbacks run outside all borrows.
pub(super) struct RegionAxSnapshot {
    pub(super) source: DocRegion,
    text: String,
    starts: Vec<usize>,
    selection: Option<((usize, Affinity), (usize, Affinity))>,
    objects: Vec<super::field_text::ObjectTextInput>,
}
impl RegionAxSnapshot {
    fn projected_spans(
        &self,
        text: &str,
        starts: &[usize],
        entries: Option<&[BlockLayout]>,
        window: openapp_geo::LayoutDirection,
        preedit: Option<&RegionAxPreedit>,
    ) -> Vec<crate::text_ax::AxRunSpan> {
        let entries = entries.filter(|entries| {
            entries.iter().all(|e| {
                self.source
                    .paragraphs()
                    .iter()
                    .any(|p| e.id == p.id() && e.para_version == p.version())
            })
        });
        let mut rows = Vec::new();
        for (index, paragraph) in self.source.paragraphs().iter().enumerate() {
            let composing = preedit.filter(|preedit| preedit.paragraph == index);
            let shape = if let Some(preedit) = composing {
                preedit.shaped.as_deref()
            } else {
                entries
                    .and_then(|entries| entries.iter().find(|entry| entry.id == paragraph.id()))
                    .and_then(|entry| entry.shaped())
                    .map(Rc::as_ref)
            };
            if let Some(shape) = shape {
                let start = starts[index];
                let len = composing.map_or(paragraph.text().as_str().len(), |preedit| {
                    preedit.byte_map.current_len()
                });
                rows.extend(
                    crate::text_ax::row_starts(shape, &text[start..start + len])
                        .into_iter()
                        .map(|byte| start + byte),
                );
            }
        }
        let spans = crate::text_ax::ax_run_spans_rows(
            text,
            |line| {
                openapp_text::bidi::resolve_direction(
                    openapp_geo::LayoutDirection::Auto,
                    line,
                    window,
                ) == openapp_geo::LayoutDirection::Rtl
            },
            &rows,
        );
        let map = preedit.and_then(|value| {
            value
                .byte_map
                .in_story(self.starts[value.paragraph], text.len())
        });
        let field_bytes: Vec<_> = self
            .objects
            .iter()
            .filter(|object| object.field.is_some())
            .filter_map(|object| map.map_or(Some(object.byte), |map| map.current_byte(object.byte)))
            .collect();
        super::field_text::isolate_field_spans(text, spans, &field_bytes)
            .expect("original fields occupy exactly one shared AX span")
    }
    /// Build semantics through the SAME character/run packer as the existing
    /// editors. The caller maps actual prepared geometry once; this disposable
    /// projection never stores a source selection or another layout cache.
    pub(super) fn ax_content(
        &self,
        entries: Option<&[BlockLayout]>,
        window: openapp_geo::LayoutDirection,
        renderer: Option<&dyn DocObjectRenderer>,
        preedit: Option<&RegionAxPreedit>,
        mut geometry: impl FnMut(
            usize,
            (usize, usize),
            &str,
            &[usize],
            bool,
        ) -> crate::text_ax::RunGeometry,
    ) -> (
        openapp_a11y::AxTextContent,
        Vec<crate::text_ax::AxRunSpan>,
        Vec<openapp_a11y::AxTextHeading>,
    ) {
        let mut composed = std::borrow::Cow::Borrowed(self.text.as_str());
        let mut starts = self.starts.clone();
        let mut objects = self.objects.clone();
        if let Some(preedit) = preedit {
            let original = preedit.byte_map.original_range();
            let prefix = self.starts[preedit.paragraph];
            composed.to_mut().replace_range(
                prefix + original.start..prefix + original.end,
                &preedit.inserted,
            );
            let map = preedit
                .byte_map
                .in_story(prefix, composed.len())
                .expect("original Region replacement is bounded by its source");
            for start in starts.iter_mut().skip(preedit.paragraph + 1) {
                *start = map
                    .current_byte(*start)
                    .expect("following original paragraph is outside replacement");
            }
            objects.retain_mut(|object| {
                if let Some(byte) = map.current_byte(object.byte) {
                    object.byte = byte;
                    true
                } else {
                    false
                }
            });
        }
        let descriptions = super::field_text::object_descriptions(&objects, renderer);
        let field_at = |byte| {
            objects
                .iter()
                .find(|object| object.byte == byte)
                .and_then(|object| object.field.as_ref())
        };
        let text = composed.as_ref();
        let spans = self.projected_spans(text, &starts, entries, window, preedit);
        let selection = if let Some(preedit) = preedit {
            self.selection.map(|_| {
                let byte = starts[preedit.paragraph] + preedit.caret;
                let at =
                    crate::text_ax::ax_caret_position(text, &spans, byte, Affinity::Downstream);
                (at, at)
            })
        } else {
            self.selection.map(|((byte, affinity), (anchor, _))| {
                (
                    crate::text_ax::ax_caret_position(text, &spans, anchor, Affinity::Downstream),
                    crate::text_ax::ax_caret_position(text, &spans, byte, affinity),
                )
            })
        };
        let mut content = crate::text_ax::line_text_content_geom(
            text,
            0,
            (0, Affinity::Downstream),
            &spans,
            |span, text, boundaries| {
                let paragraph = starts
                    .partition_point(|&start| start <= span.range.0)
                    .saturating_sub(1);
                let start = starts[paragraph];
                geometry(
                    paragraph,
                    (span.range.0 - start, span.range.1 - start),
                    text,
                    boundaries,
                    span.rtl,
                )
            },
        );
        content.selection = selection;
        for (run, span) in content.runs.iter_mut().zip(&spans) {
            let (s, e) = span.range;
            let local: Vec<_> = descriptions
                .iter()
                .filter(|(byte, _)| *byte >= s && *byte < e)
                .map(|(byte, description)| (byte - s, description.clone()))
                .collect();
            if !local.is_empty() {
                let starts = crate::text_ax::character_starts(&text[s..e]);
                (run.text, run.character_lengths) =
                    build_ax_text_with_objects(&text[s..e], &starts, &local);
            }
            // Contextual composition is always rebuilt through the SAME
            // publisher; do not splice text into an old committed row run.
            if preedit.is_some() {
                run.version = None;
            }
            if let Some(field) = field_at(s) {
                run.description = field.description.clone();
                run.activation = field.activation;
                run.version = None;
                if !field.allows_geometry() {
                    run.bounds = None;
                    run.character_positions = None;
                    run.character_widths = None;
                }
            }
        }
        let mut headings = Vec::new();
        let mut first = 0;
        for (index, paragraph) in self.source.paragraphs().iter().enumerate() {
            let end = starts.get(index + 1).copied().unwrap_or(text.len());
            let mut last = first;
            while last < spans.len()
                && (spans[last].range.0 < end
                    || (starts[index] == end && spans[last].range.0 == end))
            {
                last += 1;
            }
            if let Some(level) = paragraph.effective_props().heading {
                if first < last {
                    headings.push(openapp_a11y::AxTextHeading::new(
                        openapp_widget::ax_key(&(
                            "heading-region",
                            self.source.id(),
                            paragraph.id(),
                        )),
                        usize::from(level.level()),
                        first..last,
                    ));
                }
            }
            first = last;
        }
        (content, spans, headings)
    }
}

impl RichDocArea {
    fn region_ax_key(source: RegionId) -> u64 {
        openapp_widget::ax_key(&("native-region", source))
    }
    pub(super) fn region_for_ax_key(&self, key: u64) -> Option<RegionId> {
        if !self.presentation.get().is_paged() {
            return None;
        }
        let model = self.model.borrow_untracked();
        model
            .prepared_story_sources()
            .into_iter()
            .find(|&source| Self::region_ax_key(source) == key && model.region(source).is_some())
    }
    /// Capture every Region source BEFORE any aggregate description callback.
    pub(super) fn freeze_region_text_surfaces(
        &self,
        publication: &super::preedit_cache::PreeditPublication,
    ) -> Option<FrozenRegionSurfaces> {
        self.session.track();
        if !self.presentation.get().is_paged() {
            return None;
        }
        let bounds = self.layout_bounds.get();
        let geometry = bounds.and_then(|bounds| {
            self.handle()
                .region_geometry_for_publication(bounds, publication)
        });
        let sources = {
            let model = self.model.borrow();
            model.prepared_story_sources().into_iter().map(|source|{
            let mut label="Page region";
            'roles:for(role,default,first,odd,even)in[
                (openapp_text::PageRegionRole::Header,"Header","First-page header","Odd-page header","Even-page header"),
                (openapp_text::PageRegionRole::Footer,"Footer","First-page footer","Odd-page footer","Even-page footer")]{
                if model.page_region(role).is_some_and(|binding|binding.region==source){label=default;break;}
                for(variant,name)in[(openapp_text::PageRegionVariant::First,first),(openapp_text::PageRegionVariant::Odd,odd),(openapp_text::PageRegionVariant::Even,even)]{
                    if matches!(model.page_region_override(variant,role),openapp_text::PageRegionOverride::Bound(binding)if binding.region==source){label=name;break 'roles;}
                }
            }
            if let Some(note)=model.note_sources().into_iter().find(|note|note.region_id()==source){label=match model.note_kind(&note){Some(openapp_text::DocNoteKind::Footnote)=>"Footnote",Some(openapp_text::DocNoteKind::Endnote)=>"Endnote",None=>label};}
            (source,label)
        }).collect::<Vec<_>>()
        };
        if sources.is_empty() {
            return None;
        }
        let state = self.session.edit_state();
        let active = match state.selection.caret {
            DocAddress::Region { region, .. } => Some(region),
            _ => None,
        };
        let mut captured = Vec::with_capacity(sources.len());
        for (source, label) in sources {
            let selected = (active == Some(source)).then_some(state.selection);
            let hint = (active == Some(source))
                .then_some(state.region_occurrence)
                .flatten();
            let composing = selected.and_then(|selection| {
                let model = self.model.borrow_untracked();
                RegionAxPreedit::new(&model, selection, &self.preedit, publication)
            });
            let request = super::region_geometry::RegionAxRequest {
                bounds,
                source,
                hint,
                selected,
                preedit: composing,
            };
            let projection = self.query_core().capture_region_ax_projection(
                request,
                publication,
                geometry.clone(),
            )?;
            captured.push((source, label, projection));
        }
        Some(FrozenRegionSurfaces {
            captured,
            active,
            read_only: self.edit_gate.is_read_only(),
            disabled: !self.edit_gate.permits_input(),
        })
    }
    pub(super) fn apply_region_ax_selection(
        &self,
        source: RegionId,
        anchor: openapp_a11y::AxTextPosition,
        focus: openapp_a11y::AxTextPosition,
        ctx: &mut EventCtx<'_>,
    ) {
        // Runtime must first interpret its actual published byte packet and end
        // native composition. This callback consumes the resulting LIVE carving;
        // no Widget-side second publication or selection map is introduced.
        if !self.edit_gate.permits_input() || self.preedit.is_active() {
            return;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        let state = self.session.edit_state();
        let hint = matches!(state.selection.caret,DocAddress::Region{region,..}if region==source)
            .then_some(state.region_occurrence)
            .flatten();
        let publication = super::preedit_cache::PreeditPublication::Committed;
        let geometry = self
            .handle()
            .region_geometry_for_publication(bounds, &publication);
        let request = super::region_geometry::RegionAxRequest {
            bounds: Some(bounds),
            source,
            hint,
            selected: None,
            preedit: None,
        };
        let Some((_, spans, _, _)) =
            self.query_core()
                .region_ax_projection(request, &publication, geometry)
        else {
            return;
        };
        let selection = {
            let model = self.model.borrow_untracked();
            let Some(view) = RegionText::new(&model, source) else {
                return;
            };
            let Some(selection) = view.ax_selection(&spans, anchor, focus) else {
                return;
            };
            selection
        };
        // A current preparation failure removes geometry, not the original
        // source's logical text-selection action. Keep only an optional view
        // hint; pointer/IME admission still requires a real prepared receipt.
        let current_hint = self
            .query_core()
            .region_caret_geometry(bounds, selection.caret, hint, None)
            .map(|(_, hint)| hint)
            .or(hint);
        if !self.session.enter_region(selection.caret, current_hint) {
            return;
        }
        self.session.set_selection(selection);
        self.history.borrow_mut().break_run();
        self.pending_format.borrow_mut().take();
        gestures::retire(&self.gesture);
        self.cell_selection.set_if_changed(Selection2D::default());
        if let Some(id) = ctx.widget_id() {
            ctx.request_focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(id));
        }
        crate::editor::caret::repaint(&self.editor_repaint);
        ctx.damage_caret();
        ctx.damage_selection();
    }
}

/// Frozen inputs of THIS one compound publication only. This owns no live
/// model/index/pages/provider-cell borrow and has no persistent cache/state.
pub(super) struct FrozenRegionSurfaces {
    captured: Vec<(
        RegionId,
        &'static str,
        super::region_geometry::RegionAxProjection,
    )>,
    active: Option<RegionId>,
    read_only: bool,
    disabled: bool,
}
impl FrozenRegionSurfaces {
    pub(super) fn publish(self) -> openapp_a11y::AxTextSurfaces {
        let additional = self
            .captured
            .into_iter()
            .map(|(source, label, projection)| {
                let (content, _, headings, receipt) = projection.publish();
                let value = content.runs.iter().map(|run| run.text.as_str()).collect();
                openapp_a11y::AxTextSurface::new(
                    RichDocArea::region_ax_key(source),
                    openapp_a11y::AccessibilityNode::new(openapp_a11y::AxRole::MultilineTextField)
                        .with_name(Some(label.into()))
                        .with_value(Some(value))
                        .with_state(
                            openapp_a11y::AxState::default()
                                .with_read_only(self.read_only)
                                .with_disabled(self.disabled),
                        ),
                    content,
                )
                .with_rect(receipt.map(|(_, rect)| rect))
                .with_headings(headings)
            })
            .collect::<Vec<_>>();
        let focus = self
            .active
            .filter(|&source| {
                additional
                    .iter()
                    .any(|surface| surface.key == RichDocArea::region_ax_key(source))
            })
            .map(|source| {
                openapp_a11y::AxTextSurfaceTarget::Source(RichDocArea::region_ax_key(source))
            })
            .or_else(|| {
                self.active
                    .is_none()
                    .then_some(openapp_a11y::AxTextSurfaceTarget::Primary)
            });
        openapp_a11y::AxTextSurfaces::new(
            openapp_a11y::AccessibilityNode::new(openapp_a11y::AxRole::Group)
                .with_state(openapp_a11y::AxState::default().with_disabled(self.disabled)),
            additional,
        )
        .with_focus(focus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seed() -> (RichDocModel, RegionId) {
        let mut m = RichDocModel::new();
        m.insert_text(DocCaret::start(), "body");
        let r = m
            .create_region(vec![
                openapp_text::RegionParagraphContent::default()
                    .with_text(StyledString::with_text("aé", RichStyle::plain())),
                openapp_text::RegionParagraphContent::default()
                    .with_text(StyledString::with_text("z", RichStyle::plain())),
            ])
            .unwrap();
        (m, r)
    }
    #[test]
    fn flat_view_roundtrips_original_source_paragraphs_and_newline_boundaries() {
        let (m, r) = seed();
        let view = RegionText::new(&m, r).unwrap();
        assert_eq!(view.text(), "aé\nz");
        for byte in [0, 1, 3, 4, 5] {
            let at = view.address(byte, Affinity::Upstream).unwrap();
            assert_eq!(view.position(at), Some((byte, Affinity::Upstream)));
        }
        assert!(matches!(
            m.resolve_address(view.address(3, Affinity::Downstream).unwrap()),
            Some(ResolvedDocAddress::Region {
                paragraph: 0,
                pos: BytePos(3),
                ..
            })
        ));
        assert!(matches!(
            m.resolve_address(view.address(4, Affinity::Downstream).unwrap()),
            Some(ResolvedDocAddress::Region {
                paragraph: 1,
                pos: BytePos(0),
                ..
            })
        ));
        assert_eq!(
            view.position(
                m.address_of(ResolvedDocAddress::Document {
                    caret: DocCaret::start(),
                    affinity: Affinity::Downstream
                })
                .unwrap()
            ),
            None
        );
    }
    #[test]
    fn logical_ax_mapping_uses_native_utf8_graphemes_and_never_body_offsets() {
        let (m, r) = seed();
        let view = RegionText::new(&m, r).unwrap();
        let spans = view.spans(None, openapp_geo::LayoutDirection::Ltr);
        let byte = 4;
        let position =
            crate::text_ax::ax_caret_position(view.text(), &spans, byte, Affinity::Downstream);
        assert_eq!(
            crate::text_ax::byte_of_position_in(view.text(), &spans, position),
            byte
        );
        let body = m
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let selection = view
            .selection(DocSelection::new(body), byte, Affinity::Downstream, true)
            .unwrap();
        assert_eq!(selection.anchor, None);
        assert!(matches!(selection.caret, DocAddress::Region { .. }));
        assert_eq!(m.full_text(), "body");
    }
    #[test]
    fn source_ax_value_runs_and_selection_share_object_caption_character_packing() {
        let (mut m, r) = seed();
        let view = RegionText::new(&m, r).unwrap();
        let at = view.address(1, Affinity::Downstream).unwrap();
        drop(view);
        let (after, _) = m
            .insert_object_selection(DocSelection::new(at), Rc::new(31_u32))
            .unwrap();
        let view = RegionText::new(&m, r).unwrap();
        let selected = DocSelection::new(after.caret).with_anchor(Some(at));
        let (content, spans, _) = view.ax_snapshot(Some(selected)).ax_content(
            None,
            openapp_geo::LayoutDirection::Ltr,
            None,
            None,
            |_, _, _, _, _| crate::text_ax::RunGeometry::NONE,
        );
        assert!(content
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>()
            .contains(openapp_text::INLINE_OBJECT_AX_LABEL));
        for run in &content.runs {
            assert_eq!(
                run.character_lengths
                    .iter()
                    .map(|&n| usize::from(n))
                    .sum::<usize>(),
                run.text.len()
            );
        }
        let (anchor, focus) = content.selection.unwrap();
        assert_eq!(view.ax_selection(&spans, anchor, focus), Some(selected));
        assert_eq!(m.full_text(), "body");
        assert_eq!(
            m.region(r).unwrap().paragraphs()[0]
                .text()
                .objects()
                .count(),
            1
        );
    }
    #[test]
    fn foreign_native_selection_is_absent_from_source_ax_instead_of_mapping_body_bytes() {
        let (m, r) = seed();
        let view = RegionText::new(&m, r).unwrap();
        let body = m
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        let (content, _, _) = view.ax_snapshot(Some(DocSelection::new(body))).ax_content(
            None,
            openapp_geo::LayoutDirection::Ltr,
            None,
            None,
            |_, _, _, _, _| crate::text_ax::RunGeometry::NONE,
        );
        assert_eq!(content.selection, None);
        assert_eq!(
            content
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>(),
            "aé\nz"
        );
    }

    #[test]
    fn source_selection_ranges_keep_original_paragraph_ids_and_native_utf8_boundaries() {
        let (m, r) = seed();
        let view = RegionText::new(&m, r).unwrap();
        let a = view.address(1, Affinity::Downstream).unwrap();
        let b = view.address(5, Affinity::Downstream).unwrap();
        let expected = vec![
            (m.region(r).unwrap().paragraphs()[0].id(), 1..3),
            (m.region(r).unwrap().paragraphs()[1].id(), 0..1),
        ];
        assert_eq!(
            view.selection_ranges(DocSelection::new(b).with_anchor(Some(a))),
            Some(expected.clone())
        );
        assert_eq!(
            view.selection_ranges(DocSelection::new(a).with_anchor(Some(b))),
            Some(expected)
        );
        assert_eq!(m.full_text(), "body");
    }
    #[test]
    fn regional_selection_range_refuses_a_foreign_body_anchor_without_painting_parked_body() {
        let (m, r) = seed();
        let view = RegionText::new(&m, r).unwrap();
        let body = m
            .address_of(ResolvedDocAddress::Document {
                caret: DocCaret::start(),
                affinity: Affinity::Downstream,
            })
            .unwrap();
        assert_eq!(
            view.selection_ranges(
                DocSelection::new(view.address(1, Affinity::Downstream).unwrap())
                    .with_anchor(Some(body))
            ),
            None
        );
    }

    struct ChangingCaption {
        model: openapp_text::SharedRichDocModel,
        at: DocAddress,
        calls: Rc<Cell<usize>>,
    }
    impl DocObjectRenderer for ChangingCaption {
        fn measure(&self, _: &dyn std::any::Any, _: &openapp_text::ObjectMeasureCtx) -> Size {
            panic!("AX must not measure")
        }
        fn paint(
            &self,
            _: &dyn std::any::Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: Rect<Local>,
        ) {
            panic!("AX must not paint")
        }
        fn describe(&self, payload: &dyn std::any::Any) -> String {
            assert_eq!(payload.downcast_ref::<u32>(), Some(&31));
            self.calls.set(self.calls.get() + 1);
            self.model
                .borrow_mut()
                .edit_text(
                    DocSelection::new(self.at),
                    openapp_text::DocTextEdit::Insert("Ω"),
                )
                .unwrap();
            "original object caption".into()
        }
    }
    #[test]
    fn owned_ax_caption_callback_can_mutate_original_without_model_borrow_and_keeps_one_snapshot() {
        let (mut model, region) = seed();
        let at = RegionText::new(&model, region)
            .unwrap()
            .address(1, Affinity::Downstream)
            .unwrap();
        let payload: Rc<dyn std::any::Any> = Rc::new(31_u32);
        let (after, object) = model
            .insert_object_selection(DocSelection::new(at), Rc::clone(&payload))
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let snapshot = {
            let model = shared.borrow_untracked();
            RegionText::new(&model, region).unwrap().ax_snapshot(None)
        };
        let original = snapshot.source.paragraphs()[0]
            .text()
            .objects()
            .find(|(id, _, _)| *id == object)
            .unwrap()
            .2;
        assert!(Rc::ptr_eq(&original, &payload));
        drop(original);
        let calls = Rc::new(Cell::new(0));
        let renderer = ChangingCaption {
            model: shared.clone(),
            at: after.caret,
            calls: calls.clone(),
        };
        let (content, _, _) = snapshot.ax_content(
            None,
            openapp_geo::LayoutDirection::Ltr,
            Some(&renderer),
            None,
            |_, _, _, _, _| crate::text_ax::RunGeometry::NONE,
        );
        assert_eq!(calls.get(), 1);
        let published = content
            .runs
            .iter()
            .map(|run| run.text.as_str())
            .collect::<String>();
        assert!(published.contains("original object caption"));
        assert!(!published.contains('Ω'));
        assert!(shared
            .borrow_untracked()
            .region(region)
            .unwrap()
            .paragraphs()[0]
            .text()
            .as_str()
            .contains('Ω'));
        for run in &content.runs {
            assert_eq!(
                run.character_lengths
                    .iter()
                    .map(|&n| usize::from(n))
                    .sum::<usize>(),
                run.text.len()
            );
        }
        assert!(
            content.runs.iter().any(|run| run
                .character_lengths
                .iter()
                .any(|&len| usize::from(len) > 1)),
            "object caption retains one native character packet"
        );
    }
}
