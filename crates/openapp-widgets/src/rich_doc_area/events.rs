// Existing RichDocArea events implementation.
use super::*;

impl RichDocArea {
    pub(super) fn handle_inner(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
    ) -> EventResult {
        if matches!(
            event,
            UiEvent::KeyDown {
                key: Key::Escape,
                ..
            }
        ) {
            if matches!(
                self.gesture.borrow().as_ref(),
                Some(gestures::DocGesture::Chrome(..))
            ) {
                ctx.cancel_pointer_gesture();
                return EventResult::Handled;
            }
            if self.cancel_table_move() {
                return EventResult::Handled;
            }
        }
        let press = matches!(
            event,
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            }
        );
        if press {
            gestures::retire(&self.gesture);
        }
        // Classify once, consult the existing chrome order once, then admit
        // native region/body/cell input from that same receipt.
        let press_hit = match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Left | MouseButton::Right,
                modifiers,
                ..
            } => self.pointer_hit(
                *pos,
                editing::PressCtx {
                    modifiers: *modifiers,
                    cell_edit: self.cell_edit_active(),
                },
            ),
            _ => None,
        };
        if press
            && press_hit
                .as_ref()
                .is_some_and(|hit| self.consult_chrome(hit))
        {
            self.hold_pointer_gesture(ctx);
            return EventResult::Handled;
        }
        if let UiEvent::MouseDown { modifiers, .. } = event
            && modifiers.command()
            && let Some(hit) = press_hit.as_ref().and_then(|hit| {
                hit.regions().find_map(|region| match region {
                    editing::PointerRegion::Object(hit) => Some(hit),
                    _ => None,
                })
            })
            && self
                .handle()
                .activate_page_reference(hit.address, hit.id)
                .is_ok()
        {
            ctx.damage_caret();
            ctx.damage_selection();
            return EventResult::Handled;
        }
        // Explicit keyboard review/navigation gesture leaves ordinary Enter
        // editing intact, and is available on read-only text surfaces too.
        if let UiEvent::KeyDown {
            key: Key::Enter,
            modifiers,
            ..
        } = event
            && modifiers.command()
            && modifiers.shift
        {
            let address = self.handle().edit_state().selection.caret;
            let object = self
                .model
                .borrow_untracked()
                .object_at_address(address)
                .map(|(id, _)| id);
            if let Some(object) = object
                && self
                    .handle()
                    .activate_page_reference(address, object)
                    .is_ok()
            {
                ctx.damage_caret();
                ctx.damage_selection();
                return EventResult::Handled;
            }
        }
        if let Some(result) = self.region_pointer_press(ctx, event, press_hit.as_ref()) {
            if press {
                self.hold_pointer_gesture(ctx);
            }
            return result;
        }
        if let Some(result) = self.pointer_gesture_event(ctx, event) {
            return result;
        }
        if let UiEvent::MouseMove { pos, .. } = event {
            if self.session.region_edit_active()
                || self
                    .layout_bounds
                    .get()
                    .and_then(|bounds| {
                        let handle = self.handle();
                        let current =
                            handle.current_preedit_read(self.preedit_wrap_width(bounds.size.width));
                        let geometry = handle.region_geometry_for_publication(bounds, &current);
                        self.query_core()
                            .region_hit(bounds, *pos, &current, geometry.as_deref())
                    })
                    .is_some()
            {
                self.publish_hover(None);
                return EventResult::Ignored;
            }
        }
        if self.session.region_edit_active() {
            match event {
                UiEvent::MouseDown {
                    button: MouseButton::Left,
                    ..
                } => {
                    self.handle().finish_region_edit();
                }
                UiEvent::KeyDown {
                    key: Key::Escape, ..
                } => {
                    self.handle().finish_region_edit();
                    return EventResult::Handled;
                }
                UiEvent::MouseDown {
                    pos,
                    button: MouseButton::Right,
                    modifiers,
                    ..
                } => {
                    if !self
                        .layout_bounds
                        .get()
                        .is_some_and(|bounds| bounds.contains(*pos))
                    {
                        return EventResult::Ignored;
                    }
                    return self.open_context_menu(ctx, *pos, *modifiers);
                }
                UiEvent::MouseDown { .. } | UiEvent::MouseMove { .. } | UiEvent::MouseUp { .. } => {
                    return EventResult::Ignored
                }
                _ => {}
            }
        }
        let result = self.handle_inner_event(ctx, event, press_hit.as_ref());
        if press {
            self.hold_pointer_gesture(ctx);
        }
        result
    }

    fn handle_inner_event(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        press_hit: Option<&editing::PointerHit>,
    ) -> EventResult {
        if self.edit_gate.permits_edit() {
            if let UiEvent::KeyDown { key, modifiers, .. } = event {
                if self.handle().apply_formatting_key(key, *modifiers) {
                    ctx.damage_caret();
                    ctx.damage_selection();
                    return EventResult::Handled;
                }
            }
        }
        if let Some(result) = self.handle_story_input(ctx, event) {
            return result;
        }
        // Shared TEXT commands above resolve only the current addressed story.
        // The remaining live-cell boundary owns pointer/table containment and
        // it never forwards renderer mutations
        // through the parked body caret. Unknown keys retain the FT-1 floor.
        if self.cell_edit_active() {
            match event {
                // Containment floor for the KeyDown family (FT-1).
                UiEvent::KeyDown { .. } => {
                    return EventResult::Handled;
                }
                // Suppress the DOCUMENT context menu — its Paste / Select All
                // are the corruption vector at the stale parked caret (FT-5).
                UiEvent::MouseDown {
                    button: MouseButton::Right,
                    ..
                } => {
                    return EventResult::Handled;
                }
                // ── ADMITTED (FT-7): the SINGLE `MouseDown{Left}` boundary ──
                // The one pointer event that legitimately changes the cell-edit
                // boundary. It is routed through ONE method that either SWITCHES
                // the live cell, admits its original cell-object address, or
                // EXITS the edit. Body-object/embed forwarding remains excluded;
                // an admitted cell object never acts at the parked body caret.
                UiEvent::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers,
                    click_count,
                    ..
                } => {
                    let Some(hit) = press_hit else {
                        return EventResult::Ignored;
                    };
                    return self.handle_cell_edit_left_press(
                        ctx,
                        event,
                        hit,
                        *pos,
                        *modifiers,
                        *click_count,
                    );
                }
                // CellText, TableEdge and Chrome move/release routing is owned
                // by the one gesture dispatcher before this admission boundary.
                // ── SUPPRESSED (FT-7): the pointer move/release family ──
                // No OTHER drag state (`dragging` / `resizing`)
                // can be live during a cell edit — the `MouseDown{Left}`
                // boundary sets none of them — so the outer move/up arms would
                // reach ONLY their embed-forward tail, a mutation vector.
                // Consume here so that tail is unreachable.
                UiEvent::MouseMove { pos, modifiers, .. } => {
                    // Pure classification can publish hover inside TEXT mode;
                    // the document-mutating embed/object tail stays excluded.
                    let hit = self.pointer_hit(
                        *pos,
                        editing::PressCtx {
                            modifiers: *modifiers,
                            cell_edit: true,
                        },
                    );
                    self.publish_hover(hit.as_ref());
                    return EventResult::Ignored;
                }
                UiEvent::MouseUp { .. } => return EventResult::Ignored,
                // ── ADMITTED: read-only viewport pan ──
                // A wheel falls through to `Ignored` and the runtime's declared
                // viewport step (w5-14a) moves the offset — it cannot reach a
                // document-mutating method — so it is the one family
                // deliberately let through to the outer match. (The `editing_table` / `selected_atomic` blocks between
                // here and the outer match are both skipped while `editing_cell`
                // is `Some`.)
                UiEvent::Scroll { .. } => {}
                // ── SUPPRESSED (FT-7): whitelist DEFAULT ──
                // Every remaining family (`MouseDown` non-Left, `MouseEnter` /
                // `MouseLeave`, `Magnify` / `Rotate`, `Resize`, `Focus*`, the
                // other `Ime*` lifecycle events, `File*`, `KeyUp`) is inert at
                // the outer match (`_ => Ignored`) but is suppressed AS A CLASS
                // here so the whitelist has NO `_ => {}` fall-through into
                // mutation-capable code — the guard SHAPE the FT-1/5/7 hole
                // class kept re-opening.
                _ => return EventResult::Ignored,
            }
        }
        // Table structure ops on a FOCUSED table in CELL mode (`editing_table`
        // is `Some`, `editing_cell` is `None`; entered by clicking a cell then
        // Esc, or by walking the cell selection with the arrows). One symmetric
        // `Alt+Shift` map, the same on every host, keyed off the ACTIVE cell:
        //
        // - ArrowDown / ArrowUp insert a row below / above it;
        // - ArrowRight / ArrowLeft insert a column after / before it, VISUALLY
        //   (under a right-to-left window the grid mirrors, so ArrowLeft points
        //   toward the logical end, the TableView rule the plain arrows use);
        // - Backspace deletes its row, Delete deletes its column.
        //
        // Each routes THROUGH the one table-op door ([`RichDocAreaHandle`]: one
        // undo step per chord; bumps the block version, so the table reflows
        // and re-emits its grid/row/cell AX subtree), never a direct grid
        // mutation. `Alt+Shift` keeps the chords clear of plain-arrow cell
        // navigation and of the document caret/shortcut arms below; any other
        // key in CELL mode falls through unchanged.
        if let Some(table_block) = self.session.editing_table() {
            if self.session.editing_cell().is_none() {
                if let UiEvent::KeyDown { key, modifiers, .. } = event {
                    if modifiers.alt
                        && modifiers.shift
                        && !openapp_platform::Shortcut::accelerator_class(
                            *modifiers,
                            crate::editor::caret_edit::nav_platform(),
                        )
                    {
                        // Read the SAME published live cell the app binds to;
                        // in CELL mode it resolves to the active cell of the
                        // block being edited. The table door takes the table's
                        // stable id; the live cell reports it with the active
                        // address.
                        let Some((table, active)) = self.handle().active_cell() else {
                            return EventResult::Ignored;
                        };
                        let rtl = self.index.borrow().window_direction()
                            == openapp_geo::LayoutDirection::Rtl;
                        // `true` = toward the logical end of the row.
                        let toward_end = match key {
                            Key::ArrowRight => Some(!rtl),
                            Key::ArrowLeft => Some(rtl),
                            _ => None,
                        };
                        let handle = self.handle();
                        let handled = match key {
                            Key::ArrowDown => {
                                let _ = handle.insert_table_row(table, active.row + 1);
                                true
                            }
                            Key::ArrowUp => {
                                let _ = handle.insert_table_row(table, active.row);
                                true
                            }
                            Key::ArrowRight | Key::ArrowLeft => {
                                let at = if toward_end == Some(true) {
                                    active.col + 1
                                } else {
                                    active.col
                                };
                                let _ = handle.insert_table_col(table, at);
                                true
                            }
                            Key::Backspace => {
                                let _ = handle.delete_table_row(table, active.row);
                                true
                            }
                            Key::Delete => {
                                let _ = handle.delete_table_col(table, active.col);
                                true
                            }
                            _ => false,
                        };
                        if handled {
                            return EventResult::Handled;
                        }
                    }
                    // CELL-mode plain-arrow navigation: walk the cell
                    // selection's active cell (Shift extends), clamped to the
                    // table's dimensions. This is the keyboard walk the app's
                    // published-cell mirror must follow — the `active_cell`
                    // derived recomputes off this write, so a menu row bound to
                    // it tracks the caret's cell with no press anywhere. Mirrors
                    // the SheetView cursor grammar (`move_active`).
                    if !modifiers.alt
                        && !openapp_platform::Shortcut::accelerator_class(
                            *modifiers,
                            crate::editor::caret_edit::nav_platform(),
                        )
                    {
                        let dir = match key {
                            Key::ArrowUp => Some(CellDirection::Up),
                            Key::ArrowDown => Some(CellDirection::Down),
                            Key::ArrowLeft => Some(CellDirection::Left),
                            Key::ArrowRight => Some(CellDirection::Right),
                            _ => None,
                        };
                        // w5-184 (R2) — the arrows are VISUAL, TableView's rule
                        // (`toward_end = rightward != direction.is_rtl()`): under
                        // a right-to-left window the grid mirrors, so ← walks
                        // toward the logical END (the cell on the left).
                        let rtl = self.index.borrow().window_direction()
                            == openapp_geo::LayoutDirection::Rtl;
                        let dir = dir.map(|d| match (d, rtl) {
                            (CellDirection::Left, true) => CellDirection::Right,
                            (CellDirection::Right, true) => CellDirection::Left,
                            (d, _) => d,
                        });
                        if let Some(dir) = dir {
                            let (rows, cols) = {
                                let m = self.model.borrow();
                                match m.block(table_block).as_table() {
                                    Some(t) => (t.rows() as usize, t.cols() as usize),
                                    None => (0, 0),
                                }
                            };
                            if rows > 0 && cols > 0 {
                                let extend = modifiers.shift;
                                let changed = self.cell_selection.update_if_changed(|sel| {
                                    // The grid's one navigation step, held inside the table.
                                    let step = dir.step(sel.active());
                                    let last = |n: usize| u32::try_from(n - 1).unwrap_or(u32::MAX);
                                    let target = openapp_model::CellAddr::new(
                                        step.row.min(last(rows)),
                                        step.col.min(last(cols)),
                                    );
                                    sel.move_active_to(target, extend);
                                });
                                if changed {
                                    if let Some(bounds) = self.layout_bounds.get() {
                                        ctx.damage_rect(Rect {
                                            origin: Point::new(0.0, 0.0),
                                            size: bounds.size,
                                        });
                                    } else {
                                        crate::editor::caret::repaint(&self.editor_repaint);
                                    }
                                }
                                return EventResult::Handled;
                            }
                        }
                    }
                }
            }
        }
        // A selected atomic block captures the editing keys FIRST (the
        // E1 ordering): Backspace/Delete remove the block WHOLE and
        // Escape drops the selection; any other plain key or committed
        // text deselects and falls through to the normal arms (the
        // caret already sits at the adjacent paragraph, so typing after
        // a select lands there). MouseDown manages its own deselect.
        if let Some(block) = self.selected_atomic() {
            match event {
                UiEvent::KeyDown { key, modifiers, .. }
                    if !openapp_platform::Shortcut::accelerator_class(
                        *modifiers,
                        crate::editor::caret_edit::nav_platform(),
                    ) && !modifiers.alt =>
                {
                    match key {
                        Key::Backspace | Key::Delete => {
                            self.handle().record_edit(SnapshotSource::Structural);
                            self.session.set_selected(None);
                            self.session.set_body_anchor(None);
                            let caret = self.model.borrow_mut().remove_atomic(block);
                            self.handle().commit_edit_at(caret);
                            // The whole y-stack below the slot shifts.
                            if let Some(bounds) = self.layout_bounds.get() {
                                ctx.damage_rect(Rect {
                                    origin: Point::new(0.0, 0.0),
                                    size: bounds.size,
                                });
                            } else {
                                crate::editor::caret::repaint(&self.editor_repaint);
                            }
                            return EventResult::Handled;
                        }
                        Key::Escape => {
                            self.deselect_block(ctx);
                            return EventResult::Handled;
                        }
                        _ => self.deselect_block(ctx),
                    }
                }
                UiEvent::TextInput { .. } | UiEvent::ImeCommit { .. } => self.deselect_block(ctx),
                _ => {}
            }
        }
        match event {
            UiEvent::MouseDown {
                pos,
                button: MouseButton::Right,
                modifiers,
                ..
            } => {
                let Some(bounds) = self.layout_bounds.get() else {
                    return EventResult::Ignored;
                };
                if !bounds.contains(*pos) {
                    return EventResult::Ignored;
                }
                self.open_context_menu(ctx, *pos, *modifiers)
            }

            UiEvent::MouseDown {
                pos,
                modifiers,
                click_count,
                ..
            } => {
                let Some(bounds) = self.layout_bounds.get() else {
                    return EventResult::Ignored;
                };
                if !bounds.contains(*pos) {
                    return EventResult::Ignored;
                }
                let fallback_hit;
                let hit = if let Some(hit) = press_hit {
                    hit
                } else {
                    // Preserve the existing non-left/non-context press path.
                    fallback_hit = self.pointer_hit(
                        *pos,
                        editing::PressCtx {
                            modifiers: *modifiers,
                            cell_edit: false,
                        },
                    );
                    let Some(hit) = fallback_hit.as_ref() else {
                        return EventResult::Ignored;
                    };
                    if self.consult_chrome(hit) {
                        return EventResult::Handled;
                    }
                    hit
                };
                for region in hit.regions() {
                    match region {
                        editing::PointerRegion::Chrome { .. } => {}
                        // The common regional admission above owns this receipt.
                        editing::PointerRegion::Region(..) => return EventResult::Ignored,
                        editing::PointerRegion::Insert(insert) => {
                            self.exit_cell_edit();
                            let handle = self.handle();
                            // The affordance carries the table's stable id:
                            // the same table doors the app calls.
                            let _ = match *insert {
                                DocTableInsert::Row { table, at } => {
                                    handle.insert_table_row(table, at)
                                }
                                DocTableInsert::Col { table, at } => {
                                    handle.insert_table_col(table, at)
                                }
                            };
                            self.set_table_insert_hover(None);
                            return EventResult::Handled;
                        }
                        editing::PointerRegion::Corner(block, frame, corner) => {
                            let drag = ResizeDrag {
                                block: *block,
                                corner: *corner,
                                start: *pos,
                                start_size: Size {
                                    width: frame.rect.size.width / frame.zoom,
                                    height: frame.rect.size.height / frame.zoom,
                                },
                                start_x_offset: (frame.rect.origin.x - frame.origin_x) / frame.zoom,
                                wrap: frame.wrap,
                                zoom: frame.zoom,
                            };
                            gestures::replace(
                                &self.gesture,
                                gestures::DocGesture::Resize(
                                    drag,
                                    gestures::DragUndoBracket::capture(self),
                                ),
                            );
                            return EventResult::Handled;
                        }
                        editing::PointerRegion::TableEdge(block, edge) => {
                            if self.arm_table_edge_drag(*block, *edge, *pos) {
                                return EventResult::Handled;
                            }
                        }
                        editing::PointerRegion::Embed(embed) => {
                            if let Some(result) = self.forward_to_embed(ctx, event, embed) {
                                return result;
                            }
                        }
                        editing::PointerRegion::Object(hit) => {
                            return self.handle_object_press(ctx, event, hit, *click_count);
                        }
                        editing::PointerRegion::TableChrome(block)
                        | editing::PointerRegion::Atomic(block) => {
                            self.history.borrow_mut().break_run();
                            self.exit_cell_edit();
                            self.deselect_block(ctx);
                            self.session.set_body_anchor(None);
                            let caret = self.model.borrow_untracked().clamp(DocCaret {
                                block: *block,
                                pos: BytePos(0),
                            });
                            self.session.set_body_caret(Placed::down(caret));
                            self.session.set_selected(Some(*block));
                            self.damage_block_band(ctx, *block, false);
                            return EventResult::Handled;
                        }
                        editing::PointerRegion::Cell(block, addr, placed) => {
                            let occurrence_changed =
                                self.accept_table_occurrence(*block, *addr, *pos);
                            self.history.borrow_mut().break_run();
                            self.deselect_block(ctx);
                            self.select_or_arm_in_cell(
                                *block,
                                *addr,
                                placed.at,
                                *click_count,
                                *pos,
                            );
                            if *click_count < 2 {
                                self.session.set_cell_caret(*placed);
                            }
                            self.finish_table_occurrence(ctx, occurrence_changed);
                            return EventResult::Handled;
                        }
                        editing::PointerRegion::Caret(placed) => {
                            let placed = *placed;
                            self.history.borrow_mut().break_run();
                            if !modifiers.shift {
                                self.exit_cell_edit();
                                self.deselect_block(ctx);
                            }

                            let caret = placed.at;
                            let selection = crate::editor::selection::SelectionModel::default();
                            let anchor = modifiers.shift.then(|| {
                                self.session
                                    .body_anchor()
                                    .unwrap_or(self.session.body_caret().at)
                            });
                            let Some((anchor, active)) = selection.press(
                                *pos,
                                *click_count,
                                anchor,
                                caret,
                                |caret, granularity| {
                                    Some(match granularity {
                                        crate::editor::selection::SelectGranularity::Char => {
                                            (caret, caret)
                                        }
                                        crate::editor::selection::SelectGranularity::Word => {
                                            self.word_span(caret)
                                        }
                                        crate::editor::selection::SelectGranularity::Line => {
                                            self.paragraph_span(caret)
                                        }
                                    })
                                },
                            ) else {
                                return EventResult::Ignored;
                            };
                            self.session.set_body_anchor(Some(anchor));
                            self.session.set_body_caret(
                                if selection.granularity()
                                    == crate::editor::selection::SelectGranularity::Char
                                {
                                    placed
                                } else {
                                    Placed::down(active)
                                },
                            );
                            let version = self.model.borrow_untracked().version();
                            gestures::replace(
                                &self.gesture,
                                gestures::DocGesture::Selection(selection, version),
                            );

                            return EventResult::Handled;
                        }
                    }
                }
                self.history.borrow_mut().break_run();
                if !modifiers.shift {
                    self.exit_cell_edit();
                    self.deselect_block(ctx);
                }
                EventResult::Handled
            }

            // NON-drag moves/releases over an embed row reach the
            // embed hook (hover states, in-embed drag interactions the
            // embed runs off its own MouseDown-Handled). A text drag
            // (`dragging`) owns the pointer via the arms above.
            // w5-178 — the pointer left the editor: no table insert "+" stays
            // revealed.
            UiEvent::MouseLeave => {
                self.set_table_insert_hover(None);
                EventResult::Ignored
            }
            UiEvent::MouseMove { pos, modifiers, .. } | UiEvent::MouseUp { pos, modifiers, .. } => {
                let hit = self.pointer_hit(
                    *pos,
                    editing::PressCtx {
                        modifiers: *modifiers,
                        cell_edit: false,
                    },
                );
                if matches!(event, UiEvent::MouseMove { .. }) {
                    self.set_table_insert_hover(hit.as_ref().and_then(|hit| hit.table_insert()));
                    self.publish_hover(hit.as_ref());
                }
                if let Some(hit) = &hit {
                    for region in hit.regions() {
                        if let editing::PointerRegion::Embed(embed) = region {
                            return self
                                .forward_to_embed(ctx, event, embed)
                                .unwrap_or(EventResult::Ignored);
                        }
                    }
                }
                EventResult::Ignored
            }

            UiEvent::TextInput { .. } => self.handle_story_input_after_structure(ctx, event),

            // Detached event delivery shares the same document adapter as Runtime.
            UiEvent::ImeCommit { .. } | UiEvent::ImeComposition { .. } => {
                self.apply_ime_document_event(ctx, event)
            }

            UiEvent::KeyDown { .. } => self.handle_story_input_after_structure(ctx, event),

            _ => EventResult::Ignored,
        }
    }
}
