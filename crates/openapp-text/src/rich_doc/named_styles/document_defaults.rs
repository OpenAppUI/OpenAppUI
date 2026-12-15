//! Authored defaults and lower ambient values in one immutable native context.
use super::*;
use openapp_geo::MemoEq as _;

/// Sparse authored paragraph defaults below named definitions and direct source.
/// Run defaults and ambient omission context are independently retained layers.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct DocParagraphDefaults {
    /// Authored properties; nonneutral legacy values also retain ownership.
    pub paragraph: ParagraphProps,
    /// Explicit neutral and independent component ownership.
    pub fields: crate::ParagraphStyleFields,
    /// Complete or additive native tab source beneath named/direct rulers.
    pub tab_stops: crate::ParagraphTabs,
}

impl DocParagraphDefaults {
    /// This value with [`Self::paragraph`] set to `paragraph`.
    #[must_use]
    pub fn with_paragraph(mut self, paragraph: ParagraphProps) -> Self {
        self.paragraph = paragraph;
        self
    }

    /// This value with [`Self::fields`] set to `fields`.
    #[must_use]
    pub fn with_fields(mut self, fields: crate::ParagraphStyleFields) -> Self {
        self.fields = fields;
        self
    }

    /// This value with [`Self::tab_stops`] set to `tab_stops`.
    #[must_use]
    pub fn with_tab_stops(mut self, tab_stops: crate::ParagraphTabs) -> Self {
        self.tab_stops = tab_stops;
        self
    }
}
/// Caller-selected ambient values below all authored document/style/run layers.
/// This is native source, not a file-format mode: adapters choose foreign
/// omission policy while ordinary native documents retain their normal defaults.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct DocAmbientDefaults {
    /// Sparse ambient paragraph values, ownership and tabs.
    pub paragraph: DocParagraphDefaults,
    /// Sparse ambient character values, including explicit automatic/disabled.
    pub character: RichStyle,
}

impl DocAmbientDefaults {
    /// This value with [`Self::paragraph`] set to `paragraph`.
    #[must_use]
    pub fn with_paragraph(mut self, paragraph: DocParagraphDefaults) -> Self {
        self.paragraph = paragraph;
        self
    }

    /// This value with [`Self::character`] set to `character`.
    #[must_use]
    pub fn with_character(mut self, character: RichStyle) -> Self {
        self.character = character;
        self
    }
}
/// Opaque origin for immutable stored-context reconstruction. Cloning it keeps
/// no document/history alive. A decoder may intern this native token under its
/// own file key, but cannot manufacture a live document's lineage numerically.
#[derive(Debug, Clone)]
pub struct DocDefaultsOrigin(Weak<StyleScope>);
impl Default for DocDefaultsOrigin {
    fn default() -> Self {
        Self(Arc::downgrade(&Arc::new(StyleScope)))
    }
}
impl DocDefaultsOrigin {
    /// Mint one foreign source origin without allocating a model or history.
    pub fn new() -> Self {
        Self::default()
    }
    /// Exact native origin equivalence, independent of payload equality.
    pub fn same_origin(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}
impl PartialEq for DocDefaultsOrigin {
    fn eq(&self, other: &Self) -> bool {
        self.same_origin(other)
    }
}
impl Eq for DocDefaultsOrigin {}

/// Immutable origin-qualified context, portable with paragraph/table source.
/// Authored paragraph/character layers and lower ambient values remain separate;
/// there is one native style/default owner and no retained decoder registry.
#[derive(Debug, Clone)]
pub struct DocParagraphDefaultsBinding {
    source: Weak<StyleScope>,
    value: Arc<DocParagraphDefaults>,
    paragraph_authored: bool,
    character: Option<Arc<RichStyle>>,
    ambient: Option<Arc<DocAmbientDefaults>>,
    list_definition: Option<Arc<DocListDefinition>>,
    ambient_list_definition: Option<Arc<DocListDefinition>>,
    table_layers: Arc<Vec<DocTableStyleText>>,
    table_lists: Vec<Option<Arc<DocListDefinition>>>,
}
impl DocParagraphDefaultsBinding {
    /// Compatibility raw paragraph value; neutral if no paragraph layer was
    /// authored. Use authored_definition to distinguish absence from neutral.
    pub fn definition(&self) -> &DocParagraphDefaults {
        &self.value
    }
    /// Raw authored paragraph layer, independently of ambient context.
    pub fn authored_definition(&self) -> Option<&DocParagraphDefaults> {
        self.paragraph_authored.then_some(&self.value)
    }
    /// Raw authored character layer, independently of paragraph defaults.
    pub fn character_defaults(&self) -> Option<&RichStyle> {
        self.character.as_deref()
    }
    /// Lower caller-selected omission context, without authored materialization.
    pub fn ambient_defaults(&self) -> Option<&DocAmbientDefaults> {
        self.ambient.as_deref()
    }
    /// Native origin token for exact codec interning, also after source disposal.
    pub fn origin(&self) -> DocDefaultsOrigin {
        DocDefaultsOrigin(self.source.clone())
    }
    /// Captured conditional table layers in native cascade order. These are
    /// inherited context, never authored paragraph/run properties.
    pub fn table_style_context(&self) -> &[DocTableStyleText] {
        &self.table_layers
    }
    pub(in crate::rich_doc) fn resolved_paragraph(&self) -> DocParagraphDefaults {
        let ordinary = crate::ParagraphTabs::ordinary();
        let mut result = DocParagraphDefaults {
            tab_stops: ordinary.clone(),
            ..Default::default()
        };
        for layer in self
            .ambient
            .as_ref()
            .map(|a| &a.paragraph)
            .into_iter()
            .chain(self.authored_definition())
        {
            result.paragraph = ParagraphFormatting {
                direct: layer.fields,
                ..Default::default()
            }
            .overlay(layer.paragraph, result.paragraph);
            result.tab_stops = layer.tab_stops.resolved_over(&result.tab_stops);
        }
        for layer in self.table_layers.iter() {
            result.paragraph = ParagraphFormatting {
                direct: layer.paragraph.fields,
                ..Default::default()
            }
            .overlay(layer.paragraph.paragraph, result.paragraph);
            result.tab_stops = layer.paragraph.tab_stops.resolved_over(&result.tab_stops);
        }
        result
    }
    pub(in crate::rich_doc) fn is_absent(&self) -> bool {
        !self.paragraph_authored
            && self.character.is_none()
            && self.ambient.is_none()
            && self.table_layers.is_empty()
    }
    pub(crate) fn resolved_character(&self) -> RichStyle {
        let base = self
            .ambient
            .as_ref()
            .map_or_else(RichStyle::plain, |a| a.character.clone());
        let mut value = self
            .character
            .as_ref()
            .map_or(base.clone(), |value| value.overlay_on(base));
        for layer in self.table_layers.iter() {
            value = super::relations::combine(&layer.character, &value, layer.combination);
        }
        value
    }
}
impl PartialEq for DocParagraphDefaultsBinding {
    fn eq(&self, other: &Self) -> bool {
        self.source.ptr_eq(&other.source)
            && self.value == other.value
            && self.paragraph_authored == other.paragraph_authored
            && self.character == other.character
            && self.ambient == other.ambient
            && self.list_definition == other.list_definition
            && self.ambient_list_definition == other.ambient_list_definition
            && self.table_layers == other.table_layers
            && self.table_lists == other.table_lists
    }
}
impl openapp_geo::MemoEq for DocParagraphDefaultsBinding {
    fn memo_eq(&self, other: &Self) -> bool {
        self.source.ptr_eq(&other.source)
            && self.value.memo_eq(&other.value)
            && self.paragraph_authored == other.paragraph_authored
            && self.character.memo_eq(&other.character)
            && self.ambient.memo_eq(&other.ambient)
            && self.list_definition.memo_eq(&other.list_definition)
            && self
                .ambient_list_definition
                .memo_eq(&other.ambient_list_definition)
            && self.table_layers.memo_eq(&other.table_layers)
            && self.table_lists.memo_eq(&other.table_lists)
    }
}
openapp_geo::memo_eq_fields!(DocParagraphDefaults {
    paragraph,
    fields,
    tab_stops
});
openapp_geo::memo_eq_fields!(DocAmbientDefaults {
    paragraph,
    character
});
impl StyleStore {
    pub(in crate::rich_doc) fn defaults_binding(&self) -> Option<DocParagraphDefaultsBinding> {
        self.paragraph_defaults.clone()
    }
}
impl RichDocModel {
    /// Raw authored paragraph root; ambient-only context is not an authored root.
    pub fn document_paragraph_defaults(&self) -> Option<&DocParagraphDefaults> {
        self.styles
            .paragraph_defaults
            .as_ref()
            .and_then(|b| b.authored_definition())
    }
    /// Raw independent authored character root, without resolved materialization.
    pub fn document_character_defaults(&self) -> Option<&RichStyle> {
        self.styles
            .paragraph_defaults
            .as_ref()
            .and_then(|b| b.character_defaults())
    }
    /// Raw lower omission context selected by the caller, if any.
    pub fn document_ambient_defaults(&self) -> Option<&DocAmbientDefaults> {
        self.styles
            .paragraph_defaults
            .as_ref()
            .and_then(|b| b.ambient_defaults())
    }
    /// This document's native context origin, suitable for stored local captures.
    pub fn defaults_origin(&self) -> DocDefaultsOrigin {
        DocDefaultsOrigin(Arc::downgrade(&self.styles.scope))
    }
    /// Capture all current context, including meaningful absence, without a source
    /// write or mutable bank. Captures remain independent of later root changes.
    pub fn capture_defaults_context(&self) -> DocParagraphDefaultsBinding {
        self.styles.portable_defaults()
    }
    /// Validate immutable stored context against already registered native list
    /// identities. No model/version/history is allocated or changed; applications
    /// retain their file keys while native origin/sequence identities stay opaque.
    pub fn import_defaults_context(
        &self,
        origin: &DocDefaultsOrigin,
        paragraph: Option<DocParagraphDefaults>,
        character: Option<RichStyle>,
        ambient: Option<DocAmbientDefaults>,
    ) -> Result<DocParagraphDefaultsBinding, DocStyleError> {
        let normalize =
            |mut p: DocParagraphDefaults| -> Result<DocParagraphDefaults, DocStyleError> {
                p.paragraph = normalized_paragraph_properties(p.paragraph)?;
                Ok(p)
            };
        let paragraph = paragraph.map(normalize).transpose()?;
        if character.as_ref().is_some_and(|c| !valid_character(c))
            || ambient
                .as_ref()
                .is_some_and(|a| !valid_character(&a.character))
        {
            return Err(DocStyleError::InvalidDefinition);
        }
        let ambient = ambient
            .map(|mut a| {
                a.paragraph = normalize(a.paragraph)?;
                Ok::<_, DocStyleError>(a)
            })
            .transpose()?;
        let list = |p: Option<&DocParagraphDefaults>| {
            p.and_then(|p| p.paragraph.list_instance)
                .map(|id| {
                    self.lists
                        .definition_snapshot(id)
                        .ok_or(DocStyleError::InvalidDefinition)
                })
                .transpose()
        };
        let list_definition = list(paragraph.as_ref())?;
        let ambient_list_definition = list(ambient.as_ref().map(|a| &a.paragraph))?;
        Ok(DocParagraphDefaultsBinding {
            source: origin.0.clone(),
            paragraph_authored: paragraph.is_some(),
            value: Arc::new(paragraph.unwrap_or_default()),
            character: character.map(Arc::new),
            ambient: ambient.map(Arc::new),
            list_definition,
            ambient_list_definition,
            table_layers: Arc::new(Vec::new()),
            table_lists: Vec::new(),
        })
    }
    /// Restore conditional inherited table layers on an existing immutable
    /// default capture. The original authored/ambient layers and origin remain
    /// separate. Native list identities must already be registered; this query
    /// validates everything before returning and never changes the model.
    pub fn import_table_style_context(
        &self,
        context: &DocParagraphDefaultsBinding,
        mut layers: Vec<DocTableStyleText>,
    ) -> Result<DocParagraphDefaultsBinding, DocStyleError> {
        let mut lists = Vec::new();
        for layer in &mut layers {
            layer.paragraph.paragraph = normalized_paragraph_properties(layer.paragraph.paragraph)?;
            if !valid_character(&layer.character) {
                return Err(DocStyleError::InvalidDefinition);
            }
            lists.push(
                layer
                    .paragraph
                    .paragraph
                    .list_instance
                    .map(|id| {
                        self.lists
                            .definition_snapshot(id)
                            .ok_or(DocStyleError::InvalidDefinition)
                    })
                    .transpose()?,
            );
        }
        let mut value = context.clone();
        value.table_layers = Arc::new(layers);
        value.table_lists = lists;
        Ok(value)
    }
    /// Whether context comes from this native lineage, even when its captured
    /// value is historical. Payload equality does not imply local ownership.
    pub fn paragraph_defaults_context_is_local(
        &self,
        context: &DocParagraphDefaultsBinding,
    ) -> bool {
        context.source.ptr_eq(&Arc::downgrade(&self.styles.scope))
    }
    fn set_defaults_layers(
        &mut self,
        paragraph: Option<DocParagraphDefaults>,
        character: Option<RichStyle>,
        ambient: Option<DocAmbientDefaults>,
    ) -> Result<bool, DocStyleError> {
        let has_context = paragraph.is_some() || character.is_some() || ambient.is_some();
        let binding =
            self.import_defaults_context(&self.defaults_origin(), paragraph, character, ambient)?;
        let binding = has_context.then_some(binding);
        if self.styles.paragraph_defaults == binding {
            return Ok(false);
        }
        self.styles.paragraph_defaults = binding;
        self.version += 1;
        self.refresh_document_default_contexts();
        self.refresh_all_style_references();
        Ok(true)
    }
    /// Replace only the authored paragraph root. Character/ambient layers and
    /// immutable foreign contexts keep their independently retained source.
    pub fn set_document_paragraph_defaults(
        &mut self,
        value: Option<DocParagraphDefaults>,
    ) -> Result<bool, DocStyleError> {
        self.set_defaults_layers(
            value,
            self.document_character_defaults().cloned(),
            self.document_ambient_defaults().cloned(),
        )
    }
    /// Replace only the authored character root as one native source update.
    /// None inherits ambient/native fallback; an explicit neutral packet owns it.
    pub fn set_document_character_defaults(
        &mut self,
        value: Option<RichStyle>,
    ) -> Result<bool, DocStyleError> {
        self.set_defaults_layers(
            self.document_paragraph_defaults().cloned(),
            value,
            self.document_ambient_defaults().cloned(),
        )
    }
    /// Replace lower caller-selected context without authoring paragraph/run
    /// values or changing ordinary native defaults in unrelated documents.
    pub fn set_document_ambient_defaults(
        &mut self,
        value: Option<DocAmbientDefaults>,
    ) -> Result<bool, DocStyleError> {
        self.set_defaults_layers(
            self.document_paragraph_defaults().cloned(),
            self.document_character_defaults().cloned(),
            value,
        )
    }
    pub(in crate::rich_doc) fn refresh_document_default_contexts(&mut self) {
        let binding = self.styles.defaults_binding();
        let scope = Arc::downgrade(&self.styles.scope);
        let map = |format: &mut ParagraphFormatting| {
            if format
                .document_defaults
                .as_ref()
                .is_some_and(|old| !old.source.ptr_eq(&scope))
            {
                return false;
            }
            if format.document_defaults.memo_eq(&binding) {
                return false;
            }
            format.document_defaults = binding.clone();
            true
        };
        self.refresh_paragraph_formatting(&map);
        self.refresh_run_styles(&|raw| {
            let mut value = raw.clone();
            if raw
                .default_context
                .as_ref()
                .is_some_and(|old| old.source.ptr_eq(&scope))
            {
                value.default_context = binding.clone();
            }
            value
        });
        for index in 0..self.blocks.len() {
            if let Some(table) = self.blocks[index].as_table() {
                if table
                    .paragraph_defaults
                    .as_ref()
                    .is_none_or(|old| old.source.ptr_eq(&scope))
                {
                    self.table_mut(index).paragraph_defaults = binding.clone();
                    self.touch(index);
                }
            }
        }
    }
    /// Explicitly use this document's current baseline for addressed source.
    /// Source-preserving paste otherwise retains its origin-qualified capture.
    pub fn inherit_document_paragraph_defaults(
        &mut self,
        selection: DocSelection,
    ) -> Result<bool, DocStyleError> {
        let binding = self.styles.defaults_binding();
        story_edit::formatting::map_paragraph(self, selection, &|props, format| {
            let mut format = format.clone();
            format.document_defaults = binding.clone();
            (props, format)
        })
        .ok_or(DocStyleError::InvalidSelection)
    }
}

impl std::ops::Deref for DocParagraphDefaultsBinding {
    type Target = DocParagraphDefaults;
    fn deref(&self) -> &Self::Target {
        &self.value
    }
}
impl DocParagraphDefaultsBinding {
    pub(super) fn adopted(&self, lists: &mut super::super::lists::ListStore) -> Self {
        let mut value = self.clone();
        if let Some(source) = self.value.paragraph.list_instance {
            let id = lists.adopt_definition(
                source,
                self.list_definition
                    .as_ref()
                    .expect("validated native default counter capture"),
            );
            if id != source {
                let mut raw = (*self.value).clone();
                raw.paragraph.list_instance = Some(id);
                value.value = Arc::new(raw);
            }
        }
        if let Some(source) = self
            .ambient
            .as_ref()
            .and_then(|a| a.paragraph.paragraph.list_instance)
        {
            let id = lists.adopt_definition(
                source,
                self.ambient_list_definition
                    .as_ref()
                    .expect("validated native ambient counter capture"),
            );
            if id != source {
                let mut raw = (**self.ambient.as_ref().unwrap()).clone();
                raw.paragraph.paragraph.list_instance = Some(id);
                value.ambient = Some(Arc::new(raw));
            }
        }
        if !self.table_layers.is_empty() {
            let mut layers = (*self.table_layers).clone();
            for (layer, definition) in layers.iter_mut().zip(&self.table_lists) {
                if let Some(id) = layer.paragraph.paragraph.list_instance {
                    layer.paragraph.paragraph.list_instance = Some(
                        lists.adopt_definition(
                            id,
                            definition
                                .as_ref()
                                .expect("validated table context counter"),
                        ),
                    );
                }
                if let Some(context) = &layer.character.default_context {
                    layer.character.default_context = Some(context.adopted(lists));
                }
            }
            value.table_layers = Arc::new(layers);
        }
        value
    }
    fn refresh_list(&mut self, id: ListInstanceId, definition: &Arc<DocListDefinition>) -> bool {
        let mut changed = false;
        if self.value.paragraph.list_instance == Some(id)
            && self.list_definition.as_ref() != Some(definition)
        {
            self.list_definition = Some(definition.clone());
            changed = true;
        }
        if self
            .ambient
            .as_ref()
            .and_then(|a| a.paragraph.paragraph.list_instance)
            == Some(id)
            && self.ambient_list_definition.as_ref() != Some(definition)
        {
            self.ambient_list_definition = Some(definition.clone());
            changed = true;
        }
        changed
    }
}
impl RichDocModel {
    pub(in crate::rich_doc) fn refresh_default_list_capture(&mut self, id: ListInstanceId) {
        let Some(definition) = self.lists.definition_snapshot(id) else {
            return;
        };
        if let Some(binding) = self.styles.paragraph_defaults.as_mut() {
            binding.refresh_list(id, &definition);
        }
        self.refresh_paragraph_formatting(&|format| {
            format
                .document_defaults
                .as_mut()
                .is_some_and(|binding| binding.refresh_list(id, &definition))
        });
        self.refresh_run_styles(&|raw| {
            let mut value = raw.clone();
            if let Some(context) = value.default_context.as_mut() {
                context.refresh_list(id, &definition);
            }
            value
        });
        for index in 0..self.blocks.len() {
            if self.blocks[index]
                .as_table()
                .is_some_and(|table| table.paragraph_defaults.is_some())
                && self
                    .table_mut(index)
                    .paragraph_defaults
                    .as_mut()
                    .unwrap()
                    .refresh_list(id, &definition)
            {
                self.touch(index);
            }
        }
    }
}

impl StyleStore {
    pub(in crate::rich_doc) fn portable_defaults(&self) -> DocParagraphDefaultsBinding {
        self.defaults_binding().unwrap_or_else(|| {
            static EMPTY: std::sync::OnceLock<Arc<DocParagraphDefaults>> =
                std::sync::OnceLock::new();
            DocParagraphDefaultsBinding {
                source: Arc::downgrade(&self.scope),
                value: EMPTY
                    .get_or_init(|| Arc::new(DocParagraphDefaults::default()))
                    .clone(),
                list_definition: None,
                paragraph_authored: false,
                character: None,
                ambient: None,
                ambient_list_definition: None,
                table_layers: Arc::new(Vec::new()),
                table_lists: Vec::new(),
            }
        })
    }
}
impl RichDocModel {
    pub(in crate::rich_doc) fn portable_paragraph_formatting(
        &self,
        mut format: ParagraphFormatting,
    ) -> ParagraphFormatting {
        let base = format
            .document_defaults
            .clone()
            .unwrap_or_else(|| self.styles.portable_defaults());
        format.document_defaults = Some(if let Some(layers) = format.table_context.take() {
            self.import_table_style_context(&base, (*layers).clone())
                .expect("validated live table context")
        } else {
            base
        });
        format
    }
    pub(in crate::rich_doc) fn capture_run_default_context(
        &self,
        raw: &mut RichStyle,
        context: &DocParagraphDefaultsBinding,
    ) {
        if context.table_style_context().is_empty() {
            if raw.default_context.is_none() {
                raw.default_context = Some(context.clone());
            }
        } else {
            let base = raw.default_context.as_ref().unwrap_or(context);
            raw.default_context = Some(
                self.import_table_style_context(base, context.table_style_context().to_vec())
                    .expect("validated copied table context"),
            );
        }
    }
    // An absent source baseline is meaningful during source-preserving paste.
    // Capture neutral provenance only in the existing clipboard snapshot; do
    // not author a default layer, rewrite source or materialize empty cells.
    pub(in crate::rich_doc) fn capture_clip_default_context(&self, slice: &mut DocClipSlice) {
        self.capture_clip_notes(slice);
        let context = self.styles.portable_defaults();
        for (_, _, format) in &mut slice.paragraphs {
            *format = self.portable_paragraph_formatting(format.clone());
        }
        let mut runs = Vec::new();
        for (lo, hi, raw) in &slice.runs {
            let mut cuts = vec![*lo];
            cuts.extend(
                slice
                    .paragraphs
                    .iter()
                    .map(|(at, _, _)| *at)
                    .filter(|at| *at > *lo && *at < *hi),
            );
            cuts.push(*hi);
            for cut in cuts.windows(2) {
                let mut value = raw.clone();
                let source = slice
                    .paragraphs
                    .iter()
                    .rev()
                    .find(|(at, _, _)| *at <= cut[0])
                    .and_then(|(_, _, format)| format.document_defaults.as_ref())
                    .unwrap_or(&context);
                self.capture_run_default_context(&mut value, source);
                runs.push((cut[0], cut[1], value));
            }
        }
        slice.runs = runs;
        for region in &mut slice.section_regions {
            for paragraph in &mut region.content {
                if paragraph.formatting.document_defaults.is_none() {
                    paragraph.formatting.document_defaults = Some(context.clone());
                }
            }
        }
        for (_, block) in &mut slice.atomics {
            if let DocBlock::Table(table) = block {
                let binding = table
                    .paragraph_defaults
                    .get_or_insert_with(|| context.clone())
                    .clone();
                for (address, mut cell) in table.grid.occupied_cells() {
                    for paragraph in &mut cell.paras {
                        if paragraph.formatting.document_defaults.is_none() {
                            paragraph.formatting.document_defaults = Some(binding.clone());
                        }
                    }
                    table.grid.set_cell(address, cell);
                }
            }
        }
    }
}

impl DocTable {
    /// Raw lower default-context owner, independent of occupied/covered original
    /// projections. This query never materializes a cell or probes a new row.
    pub fn paragraph_defaults_context(&self) -> Option<&DocParagraphDefaultsBinding> {
        self.paragraph_defaults.as_ref()
    }
}
impl RichDocModel {
    /// Restore a table's exact lower immutable context. Existing originals keep
    /// their own overriding captures. Portable native counters are adopted by
    /// the existing list store; foreign target tables refuse before adoption.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a validated target block that is not a table.
    pub fn set_table_paragraph_defaults_context(
        &mut self,
        table: BlockId,
        value: Option<DocParagraphDefaultsBinding>,
    ) -> Result<bool, DocStyleError> {
        let index = self
            .blocks
            .iter()
            .position(|b| b.id() == table)
            .ok_or(DocStyleError::InvalidSelection)?;
        let original = self.blocks[index]
            .as_table()
            .ok_or(DocStyleError::InvalidSelection)?;
        if original.paragraph_defaults == value {
            return Ok(false);
        }
        let value = value.map(|v| v.adopted(&mut self.lists));
        if self.blocks[index]
            .as_table()
            .expect("validated target table")
            .paragraph_defaults
            == value
        {
            return Ok(false);
        }
        self.table_mut(index).paragraph_defaults = value;
        self.touch(index);
        Ok(true)
    }
}
