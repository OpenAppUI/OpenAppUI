//! Native input policy over the one addressed text session.
use super::*;
use openapp_text::{DocParagraphEdit, DocSelection, DocTextEdit, DocTextMove, ResolvedDocAddress};

enum Motion {
    Logical(DocTextMove),
    Vertical(bool),
    Page(bool),
}

impl RichDocArea {
    /// Text commands share one dispatch before the pointer/grid containment
    /// policy. Whole atomic selection and two-dimensional CELL mode retain
    /// their existing structural command handling.
    pub(super) fn handle_story_input(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> Option<EventResult> {
        if self.selected_atomic().is_some()
            || (self.session.editing_table().is_some() && self.session.editing_cell().is_none())
        {
            return None;
        }
        self.story_input(ctx, event)
    }

    /// Re-enter the same parser after the outer structural policy has changed
    /// or declined the selected unit/grid target.
    pub(super) fn handle_story_input_after_structure(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> EventResult {
        self.story_input(ctx, event).unwrap_or(EventResult::Ignored)
    }

    fn story_input(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> Option<EventResult> {
        // Logical text/format/history commands keep the native source even
        // under a current layout error, so Undo can recover an oversized header.
        // Pointer, spatial motion and IME use their actual prepared-view gates.
        match event {
            UiEvent::ImeCommit { .. } | UiEvent::ImeComposition { .. } => {
                Some(self.apply_ime_document_event(ctx, event))
            }
            UiEvent::KeyDown {
                key: Key::Escape, ..
            } => {
                if self.cell_edit_active() {
                    self.exit_cell_edit_to_cell_mode();
                    Some(EventResult::Handled)
                } else if self.session.has_selection() {
                    self.move_story(Motion::Logical(DocTextMove::Forward), false);
                    Some(EventResult::Handled)
                } else {
                    Some(EventResult::Ignored)
                }
            }
            UiEvent::TextInput { text } if !text.is_empty() => {
                Some(self.apply_story_text(ctx, DocTextEdit::Insert(text), true))
            }
            UiEvent::KeyDown {
                key: Key::Character(key),
                modifiers,
                ..
            } if modifiers.is_accelerator_chord(crate::editor::caret_edit::nav_platform()) => {
                let list = match (key.as_str(), modifiers.shift) {
                    ("8" | "*", true) => Some(ListStyle::Bullet),
                    ("7" | "&", true) => Some(ListStyle::Numbered),
                    _ => None,
                };
                if let Some(style) = list {
                    return Some(
                        self.apply_story_paragraphs(ctx, DocParagraphEdit::ToggleList(style)),
                    );
                }
                let handle = self.handle();
                use openapp_platform::EditCommand as E; // U5-3: the one edit-command table (heat 1 lane A, RDA lease rule 2).
                let accepted = match E::from_key(
                    &Key::Character(key.clone()),
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) {
                    Some(E::Copy) => handle.copy(),
                    Some(E::Cut) => handle.cut(),
                    Some(E::Paste) => handle.paste(),
                    Some(E::SelectAll) => {
                        handle.select_all();
                        true
                    }
                    Some(E::Undo) => handle.undo(),
                    Some(E::Redo) => handle.redo(),
                    None => return None,
                };
                Some(if accepted {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                })
            }
            UiEvent::KeyDown { key, modifiers, .. }
                if matches!(key, Key::ArrowLeft | Key::ArrowRight)
                    && crate::editor::caret_edit::word_nav_chord(
                        *modifiers,
                        crate::editor::caret_edit::nav_platform(),
                    ) =>
            {
                let motion = if matches!(key, Key::ArrowLeft) {
                    DocTextMove::WordBackward
                } else {
                    DocTextMove::WordForward
                };
                self.move_story(Motion::Logical(motion), modifiers.shift);
                Some(EventResult::Handled)
            }
            UiEvent::KeyDown { key, modifiers, .. }
                if openapp_platform::Shortcut::modifiers_match(
                    Modifiers::ACCELERATOR | (*modifiers & Modifiers::SHIFT),
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                    openapp_platform::ModifierMatch::Exact,
                ) =>
            {
                let motion = match key {
                    Key::ArrowLeft => DocTextMove::ParagraphStart,
                    Key::ArrowRight => DocTextMove::ParagraphEnd,
                    Key::ArrowUp | Key::Home => DocTextMove::StoryStart,
                    Key::ArrowDown | Key::End => DocTextMove::StoryEnd,
                    _ => return None,
                };
                self.move_story(Motion::Logical(motion), modifiers.shift);
                Some(EventResult::Handled)
            }
            UiEvent::KeyDown { key, modifiers, .. }
                if !openapp_platform::Shortcut::accelerator_class(
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ) && !modifiers.alt =>
            {
                let motion = match key {
                    Key::ArrowLeft => Some(Motion::Logical(DocTextMove::Backward)),
                    Key::ArrowRight => Some(Motion::Logical(DocTextMove::Forward)),
                    Key::ArrowUp => Some(Motion::Vertical(false)),
                    Key::ArrowDown => Some(Motion::Vertical(true)),
                    Key::Home => Some(Motion::Logical(DocTextMove::ParagraphStart)),
                    Key::End => Some(Motion::Logical(DocTextMove::ParagraphEnd)),
                    Key::PageUp => Some(Motion::Page(false)),
                    Key::PageDown => Some(Motion::Page(true)),
                    _ => None,
                };
                if let Some(motion) = motion {
                    self.move_story(motion, modifiers.shift);
                    return Some(EventResult::Handled);
                }
                match key {
                    Key::Tab => {
                        if self.story_selection_has_list() {
                            Some(self.apply_story_paragraphs(
                                ctx,
                                if modifiers.shift {
                                    DocParagraphEdit::OutdentList
                                } else {
                                    DocParagraphEdit::IndentList
                                },
                            ))
                        } else if modifiers.shift {
                            Some(EventResult::Ignored)
                        } else {
                            Some(self.apply_story_text(ctx, DocTextEdit::Insert("\t"), false))
                        }
                    }
                    Key::Backspace | Key::Delete | Key::Enter => {
                        // An in-paragraph break precedes ordinary Enter's list
                        // and paragraph-split policy in every addressed story.
                        if *key == Key::Enter && modifiers.shift {
                            return Some(self.apply_story_text(
                                ctx,
                                DocTextEdit::Insert("\u{2028}"),
                                false,
                            ));
                        }
                        if let Some(result) = self.paragraph_key_policy(ctx, key) {
                            return Some(result);
                        }
                        let edit = match key {
                            Key::Backspace => DocTextEdit::DeleteBackward,
                            Key::Delete => DocTextEdit::DeleteForward,
                            _ => DocTextEdit::Split,
                        };
                        Some(self.apply_story_text(ctx, edit, false))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub(super) fn apply_story_text(
        &self,
        ctx: &mut EventCtx<'_>,
        edit: DocTextEdit<'_>,
        auto_list: bool,
    ) -> EventResult {
        let state = self.session.edit_state();
        if self.session.region_edit_active() {
            let convert = auto_list && self.auto_list && edit.inserted_text() == Some(" ");
            if self
                .handle()
                .edit_story_text_scoped(edit, convert)
                .is_some()
            {
                // One shared source can change every visible page and its body
                // reservation. No parked body block is a valid damage owner.
                self.damage_region_source_edit(ctx);
            }
            return EventResult::Handled;
        }
        let had_selection = self.session.has_selection();
        let (block, cell, structural) = {
            let model = self.model.borrow_untracked();
            let Some(target) = model.resolve_address(state.selection.caret) else {
                return EventResult::Ignored;
            };
            match target {
                ResolvedDocAddress::Cell { caret, .. } => (caret.block, true, true),
                target => {
                    let Some(point) = target.body_boundary() else {
                        return EventResult::Ignored;
                    };
                    let caret = model.clamp(point);
                    let block = self.selection().map_or(caret.block, |(a, _)| a.block);
                    // The edit answers whether it changes paragraph structure (api-h2 lane E2).
                    let structural = edit.is_structural_at(
                        caret.pos.0,
                        model.paragraph(caret.block).len().0,
                        caret.block > 0,
                        caret.block + 1 < model.block_count(),
                    );
                    (block, false, structural)
                }
            }
        };
        let before_height = self.block_height(block);
        let convert = auto_list && self.auto_list && edit.inserted_text() == Some(" ");
        let Some(converted) = self.handle().edit_story_text_scoped(edit, convert) else {
            return EventResult::Handled;
        };
        if cell || structural || had_selection || converted {
            let after_block = self
                .session
                .editing_table()
                .unwrap_or(self.session.body_caret().at.block);
            self.damage_block_band(ctx, block.min(after_block), true);
        } else {
            self.damage_edit_tail(ctx, block, before_height);
        }
        ctx.damage_caret();
        ctx.damage_selection();
        EventResult::Handled
    }

    pub(super) fn damage_region_source_edit(&self, ctx: &mut EventCtx<'_>) {
        if let Some(bounds) = self.layout_bounds.get() {
            ctx.damage_rect(Rect {
                origin: Point::new(0.0, 0.0),
                size: bounds.size,
            });
        } else {
            crate::editor::caret::repaint(&self.editor_repaint);
        }
        ctx.damage_caret();
        ctx.damage_selection();
    }

    fn arm_story_motion(&self, extend: bool) {
        self.history.borrow_mut().break_run();
        let mut selection = self.session.edit_state().selection;
        selection.anchor = if extend {
            selection.anchor.or(Some(selection.caret))
        } else {
            None
        };
        self.session.set_selection(selection);
    }

    fn move_story(&self, motion: Motion, extend: bool) {
        self.history.borrow_mut().break_run();
        if let Motion::Logical(motion) = motion {
            self.session.drop_vertical_goal();
            let before = self.session.edit_state().selection;
            let after = self
                .model
                .borrow_untracked()
                .move_selection(before, motion, extend);
            if let Some(after) = after {
                self.place_story_selection(after);
            }
            return;
        }
        if self.session.region_edit_active() {
            let Some(bounds) = self.layout_bounds.get() else {
                return;
            };
            let state = self.session.edit_state();
            let openapp_text::DocAddress::Region { region, .. } = state.selection.caret else {
                return;
            };
            let handle = self.handle();
            let current = handle.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
            let Some(geometry) = handle.region_geometry_for_publication(bounds, &current) else {
                return;
            };
            let Some(((rect, _), hint)) = handle.region_caret_view(&current, Some(&geometry))
            else {
                return;
            };
            let (down, page) = match motion {
                Motion::Vertical(down) => (down, false),
                Motion::Page(down) => (down, true),
                Motion::Logical(_) => unreachable!(),
            };
            let y = if page {
                rect.origin.y
                    + if down {
                        bounds.size.height
                    } else {
                        -bounds.size.height
                    }
            } else if down {
                rect.origin.y + rect.size.height * 1.5
            } else {
                rect.origin.y - rect.size.height * 0.5
            };
            let Some(caret) = self.query_core().region_drag_hit(
                bounds,
                region,
                hint,
                Point::new(rect.origin.x, y),
                &current,
                Some(&geometry),
            ) else {
                return;
            };
            self.arm_story_motion(extend);
            self.session
                .set_selection(self.session.edit_state().selection.with_caret(caret));
            self.session.set_region_occurrence(hint);
            return;
        }
        self.arm_story_motion(extend);
        if let (Some(addr), Some(block)) =
            (self.session.editing_cell(), self.session.editing_table())
        {
            let Some(bounds) = self.layout_bounds.get() else {
                return;
            };
            let Some((x, y, height)) = self.handle().cell_caret_local_rect() else {
                return;
            };
            let (down, page) = match motion {
                Motion::Vertical(down) => (down, false),
                Motion::Page(down) => (down, true),
                Motion::Logical(_) => unreachable!(),
            };
            let target_y = if page {
                y + if down {
                    bounds.size.height
                } else {
                    -bounds.size.height
                }
            } else if down {
                y + height * 1.5
            } else {
                y - height * 0.5
            };
            let placed = self.cell_placed_at_point(
                block,
                addr,
                Point::new(bounds.origin.x + x, bounds.origin.y + target_y),
            );
            let address = self
                .model
                .borrow_untracked()
                .address_of(ResolvedDocAddress::Cell {
                    caret: openapp_text::CellCaret::new(
                        block,
                        addr.row,
                        addr.col,
                        BytePos(placed.at),
                    ),
                    affinity: placed.affinity,
                });
            if let Some(caret) = address {
                let before = self.session.edit_state().selection;
                self.session.set_selection(before.with_caret(caret));
            }
        } else {
            match motion {
                Motion::Vertical(down) => self.move_vertical(down),
                Motion::Page(down) => self.move_page(down),
                Motion::Logical(_) => unreachable!(),
            }
        }
    }

    fn place_story_selection(&self, mut selection: DocSelection) {
        let resolved = self
            .model
            .borrow_untracked()
            .resolve_address(selection.caret);
        let target = match resolved {
            Some(ResolvedDocAddress::Document { caret, affinity }) => {
                let placed = self.placed_doc(caret, affinity);
                Some(ResolvedDocAddress::Document {
                    caret: placed.at,
                    affinity: placed.affinity,
                })
            }
            Some(ResolvedDocAddress::Cell { caret, affinity }) => {
                let placed = self.cell_placed(caret.pos.0, affinity);
                Some(ResolvedDocAddress::Cell {
                    caret: caret.with_pos(BytePos(placed.at)),
                    affinity: placed.affinity,
                })
            }
            Some(at @ ResolvedDocAddress::Region { .. }) => Some(at),
            _ => None,
        };
        if let Some(caret) = target.and_then(|at| self.model.borrow_untracked().address_of(at)) {
            selection.caret = caret;
            self.session.set_selection(selection);
        }
    }

    fn apply_story_paragraphs(
        &self,
        ctx: &mut EventCtx<'_>,
        edit: DocParagraphEdit,
    ) -> EventResult {
        if !self.edit_gate.permits_edit() {
            return EventResult::Ignored;
        }
        if self.session.region_edit_active() {
            if self.handle().edit_story_paragraphs_scoped(edit) {
                self.damage_region_source_edit(ctx);
            }
            return EventResult::Handled;
        }
        let block = self
            .session
            .editing_table()
            .unwrap_or_else(|| self.handle().span().0.block);
        if self.handle().edit_story_paragraphs_scoped(edit) {
            self.damage_block_band(ctx, block, true);
            ctx.damage_caret();
            ctx.damage_selection();
        }
        EventResult::Handled
    }

    fn story_selection_has_list(&self) -> bool {
        let model = self.model.borrow_untracked();
        if self.session.region_edit_active() {
            return model
                .run_format(self.session.edit_state().selection)
                .is_some_and(|query| {
                    query
                        .paragraphs()
                        .iter()
                        .any(|props| props.list != ListStyle::None)
                });
        }
        if let (Some(block), Some(addr)) =
            (self.session.editing_table(), self.session.editing_cell())
        {
            let (lo, hi) = self.session.cell_range().unwrap_or_else(|| {
                let at = self.session.cell_caret().at;
                (at, at)
            });
            model
                .cell_span_paragraph_props(block, addr, lo.min(hi), lo.max(hi))
                .iter()
                .any(|p| p.list != ListStyle::None)
        } else {
            let (a, b) = self.handle().span();
            let (a, b) = (model.clamp(a), model.clamp(b));
            (a.block..=b.block).any(|i| {
                model
                    .block(i)
                    .as_paragraph()
                    .is_some_and(|p| p.effective_props().list != ListStyle::None)
            })
        }
    }

    /// Paragraph properties are read from their storage carrier; one policy
    /// and one native paragraph transaction serve both addressed stories.
    fn paragraph_key_policy(&self, ctx: &mut EventCtx<'_>, key: &Key) -> Option<EventResult> {
        if self.session.has_selection() {
            return None;
        }
        let (pos, props, empty) = {
            let model = self.model.borrow_untracked();
            match model.resolve_address(self.session.edit_state().selection.caret)? {
                ResolvedDocAddress::Document { caret, .. } => {
                    let paragraph = model.paragraph(caret.block);
                    (caret.pos, paragraph.effective_props(), paragraph.is_empty())
                }
                ResolvedDocAddress::Cell { caret, .. } => {
                    let cell = model
                        .block(caret.block)
                        .as_table()?
                        .cell_or_default(caret.row, caret.col);
                    let (paragraph, pos) = cell.resolve_flat(caret.pos.0);
                    cell.paras
                        .get(paragraph)
                        .map_or((pos, openapp_text::ParagraphProps::default(), true), |p| {
                            (pos, p.effective_props(), p.text.as_str().is_empty())
                        })
                }
                ResolvedDocAddress::Region {
                    region,
                    paragraph,
                    pos,
                    ..
                } => {
                    let paragraph = model.region(region)?.paragraphs().get(paragraph)?;
                    (pos, paragraph.effective_props(), paragraph.is_empty())
                }
                _ => return None,
            }
        };
        let edit = if *key == Key::Backspace && pos.0 == 0 && props.list != ListStyle::None {
            DocParagraphEdit::OutdentList
        } else if *key == Key::Backspace && pos.0 == 0 && props.align != TextAlign::Start {
            DocParagraphEdit::Alignment(TextAlign::Start)
        } else if *key == Key::Enter && empty && props.list != ListStyle::None {
            DocParagraphEdit::ClearList
        } else {
            return None;
        };
        Some(self.apply_story_paragraphs(ctx, edit))
    }
}
