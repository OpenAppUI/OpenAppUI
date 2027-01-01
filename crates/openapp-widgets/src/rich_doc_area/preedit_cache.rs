//! Prepared current native value in the existing shared preedit cache.
use super::current_cell_overlay::PreparedCurrentCell;
use super::preedit_cache_admission::Admission;
use super::preedit_resources::PreparedResourceInputs;
use super::*;

pub(super) struct PreparedPreeditParagraph {
    pub(super) shaped: Rc<LaidOutParagraph>,
    pub(super) body_fragments: Vec<PagedSlice>,
    pub(super) scope: PreparedPreeditScope,
    pub(super) byte_map: NativePreeditByteMap,
    pub(super) objects: Vec<(ObjectId, usize)>,
    pub(super) resources: Rc<PreparedResourceInputs>,
    pub(super) geometry_resources: Option<super::preedit_resources::PreparedGeometryResources>,
}
/// One admitted story kind; Region metadata carries no second native owner.
pub(super) enum PreparedPreeditScope {
    Body,
    Cell(Rc<PreparedCurrentCell>),
    Region(super::region_geometry::PreparedRegionPreedit),
}
#[derive(Clone, Copy)]
struct CellSource {
    block: usize,
    addr: CellAddr,
    paragraph: usize,
}
pub(super) struct Inputs {
    pub(super) key: PreeditParagraphKey,
    pub(super) temporary: StyledString,
    pub(super) formatting: openapp_text::ParagraphFormatting,
    pub(super) objects: Option<Rc<dyn DocObjectRenderer>>,
    pub(super) fields: openapp_text::PreparedDocFieldInputs,
    cell: Option<CellSource>,
    caret: usize,
    reusable: bool,
}
impl RichDocAreaHandle {
    // This helper reads inputs only. It never shapes, measures or plans pages.
    // Query readers may compare keys, but only preedit_prepared may prepare them.
    fn preedit_inputs(&self, wrap: f32) -> Option<Inputs> {
        let (pre, _) = self.preedit.snapshot()?;
        let selection = self.session.edit_state().selection;
        let address = selection.caret;
        let model = self.model.borrow_untracked();
        let model_version = model.version();
        let window_direction = self.layout_bounds.direction();
        let (temporary, props, formatting, version, wrap, cell) =
            match model.resolve_address(address)? {
                openapp_text::ResolvedDocAddress::Document { caret, .. } => {
                    let p = model.paragraph(caret.block);
                    let width = if self.presentation.get().is_paged() {
                        let pages = self.page_layout.borrow();
                        pages
                            .pages()
                            .iter()
                            .find_map(|page| {
                                page.slices
                                    .iter()
                                    .find(|slice| slice.block == p.id())
                                    .and_then(|slice| page.slice_column_rect(slice))
                            })
                            .map_or(wrap, |rect| rect.size.width)
                    } else {
                        wrap
                    };
                    (
                        p.text().clone(),
                        p.props(),
                        p.formatting().clone(),
                        p.version(),
                        width,
                        None,
                    )
                }
                openapp_text::ResolvedDocAddress::Cell { caret, .. } => {
                    let original = model
                        .block(caret.block)
                        .as_table()?
                        .cell_or_default(caret.row, caret.col);
                    let paragraph = original.resolve_flat(caret.pos.0).0;
                    let (text, props, formatting) = original.paras.get(paragraph).map_or_else(
                        || {
                            (
                                StyledString::new(),
                                openapp_text::ParagraphProps::default(),
                                openapp_text::ParagraphFormatting::default(),
                            )
                        },
                        |p| (p.text.clone(), p.props, p.formatting.clone()),
                    );
                    let width =
                        if self.presentation.get().is_paged() {
                            let pages = self.page_layout.borrow();
                            let index = self.index.borrow();
                            let original = index.entries().get(caret.block)?;
                            pages.pages().iter().find_map(|page| {
                                page.slices
                                    .iter()
                                    .filter(|slice| slice.block == original.id)
                                    .filter(|slice| {
                                        slice.table_rows.as_ref().is_some_and(|rows| {
                                            rows.contains(&(caret.row as usize))
                                        }) || slice.repeated_table_rows.as_ref().is_some_and(
                                            |rows| rows.contains(&(caret.row as usize)),
                                        ) || slice.table_pieces.as_ref().is_some_and(|pieces| {
                                            pieces.iter().any(|piece| {
                                                piece.cells.iter().any(|cell| {
                                                    cell.cell == CellAddr::new(caret.row, caret.col)
                                                })
                                            })
                                        })
                                    })
                                    .find_map(|slice| {
                                        let BlockLayoutKind::Table(rows) =
                                            &page.prepared_layout(slice).unwrap_or(original).kind
                                        else {
                                            return None;
                                        };
                                        let cell = rows
                                            .get(caret.row as usize)?
                                            .cells
                                            .get(caret.col as usize)?;
                                        let insets = cell.content_insets();
                                        Some(
                                            (cell.display_width() - insets.left - insets.right)
                                                .max(1.0),
                                        )
                                    })
                            })?
                        } else {
                            self.with_live_cell_layout(|cell| {
                                (cell.display_width()
                                    - cell.content_insets().left
                                    - cell.content_insets().right)
                                    .max(1.0)
                            })?
                        };
                    (
                        text,
                        props,
                        formatting,
                        model.version(),
                        width,
                        Some(CellSource {
                            block: caret.block,
                            addr: CellAddr::new(caret.row, caret.col),
                            paragraph,
                        }),
                    )
                }
                openapp_text::ResolvedDocAddress::Region {
                    region, paragraph, ..
                } => {
                    if !self.preedit.composition_is_current() {
                        return None;
                    }
                    let p = model.region(region)?.paragraphs().get(paragraph)?;
                    let (width, _) = self.current_region_native_identity(
                        address,
                        self.session.edit_state().region_occurrence,
                    )?;
                    (
                        p.text().clone(),
                        p.props(),
                        p.formatting().clone(),
                        p.version(),
                        width,
                        None,
                    )
                }
                _ => return None,
            };
        let replacement = single_paragraph_replacement(&model, selection)?;
        if !temporary.as_str().is_char_boundary(replacement.start)
            || !temporary.as_str().is_char_boundary(replacement.end)
        {
            return None;
        }
        let insertion = BytePos(replacement.start);
        let replacement_end = BytePos(replacement.end);
        drop(model);
        let resources = self.capture_preedit_resources()?;
        let objects = resources.objects();
        let accepted_page_generation = if self.presentation.get().is_paged() {
            let pages = self.page_layout.borrow();
            if pages.preparation_error().is_some() {
                return None;
            }
            Some(pages.prepared_generation())
        } else {
            None
        };
        let region_identity = if matches!(address, openapp_text::DocAddress::Region { .. }) {
            let (width, identity) = self.current_region_native_identity(
                address,
                self.session.edit_state().region_occurrence,
            )?;
            if width.to_bits() != wrap.to_bits() {
                return None;
            }
            Some(identity)
        } else {
            None
        };
        let reusable = resources.reusable()
            && accepted_page_generation != Some(u64::MAX)
            && region_identity
                .as_ref()
                .is_none_or(|identity| identity.generation != u64::MAX);
        // layout_key is an application door. Check its source/provider/font
        // effects after all model/cache borrows were released.
        if self.session.edit_state().selection != selection
            || self.preedit.snapshot().is_none_or(|(text, _)| text != pre)
            || openapp_text::font_install_generation() != resources.font_generation
            || self.layout_bounds.direction() != window_direction
        {
            return None;
        }
        let live_objects = self.object_renderer.borrow().clone();
        if !match (&objects, &live_objects) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        } {
            return None;
        }
        let live_version = {
            let model = self.model.borrow_untracked();
            if model.version() != model_version {
                return None;
            }
            match model.resolve_address(address)? {
                openapp_text::ResolvedDocAddress::Document { caret, .. } if cell.is_none() => {
                    model.paragraph(caret.block).version()
                }
                openapp_text::ResolvedDocAddress::Cell { .. } if cell.is_some() => model.version(),
                openapp_text::ResolvedDocAddress::Region {
                    region, paragraph, ..
                } if region_identity.is_some() => {
                    model.region(region)?.paragraphs().get(paragraph)?.version()
                }
                _ => return None,
            }
        };
        if live_version != version {
            return None;
        }
        let fields = {
            let model = self.model.borrow_untracked();
            self.index
                .try_borrow()
                .ok()?
                .prepared_source_fields(&model, address)?
        };
        let cell_identity = match cell {
            Some(source) => Some(self.current_cell_native_identity(
                source.block,
                source.addr,
                accepted_page_generation,
            )?),
            None => None,
        };
        let body_block = {
            let model = self.model.borrow_untracked();
            match model.resolve_address(address)? {
                openapp_text::ResolvedDocAddress::Document { caret, .. } => Some(caret.block),
                _ => None,
            }
        };
        let body_identity = match body_block {
            Some(block) => {
                Some(self.current_body_native_identity(block, accepted_page_generation)?)
            }
            None => None,
        };
        let key = PreeditParagraphKey {
            address,
            version,
            model_version,
            window_direction,
            insertion,
            replacement_end,
            props,
            text: pre,
            style: self.query_core().text_style(),
            width_bits: wrap.to_bits(),
            resources,
            accepted_page_generation,
            cell_identity,
            body_identity,
            region_identity,
        };
        // Cursor-only changes share the accepted shape, but the byte must
        // come from the final read after all application metadata callbacks.
        let (current_text, current_cursor) = self.preedit.snapshot()?;
        if current_text != key.text {
            return None;
        }
        let caret =
            insertion.0 + crate::editor::DocumentPreedit::caret_end(&current_text, current_cursor);
        Some(Inputs {
            key,
            temporary,
            formatting,
            objects,
            fields,
            cell,
            caret,
            reusable,
        })
    }
    /// Replaces the old monolithic handle.rs implementation, retaining its
    /// public/private signature and the body's original style/shape policy.
    pub(super) fn preedit_prepared(
        &self,
        wrap: f32,
    ) -> Option<(Rc<PreparedPreeditParagraph>, usize)> {
        // Enter BEFORE ordinary resync/provider metadata calls: reentrancy
        // refuses an in-flight map without borrowing the cache across callbacks.
        let admission = Admission::begin(&self.preedit_cache)?;
        let owner = self.query_core().preparation_owner(&admission);
        if self.preedit.snapshot().is_none() {
            admission.clear();
            return None;
        }
        if let Some(bounds) = self.layout_bounds.get() {
            owner.sync_layout(bounds.size.width);
        }
        let mut inputs = self.preedit_inputs(wrap)?;
        if let Some(cached) = inputs
            .reusable
            .then(|| admission.matching(&inputs.key))
            .flatten()
        {
            return Some((admission.accept_existing(cached), inputs.caret));
        }
        // Retain exactly one last accepted native owner for the IME bridge.
        // Busy/Unavailable readers cannot expose it as a current source map.
        let leading_region = matches!(inputs.key.address, openapp_text::DocAddress::Region { .. })
            && inputs.key.insertion == BytePos(0)
            && !inputs.temporary.as_str().is_empty();
        let carried = inputs.temporary.boundary_insertion_style(
            inputs.key.insertion,
            if leading_region || inputs.key.insertion < inputs.key.replacement_end {
                openapp_text::BoundaryInsertionStyle::RightRun
            } else {
                openapp_text::BoundaryInsertionStyle::Active
            },
        );
        let style = if leading_region
            || inputs.temporary.as_str().is_empty()
            || carried.named_style.is_some()
            || carried.direct != openapp_text::RunStyleFields::EMPTY
            || inputs.formatting.named_style.is_some()
        {
            carried
        } else {
            RichStyle::plain()
        };
        let original_len = inputs.temporary.as_str().len();
        inputs.temporary.replace_styled(
            inputs.key.insertion..inputs.key.replacement_end,
            &inputs.key.text,
            style,
        );
        // Native synchronization and measure retain the existing index/model
        // owners. Ordinary public queries refuse through the same cache Busy
        // admission; only this explicit producer context may resynchronize.
        let shaped = Rc::new(
            self.index
                .borrow_mut()
                .layout_provisional_paragraph_with_fields(
                    &inputs.temporary,
                    inputs.key.props,
                    &inputs.formatting,
                    &inputs.key.style,
                    f32::from_bits(inputs.key.width_bits),
                    openapp_text::DocPreeditFieldObjects::new(&inputs.fields)
                        .with_renderer(inputs.objects.as_deref()),
                )?,
        );
        // SAME accepted original native index/page/field frame remains intact.
        // The in-context provisional producer does not invalidate it. Restoring
        // through ordinary MAX synchronization here would replace that owner.

        let fresh = self.preedit_inputs(wrap)?;
        if !inputs
            .key
            .resources
            .same_preparation_resources(&fresh.key.resources)
        {
            return None;
        }
        inputs.key.resources = fresh.key.resources;
        inputs.key.accepted_page_generation = fresh.key.accepted_page_generation;
        inputs.key.cell_identity = fresh.key.cell_identity;
        inputs.key.body_identity = fresh.key.body_identity;
        inputs.key.region_identity = fresh.key.region_identity;
        // Identity is not Clone; read the post-resync key once more for the
        // remaining full source/provider/style comparison before publication.
        let fresh = self.preedit_inputs(wrap)?;
        if fresh.key != inputs.key {
            return None;
        }
        // Build geometry from the SAME already observed source/resource/field
        // receipt. Ordinary view_tx would create a fresh MAX field plan here.
        let geometry_resources = if self.presentation.get().is_paged() {
            Some(
                inputs
                    .key
                    .resources
                    .geometry_inputs(&self.embeds.borrow())?,
            )
        } else {
            None
        };
        let tx = if self.presentation.get().is_paged() {
            Some(owner.view_tx_for_resources(
                self.layout_bounds.get()?,
                &inputs.key.resources,
                geometry_resources,
                None,
            )?)
        } else {
            None
        };
        let body_fragments = if inputs.cell.is_none() && inputs.key.region_identity.is_none() {
            if let Some(DocViewTransform::Paged(geometry)) = tx.as_ref() {
                let block = {
                    let model = self.model.borrow_untracked();
                    let openapp_text::ResolvedDocAddress::Document { caret, .. } =
                        model.resolve_address(inputs.key.address)?
                    else {
                        return None;
                    };
                    caret.block
                };
                self.prepare_current_body(block, geometry, &inputs, &shaped)?
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        let cell = if let Some(source) = inputs.cell {
            let current = self.with_live_cell_layout(|cell| {
                cell.with_current_native_objects(
                    source.paragraph,
                    Rc::clone(&shaped),
                    inputs
                        .temporary
                        .objects()
                        .map(|(id, byte, _)| (id, byte.0))
                        .collect(),
                )
            })??;
            let entry = self.index.borrow().entries().get(source.block)?.clone();
            let prepared = if self.presentation.get().is_paged() {
                let Some(DocViewTransform::Paged(geometry)) = tx.as_ref() else {
                    return None;
                };
                let (original, fields) = {
                    let model = self.model.borrow_untracked();
                    let table = model.block(source.block).as_table()?;
                    let original = table.cell_or_default(source.addr.row, source.addr.col);
                    let mut fields = Vec::new();
                    let mut flat = 0;
                    let index = self.index.borrow();
                    for paragraph in &original.paras {
                        let address = model.address_of(openapp_text::ResolvedDocAddress::Cell {
                            caret: openapp_text::CellCaret::new(
                                source.block,
                                source.addr.row,
                                source.addr.col,
                                BytePos(flat),
                            ),
                            affinity: openapp_text::Affinity::Downstream,
                        })?;
                        fields.push(index.prepared_source_fields(&model, address)?);
                        flat += paragraph.text.as_str().len() + 1;
                    }
                    (original, fields)
                };
                PreparedCurrentCell::prepare(
                    &entry,
                    source.addr,
                    source.paragraph,
                    current,
                    geometry,
                    |templates| {
                        self.index
                            .borrow_mut()
                            .layout_provisional_cell_windows_with_fields(
                                entry.id,
                                source.addr,
                                &original,
                                source.paragraph,
                                &inputs.temporary,
                                &inputs.key.style,
                                &fields,
                                inputs.objects.as_deref(),
                                templates,
                            )
                    },
                )
                .ok()?
            } else {
                PreparedCurrentCell::whole(&entry, source.addr, source.paragraph, current)?
            };
            Some(Rc::new(prepared))
        } else {
            None
        };
        // The geometry-cache provider-key callbacks also precede publication.
        let accepted = self.preedit_inputs(wrap)?;
        if !inputs
            .key
            .resources
            .same_preparation_resources(&accepted.key.resources)
        {
            return None;
        }
        // Geometry metadata may make the ordinary registry owner incorporate
        // already observed exact child keys. Retain its ACTUAL final original
        // generation; source/providers/configuration must otherwise be equal.
        inputs.key.resources = Rc::clone(&accepted.key.resources);
        if accepted.key != inputs.key {
            return None;
        }
        let objects = inputs
            .temporary
            .objects()
            .map(|(id, byte, _)| (id, byte.0))
            .collect::<Vec<_>>();
        let scope = if let Some(identity) = inputs.key.region_identity.as_ref() {
            PreparedPreeditScope::Region(
                super::region_geometry::PreparedRegionPreedit::from_identity(
                    inputs.key.address,
                    identity,
                    &shaped,
                    &objects,
                )?,
            )
        } else {
            cell.map_or(PreparedPreeditScope::Body, PreparedPreeditScope::Cell)
        };
        let byte_map = NativePreeditByteMap::new(
            inputs.key.insertion.0..inputs.key.replacement_end.0,
            inputs.key.text.len(),
            original_len,
            &shaped,
        )?;
        let value = Rc::new(PreparedPreeditParagraph {
            shaped: Rc::clone(&shaped),
            body_fragments,
            scope,
            byte_map,
            objects,
            resources: Rc::clone(&inputs.key.resources),
            geometry_resources,
        });
        // A genuine off-paper caret is representable and remains valid. A
        // coordinate overflow or unsupported projection is Unavailable before
        // publication, retaining the last accepted native owner and IME stamp.
        if matches!(value.scope, PreparedPreeditScope::Cell(_)) {
            self.prepared_cell_caret_local(self.layout_bounds.get()?, &value, accepted.caret)?;
        }
        admission.publish(inputs.key, Rc::clone(&value));
        Some((value, accepted.caret))
    }
    /// Existing body/private caller door remains unchanged. Current live
    /// caret/paint owners consume preedit_prepared directly, including MAX
    /// no-reuse preparation, instead of dropping then relooking-up its entry.
    pub(super) fn preedit_shape(&self, wrap: f32) -> Option<(Rc<LaidOutParagraph>, usize)> {
        self.preedit_prepared(wrap)
            .map(|(prepared, caret)| (Rc::clone(&prepared.shaped), caret))
    }
    /// Pure consumers borrow one already accepted immutable value, including
    /// MAX. This is not a native preparation reuse decision: the NEXT producer
    /// request still shapes/measures fresh under MAX. Nested current queries
    /// must not ordinary-resync and invalidate their own accepted geometry.
    pub(super) fn cached_preedit_prepared(
        &self,
        wrap: f32,
    ) -> Option<(Rc<PreparedPreeditParagraph>, usize)> {
        let admission = Admission::consume(&self.preedit_cache)?;
        let inputs = self.preedit_inputs(wrap)?;
        let value = admission.matching(&inputs.key)?;
        Some((admission.accept_existing(value), inputs.caret))
    }
    /// One typed current read for every story and sibling consumer. Accepted
    /// Body still freezes committed grid/sibling geometry in its publication;
    /// absence of a CELL scope never authorizes an ordinary nested resync.
    pub(super) fn current_preedit_read(&self, wrap: f32) -> PreeditPublication {
        if self.preedit_cache.borrow().busy() {
            return PreeditPublication::Unavailable;
        }
        if self.preedit.snapshot().is_none() {
            return PreeditPublication::Committed;
        }
        match self.cached_preedit_prepared(wrap) {
            Some((prepared, caret)) => PreeditPublication::Accepted { prepared, caret },
            None => PreeditPublication::Unavailable,
        }
    }
}

/// Selection operand of the SAME one-paragraph native producer. Cross-source
/// or cross-paragraph replacements are unavailable to that producer rather
/// than being mislabeled as caret insertion. Commit remains the native edit.
pub(super) fn single_paragraph_replacement(
    model: &RichDocModel,
    selection: openapp_text::DocSelection,
) -> Option<std::ops::Range<usize>> {
    let focus = model.resolve_address(selection.caret)?;
    let anchor = model.resolve_address(selection.anchor.unwrap_or(selection.caret))?;
    use openapp_text::ResolvedDocAddress as Address;
    let (a, b) = match (focus, anchor) {
        (Address::Document { caret: a, .. }, Address::Document { caret: b, .. })
            if a.block == b.block =>
        {
            (a.pos.0, b.pos.0)
        }
        (
            Address::Region {
                region: a,
                paragraph: ap,
                pos: at,
                ..
            },
            Address::Region {
                region: b,
                paragraph: bp,
                pos: bt,
                ..
            },
        ) if a == b && ap == bp => (at.0, bt.0),
        (Address::Cell { caret: a, .. }, Address::Cell { caret: b, .. })
            if a.block == b.block && a.row == b.row && a.col == b.col =>
        {
            let cell = model
                .block(a.block)
                .as_table()?
                .cell_or_default(a.row, a.col);
            let (ap, at) = cell.resolve_flat(a.pos.0);
            let (bp, bt) = cell.resolve_flat(b.pos.0);
            if ap != bp {
                return None;
            }
            (at.0, bt.0)
        }
        _ => return None,
    };
    Some(a.min(b)..a.max(b))
}

/// Source replacement metadata in the SAME existing Body/Cell/Region map.
#[derive(Clone, Copy)]
pub(super) struct NativePreeditByteMap {
    insertion: usize,
    replacement_end: usize,
    inserted_len: usize,
    original_len: usize,
}
impl NativePreeditByteMap {
    fn new(
        range: std::ops::Range<usize>,
        inserted_len: usize,
        original_len: usize,
        native: &LaidOutParagraph,
    ) -> Option<Self> {
        let map = if range.is_empty() {
            Self::for_splice(range.start, inserted_len, original_len)?
        } else {
            Self::for_replacement(range, inserted_len, original_len)?
        };
        (map.current_len() == native.text_byte_len()).then_some(map)
    }
    pub(super) fn for_splice(
        insertion: usize,
        inserted_len: usize,
        original_len: usize,
    ) -> Option<Self> {
        Self::for_replacement(insertion..insertion, inserted_len, original_len)
    }
    pub(super) fn for_replacement(
        range: std::ops::Range<usize>,
        inserted_len: usize,
        original_len: usize,
    ) -> Option<Self> {
        if range.start > range.end || range.end > original_len {
            return None;
        }
        original_len
            .checked_sub(range.end - range.start)?
            .checked_add(inserted_len)?;
        Some(Self {
            insertion: range.start,
            replacement_end: range.end,
            inserted_len,
            original_len,
        })
    }
    pub(super) fn original_range(self) -> std::ops::Range<usize> {
        self.insertion..self.replacement_end
    }
    pub(super) fn current_len(self) -> usize {
        self.original_len - (self.replacement_end - self.insertion) + self.inserted_len
    }
    pub(super) fn marked_range(self) -> std::ops::Range<usize> {
        self.insertion..self.insertion + self.inserted_len
    }
    pub(super) fn original_byte(self, current: usize) -> usize {
        if current <= self.insertion {
            return current.min(self.original_len);
        }
        if current <= self.insertion + self.inserted_len {
            self.insertion
        } else {
            (current - self.inserted_len)
                .saturating_add(self.replacement_end - self.insertion)
                .min(self.original_len)
        }
    }
    pub(super) fn current_ranges(
        self,
        range: std::ops::Range<usize>,
    ) -> [Option<std::ops::Range<usize>>; 2] {
        let start = range.start.min(self.original_len);
        let end = range.end.min(self.original_len);
        if start >= end {
            return [None, None];
        }
        let left_end = end.min(self.insertion);
        let right_start = start.max(self.replacement_end);
        [
            (start < left_end).then_some(start..left_end),
            (right_start < end)
                .then(|| self.current_byte(right_start).unwrap()..self.current_byte(end).unwrap()),
        ]
    }
    pub(super) fn in_story(self, prefix: usize, current_total: usize) -> Option<Self> {
        let original_len = current_total
            .checked_sub(self.inserted_len)?
            .checked_add(self.replacement_end - self.insertion)?;
        Self::for_replacement(
            prefix.checked_add(self.insertion)?..prefix.checked_add(self.replacement_end)?,
            self.inserted_len,
            original_len,
        )
    }
    pub(super) fn current_byte(self, original: usize) -> Option<usize> {
        if original > self.original_len {
            return None;
        }
        if original < self.insertion {
            return Some(original);
        }
        if original < self.replacement_end {
            return None;
        }
        original
            .checked_sub(self.replacement_end - self.insertion)?
            .checked_add(self.inserted_len)
    }
}

impl PreparedPreeditParagraph {
    pub(super) fn cell_byte_map(&self) -> Option<NativePreeditByteMap> {
        let PreparedPreeditScope::Cell(current) = &self.scope else {
            return None;
        };
        let prefix = current
            .cell
            .paras
            .iter()
            .take(current.paragraph)
            .try_fold(0usize, |sum, p| {
                sum.checked_add(p.shaped.text_byte_len())?.checked_add(1)
            })?;
        let bytes = current
            .cell
            .paras
            .iter()
            .try_fold(0usize, |sum, p| sum.checked_add(p.shaped.text_byte_len()))?;
        let total = bytes.checked_add(current.cell.paras.len().saturating_sub(1))?;
        self.byte_map.in_story(prefix, total)
    }
}

// Body/Cell/Region callers explicitly thread this read.
// This stack-scoped context has no independent cache, epoch or native owner.
pub(super) enum PreeditPublication {
    Committed,
    Accepted {
        prepared: Rc<PreparedPreeditParagraph>,
        caret: usize,
    },
    Unavailable,
}
impl RichDocAreaHandle {
    /// One compound publication consumes one accepted native value. The body,
    /// grids and every Region sibling receive this SAME context and must skip
    /// ordinary sync for Accepted, even when its active scope belongs elsewhere.
    ///
    /// Application alt-text/metadata callbacks can invalidate source during AX
    /// building. Revalidate once after the whole publication; on mismatch strip
    /// ALL geometry via refuse while retaining logical text and last native IME.
    /// No retry, shape, measure, layout repair or committed-geometry fallback.
    pub(super) fn with_preedit_publication<T>(
        &self,
        wrap: f32,
        publish: impl FnOnce(PreeditPublication) -> T,
        refuse: impl FnOnce(&mut T),
    ) -> T {
        if self.preedit_cache.borrow().busy() {
            return publish(PreeditPublication::Unavailable);
        }
        if self.preedit.snapshot().is_none() {
            return publish(PreeditPublication::Committed);
        }
        let Some(admission) = Admission::consume(&self.preedit_cache) else {
            return publish(PreeditPublication::Unavailable);
        };
        let Some(inputs) = self.preedit_inputs(wrap) else {
            return publish(PreeditPublication::Unavailable);
        };
        let Some(prepared) = admission.matching(&inputs.key) else {
            return publish(PreeditPublication::Unavailable);
        };
        // Busy remains held across every sibling. Nested independent readers
        // and producer requests refuse reentrancy instead of accepting half a map.
        let mut result = publish(PreeditPublication::Accepted {
            prepared: Rc::clone(&prepared),
            caret: inputs.caret,
        });
        if self
            .preedit_inputs(wrap)
            .is_some_and(|fresh| fresh.key == inputs.key && fresh.caret == inputs.caret)
        {
            let _ = admission.accept_existing(prepared);
        } else {
            refuse(&mut result);
            // Admission Drop marks Unavailable, retaining the SAME last owner.
        }
        result
    }
}
