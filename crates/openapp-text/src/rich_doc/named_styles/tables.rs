//! Conditional container appearance in the existing native style bank.
use super::*;
use std::num::NonZeroU32;
/// Scoped native table-style identity, using the same allocator as text styles.
/// Equal display names do not make foreign or historically different style
/// definitions interchangeable during binding or clipboard adoption.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TableStyleId(pub(super) ScopedStyleId);
/// Immutable definition captured by one table binding at its current revision.
/// Clipboard snapshots retain this definition together with its scoped identity
/// even after the live style bank changes or its source model retires.
#[derive(Clone, Debug, PartialEq)]
pub struct TableStyleBinding {
    id: TableStyleId,
    definition: Arc<DocTableStyle>,
    pub(super) graph: Option<Arc<StyleStore>>,
}
impl TableStyleBinding {
    /// Native scoped identity; names are labels and may collide.
    pub fn id(&self) -> &TableStyleId {
        &self.id
    }
    /// Resolved owned definition, readable independently of model lifetime.
    /// Raw source and parent identities remain in authored_definition/authored_graph.
    pub fn definition(&self) -> &DocTableStyle {
        &self.definition
    }
    /// Exact authored node before resolving its captured parent chain.
    pub fn authored_definition(&self) -> &DocTableStyle {
        self.graph
            .as_ref()
            .and_then(|g| g.tables.get(&self.id.0.key))
            .map_or(&self.definition, |(_, d)| d)
    }
    /// Complete immutable raw table graph, independent of later live edits.
    pub fn authored_graph(&self) -> Vec<(TableStyleId, DocTableStyle)> {
        self.graph.as_ref().map_or_else(
            || vec![(self.id.clone(), self.definition.as_ref().clone())],
            |g| {
                g.tables
                    .values()
                    .map(|(id, d)| (id.clone(), d.as_ref().clone()))
                    .collect()
            },
        )
    }
}
/// Conditional regions in increasing precedence; direct original-cell values
/// layer above every region. Corners require both corresponding look flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DocTableStyleRegion {
    /// Entire original table.
    Whole,
    /// First, third, etc. body row bands.
    OddRows,
    /// Second, fourth, etc. body row bands.
    EvenRows,
    /// First, third, etc. body column bands.
    OddColumns,
    /// Second, fourth, etc. body column bands.
    EvenColumns,
    /// Original logical first column.
    FirstColumn,
    /// Original logical last column.
    LastColumn,
    /// All original leading header rows, independent of page repetitions.
    Header,
    /// Original logical first row.
    FirstRow,
    /// Original logical last row.
    LastRow,
    /// First row and first column.
    TopLeft,
    /// First row and last column.
    TopRight,
    /// Last row and first column.
    BottomLeft,
    /// Last row and last column.
    BottomRight,
}
/// Sparse native paragraph/run context for a conditional table region. It
/// reuses the existing paragraph masks, tab source and run combination policy;
/// original cell paragraphs/runs retain their authored source.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct DocTableStyleText {
    /// Paragraph values and exact neutral/component ownership beneath named styles.
    pub paragraph: DocParagraphDefaults,
    /// Sparse inherited run values beneath named paragraph/character/direct layers.
    pub character: RichStyle,
    /// Explicit named-layer boolean combination; default is absolute overlay.
    pub combination: DocStyleCombination,
}
impl DocTableStyleText {
    /// Author a complete sparse context; validation occurs at the style-bank door.
    pub fn new(paragraph: DocParagraphDefaults, character: RichStyle) -> Self {
        Self {
            paragraph,
            character,
            ..Self::default()
        }
    }
    /// Set the same generic combination policy used by native named text layers.
    pub fn with_combination(mut self, value: DocStyleCombination) -> Self {
        self.combination = value;
        self
    }
}
openapp_geo::memo_eq_fields!(DocTableStyleText {
    paragraph,
    character,
    combination
});

/// One sparse appearance layer; default raw values without direct bits inherit.
/// This uses the existing cell-property carrier and explicit neutral-intent mask;
/// native conditional precedence and direct cell values resolve its appearance.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocTableStyleRule {
    /// Original conditional region.
    pub region: DocTableStyleRegion,
    /// Existing cell property carrier, including explicit neutral intent.
    pub props: DocCellProps,
    /// Optional inherited text context in this same conditional region.
    pub text: Option<DocTableStyleText>,
}

impl DocTableStyleRule {
    /// Add inherited text without changing the original cell/run source.
    pub fn with_text(mut self, value: DocTableStyleText) -> Self {
        self.text = Some(value);
        self
    }

    /// A rule applying `props` to the conditional `region`.
    pub fn new(region: DocTableStyleRegion, props: DocCellProps) -> Self {
        Self {
            region,
            props,
            text: None,
        }
    }
}
/// Owned native table-container style, suitable for public file reconstruction.
/// Raw source includes parent relationships, named table defaults and sparse
/// cell/paragraph/run rules. Native bindings capture a resolved immutable graph;
/// file-format mapping and border-conflict policy remain in adapters.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocTableStyle {
    /// Same-kind scoped raw parent. Native setters reject foreign IDs and cycles.
    pub parent: Option<TableStyleId>,
    /// Named table fallback source with distinct outside/inside border channels.
    /// Direct table fallbacks and conditional/original-cell source layer above it.
    pub border_defaults: Option<super::super::DocTableBorderDefaults>,
    /// Named table padding defaults, distinct from Whole-cell rules and direct padding.
    pub inset_defaults: DocCellInsets,
    /// Optional complete conditional precedence, least to most specific. None
    /// inherits the parent order or the established native order at the root.
    pub region_order: Option<Vec<DocTableStyleRegion>>,
    /// Explicit ownership of the neutral one-row band size in a child style.
    pub own_row_band_size: bool,
    /// Explicit ownership of the neutral one-column band size in a child style.
    pub own_column_band_size: bool,
    /// Default cell spacing outside content margins. None contributes no
    /// source; direct table and original row spacing retain precedence.
    pub cell_spacing: Option<f32>,
    /// Trimmed nonempty label. Multiple distinct definitions may share it.
    pub name: String,
    /// At most one rule per region, normalized into fixed precedence order.
    pub rules: Vec<DocTableStyleRule>,
    /// Positive body rows per alternating band; default one.
    pub row_band_size: NonZeroU32,
    /// Positive body columns per alternating band; default one.
    pub column_band_size: NonZeroU32,
}

impl DocTableStyle {
    /// Retain a scoped same-kind parent; definition publication validates it.
    pub fn with_parent(mut self, value: Option<TableStyleId>) -> Self {
        self.parent = value;
        self
    }
    /// Retain six-channel or legacy per-cell named fallback source.
    pub fn with_border_defaults(
        mut self,
        value: Option<super::super::DocTableBorderDefaults>,
    ) -> Self {
        self.border_defaults = value;
        self
    }
    /// Retain sparse table-level padding independently of whole-cell rules.
    pub fn with_inset_defaults(mut self, value: DocCellInsets) -> Self {
        self.inset_defaults = value;
        self
    }
    /// Select a complete generic region order; duplicate/missing regions refuse.
    pub fn with_region_order(mut self, value: Vec<DocTableStyleRegion>) -> Self {
        self.region_order = Some(value);
        self
    }

    /// This value with [`Self::name`] set to `name`.
    #[must_use]
    pub fn with_name(mut self, name: String) -> Self {
        self.name = name;
        self
    }

    /// This value with [`Self::rules`] set to `rules`.
    #[must_use]
    pub fn with_rules(mut self, rules: Vec<DocTableStyleRule>) -> Self {
        self.rules = rules;
        self
    }

    /// This value with [`Self::row_band_size`] set to `row_band_size`.
    #[must_use]
    pub fn with_row_band_size(mut self, row_band_size: NonZeroU32) -> Self {
        self.row_band_size = row_band_size;
        self.own_row_band_size = true;
        self
    }

    /// This value with [`Self::column_band_size`] set to `column_band_size`.
    #[must_use]
    pub fn with_column_band_size(mut self, column_band_size: NonZeroU32) -> Self {
        self.column_band_size = column_band_size;
        self.own_column_band_size = true;
        self
    }
}
impl Default for DocTableStyle {
    fn default() -> Self {
        Self {
            parent: None,
            border_defaults: None,
            inset_defaults: DocCellInsets::default(),
            region_order: None,
            own_row_band_size: false,
            own_column_band_size: false,
            cell_spacing: None,
            name: String::new(),
            rules: Vec::new(),
            row_band_size: NonZeroU32::MIN,
            column_band_size: NonZeroU32::MIN,
        }
    }
}
/// Per-table conditional switches. Enabled header/first/last edges are excluded
/// before counting body bands; first remaining band is Odd. Physical borders
/// stay physical in RTL; column-region membership remains logical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocTableStyleLook {
    /// Apply Header to the existing original leading header extent.
    pub header: bool,
    /// Apply FirstRow and enable corresponding top corners.
    pub first_row: bool,
    /// Apply LastRow and enable corresponding bottom corners.
    pub last_row: bool,
    /// Apply FirstColumn and enable corresponding first-column corners.
    pub first_column: bool,
    /// Apply LastColumn and enable corresponding last-column corners.
    pub last_column: bool,
    /// Apply alternating body row bands.
    pub row_bands: bool,
    /// Apply alternating body column bands.
    pub column_bands: bool,
}

impl DocTableStyleLook {
    /// This value with [`Self::header`] set to `header`.
    #[must_use]
    pub fn with_header(mut self, header: bool) -> Self {
        self.header = header;
        self
    }

    /// This value with [`Self::first_row`] set to `first_row`.
    #[must_use]
    pub fn with_first_row(mut self, first_row: bool) -> Self {
        self.first_row = first_row;
        self
    }

    /// This value with [`Self::last_row`] set to `last_row`.
    #[must_use]
    pub fn with_last_row(mut self, last_row: bool) -> Self {
        self.last_row = last_row;
        self
    }

    /// This value with [`Self::first_column`] set to `first_column`.
    #[must_use]
    pub fn with_first_column(mut self, first_column: bool) -> Self {
        self.first_column = first_column;
        self
    }

    /// This value with [`Self::last_column`] set to `last_column`.
    #[must_use]
    pub fn with_last_column(mut self, last_column: bool) -> Self {
        self.last_column = last_column;
        self
    }

    /// This value with [`Self::row_bands`] set to `row_bands`.
    #[must_use]
    pub fn with_row_bands(mut self, row_bands: bool) -> Self {
        self.row_bands = row_bands;
        self
    }

    /// This value with [`Self::column_bands`] set to `column_bands`.
    #[must_use]
    pub fn with_column_bands(mut self, column_bands: bool) -> Self {
        self.column_bands = column_bands;
        self
    }
}
impl Default for DocTableStyleLook {
    fn default() -> Self {
        Self {
            header: false,
            first_row: false,
            last_row: false,
            first_column: false,
            last_column: false,
            row_bands: true,
            column_bands: true,
        }
    }
}
fn normalized(mut value: DocTableStyle) -> Result<DocTableStyle, DocStyleError> {
    if value.cell_spacing.is_some_and(|v| {
        !v.is_finite() || v < 0.0 || v > f32::MAX / (f64::from(u32::MAX) + 1.0) as f32
    }) {
        return Err(DocStyleError::InvalidDefinition);
    }

    value.name = normalized_name(&value.name)?;
    if let Some(order) = &value.region_order {
        let mut unique = order.clone();
        unique.sort();
        unique.dedup();
        if unique != DocTableStyleRegion::ALL {
            return Err(DocStyleError::InvalidDefinition);
        }
    }
    value.border_defaults = value
        .border_defaults
        .map(|v| v.normalized().ok_or(DocStyleError::InvalidDefinition))
        .transpose()?;
    value.inset_defaults = value
        .inset_defaults
        .normalized()
        .ok_or(DocStyleError::InvalidDefinition)?;
    for rule in &mut value.rules {
        if let Some(text) = &mut rule.text {
            text.paragraph.paragraph = normalized_paragraph_properties(text.paragraph.paragraph)?;
            if !valid_character(&text.character) {
                return Err(DocStyleError::InvalidDefinition);
            }
        }
    }
    value.rules.sort_by_key(|rule| rule.region);
    if value
        .rules
        .windows(2)
        .any(|pair| pair[0].region == pair[1].region)
    {
        return Err(DocStyleError::InvalidDefinition);
    }
    for rule in &mut value.rules {
        rule.props = rule
            .props
            .normalized()
            .ok_or(DocStyleError::InvalidDefinition)?;
    }
    Ok(value)
}
impl DocTableStyleRegion {
    /// Complete established native precedence, also useful for explicit child
    /// reset. Adapters may select another complete order on the same resolver.
    pub const ALL: [Self; 14] = [
        Self::Whole,
        Self::OddRows,
        Self::EvenRows,
        Self::OddColumns,
        Self::EvenColumns,
        Self::FirstColumn,
        Self::LastColumn,
        Self::Header,
        Self::FirstRow,
        Self::LastRow,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];

    fn applies(self, table: &DocTable, address: CellAddr, style: &DocTableStyle) -> bool {
        let look = table.style_look;
        let (row, col) = (address.row, address.col);
        let first_row = look.first_row && row == 0;
        let last_row = look.last_row && row + 1 == table.rows;
        let first_col = look.first_column && col == 0;
        let last_col = look.last_column && col + 1 == table.cols;
        let row_start = if look.header {
            table.header_rows.max(u32::from(look.first_row))
        } else {
            u32::from(look.first_row)
        }
        .min(table.rows);
        let row_end = table.rows.saturating_sub(u32::from(look.last_row));
        let col_start = u32::from(look.first_column).min(table.cols);
        let col_end = table.cols.saturating_sub(u32::from(look.last_column));
        let row_band = (look.row_bands && row >= row_start && row < row_end)
            .then(|| ((row - row_start) / style.row_band_size.get()) % 2);
        let col_band = (look.column_bands && col >= col_start && col < col_end)
            .then(|| ((col - col_start) / style.column_band_size.get()) % 2);
        match self {
            Self::Whole => true,
            Self::OddRows => row_band == Some(0),
            Self::EvenRows => row_band == Some(1),
            Self::OddColumns => col_band == Some(0),
            Self::EvenColumns => col_band == Some(1),
            Self::FirstColumn => first_col,
            Self::LastColumn => last_col,
            Self::Header => look.header && row < table.header_rows,
            Self::FirstRow => first_row,
            Self::LastRow => last_row,
            Self::TopLeft => first_row && first_col,
            Self::TopRight => first_row && last_col,
            Self::BottomLeft => last_row && first_col,
            Self::BottomRight => last_row && last_col,
        }
    }
}
impl DocTable {
    // Validate the native conditional context at every distinct region class,
    // then every authored sparse override. Class representatives are bounded
    // by rule vocabulary, not logical grid area; no unset cells are materialized.
    pub(in crate::rich_doc) fn valid_cell_context(&self) -> bool {
        if self.rows == 0 || self.cols == 0 {
            return true;
        }
        let (row_band, col_band) = self.style_binding.as_ref().map_or((1, 1), |binding| {
            (
                binding.definition.row_band_size.get(),
                binding.definition.column_band_size.get(),
            )
        });
        let row_start = if self.style_look.header {
            self.header_rows.max(u32::from(self.style_look.first_row))
        } else {
            u32::from(self.style_look.first_row)
        }
        .min(self.rows);
        let col_start = u32::from(self.style_look.first_column).min(self.cols);
        let representatives = |count: u32, start: u32, header: u32, band: u32| {
            let mut values = vec![
                0,
                1,
                count.saturating_sub(1),
                count.saturating_sub(2),
                header.saturating_sub(1),
                header,
                start,
            ];
            values.extend(start.checked_add(band));
            values.retain(|value| *value < count);
            values.sort_unstable();
            values.dedup();
            values
        };
        let mut rows = representatives(self.rows, row_start, self.header_rows, row_band);
        let cols = representatives(self.cols, col_start, 0, col_band);
        if !self.spacing.exceptions.is_empty() || !self.spacing.rows.is_empty() {
            let axes: std::collections::HashMap<_, _> = self
                .row_ids
                .iter()
                .copied()
                .enumerate()
                .map(|(at, id)| (id, at as u32))
                .collect();
            rows.extend(
                self.spacing
                    .exceptions
                    .iter()
                    .chain(&self.spacing.rows)
                    .filter_map(|(row, _)| axes.get(row).copied()),
            );
            rows.sort_unstable();
            rows.dedup();
        }
        rows.iter().all(|&row| {
            cols.iter().all(|&col| {
                self.resolve_cell_props(CellAddr::new(row, col), DocCellProps::default())
                    .is_some()
            })
        }) && self
            .grid
            .occupied_cells()
            .into_iter()
            .all(|(address, cell)| self.resolve_cell_props(address, cell.props).is_some())
    }
    /// Captured native binding. Reading it cannot mutate the style bank.
    pub fn style_binding(&self) -> Option<&TableStyleBinding> {
        self.style_binding.as_ref()
    }
    /// Conditional switches belonging to this original table.
    pub fn style_look(&self) -> DocTableStyleLook {
        self.style_look
    }
    /// Resolve appearance without materializing an unset original cell.
    /// Covered addresses retain their own source properties; merged paint uses
    /// the existing canonical anchor and splitting reveals those originals.
    pub fn resolved_cell_props(&self, address: CellAddr) -> Option<DocCellProps> {
        self.resolve_cell_props(
            address,
            self.cell(address)
                .map_or_else(DocCellProps::default, |cell| cell.props),
        )
    }
    // Preparation already owns the cell capture; do not deep-clone its text a
    // second time just to read the same authored Copy appearance properties.
    pub(crate) fn resolve_cell_props(
        &self,
        address: CellAddr,
        authored: DocCellProps,
    ) -> Option<DocCellProps> {
        self.resolve_cell_props_in(address, authored, crate::Direction::Ltr)
    }
    /// Effective original/merged cell appearance in the actual native physical
    /// layout direction. The compatibility query uses LTR original coordinates.
    pub fn resolved_cell_props_in(
        &self,
        address: CellAddr,
        direction: crate::LayoutDirection,
    ) -> Option<DocCellProps> {
        let direction = crate::Direction::from(direction);
        self.resolve_cell_props_in(
            address,
            self.cell(address)
                .map_or_else(DocCellProps::default, |cell| cell.props),
            direction,
        )
    }
    pub(crate) fn resolve_cell_props_in(
        &self,
        address: CellAddr,
        authored: DocCellProps,
        direction: crate::Direction,
    ) -> Option<DocCellProps> {
        if address.row >= self.rows || address.col >= self.cols {
            return None;
        }
        let mut props = DocCellProps::default();
        if let Some(borders) = self.resolved_border_fallback() {
            props.borders = borders.at(self, address, direction);
        }
        if let Some(binding) = &self.style_binding {
            binding.definition.inset_defaults.overlay(&mut props.insets);
        }
        if let Some(insets) = self.inset_defaults {
            insets.overlay(&mut props.insets);
        }
        if let Some(binding) = &self.style_binding {
            for rule in &binding.definition.rules {
                if rule.region.applies(self, address, &binding.definition) {
                    rule.props.overlay(&mut props);
                }
            }
        }
        if let Some(insets) = self.direct_insets {
            insets.overlay(&mut props.insets);
        }
        authored.overlay(&mut props);
        props.direct = authored.direct;
        let props = props.normalized()?;
        let gap = self.row_spacing_at(address.row)?.0;
        let insets = props.insets.resolved();
        if f64::from(insets.top) + f64::from(insets.bottom) + 2.0 * f64::from(gap)
            > f64::from(f32::MAX)
            || f64::from(insets.left) + f64::from(insets.right) + 2.0 * f64::from(gap)
                > f64::from(f32::MAX)
        {
            return None;
        }
        Some(props)
    }
}
impl RichDocModel {
    /// Read one definition in this document lineage, refusing foreign IDs.
    pub fn table_style(&self, id: &TableStyleId) -> Option<&DocTableStyle> {
        if !self.styles.owns(&id.0) {
            return None;
        }
        let (registered, value) = self.styles.tables.get(&id.0.key)?;
        (registered == id).then_some(value.as_ref())
    }
    /// Read native definitions in stable allocation order, including unbound ones.
    pub fn table_styles(&self) -> impl Iterator<Item = (TableStyleId, &DocTableStyle)> {
        self.styles
            .tables
            .values()
            .map(|(id, value)| (id.clone(), value.as_ref()))
    }
    fn validate_table_text_lists(&self, value: &DocTableStyle) -> Result<(), DocStyleError> {
        for text in value.rules.iter().filter_map(|r| r.text.as_ref()) {
            if text
                .paragraph
                .paragraph
                .list_instance
                .is_some_and(|id| self.lists.definition_snapshot(id).is_none())
            {
                return Err(DocStyleError::InvalidDefinition);
            }
        }
        Ok(())
    }
    /// Create a scoped table definition. Parent graph validation happens before
    /// minting/publication, so foreign input changes no allocator or revision.
    pub fn create_table_style(
        &mut self,
        value: DocTableStyle,
    ) -> Result<TableStyleId, DocStyleError> {
        let value = normalized(value)?;
        self.validate_table_text_lists(&value)?;
        if let Some(parent) = &value.parent {
            self.table_style(parent)
                .ok_or(DocStyleError::UnknownStyle)?;
        }
        let id = TableStyleId(self.styles.mint());
        self.styles
            .tables
            .insert(id.0.key, (id.clone(), Arc::new(value)));
        self.version += 1;
        Ok(id)
    }
    /// Update a raw node and every descendant binding in one publication.
    /// Captured historical graphs remain immutable; original cells are not rewritten.
    pub fn update_table_style(
        &mut self,
        id: &TableStyleId,
        value: DocTableStyle,
    ) -> Result<bool, DocStyleError> {
        if self.table_style(id).is_none() {
            return Err(DocStyleError::UnknownStyle);
        }
        let value = normalized(value)?;
        self.validate_table_text_lists(&value)?;
        if self.table_style(id) == Some(&value) {
            return Ok(false);
        }
        let mut bank = self.styles.clone();
        bank.tables.insert(id.0.key, (id.clone(), Arc::new(value)));
        bank.validate_table_graph()?;
        let mut reached = Vec::new();
        for (index, block) in self.blocks.iter().enumerate() {
            let Some(table) = block.as_table() else {
                continue;
            };
            let Some(old) = &table.style_binding else {
                continue;
            };
            let binding = bank.table_binding(&old.id);
            if &binding == old {
                continue;
            }
            let mut candidate = table.clone();
            candidate.style_binding = Some(binding.clone());
            if !candidate.valid_cell_context() {
                return Err(DocStyleError::InvalidDefinition);
            }
            reached.push((index, binding));
        }
        self.styles = bank;
        self.version += 1;
        for (index, binding) in reached {
            self.table_mut(index).style_binding = Some(binding);
            self.touch(index);
        }
        Ok(true)
    }
    /// Change only the raw parent edge through the same validated definition door.
    pub fn set_table_style_parent(
        &mut self,
        id: &TableStyleId,
        parent: Option<TableStyleId>,
    ) -> Result<bool, DocStyleError> {
        let mut value = self
            .table_style(id)
            .ok_or(DocStyleError::UnknownStyle)?
            .clone();
        value.parent = parent;
        self.update_table_style(id, value)
    }
    /// Remove an unbound node with no children; never silently flatten a graph.
    pub fn remove_table_style(&mut self, id: &TableStyleId) -> Result<(), DocStyleError> {
        if self.table_style(id).is_none() {
            return Err(DocStyleError::UnknownStyle);
        }
        if self
            .styles
            .tables
            .values()
            .any(|(_, d)| d.parent.as_ref() == Some(id))
            || self
                .blocks
                .iter()
                .filter_map(DocBlock::as_table)
                .any(|t| t.style_binding.as_ref().is_some_and(|b| &b.id == id))
        {
            return Err(DocStyleError::InUse);
        }
        self.styles.tables.remove(&id.0.key);
        self.version += 1;
        Ok(())
    }
    /// Bind or clear one original table, preserving all direct source properties.
    pub fn bind_table_style(
        &mut self,
        index: usize,
        id: Option<&TableStyleId>,
    ) -> Result<bool, DocStyleError> {
        let table = self
            .blocks
            .get(index)
            .and_then(DocBlock::as_table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let binding = if let Some(id) = id {
            self.table_style(id).ok_or(DocStyleError::UnknownStyle)?;
            Some(self.styles.table_binding(id))
        } else {
            None
        };
        if table.style_binding == binding {
            return Ok(false);
        }
        let mut candidate = table.clone();
        candidate.style_binding = binding.clone();
        if !candidate.valid_cell_context() {
            return Err(DocStyleError::InvalidDefinition);
        }
        self.table_mut(index).style_binding = binding;
        self.touch(index);
        Ok(true)
    }
    /// Change conditional switches without rewriting cells or moving selection.
    pub fn set_table_style_look(
        &mut self,
        index: usize,
        look: DocTableStyleLook,
    ) -> Result<bool, DocStyleError> {
        let table = self
            .blocks
            .get(index)
            .and_then(DocBlock::as_table)
            .ok_or(DocStyleError::InvalidSelection)?;
        if table.style_look == look {
            return Ok(false);
        }
        let mut candidate = table.clone();
        candidate.style_look = look;
        if !candidate.valid_cell_context() {
            return Err(DocStyleError::InvalidDefinition);
        }
        self.table_mut(index).style_look = look;
        self.touch(index);
        Ok(true)
    }
}
openapp_geo::reflexive_eq!(TableStyleId);
openapp_geo::memo_eq_fields!(TableStyleBinding {
    id,
    definition,
    graph
});
openapp_geo::memo_eq_fields!(DocTableStyle {
    parent,
    border_defaults,
    inset_defaults,
    region_order,
    own_row_band_size,
    own_column_band_size,
    cell_spacing,
    name,
    rules,
    row_band_size,
    column_band_size
});
openapp_geo::memo_eq_fields!(DocTableStyleRule {
    region,
    props,
    text
});
openapp_geo::reflexive_eq!(DocTableStyleRegion);
openapp_geo::reflexive_eq!(DocTableStyleLook);

impl StyleStore {
    fn validate_table_graph(&self) -> Result<(), DocStyleError> {
        for (root, _) in self.tables.values() {
            let mut at = Some(root.clone());
            let mut seen = std::collections::BTreeSet::new();
            while let Some(id) = at {
                if !self.owns(&id.0) {
                    return Err(DocStyleError::UnknownStyle);
                }
                let (registered, value) = self
                    .tables
                    .get(&id.0.key)
                    .ok_or(DocStyleError::UnknownStyle)?;
                if registered != &id {
                    return Err(DocStyleError::UnknownStyle);
                }
                if !seen.insert(id.0.key) {
                    return Err(DocStyleError::Cycle);
                }
                at = value.parent.clone();
            }
        }
        Ok(())
    }
    pub(super) fn table_binding(&self, id: &TableStyleId) -> TableStyleBinding {
        let mut chain = Vec::new();
        let mut at = Some(id.clone());
        while let Some(node) = at {
            let raw = &self.tables[&node.0.key].1;
            at = raw.parent.clone();
            chain.push(node);
        }
        let mut graph = StyleStore {
            scope: self.scope.clone(),
            next_id: self.next_id,
            ..StyleStore::default()
        };
        let mut value = DocTableStyle::default();
        for node in chain.into_iter().rev() {
            let raw = self.tables[&node.0.key].1.clone();
            graph.tables.insert(node.0.key, (node.clone(), raw.clone()));
            value.name = raw.name.clone();
            value.parent = raw.parent.clone();
            value.cell_spacing = raw.cell_spacing.or(value.cell_spacing);
            if raw.border_defaults.is_some() {
                value.border_defaults =
                    merge_table_borders(value.border_defaults, raw.border_defaults);
            }
            raw.inset_defaults.overlay(&mut value.inset_defaults);
            if raw.region_order.is_some() {
                value.region_order = raw.region_order.clone();
            }
            if raw.own_row_band_size || raw.row_band_size != NonZeroU32::MIN {
                value.row_band_size = raw.row_band_size;
            }
            if raw.own_column_band_size || raw.column_band_size != NonZeroU32::MIN {
                value.column_band_size = raw.column_band_size;
            }
            value.rules.extend(raw.rules.iter().cloned());
        }
        let order = value
            .region_order
            .as_deref()
            .unwrap_or(&DocTableStyleRegion::ALL);
        value.rules.sort_by_key(|rule| {
            order
                .iter()
                .position(|r| *r == rule.region)
                .expect("validated order")
        });
        TableStyleBinding {
            id: id.clone(),
            definition: Arc::new(value),
            graph: Some(Arc::new(graph)),
        }
    }
    pub(super) fn adopt_table_binding(&mut self, source: &TableStyleBinding) -> TableStyleBinding {
        let graph = source.authored_graph();
        if graph.iter().all(|(id, raw)| {
            self.tables
                .get(&id.0.key)
                .is_some_and(|(native, d)| native == id && d.as_ref() == raw)
        }) {
            return self.table_binding(&source.id);
        }
        let mut mapping: BTreeMap<u64, TableStyleId> = BTreeMap::new();
        let mut pending = graph;
        while !pending.is_empty() {
            let at = pending
                .iter()
                .position(|(_, d)| {
                    d.parent
                        .as_ref()
                        .is_none_or(|p| mapping.contains_key(&p.0.key))
                })
                .expect("captured acyclic graph");
            let (old, mut value) = pending.remove(at);
            let raw = value.clone();
            value.parent = value.parent.as_ref().map(|p| mapping[&p.0.key].clone());
            // Equal raw child source is insufficient when the same parent ID
            // names different immutable historical captures in this clipboard.
            let reused = self
                .table_origins
                .iter()
                .find(|(id, d, target)| {
                    id == &old
                        && d == &raw
                        && self
                            .tables
                            .get(&target.0.key)
                            .is_some_and(|(registered, node)| {
                                registered == target && node.as_ref() == &value
                            })
                })
                .map(|(_, _, id)| id.clone());
            let exact = self
                .tables
                .get(&old.0.key)
                .filter(|(id, d)| id == &old && d.as_ref() == &value)
                .map(|(id, _)| id.clone());
            let id = if let Some(id) = reused.or(exact) {
                id
            } else {
                let id = TableStyleId(self.mint());
                self.tables.insert(id.0.key, (id.clone(), Arc::new(value)));
                id
            };
            let origin = (old.clone(), raw, id.clone());
            if !self.table_origins.contains(&origin) {
                self.table_origins.push(origin);
            }
            mapping.insert(old.0.key, id);
        }
        self.table_binding(&mapping[&source.id.0.key])
    }
}
fn merge_table_borders(
    base: Option<super::super::DocTableBorderDefaults>,
    raw: Option<super::super::DocTableBorderDefaults>,
) -> Option<super::super::DocTableBorderDefaults> {
    use super::super::{DocTableBorderDefaults as D, DocTableEdgeBorders as E};
    match (base, raw) {
        (Some(D::Edges(b)), Some(D::Edges(r))) => {
            let side = |raw, base| {
                if raw == DocCellBorder::Inherit {
                    base
                } else {
                    raw
                }
            };
            Some(D::Edges(E {
                top: side(r.top, b.top),
                right: side(r.right, b.right),
                bottom: side(r.bottom, b.bottom),
                left: side(r.left, b.left),
                inside_horizontal: side(r.inside_horizontal, b.inside_horizontal),
                inside_vertical: side(r.inside_vertical, b.inside_vertical),
            }))
        }
        (base, None) => base,
        (_, raw) => raw,
    }
}

impl DocTable {
    pub(crate) fn text_context(&self, address: CellAddr) -> Option<Arc<Vec<DocTableStyleText>>> {
        let binding = self.style_binding.as_ref()?;
        let layers: Vec<_> = binding
            .definition
            .rules
            .iter()
            .filter(|r| r.region.applies(self, address, &binding.definition))
            .filter_map(|r| r.text.clone())
            .collect();
        (!layers.is_empty()).then(|| Arc::new(layers))
    }
    pub(crate) fn resolved_border_fallback(&self) -> Option<super::super::DocTableBorderDefaults> {
        merge_table_borders(
            self.style_binding
                .as_ref()
                .and_then(|b| b.definition.border_defaults),
            self.border_defaults,
        )
    }
}

impl DocTable {
    // Only unowned topological fallback sides are suppressed at a physical
    // cut through an original. Named/direct declarations keep native whole-side
    // semantics; explicit unit segment overrides retain their own precedence.
    pub(crate) fn border_fallback_cut_sides(
        &self,
        address: CellAddr,
        direction: crate::Direction,
    ) -> crate::DocCellStyleFields {
        use crate::{DocCellBorder, DocCellStyleField as Field, DocCellStyleFields as Fields};
        if !matches!(
            self.resolved_border_fallback(),
            Some(super::super::DocTableBorderDefaults::Edges(_))
        ) {
            return Fields::EMPTY;
        }
        let mut result = Fields::EMPTY;
        let Some(resolved) = self.resolved_cell_props_in(address, direction.into()) else {
            return result;
        };
        for (field, value) in [
            (Field::TopBorder, resolved.borders.top),
            (Field::BottomBorder, resolved.borders.bottom),
        ] {
            if value != DocCellBorder::Inherit {
                result.insert(field);
            }
        }
        let mut exclude = |props: DocCellProps| {
            if props.owns_border(Field::TopBorder, props.borders.top) {
                result.remove(Field::TopBorder);
            }
            if props.owns_border(Field::BottomBorder, props.borders.bottom) {
                result.remove(Field::BottomBorder);
            }
        };
        if let Some(binding) = &self.style_binding {
            for rule in &binding.definition.rules {
                if rule.region.applies(self, address, &binding.definition) {
                    exclude(rule.props);
                }
            }
        }
        if let Some(cell) = self.cell(address) {
            exclude(cell.props);
        }
        result
    }
}
