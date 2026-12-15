// Existing RichDocArea accessibility implementation.
use super::*;

/// RichDocArea's caret face for the testkit's `EditorProbe`: its
/// caret is a document caret (`doc_caret`); it has no single `Caret`, no
/// field paragraph and no installable caret.
#[cfg(any(test, feature = "__test-support"))]
impl crate::editor::probe::EditorProbeTarget for RichDocArea {
    fn probe_install_spell_store(&self, store: Rc<RefCell<dyn openapp_text::SpellCheckStore>>) {
        self.spell.install_store(store);
    }
    fn probe_spell_spans(&self) -> Vec<openapp_text::MisspelledSpan> {
        self.spell.spans()
    }
    fn probe_spell_pass(
        &self,
        provider: std::sync::Arc<dyn openapp_text::SpellCheckProvider + Send + Sync>,
        locale: &openapp_geo::Locale,
    ) {
        self.spell.scan_blocking(provider.as_ref(), locale);
    }
    fn probe_spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>> {
        self.edit_document().spell_damage(before, after)
    }
    fn probe_editor_name(&self) -> &'static str {
        "RichDocArea"
    }

    fn probe_caret(&self) -> Option<openapp_text::Caret> {
        crate::editor::probe::not_this_editors_op(
            self.probe_editor_name(),
            "caret (a document caret: doc_caret)",
        )
    }

    fn probe_doc_caret(&self) -> DocCaret {
        self.session.body_caret().at
    }

    fn probe_install_caret(&self, _caret: openapp_text::Caret) {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "install_caret")
    }

    fn probe_paragraph(&self) -> Option<std::sync::Arc<openapp_text::LaidOutParagraph>> {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "paragraph")
    }

    fn probe_caret_local_rect(&self) -> Option<Rect<Local>> {
        self.edit_document().caret_local_rect()
    }

    fn probe_caret_height(&self) -> f32 {
        crate::editor::probe::not_this_editors_op(self.probe_editor_name(), "caret_height")
    }

    fn probe_move_caret_down_with_layout(
        &self,
        _para: &openapp_text::LaidOutParagraph,
        _text: &str,
        _pos: usize,
    ) -> usize {
        crate::editor::probe::not_this_editors_op(
            self.probe_editor_name(),
            "move_caret_down_with_layout (not an area op)",
        )
    }
}
impl RichDocArea {
    /// Describe the authoritative currently published body OR active-cell
    /// stream. Grid text stays in its existing subtree; no duplicate text tree.
    pub(super) fn text_heading_groups(
        &self,
        content: &openapp_a11y::AxTextContent,
    ) -> Vec<openapp_a11y::AxTextHeading> {
        self.session.track();
        let model = self.model.borrow();
        let mut groups = Vec::new();
        match self.session.edit_state().selection.caret {
            openapp_text::DocAddress::Document { .. } | openapp_text::DocAddress::Region { .. } => {
                let published = self.ax_published_runs.borrow();
                if published.len() != model.block_count()
                    || published.iter().map(Vec::len).sum::<usize>() != content.runs.len()
                {
                    return groups;
                }
                let mut first = 0;
                for (block, spans) in published.iter().enumerate() {
                    let end = first + spans.len();
                    if let Some(level) = model
                        .block(block)
                        .as_paragraph()
                        .and_then(|p| p.effective_props().heading)
                    {
                        if first < end {
                            groups.push(openapp_a11y::AxTextHeading::new(
                                openapp_widget::ax_key(&("heading-body", model.block(block).id())),
                                usize::from(level.level()),
                                first..end,
                            ));
                        }
                    }
                    first = end;
                }
            }
            address @ openapp_text::DocAddress::Cell { .. } => {
                let Some(openapp_text::ResolvedDocAddress::Cell { caret, .. }) =
                    model.resolve_address(address)
                else {
                    return groups;
                };
                let Some(table) = model.block(caret.block).as_table() else {
                    return groups;
                };
                let cell = table.cell_or_default(caret.row, caret.col);
                let map = self.preedit.snapshot().and_then(|(marked, _)| {
                    let selected = self.session.edit_state().selection;
                    let anchor = selected
                        .anchor
                        .and_then(|address| model.resolve_address(address))
                        .and_then(|resolved| match resolved {
                            openapp_text::ResolvedDocAddress::Cell { caret: anchor, .. }
                                if anchor.block == caret.block
                                    && anchor.row == caret.row
                                    && anchor.col == caret.col =>
                            {
                                Some(anchor.pos.0)
                            }
                            _ => None,
                        })
                        .unwrap_or(caret.pos.0);
                    super::preedit_cache::NativePreeditByteMap::for_replacement(
                        anchor.min(caret.pos.0)..anchor.max(caret.pos.0),
                        marked.len(),
                        cell.flat_text().len(),
                    )
                });
                let published = self.ax_published_cell_runs.borrow();
                if published.len() != content.runs.len() {
                    return groups;
                }
                let mut flat = 0;
                let mut first = 0;
                for (index, paragraph) in cell.paras.iter().enumerate() {
                    let end_byte = flat
                        + paragraph.text.as_str().len()
                        + usize::from(index + 1 < cell.paras.len());
                    let current_end = map
                        .and_then(|map| map.current_byte(end_byte))
                        .unwrap_or(end_byte);
                    let current_start = map.and_then(|map| map.current_byte(flat)).unwrap_or(flat);
                    let mut end = first;
                    while end < published.len()
                        && (published[end].range.0 < current_end
                            || (current_start == current_end
                                && published[end].range.0 == current_start))
                    {
                        end += 1;
                    }
                    if let Some(level) = paragraph.effective_props().heading {
                        if first < end {
                            groups.push(openapp_a11y::AxTextHeading::new(
                                openapp_widget::ax_key(&(
                                    "heading-cell",
                                    model.block(caret.block).id(),
                                    table.row_id(caret.row),
                                    table.col_id(caret.col),
                                    flat,
                                )),
                                usize::from(level.level()),
                                first..end,
                            ));
                        }
                    }
                    first = end;
                    flat = end_byte;
                }
            }
        }
        groups
    }

    /// Model bytes behind the body AX runs. Tables stay in the grid subtree;
    /// their body contribution is only the inter-block join.
    pub(super) fn ax_model_text(model: &openapp_text::RichDocModel, block: usize) -> String {
        let mut text = model
            .block(block)
            .as_paragraph()
            .map(|paragraph| paragraph.text().as_str().to_owned())
            .unwrap_or_default();
        if block + 1 < model.block_count() {
            text.push('\n');
        }
        text
    }

    /// **The accessibility run table**: per block, its runs'
    /// typed model-byte spans — the carving [`Self::accessibility_text`]
    /// PUBLISHED (the recorded table, split at the rows it read).
    /// Before a first publish, the unwrapped carving (`text_ax::line_run_spans`
    /// over the block's text + join `\n`, under its first strong character's
    /// direction, else the window's). The inbound selection inverts it.
    fn ax_run_table(&self) -> Vec<Vec<crate::text_ax::AxRunSpan>> {
        {
            let published = self.ax_published_runs.borrow();
            if !published.is_empty() {
                return published.clone();
            }
        }
        let window_rtl = self.layout_bounds.direction() == Some(openapp_geo::LayoutDirection::Rtl);
        let m = self.model.borrow_untracked();
        let count = m.block_count();
        (0..count)
            .map(|i| {
                let text = Self::ax_model_text(&m, i);
                let base_rtl = openapp_text::bidi::resolve_direction(
                    openapp_geo::LayoutDirection::Auto,
                    &text,
                    if window_rtl {
                        openapp_geo::LayoutDirection::Rtl
                    } else {
                        openapp_geo::LayoutDirection::Ltr
                    },
                ) == openapp_geo::LayoutDirection::Rtl;
                crate::text_ax::line_run_spans(&text, base_rtl)
                    .into_iter()
                    .map(|(s, e, rtl, continues_line)| crate::text_ax::AxRunSpan {
                        range: (s, e),
                        rtl,
                        continues_line,
                    })
                    .collect()
            })
            .collect()
    }

    /// Reuse the last published cell carving; before first publication use
    /// the shared unwrapped carving. Invalidated UTF-8 spans are discarded.
    fn cell_edit_run_spans(&self, text: &str) -> Vec<crate::text_ax::AxRunSpan> {
        let published = self.ax_published_cell_runs.borrow();
        if !published.is_empty()
            && published.iter().all(|span| {
                span.range.0 <= span.range.1
                    && text.is_char_boundary(span.range.0)
                    && text.is_char_boundary(span.range.1)
            })
        {
            return published.clone();
        }
        let window_rtl = self.layout_bounds.direction() == Some(openapp_geo::LayoutDirection::Rtl);
        crate::text_ax::ax_run_spans_with(text, |line| {
            openapp_text::bidi::resolve_direction(
                openapp_geo::LayoutDirection::Auto,
                line,
                if window_rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                },
            ) == openapp_geo::LayoutDirection::Rtl
        })
    }

    /// Standalone callers receive the same compound validation as runtime
    /// publication. Aggregate callers pass their already held context directly.
    pub(super) fn cell_edit_ax_text(&self) -> Option<openapp_a11y::AxTextContent> {
        let handle = self.handle();
        let wrap = self
            .layout_bounds
            .get()
            .map_or(1.0, |bounds| handle.preedit_wrap_width(bounds.size.width));
        handle.with_preedit_publication(
            wrap,
            |publication| self.cell_edit_ax_text_for(&publication),
            |content| {
                if let Some(content) = content {
                    for run in &mut content.runs {
                        run.bounds = None;
                        run.character_positions = None;
                        run.character_widths = None;
                    }
                }
            },
        )
    }

    /// The accessibility grid of the table `table` (its stable block id), from
    /// the same capture and validation the published tree uses; `None` when
    /// the id names no table of this document.
    pub fn table_accessibility(&self, table: BlockId) -> Option<openapp_a11y::AxGrid> {
        let key = {
            let model = self.model.borrow_untracked();
            let block = model
                .blocks()
                .find(|block| block.id() == table && block.as_table().is_some())?;
            openapp_widget::ax_key(&block.id())
        };
        self.read_accessibility_snapshot()
            .grids
            .into_iter()
            .find(|(id, _)| *id == key)
            .map(|(_, grid)| grid)
    }
}

impl RichDocArea {
    fn damage_story_composition(&self, ctx: &mut EventCtx<'_>) {
        if self.session.region_edit_active() {
            self.damage_region_source_edit(ctx);
        } else {
            let block = self.session.editing_table().unwrap_or_else(|| {
                self.model
                    .borrow_untracked()
                    .clamp(self.session.body_caret().at)
                    .block
            });
            self.damage_block_band(ctx, block, true);
        }
    }

    pub(super) fn apply_ime_document_event(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> EventResult {
        openapp_widget::ImeDocumentEdit::from_event(event).map_or(EventResult::Ignored, |edit| {
            self.apply_document_input(ctx, edit)
        })
    }

    pub(super) fn apply_document_input(
        &self,
        ctx: &mut EventCtx<'_>,
        edit: openapp_widget::ImeDocumentEdit<'_>,
    ) -> EventResult {
        if !matches!(edit, openapp_widget::ImeDocumentEdit::Cancel)
            && !self.edit_gate.permits_edit()
        {
            return EventResult::Ignored;
        }

        // Source deletion ends Region input. A merely unavailable current
        // geometry must retain the last true native IME owner instead.
        if self.session.region_edit_active()
            && self
                .model
                .borrow_untracked()
                .resolve_address(self.session.edit_state().selection.caret)
                .is_none()
        {
            self.preedit.cancel(&self.editor_repaint);
            return EventResult::Handled;
        }
        // Reuse the existing composition snapshot only for a pending quiet
        // request. No extra composition owner/clock is retained. Ordinary IME
        // and reference-caret reveal keep their existing paths unchanged.
        let quiet_before = self
            .explicit_reveal
            .get()
            .filter(|(_, _, address)| address.is_some());
        let composition_before = quiet_before.map(|_| self.preedit.snapshot());
        let result = match self.preedit.apply_edit(edit) {
            Some(crate::editor::DocumentPreeditEvent::Commit { text, had_preedit }) => {
                if !text.is_empty() {
                    self.apply_story_text(ctx, openapp_text::DocTextEdit::Insert(text), false);
                }
                if had_preedit {
                    self.damage_story_composition(ctx);
                }
                if !text.is_empty() || had_preedit {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            Some(crate::editor::DocumentPreeditEvent::Cancel { had_preedit }) => {
                if had_preedit {
                    self.damage_story_composition(ctx);
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            Some(crate::editor::DocumentPreeditEvent::Composition) => {
                self.damage_story_composition(ctx);
                EventResult::Handled
            }
            None => EventResult::Ignored,
        };
        if result == EventResult::Handled {
            if composition_before.is_some_and(|before| before != self.preedit.snapshot())
                && self.explicit_reveal.get() == quiet_before
            {
                self.explicit_reveal.set(None);
            }
            if let Some(bounds) = self.layout_bounds.get() {
                let _ = self
                    .handle()
                    .preedit_prepared(self.preedit_wrap_width(bounds.size.width));
            }
        }
        result
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl openapp_widget::Accessible for RichDocArea {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}
impl RichDocArea {
    pub(super) fn apply_ax_selection(
        &self,
        anchor: openapp_a11y::AxTextPosition,
        focus: openapp_a11y::AxTextPosition,
    ) {
        // The live cell text surface redirects AT actions into that exact
        // addressed story, using the same byte carving and affinity rule as
        // the body. Compatibility character-count signals are observations.
        if self.cell_edit_active() {
            let before = self.session.edit_state().selection;
            let selection = {
                let model = self.model.borrow_untracked();
                let Some(openapp_text::ResolvedDocAddress::Cell { caret, .. }) =
                    model.resolve_address(before.caret)
                else {
                    return;
                };
                let Some(table) = model.block(caret.block).as_table() else {
                    return;
                };
                let original = table.cell_or_default(caret.row, caret.col).flat_text();
                drop(model);
                let source = self
                    .cell_ax_source(&super::preedit_cache::PreeditPublication::Unavailable)
                    .filter(|source| {
                        source.block == caret.block
                            && source.addr == CellAddr::new(caret.row, caret.col)
                    });
                let text = source
                    .as_ref()
                    .map_or(original, |source| source.text.clone());
                let map = source.as_ref().and_then(|source| source.byte_map);
                let spans = self.cell_edit_run_spans(&text);
                let model = self.model.borrow_untracked();
                let address = |position| {
                    let byte = crate::text_ax::byte_of_position_in(&text, &spans, position);
                    let pos = BytePos(map.map_or(byte, |map| map.original_byte(byte)));
                    let affinity = crate::text_ax::ax_position_affinity(&text, &spans, position);
                    model.address_of(openapp_text::ResolvedDocAddress::Cell {
                        caret: caret.with_pos(pos),
                        affinity,
                    })
                };
                let (Some(a), Some(f)) = (address(anchor), address(focus)) else {
                    return;
                };
                let collapsed = crate::text_ax::byte_of_position_in(&text, &spans, anchor)
                    == crate::text_ax::byte_of_position_in(&text, &spans, focus);
                openapp_text::DocSelection::new(f).with_anchor((!collapsed).then_some(a))
            };
            self.history.borrow_mut().break_run();
            self.session.set_selection(selection);
            if self.session.edit_state().selection != before {
                crate::editor::caret::repaint(&self.editor_repaint);
            }
            return;
        }
        // Card `w5-141c`: invert the SAME carving the runs were published under
        // — a run index names one direction run of one block.
        let table = self.ax_run_table();
        // w5-141b2 — with the affinity the AT's position names: a focus at
        // its run's END that the next run of the same paragraph continues is
        // upstream (the twin of `text_ax::ax_position_affinity`).
        let caret_of = |pos: &openapp_a11y::AxTextPosition| -> (DocCaret, openapp_text::Affinity) {
            let m = self.model.borrow_untracked();
            let mut remaining = pos.run;
            let mut found = None;
            for (block, spans) in table.iter().enumerate() {
                if remaining < spans.len() {
                    found = Some((block, remaining));
                    break;
                }
                remaining -= spans.len();
            }
            let (block, run) = found.unwrap_or_else(|| {
                let block = table.len() - 1;
                (block, table[block].len().saturating_sub(1))
            });
            let seed = m.clamp(DocCaret {
                block,
                pos: BytePos(0),
            });
            let paragraph = m.paragraph(seed.block);
            let text = if seed.block == block {
                Self::ax_model_text(&m, block)
            } else {
                paragraph.text().as_str().to_owned()
            };
            // Preserve the legacy atomic-run clamp over the nearest paragraph's
            // complete logical text. This fallback is never published as a run.
            let fallback = [crate::text_ax::AxRunSpan {
                range: (0, text.len()),
                rtl: false,
                continues_line: false,
            }];
            let (spans, run) = if seed.block == block {
                (table[block].as_slice(), run)
            } else {
                (fallback.as_slice(), 0)
            };
            let local = openapp_a11y::AxTextPosition::new(run, pos.character);
            let byte =
                crate::text_ax::byte_of_position_in(&text, spans, local).min(paragraph.len().0);
            // A changed model may invalidate an old published byte boundary.
            // The shared inverse clamps it; a clamped position stands downstream.
            let valid = spans.iter().all(|span| {
                text.is_char_boundary(span.range.0) && text.is_char_boundary(span.range.1)
            });
            let affinity = if seed.block == block && valid {
                crate::text_ax::ax_position_affinity(&text, spans, local)
            } else {
                openapp_text::Affinity::Downstream
            };
            (
                DocCaret {
                    block: seed.block,
                    pos: BytePos(byte),
                },
                affinity,
            )
        };
        let (a, _) = caret_of(&anchor);
        let (f, focus_affinity) = caret_of(&focus);
        // This legacy primary action deliberately addresses the BODY stream.
        self.handle().finish_region_edit();
        self.history.borrow_mut().break_run();
        self.session.set_body_anchor((a != f).then_some(a));
        self.session
            .set_body_caret(self.placed_doc(f, focus_affinity));
        self.publish_caret_band();
        self.refresh_caret_cache();
        self.refresh_selection_cache();
        crate::editor::caret::repaint(&self.editor_repaint);
    }
}
