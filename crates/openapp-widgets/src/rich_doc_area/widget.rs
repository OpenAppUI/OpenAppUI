// Existing RichDocArea widget implementation.
use super::*;

impl Renderable for RichDocArea {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.font_size.set_type_scale(&ctx.theme.type_scale);
        // Seam #4 — deliberately NARROW subscriptions: whole-widget
        // mounted repaints and scrolling (a scroll moves every
        // pixel). Typing, caret moves, and selection changes are NOT
        // subscribed: paint `peek`s them and the event tail raises
        // targeted `damage_rect` block bands, which the runtime clips
        // the repaint to.
        // w5-188 — typography reflow affects every text pixel. Preparation's
        // ContentScoped subscription updates geometry, but cannot damage the
        // whole document; this paint read is the same whole-paint channel as
        // the scroll subscription, with no second stored scale.
        let _ = crate::typography::content_scale();
        // The existing tracked label lookup also subscribes whole-document
        // paint: changing relative phrases can reshape and repaginate fields.
        let _ = super::field_text::current_labels();
        let _ = self.foreign_revision.get();
        // **Card A4.** TRACKED read of the shared controller offset — this is
        // the scroll subscription (a scroll moves every pixel; the old
        // `scroll_y` signal subscribe lived here). `peek` everywhere else.
        let scroll_y = self.controller.offset_signal().get().y;
        // **Card K2.** In PAGED mode, the ONE tracking subscription to the
        // reactive view-scale factor — the whole live-re-zoom repaint story. A
        // `handle.set_page_zoom` sets this Signal; because paint subscribed
        // here, the widget owes a frame (`window_needs_redraw`) and re-runs with
        // the new factor, WITHOUT any `version` bump or repaint request. The
        // equality-guarded `content_size` commit below then picks up the new
        // scroll extent. Gated on paged so a CONTINUOUS frame never subscribes —
        // the pending zoom is invisible to it, and a continuous op-stream stays
        // byte-identical whatever the stored factor. Every other zoom read is a
        // `peek` (`DocQueryCore::view_zoom`), so this is the sole subscription.
        if self.presentation.get().is_paged() {
            let _ = self.query_core().applied_zoom(true);
        }
        let th = self.theme_cache.borrow().clone();

        let scroll_y = scroll_y.min(self.controller.offset_signal().peek().y);
        // w5-104 — the document is scrolled content: it paints cut to the
        // declared body (the bounds) through the one door.
        ctx.scrolled(&self.controller, bounds, |ctx| {
            self.paint_document(ctx, bounds, &th, scroll_y);
            // w5-177 — the selected embed's corner handles, from the ONE
            // geometry the press / hover / cursor hit (both view modes).
            self.paint_resize_handles(ctx, &th);
            // w5-178 — the hovered table insert "+", from the same geometry
            // the press / hover / cursor hit.
            self.paint_table_insert(ctx);
        });
        // The document body is clipped/scrolled, but its focus belongs to the
        // editor viewport. Use the existing text-family any-focus ring outside
        // that scope, exactly once, without moving document/caret geometry.
        let focus = crate::pseudo_state_paint::text_family_focus(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            ctx.app_theme(),
        );
        self.focus_effects
            .paint_outline(ctx, bounds, 0.0, focus.ring, focus.armed);
    }
}
impl openapp_widget::Sizable for RichDocArea {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
/// The document base font source is shared with handles and resolved on use.
/// Paragraph/run formatting remains authoritative over the live base. The
/// document paints its own page chrome, so every box property and every state
/// is rejected.
impl Styleable for RichDocArea {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, _target: StyleTarget) -> bool {
        false
    }
}
impl RichDocArea {
    // The viewport consumes this one-shot anchor after committing fresh extents.
    // Keep quiet reading intent, as for existing explicit page navigation.
    fn restore_zoom_anchor(&self) -> Option<Point<Content>> {
        let (
            revision,
            state,
            Some(DocQuietView::Zoom {
                page,
                point,
                user_scroll,
                pending: true,
            }),
        ) = self.explicit_reveal.get()?
        else {
            return None;
        };
        self.explicit_reveal.set(Some((
            revision,
            state,
            Some(DocQuietView::Zoom {
                page,
                point,
                user_scroll,
                pending: false,
            }),
        )));
        if revision != self.model.revision()
            || state != self.session.edit_state()
            || user_scroll != self.controller.user_scroll_signal().peek()
        {
            return None;
        }
        self.handle()
            .with_page_query(|core| core.reading_anchor_offset(page, point))
    }

    /// The document IME operation the mounted adapter applies: cancellation
    /// clears the provisional presentation, never a synthetic commit.
    fn ime_document_edit(
        &self,
        ctx: &mut EventCtx<'_>,
        edit: openapp_widget::ImeDocumentEdit<'_>,
    ) -> openapp_widget::ImeEditOutcome {
        if matches!(edit, openapp_widget::ImeDocumentEdit::Cancel) && !self.preedit.is_active() {
            return openapp_widget::ImeEditOutcome::Unchanged;
        }
        openapp_widget::ImeEditOutcome::from_event(self.apply_document_input(ctx, edit))
    }
}

impl Widget for RichDocArea {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        match target {
            openapp_widget::AxActionTarget::Node | openapp_widget::AxActionTarget::PrimaryText => {
                // Declare inherent bindings without invoking application text callbacks.
                openapp_widget::AxActionTable::default()
                    .click_to_focus()
                    .text_selection(|anchor, focus, _ctx| self.apply_ax_selection(anchor, focus))
            }
            openapp_widget::AxActionTarget::InlineText(key) => {
                let object = ObjectId::new(key);
                let Some(address) = self.model.borrow_untracked().native_field_address(object)
                else {
                    return openapp_widget::AxActionTable::default();
                };
                if !self
                    .model
                    .borrow_untracked()
                    .field_reference_is_interactive(address)
                {
                    return openapp_widget::AxActionTable::default();
                }
                openapp_widget::AxActionTable::default().click(move |_ctx| {
                    let _ = self.handle().activate_page_reference(address, object);
                })
            }
            openapp_widget::AxActionTarget::Item(key) => {
                let index = {
                    let model = self.model.borrow_untracked();
                    model
                        .blocks()
                        .enumerate()
                        .find(|(_, source)| {
                            source.as_embed().is_some()
                                && openapp_widget::ax_key(&source.id()) == key
                        })
                        .map(|(index, _)| index)
                };
                if index.is_some() {
                    openapp_widget::AxActionTable::default().click(move |_ctx| {
                        let current = {
                            let model = self.model.borrow_untracked();
                            model
                                .blocks()
                                .find(|source| {
                                    source.as_embed().is_some()
                                        && openapp_widget::ax_key(&source.id()) == key
                                })
                                .map(|source| source.id())
                        };
                        if let Some(id) = current {
                            self.handle().select_block(id);
                        }
                    })
                } else {
                    openapp_widget::AxActionTable::default()
                }
            }
            openapp_widget::AxActionTarget::TextSurface(key) => {
                let Some(source) = self.region_for_ax_key(key) else {
                    return openapp_widget::AxActionTable::default();
                };
                openapp_widget::AxActionTable::default().text_selection(
                    move |anchor, focus, ctx| {
                        self.apply_region_ax_selection(source, anchor, focus, ctx)
                    },
                )
            }
        }
    }
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        self.read_accessibility_snapshot().items
    }
    fn accessibility_text_surfaces(&self) -> Option<openapp_a11y::AxTextSurfaces> {
        self.read_accessibility_snapshot().surfaces
    }

    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.focus_effects.outline_reach()
    }
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.focus_effects.painted_outline_reach()
    }
    fn anchor_reach(&self) -> openapp_geo::Insets {
        self.focus_effects.armed_reach()
    }
    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.font_size.set_type_scale(&cascade.type_scale);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.layout_bounds))
    }
    // Seam #4 — RichDocArea owns a NARROW damage channel: typing/caret moves
    // raise a block-band `EventCtx::damage_rect` and unknown-shape mutations
    // request a mounted whole-widget repaint. Its `prepare_geometry` reads
    // caret / anchor / version with `get()` so a change re-prepares the layout,
    // but those reads must NOT whole-mark the widget (D2): declaring
    // content-damage ownership makes the runtime track them
    // `FieldTag::ContentScoped` — re-preparation without a paint-dirty bit — so
    // an arrow move damages only the touched blocks instead of the whole box.
    fn owns_content_damage(&self) -> bool {
        true
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // w6-04a2b (G3) — the ONE caret width: the theme's.
        self.caret_width
            .set(Some(openapp_style::defaults::caret_width(ctx.app_theme)));
        let pack = openapp_style::defaults::text_field_slots(ctx.app_theme);
        self.focus_effects
            .prepare_outline(openapp_style::armed_outline_reach(
                &StyleSlots::default(),
                &pack,
            ));
        self.font_size.set_type_scale(&ctx.theme.type_scale);
        let _ = self.version.get();
        self.session.track();
        let _ = self.caret.get().at;
        let _ = self.anchor.get();
        let _ = self.controller.offset_signal().get();
        // R3 — the view-scale subscription is PAGED-ONLY, mirroring paint's
        // Seam K2 gate. A CONTINUOUS presentation applies zoom 1.0 and the
        // carve is zoom-invariant, so a continuous prepare must NOT subscribe
        // to the zoom factor — otherwise a `set_page_zoom` on a continuous
        // widget dirties this geometry-preparation scope and the live window
        // wrongly owes a frame (the pending factor is meant to stay a
        // subscriberless orphan until a paged build applies it). `b46801d00`
        // introduced this preparation walk with an UNCONDITIONAL `zoom.get()`,
        // which regressed that property (the `continuous_set_page_zoom_does_not
        // _make_the_window_owe_a_repaint` witness). `presentation.get()` stays
        // subscribed (the `if` condition reads it) so a mode flip re-prepares.
        self.sync_paged();
        if self.presentation.get().is_paged() {
            self.page_radius.set(Some(
                self.page_surface
                    .radius(ctx.app_theme.radius.sm, &ctx.theme.radius),
            ));
            let _ = self.query_core().applied_zoom(true);
        } else {
            self.page_radius.set(None);
        }
        self.prepare_layout_index(ctx, bounds);

        // w5-14b — the extents are the declaration's (committed before this
        // preparation from the same layout index): the bounds, and the
        // page-aware `content_extent`; width tracks the viewport (a document
        // scrolls vertically only).

        // Prepare composition even when a live selection hides the caret;
        // its glyph paragraph is still a rendering input.
        let _ = self.preedit_shape(self.preedit_wrap_width(bounds.size.width));
        self.prepare_addressed_find();
        let quiet_address = self
            .explicit_reveal
            .get()
            .and_then(|(revision, state, address)| {
                (revision == self.model.revision() && state == self.session.edit_state())
                    .then_some(address)
                    .flatten()
            });
        let band = match quiet_address {
            Some(DocQuietView::Address(address)) => self.handle().addressed_view_band(address),
            Some(DocQuietView::Page(page)) => self.query_core().page_view_band(page),
            Some(DocQuietView::Find) => self.addressed_reveal_band(),
            Some(DocQuietView::Zoom { .. }) => None,
            None => self.caret_band(),
        };
        let explicit = self
            .explicit_reveal
            .get()
            .is_some_and(|(revision, state, _)| {
                revision == self.model.revision() && state == self.session.edit_state()
            });
        if self.explicit_reveal.get().is_some() && !explicit {
            self.explicit_reveal.set(None);
        }
        let focused = crate::pseudo_state_paint::read_pseudo_state_geometry(ctx).focused();
        if explicit || (focused && self.pressed_caret.get() != Some(self.session.body_caret().at)) {
            crate::editor::reveal::reveal_caret(self.mounted.get(), &self.caret_follow, band, true);
            // Keep the request across unfocused modal preparation. Once the
            // focused fresh geometry exists, normal engine follow owns it.
            if explicit && quiet_address.is_none() && focused && band.is_some() {
                self.explicit_reveal.set(None);
            }
        } else {
            self.caret_follow.set_if_changed(None);
        }
        self.refresh_caret_cache();
        self.refresh_selection_cache();
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // phase6.6 A-sizing conformance — an empty `LayoutStyle` delegates to the
        // default `LayoutStyle` (fill-allocation unchanged); a declared
        // `.width()`/`.height()` participates.
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The connected-tree fill SOURCE — a `RichDocArea` is
    /// [`TaffyStyleContribution::IntrinsicFill`](openapp_widget::TaffyStyleContribution::IntrinsicFill),
    /// the `TextArea`/`RichTextArea` fill-the-parent shape: its
    /// `Renderable::layout` returns `c.max` on BOTH axes (the widget IS its
    /// scrolling viewport), so the reconciler stamps `flex_grow 1` +
    /// `flex_shrink 1` + `flex_basis Length(0)` + `align_self Stretch` +
    /// `Auto × Auto` size. Without this the leaf falls to the no-hook
    /// (`no_hook_leaf_measure`) arm, which freezes the `c.max` answer as a rigid
    /// `Length × Length` min-content floor — inside a `.fill()` flex cell that
    /// floor DISPLACES the fixed siblings clean out of the window (a document
    /// canvas next to a fixed outline/inspector pane erases that pane).
    /// `basis 0` is the cure: the box grows to fill via `flex_grow` but imposes
    /// NO minimum.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }

    /// **Hug-preferred size (the IntrinsicFill × measure compose).** A pure
    /// `IntrinsicFill` leaf has ZERO intrinsic extent, so a hug-sized ancestor
    /// chain (a bare non-root `column()`, wrapped or not) silently renders the
    /// document canvas 0-area. This closure feeds taffy's INTRINSIC sizing
    /// only — the reconciler keeps the fill facets and stamps an explicit ZERO
    /// min floor — so hug ancestors read a real preferred extent while fill
    /// contexts and the no-displacement contract stay byte-identical. The doc
    /// tier owns its typography (no cascade read); the line box is the
    /// an estimate over the 16 pt default body font.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.font_size.set_type_scale(&ctx.theme().type_scale);
        /// The line-box estimate: the 16 pt default body font × the house
        /// 1.5 line factor. A per-block exact metric would subscribe layout
        /// to the whole document; the hug answer only needs a stable,
        /// visibly-present preferred extent.
        const HUG_LINE_BOX: f32 = 16.0 * 1.5;
        /// Preferred hug height in line boxes (editor-family constant).
        const HUG_PREFERRED_LINES: f32 = 4.0;
        /// Preferred hug width in line boxes (≈ 24 em) — the unbounded /
        /// max-content answer only; a definite width offer is echoed.
        const HUG_PREFERRED_WIDTH_LINES: f32 = 16.0;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                openapp_geo::Size {
                    width: match width {
                        Some(w) if w.is_finite() => w,
                        _ => HUG_LINE_BOX * HUG_PREFERRED_WIDTH_LINES,
                    },
                    height: HUG_LINE_BOX * HUG_PREFERRED_LINES,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn cancel_pointer_gesture(&self) {
        gestures::retire(&self.gesture);
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if !self.edit_gate.permits_event(event) {
            return EventResult::Ignored;
        }
        let before = self.dispatch_text_selection();
        let res = self.handle_inner(ctx, event);
        if matches!(res, EventResult::Handled) {
            // w7-15c (ruling c): a press places the caret without arming the
            // follow.
            let pressed = matches!(event, UiEvent::MouseDown { .. });
            self.post_dispatch_damage(ctx, before, pressed);
        }
        res
    }

    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.edit_gate.disabled_source())
    }
    fn is_focusable(&self) -> bool {
        self.edit_gate.permits_input()
    }

    fn as_findable(&self) -> Option<&dyn openapp_widget::Findable> {
        Some(self)
    }

    /// **Explicit editability declaration (default-DENY).**
    ///
    /// `RichDocArea` is a custom editor (own document model, own
    /// `ImeCommit` / `ImeComposition` arms in [`Widget::handle`]);
    /// `Widget::accepts_text_input()` defaults to `false`, so the
    /// document tier MUST declare `-> true` to keep the OS IME enabled
    /// + the candidate window anchored while focused — CodeArea's
    /// exact contract. The shared gate keeps native IME disabled while a
    /// reactive read-only or disabled source refuses edits.
    fn accepts_text_input(&self) -> bool {
        self.edit_gate.permits_edit()
    }

    fn wants_tab(&self) -> bool {
        // The multi-line Tab contract: in a list, Tab / Shift+Tab indent and
        // outdent the items; outside a list, Tab inserts a tab character and
        // Shift+Tab returns Ignored, so backward focus traversal proceeds.
        // Ctrl+Tab / Ctrl+Shift+Tab are never edits (the story keys skip
        // command-class chords), so they move focus. A read-only or disabled
        // document leaves Tab to focus traversal.
        self.edit_gate.permits_edit()
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        mount.publish_id(&self.widget_id_cell);
        *self.editor_repaint.borrow_mut() = Some(mount.repaint_handle());
        self.edit_gate.attach_mounted_retirement(
            mount,
            Some(Rc::new(gestures::ChromeRetirement(Rc::downgrade(
                &self.gesture,
            )))),
        );

        // w5-14a — the document viewport's wheel and gesture latch are the
        // runtime's. `Contain`: an editor viewport never lets the page scroll
        // under the pointer (the documented pre-A4 behaviour). The user-scroll
        // watch re-arms the overlay bar; its first run only records the
        // generation.
        let declaration =
            openapp_widget::ScrollViewport::new(&self.controller, if self.presentation.get().is_paged() {openapp_widget::ScrollAxes::Both}else{openapp_widget::ScrollAxes::Vertical}, openapp_widget::EdgePolicy::Contain)
                // Paper coordinates are physical even for RTL text. The existing
                // viewport handles wheel/reveal conversion once in this frame.
                .horizontal_content_direction(openapp_geo::LayoutDirection::Ltr)
                .extent(|area: &Self, ctx, bounds| {
                    area.prepare_layout_index(ctx, bounds);
                    // Extent may commit again after a clean geometry job was
                    // skipped. Complete this native producer's current value
                    // after its committed resync, including MAX resources.
                    let _=area.preedit_shape(area.preedit_wrap_width(bounds.size.width));
                    Size { width: if area.presentation.get().is_paged() {
                        let zoom=area.query_core().applied_zoom(true);
                        bounds.size.width.max((area.page_layout.borrow().pages().iter().map(|page|page.page_setup().page_width).reduce(f32::max).unwrap_or_else(||area.model.borrow_untracked().page_setup().page_width)
                            +2.0*area.presentation.get().page_inset())*zoom)
                    } else { bounds.size.width }, height: area.content_extent() }
                })
                .anchor_to(Self::restore_zoom_anchor)
                .follow(|area: &Self, _, _| area.caret_follow.get())
                .scrollbar(openapp_widget::ScrollbarKind::Interactive, openapp_widget::ScrollbarMode::Auto)
                // w7-15c — the caret follow (`Self::publish_caret_band`).
                ;
        mount.scroll_viewport(declaration);
        self.mounted.set(Some(mount.mounted_node()));

        // p6-08 partial-repaint: bind the spell-check runner to THIS widget —
        // the id a damage request routes by, plus the mapper that turns a
        // span-set change into the block bands that must repaint. Bound HERE
        // (not at construction) because this is where the widget first learns
        // its own id, and the builder chain is finished so the mapper's
        // captured geometry inputs are the final ones.
        self.spell.attach_mounted(
            mount,
            self.widget_id_cell.read_only(),
            crate::editor::spell::mounted_damage(&self.document_view),
        );
        // E2 hover seam (w5-61) — bind this node's own pseudo-state source
        // once, and attach the reporter to it: `DocHoverReporter::target`
        // reads the runtime's `pseudo::HOVER` bit, so it reads `None` the
        // moment the pointer moves onto a SIBLING widget (or this widget's
        // context menu), an event this widget never sees.
        if let Some(rep) = &self.hover_reporter {
            rep.over_document.attach(self.edit_gate.states.clone());
        }
        // w6-04a2b / w6-04a2c — the ONE caret mount over the ONE edit document.
        let document = self.edit_document();
        *self.document_view.borrow_mut() = Some(Rc::downgrade(&document));
        let (position, view) = crate::editor::caret::declaration(document);
        let input = self.handle();
        let adapter = self.preedit.adapter_with_settlement(
            move || {
                input
                    .input_settlement_revision(input.model.revision())
                    .is_some()
            },
            crate::editor::caret::document_edit(Self::ime_document_edit),
        );
        mount.editor(openapp_widget::EditorMount::ime(
            openapp_widget::ImeBinding::document(position, view, adapter),
        ));
        self.spell.kick();
    }

    /// Seam #5 leg 2 at the DOCUMENT tier (CodeArea's mirror): one
    /// [`openapp_a11y::AxTextRun`] per BLOCK — the paragraph text plus
    /// the join `\n` (atomic blocks publish just the join, matching
    /// [`RichDocModel::full_text`] and the `doc_caret_global_usv`
    /// global-offset math) with per-grapheme `character_lengths` — plus the live
    /// caret/selection as `(anchor, focus)` run positions. The publish
    /// engine expands these into synthetic `TextRun` children, flipping
    /// `supports_text_ranges` for VoiceOver. Geometry legs are
    /// published for the VISIBLE band only (off-screen paragraphs
    /// degrade per the accesskit contract; no magnifier tracks an
    /// off-screen caret).
    fn accessibility_text_headings(
        &self,
        content: &openapp_a11y::AxTextContent,
    ) -> Vec<openapp_a11y::AxTextHeading> {
        self.text_heading_groups(content)
    }

    fn accessibility_text(&self) -> Option<openapp_a11y::AxTextContent> {
        self.read_accessibility_snapshot().text
    }

    fn accessibility_snapshot(&self) -> Option<openapp_widget::WidgetAccessibilitySnapshot> {
        Some(self.read_accessibility_snapshot())
    }

    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        if self.layout_bounds.get().is_none() {
            return Some(CursorIcon::IBeam);
        }
        let win = self.layout_bounds.to_committed(local_pos);
        Some(
            self.pointer_hit(
                win,
                editing::PressCtx {
                    modifiers: Modifiers::NONE,
                    cell_edit: self.cell_edit_active(),
                },
            )
            .map_or(CursorIcon::IBeam, |hit| hit.cursor(self)),
        )
    }

    /// The whole-widget container node (a `MultilineTextField`). Each
    /// `DocBlock::Table` block ADDITIONALLY publishes a live grid/row/cell AX
    /// subtree — an `AxRole::Grid` over `AxRole::Row` → `AxRole::Cell` nodes
    /// carrying `position_in_set` / `size_of_set` / `row_index` / `col_index` —
    /// via the [`Widget::accessibility_grids`]
    /// hook this widget overrides ([`Self::accessibility_grids`]),
    /// so the publish engine emits the grid subtree as synthetic
    /// descendants of this node. That is a real navigable emission into the
    /// published tree — NOT a flat `TextRun` expansion, and NOT a mere return
    /// value: an AT user walks the table by row and cell.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        self.read_accessibility_snapshot().node
    }

    /// **Live grid AX emission.** One
    /// [`openapp_a11y::AxGrid`] per `DocBlock::Table` block — keyed by the block
    /// identity so a table keeps its synthetic NodeIds across an edit to a sibling
    /// block — built by the SSOT [`Self::table_accessibility`]. The publish
    /// engine ([`Widget::accessibility_grids`])
    /// expands each into synthetic Grid → Row → Cell descendants parented under
    /// this widget's own node, preserving the `position_in_set` / `size_of_set`
    /// / `row_index` / `col_index` stamps. A surfaced structure op
    /// ([`RichDocAreaHandle::insert_table_row`] et al.) bumps the block version → this widget
    /// re-publishes → the grid subtree is re-emitted with the new row/cell
    /// cardinality (observable (b): `insert_row` emits a new `AxRole::Row`).
    fn accessibility_grids(&self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        self.read_accessibility_snapshot().grids
    }
}

impl openapp_widget::__private::WidgetProbes for RichDocArea {
    fn context_menu_binding(&self) -> Option<&dyn std::any::Any> {
        Some(&self.context_menu_binding)
    }
}
impl crate::editor::spell::SpellConfiguration for RichDocArea {
    fn configure_spell(&mut self, config: crate::SpellcheckConfig) {
        self.spell.configure_enabled(config.into_binding(), true);
    }
}
// U4-5: adaptation only; all public menu methods live on WidgetContextMenu.
impl crate::context_menu::binding::Bound for RichDocArea {
    fn menu_activated(
        &self,
    ) -> std::rc::Rc<crate::lazy_event::LazyEvent<openapp_platform_services::ActionId>> {
        self.context_menu_binding.observe_activated()
    }
}
